use super::*;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum Grade {
    C,
    B,
    Bbb,
    A,
    APlus,
    Aa,
    AaPlus,
    Aaa,
}
impl Grade {
    fn spread(self) -> u32 {
        match self {
            Self::Aaa => 0,
            Self::AaPlus => 25,
            Self::Aa => 55,
            Self::APlus => 85,
            Self::A => 125,
            Self::Bbb => 200,
            Self::B => 375,
            Self::C => 700,
        }
    }
    fn down(self) -> Self {
        match self {
            Self::Aaa => Self::AaPlus,
            Self::AaPlus => Self::Aa,
            Self::Aa => Self::APlus,
            Self::APlus => Self::A,
            Self::A => Self::Bbb,
            Self::Bbb => Self::B,
            Self::B | Self::C => Self::C,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Credit {
    pub grade: Grade,
    pub defaults: u32,
}
impl Credit {
    /// Underwriting terms in basis points; not production modifiers.
    pub fn required_yield_bp(&self, base_yield_bp: u16, overseas: bool) -> u32 {
        u32::from(base_yield_bp)
            .saturating_add(self.grade.spread())
            .saturating_add(
                self.defaults
                    .saturating_mul(if overseas { 150 } else { 100 }),
            )
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Frequency {
    Quarterly,
    Annual,
}
impl Frequency {
    fn months(self) -> u32 {
        match self {
            Self::Quarterly => 3,
            Self::Annual => 12,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub id: Id,
    pub polity: Id,
    pub money: Money,
    pub face: u64,
    /// Stable ID of an existing fiscal obligation in the book.
    pub outlay: Id,
    pub base_yield_bp: u16,
    pub coupon_bp: u16,
    pub frequency: Frequency,
    pub periods: u16,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Bid {
    pub account: Id,
    pub max_units: u64,
    pub reserve_floor: u64,
    pub min_grade: Grade,
    pub min_yield_bp: u16,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Status {
    Current,
    InArrears,
    Repaid,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Bond {
    pub terms: Issue,
    pub holders: BTreeMap<Id, u64>,
    pub issue_day: u32,
    pub due_days: Vec<u32>,
    pub settled: u16,
    pub status: Status,
    pub first_missed: Option<u32>,
}

// Gregorian day zero is 1900-01-01; re-anchor each coupon to the original issue day-of-month.
fn leap(y: u32) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}
fn month_len(y: u32, m: u32) -> u32 {
    match m {
        4 | 6 | 9 | 11 => 30,
        2 => 28 + u32::from(leap(y)),
        _ => 31,
    }
}
fn before_year(y: u32) -> u32 {
    let a = y - 1;
    365 * a + a / 4 - a / 100 + a / 400
}
fn schedule(day: u32, f: Frequency, n: u16) -> Result<Vec<u32>> {
    if n == 0 || n > 400 || day >= before_year(9900) - before_year(1900) {
        return Err(Error::Terms);
    }
    let mut left = day;
    let mut y = 1900;
    while left >= 365 + u32::from(leap(y)) {
        left -= 365 + u32::from(leap(y));
        y += 1;
    }
    let mut m = 1;
    while left >= month_len(y, m) {
        left -= month_len(y, m);
        m += 1;
    }
    let mut out = vec![];
    for p in 1..=n {
        let idx = y * 12 + (m - 1) + u32::from(p) * f.months();
        let (yy, mm) = (idx / 12, idx % 12 + 1);
        let days = before_year(yy) - before_year(1900)
            + (1..mm).map(|i| month_len(yy, i)).sum::<u32>()
            + (left + 1).min(month_len(yy, mm))
            - 1;
        out.push(days);
    }
    Ok(out)
}

impl FinanceBook {
    pub fn standing(&self, polity: &str) -> Option<&Credit> {
        self.credit.get(polity)
    }
    pub fn bond(&self, id: &str) -> Option<&Bond> {
        self.bonds.get(id)
    }
    /// All-or-none issue at par. Allocate firm bids by required yield, then by account ID.
    pub fn issue(&mut self, terms: Issue, bids: Vec<Bid>) -> Result<()> {
        if self.bonds.contains_key(&terms.id) {
            return Err(Error::Duplicate);
        }
        if terms.id.trim().is_empty()
            || terms.face == 0
            || terms.coupon_bp > 10_000
            || matches!(&terms.money,Money::Notes(p) if p!=&terms.polity)
        {
            return Err(Error::Terms);
        }
        let treasury = self
            .treasuries
            .get(&terms.polity)
            .ok_or(Error::Unknown)?
            .clone();
        let obligation = self.outlays.get(&terms.outlay).ok_or(Error::Unknown)?;
        if obligation.terms.polity != terms.polity || obligation.terms.money != terms.money {
            return Err(Error::Identity);
        }
        let usable = self.available_cash(&treasury, &terms.money)?;
        if terms.face > obligation.unfunded()?.saturating_sub(usable) {
            return Err(Error::OutsideDeficit);
        }
        let reserved = obligation
            .reserved
            .checked_add(terms.face)
            .ok_or(Error::Overflow)?;
        let standing = self.credit.get(&terms.polity).ok_or(Error::Unknown)?;
        let due_days = schedule(self.day, terms.frequency, terms.periods)?;
        let mut seen = std::collections::BTreeSet::new();
        let mut eligible = vec![];
        for b in bids {
            if !seen.insert(b.account.clone()) {
                return Err(Error::Duplicate);
            }
            let a = self.accounts.get(&b.account).ok_or(Error::Unknown)?;
            if !matches!(a.role, Role::Bank | Role::Capitalist | Role::Syndicate)
                || b.max_units == 0
            {
                return Err(Error::Terms);
            }
            let yield_bp = standing
                .required_yield_bp(terms.base_yield_bp, a.polity != terms.polity)
                .max(u32::from(b.min_yield_bp));
            if u32::from(terms.coupon_bp) >= yield_bp && standing.grade >= b.min_grade {
                let usable = self
                    .balance(&b.account, &terms.money)?
                    .saturating_sub(b.reserve_floor)
                    .min(b.max_units);
                if usable > 0 {
                    eligible.push((yield_bp, b.account, usable));
                }
            }
        }
        eligible.sort();
        let mut left = terms.face;
        let mut holders = BTreeMap::new();
        let mut posts = vec![];
        for (_, id, units) in eligible {
            if left == 0 {
                break;
            }
            let take = units.min(left);
            left -= take;
            holders.insert(id.clone(), take);
            posts.push(Posting {
                day: self.day,
                debit_from: id,
                credit_to: treasury.clone(),
                money: terms.money.clone(),
                units: take,
                purpose: Purpose::BondSubscription {
                    bond: terms.id.clone(),
                },
            });
        }
        if left > 0 {
            return Err(Error::NotSubscribed);
        }
        self.apply(posts)?;
        self.outlays
            .get_mut(&terms.outlay)
            .expect("validated obligation")
            .reserved = reserved;
        self.bonds.insert(
            terms.id.clone(),
            Bond {
                terms,
                holders,
                issue_day: self.day,
                due_days,
                settled: 0,
                status: Status::Current,
                first_missed: None,
            },
        );
        Ok(())
    }
    /// Close the preceding interval and service dues on the new date. Repeating a day cannot pay twice.
    pub fn advance_to(&mut self, day: u32) -> Result<()> {
        if day == self.day {
            return Ok(());
        }
        if self.day.checked_add(1) != Some(day) {
            return Err(Error::Clock);
        }
        // Only due days need an atomic rollback copy, not the daily fast path.
        if !self.bonds.values().any(|b| {
            b.due_days
                .get(usize::from(b.settled))
                .is_some_and(|&d| d <= day)
        }) {
            self.day = day;
            return Ok(());
        }
        let mut stage = self.clone();
        stage.day = day;
        let mut due = std::collections::BTreeSet::new();
        for (id, b) in &stage.bonds {
            if let Some(&d) = b.due_days.get(usize::from(b.settled)) {
                if d <= day {
                    due.insert((d, id.clone()));
                }
            }
        }
        while let Some((_, id)) = due.pop_first() {
            if stage.service(&id)? {
                let b = &stage.bonds[&id];
                if let Some(&d) = b.due_days.get(usize::from(b.settled)) {
                    if d <= day {
                        due.insert((d, id));
                    }
                }
            }
        }
        *self = stage;
        Ok(())
    }
    fn service(&mut self, id: &str) -> Result<bool> {
        let b = &self.bonds[id];
        let t = &b.terms;
        let period = b.settled.checked_add(1).ok_or(Error::Overflow)?;
        let treasury = self.treasuries[&t.polity].clone();
        let mut posts = vec![];
        let mut total = 0u128;
        let divisor = 10_000u128 * (12 / u128::from(t.frequency.months()));
        for (holder, &face) in &b.holders {
            // Difference of cumulative coupon entitlements preserves fractional carry across dates.
            let annual = u128::from(face) * u128::from(t.coupon_bp);
            let interest =
                annual * u128::from(period) / divisor - annual * u128::from(period - 1) / divisor;
            if interest > 0 {
                posts.push(Posting {
                    day: self.day,
                    debit_from: treasury.clone(),
                    credit_to: holder.clone(),
                    money: t.money.clone(),
                    units: u64::try_from(interest).map_err(|_| Error::Overflow)?,
                    purpose: Purpose::Interest {
                        bond: id.into(),
                        period,
                    },
                });
                total += interest;
            }
            if period == t.periods {
                posts.push(Posting {
                    day: self.day,
                    debit_from: treasury.clone(),
                    credit_to: holder.clone(),
                    money: t.money.clone(),
                    units: face,
                    purpose: Purpose::Redemption { bond: id.into() },
                });
                total += u128::from(face);
            }
        }
        if u128::from(self.available_cash(&treasury, &t.money)?) < total {
            if b.first_missed.is_none() {
                let credit = self.credit.get_mut(&t.polity).ok_or(Error::Unknown)?;
                credit.defaults = credit.defaults.checked_add(1).ok_or(Error::Overflow)?;
                credit.grade = credit.grade.down();
            }
            let b = self.bonds.get_mut(id).ok_or(Error::Unknown)?;
            b.first_missed.get_or_insert(self.day);
            b.status = Status::InArrears;
            return Ok(false);
        }
        self.apply(posts)?;
        let b = self.bonds.get_mut(id).ok_or(Error::Unknown)?;
        b.settled = period;
        b.status = if period == b.terms.periods {
            Status::Repaid
        } else {
            Status::Current
        };
        Ok(true)
    }
}
