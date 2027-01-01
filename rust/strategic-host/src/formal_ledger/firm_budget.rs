//! One wallet per legal payer. A weekly allotment is a real reservation,
//! not a second balance. Cleared proceeds are attribution, never new money.
use super::*;
use crate::formal_clock::MINUTES_PER_DAY;

const WEEK: i64 = 7;
const HOLD: &str = "factory-hold:";
const TOP_UP: &str = "factory-cart:";
const CREDIT: &str = "factory-refund:";

pub(super) fn restricted(id: &str) -> bool {
    [HOLD, TOP_UP, CREDIT, "facility-service:", "upkeep:"].iter().any(|s| id.starts_with(s))
}

#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Book(BTreeMap<String, Wallet>);

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wallet {
    day: i64,
    wages: i64,
    sites: BTreeMap<String, Site>,
    // Only the first opening of the day may add its quote to next week's
    // forecast. A restored wallet already includes the settled day's work.
    #[serde(skip)]
    collect_quotes: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Site {
    operator: String,
    since: i64,
    // Exclusive of grant; net of wages, distributions and all other debits.
    cleared: i64,
    grant: i64,
    requested: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shop: Option<ShopWear>,
}

/// Unbilled work only. The enclosing wallet and site supply the account,
/// operator and firm, including their ordinary retirement on a transfer.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShopWear {
    day: i64,
    // LCM(40, 350). One residue preserves both physical thresholds.
    posts: u16,
    fractions: [u8; 2],
}

fn period(day: i64) -> i64 { (day - 1) / WEEK }
fn key(day: i64, account: &str, firm: &str) -> String {
    format!("{HOLD}{}:{}:{account}:{firm}", period(day), account.len())
}

// Integer largest remainders; rotate exact ties between weeks. BTreeMap
// supplies canonical order even when the list of shifts is reversed.
pub(crate) fn allocate(cash: i64, demand: &BTreeMap<String, i64>, week: i64) -> BTreeMap<String, i64> {
    let due: i128 = demand.values().map(|&v| i128::from(v)).sum();
    if due <= cash as i128 { return demand.clone(); }
    let mut left = cash;
    let mut shares = BTreeMap::new();
    let mut remainders = Vec::new();
    let n = demand.len();
    for (i, (site, value)) in demand.iter().enumerate() {
        let numerator = i128::from(*value) * i128::from(cash);
        let grant = (numerator / due) as i64;
        left -= grant;
        shares.insert(site.clone(), grant);
        remainders.push((-(numerator % due), (i + n - week as usize % n) % n, site));
    }
    remainders.sort_unstable();
    for (_, _, site) in remainders.into_iter().take(left as usize) {
        *shares.get_mut(site).unwrap() += 1;
    }
    shares
}

impl Book {
    /// A failed guarantee may have consumed cleared proceeds at the sponsor.
    /// No other factory's budget participates in the advance.
    pub(super) fn save_payer(&self, payer: &str) -> impl FnOnce(&mut Self) + 'static {
        let saved = self.0.get_key_value(payer).map(|(id, wallet)| (id.clone(), wallet.clone()));
        move |book| {
            if let Some((id, wallet)) = saved { book.0.insert(id, wallet); }
        }
    }

    pub(super) fn is_empty(&self) -> bool { self.0.is_empty() }

    pub(super) fn tracks(&self, payer: &str) -> bool { self.0.contains_key(payer) }

    // Called only after a new PlantInvoice has actually cleared, never on a
    // quote, conversion, subsidy, replay of a transfer or restore of history.
    pub(super) fn earned(&mut self, payer: &str, site: &str, amount: i64) {
        let Some(wallet) = self.0.get_mut(payer) else { return };
        let Some(key) = site.strip_prefix("site:") else { return };
        if let Some(row) = wallet.sites.get_mut(&format!("firm:{key}")) {
            row.cleared += amount;
        }
    }

    pub(super) fn debit(&mut self, tx: &Receipt<'_>, reference: &str, closing: i64) {
        let Some(wallet) = self.0.get_mut(tx.from) else { return };
        // Authorized maintenance is accounted once, at batch commit.
        if restricted(tx.id) { return; }
        let key = reference.strip_prefix("site:").map(|k| format!("firm:{k}"));
        let target = key.as_deref().unwrap_or(reference);
        let mut rest = tx.amount;
        if let Some(row) = wallet.sites.get_mut(target) {
            let used = row.cleared.min(rest);
            row.cleared -= used;
            rest -= used;
            // Assigned wages and distributions cannot spend a sibling's
            // provenance. Other cash outlays remain attributable only to
            // the payer; reserve every sibling's unused ordinary grant.
            let grant: i64 = wallet.sites.values().map(|s| s.grant).sum();
            rest = rest.min((wallet.earned() + grant - closing).max(0));
            if rest == 0 { return; }
        }
        // Unlabelled senior parent payments retire provenance pro rata.
        // A later loan or unrelated deposit must not resurrect spent income.
        let earned: BTreeMap<_, _> = wallet.sites.iter().map(|(k,s)| (k.clone(), s.cleared)).collect();
        for (key, used) in allocate(rest, &earned, period(wallet.day)) {
            wallet.sites.get_mut(&key).unwrap().cleared -= used;
        }
    }
}

impl Wallet {
    fn earned(&self) -> i64 { self.sites.values().map(|s| s.cleared).sum() }
}

// Snapshot before production: the first shift's actual receipt belongs
// exclusively to the earning site; it must not change a sibling's grant.
pub(crate) struct Opening {
    free: i64,
    prior: BTreeMap<String, i64>,
    daily_base: BTreeMap<String, i64>,
}

impl Opening {
    pub(crate) fn shop_base(&mut self, firm: &str, bill: i64) {
        self.daily_base.insert(firm.to_owned(), bill);
    }
}

// A policy only divides an existing amount between supplies and repairs.
// The ledger owns the payer, the sites, all ceilings and the reservations.
type WeekSplit<'a> = dyn Fn(&str, i64, [i64; 2]) -> [i64; 2] + 'a;

fn divide_week(split: &WeekSplit<'_>, operator: &str, cash: i64, gaps: [i64; 2]) -> io::Result<[i64; 2]> {
    let grant = split(operator, cash, gaps);
    if grant.iter().zip(gaps).any(|(&n, gap)| !(0..=gap).contains(&n))
        || grant[0].checked_add(grant[1]) != Some(cash.min(gaps[0].saturating_add(gaps[1]))) {
        return Err(invalid("invalid factory function allocation"));
    }
    Ok(grant)
}

impl Ledger {
    /// Bind every site before the first production posting, including idle
    /// lines. A change of operator invalidates both the old claim and hold.
    pub(crate) fn open_factory_day(
        &mut self, day: i64, roster: Vec<(String, String, String)>,
        unpaid: impl Fn(&str) -> u64,
    ) -> io::Result<BTreeMap<String, Opening>> {
        if day < 0 || self.factory.0.values().any(|w| day < w.day) {
            return Err(invalid("out of order factory budget"));
        }
        let fresh = self.factory.0.values().all(|w| day != w.day);
        let mut active = BTreeMap::<String, BTreeMap<String, String>>::new();
        for (firm, operator, owner) in roster {
            let Some(balance) = self.default_account(&owner) else { continue };
            if !self.accounts[balance.account_id].firm_role() { continue; }
            let sites = active.entry(balance.account_id.into()).or_default();
            if sites.insert(firm, operator).is_some() { return Err(invalid("duplicate operating site")); }
        }
        let mut releases = Vec::new();
        let mut next = BTreeMap::new();
        for (payer, mut old) in std::mem::take(&mut self.factory.0) {
            let renewed = period(old.day) != period(day);
            let mut wallet = Wallet::default();
            for (firm, mut row) in std::mem::take(&mut old.sites) {
                let current = active.get(&payer).and_then(|s| s.get(&firm)) == Some(&row.operator);
                if (renewed || !current) && row.grant > 0 {
                    releases.push((key(old.day, &payer, &firm), row.grant));
                    row.grant = 0;
                }
                if current {
                    if period(day) > period(old.day) + 1 { row.requested = 0; }
                    wallet.sites.insert(firm, row);
                }
            }
            if !wallet.sites.is_empty() { next.insert(payer, wallet); }
        }
        for (id, amount) in releases { self.release_checked(&id, amount)?; }
        let mut opening = BTreeMap::new();
        for (payer, sites) in active {
            let wallet = next.entry(payer.clone()).or_insert_with(Wallet::default);
            wallet.day = day;
            wallet.collect_quotes = fresh;
            wallet.wages = unpaid(&payer).min(MAX_AMOUNT as u64) as i64;
            for (firm, operator) in sites {
                wallet.sites.entry(firm).or_insert_with(|| Site { operator, since: day, ..Site::default() });
            }
            let account = &self.accounts[&payer];
            // Do not turn today's production deposits into pooled money.
            let ordinary = (account.balance - account.reserved - wallet.wages - wallet.earned()).max(0);
            if fresh && (day - 1) % WEEK == 0 {
                let prior = wallet.sites.iter().map(|(firm, site)| (firm.clone(),site.cleared)).collect();
                opening.insert(payer, Opening { free: ordinary, prior, daily_base: BTreeMap::new() });
            }
        }
        self.factory.0 = next;
        Ok(opening)
    }

    /// First-day quote x7 or last week's submitted need, whichever is
    /// larger. No shortage is financed from a sibling's retained proceeds.
    pub(crate) fn plan_factory_week(
        &mut self, opening: BTreeMap<String, Opening>, quotes: &BTreeMap<String, i64>,
        overhauls: &BTreeMap<String, i64>,
    ) -> io::Result<()> {
        self.plan_factory_week_with(opening, quotes, overhauls, |_, _| true, None)
    }

    pub(crate) fn plan_factory_week_with(
        &mut self, opening: BTreeMap<String, Opening>, quotes: &BTreeMap<String, i64>,
        overhauls: &BTreeMap<String, i64>, supplies_enabled: impl Fn(&str, &str) -> bool,
        split: Option<&WeekSplit<'_>>,
    ) -> io::Result<()> {
        for (payer, morning) in opening {
            let account = &self.accounts[&payer];
            let wallet = &self.factory.0[&payer];
            let day = wallet.day;
            let cash = morning.free.min((account.balance - account.reserved - wallet.wages - wallet.earned()).max(0));
            let mut bids = BTreeMap::new();
            let mut needs = BTreeMap::<&str, [BTreeMap<String, i64>; 2]>::new();
            let policy = split.filter(|_| wallet.sites.len() > 1 && cash > 0);
            for (firm, row) in &wallet.sites {
                let first = quotes.get(firm).copied().unwrap_or(0);
                let overhaul = overhauls.get(firm).copied().unwrap_or(0);
                let supplies = if supplies_enabled(&row.operator, firm) {
                    // A lot crossed with earlier work belongs to today only.
                    let base = morning.daily_base.get(firm).copied().unwrap_or(first).min(first);
                    row.requested.max(first + base * (WEEK - 1))
                } else { 0 };
                let forecast = (supplies + overhaul).min(MAX_AMOUNT);
                let prior = morning.prior[firm].min(row.cleared).min(forecast);
                bids.insert(firm.clone(), forecast - prior);
                if let Some(split) = policy {
                    let due = [supplies, overhaul];
                    let covered = divide_week(split, &row.operator, prior, due)?;
                    let lines = needs.entry(&row.operator).or_default();
                    for i in 0..2 {
                        let gap = due[i] - covered[i];
                        if gap > 0 { lines[i].insert(firm.clone(), gap); }
                    }
                }
            }
            // Preserve the ordinary division between distinct operators.
            // No hold is posted until each operator's common money has
            // been divided by function and then by its sites' net gaps.
            let mut grants = allocate(cash, &bids, period(day));
            if let Some(split) = policy {
                for (operator, lines) in needs {
                    if lines.iter().any(BTreeMap::is_empty) { continue; }
                    let mut pooled = 0;
                    for (firm, row) in &wallet.sites {
                        if row.operator == operator {
                            pooled += std::mem::take(grants.get_mut(firm).unwrap());
                        }
                    }
                    let gaps = lines.each_ref().map(|line| line.values().copied().fold(0i64, i64::saturating_add));
                    let by_function = divide_week(split, operator, pooled, gaps)?;
                    for (line, amount) in lines.iter().zip(by_function) {
                        for (firm, part) in allocate(amount, line, period(day)) {
                            *grants.get_mut(&firm).unwrap() += part;
                        }
                    }
                }
            }
            for (firm, grant) in grants {
                if grant > 0 { self.reserve_checked(&key(day, &payer, &firm), &payer, grant)?; }
                let row = self.factory.0.get_mut(&payer).unwrap().sites.get_mut(&firm).unwrap();
                row.grant = grant;
                row.requested = 0;
            }
        }
        for wallet in self.factory.0.values_mut() {
            if !std::mem::take(&mut wallet.collect_quotes) { continue; }
            for (firm, row) in &mut wallet.sites {
                let quote = quotes.get(firm).copied().unwrap_or(0);
                row.requested = (row.requested + quote).min(MAX_AMOUNT);
            }
        }
        Ok(())
    }

    pub(crate) fn accrue_shop_work(&mut self, account: &str, firm: &str, operator: &str,
        day: i64, worked: i64) -> Option<(u16, &mut [u8; 2])> {
        let wallet = self.factory.0.get_mut(account)?;
        if !wallet.collect_quotes || wallet.day != day || day <= 0 || worked <= 0 { return None; }
        let site = wallet.sites.get_mut(firm)?;
        if site.operator != operator { return None; }
        let row = site.shop.get_or_insert_with(ShopWear::default);
        if row.day >= day { return None; }
        let previous = row.posts;
        row.posts = ((i64::from(previous) + worked % 1400) % 1400) as u16;
        row.day = day;
        Some((previous, &mut row.fractions))
    }

    pub(crate) fn shop_work_matches(&self, account: &str, firm: &str, operator: &str,
        day: i64, worked: i64, prior: u16) -> Option<bool> {
        let site = self.factory.0.get(account)?.sites.get(firm)?;
        Some(site.operator == operator && site.shop.as_ref().is_some_and(|s| s.day == day
            && (i64::from(s.posts) - worked % 350).rem_euclid(350) == i64::from(prior)))
    }

    pub(crate) fn has_shop_wear(&self) -> bool {
        self.factory.0.values().any(|w| w.sites.values().any(|s| s.shop.is_some()))
    }

    pub(crate) fn factory_limit(&self, account: &str, firm: &str, minute: i64) -> i64 {
        let Some(wallet) = self.factory.0.get(account) else { return 0 };
        if wallet.day != minute / MINUTES_PER_DAY { return 0; }
        let Some(row) = wallet.sites.get(firm) else { return 0 };
        let payer = &self.accounts[account];
        let sibling = wallet.earned() - row.cleared;
        let spendable = payer.balance - payer.reserved + row.grant - wallet.wages - sibling;
        (row.grant + row.cleared).min(spendable.max(0))
    }

    #[cfg(test)]
    pub(crate) fn factory_trace(&self, owner: &str, firm: &str, minute: i64) -> [i64;6] {
        let Some(b) = self.default_account(owner) else { return [0;6] };
        let Some(w) = self.factory.0.get(b.account_id) else { return [b.cash,b.reserved,0,0,0,0] };
        let Some(row) = w.sites.get(firm) else { return [b.cash,b.reserved,w.wages,0,0,0] };
        [b.cash,b.reserved,w.wages,row.grant,row.cleared,self.factory_limit(b.account_id,firm,minute)]
    }

    pub(crate) fn dividend_guard(&self, account: &str, firm: &str) -> i64 {
        let Some(wallet) = self.factory.0.get(account) else { return 0 };
        // All grants are already excluded by Balance::available.
        wallet.wages + wallet.earned() - wallet.sites.get(firm).map_or(0, |s| s.cleared)
    }

    /// Closed checkout: no caller-supplied releases. Bind *each* leg to the
    /// same operation and beneficiary before allowing the aggregate debit.
    pub(crate) fn factory_payment(
        &mut self, firm: &str, batch: &str, legs: &[PaymentLeg<'_>], minute: i64,
    ) -> io::Result<()> {
        let bad = || invalid("invalid factory payment authorization");
        let first = legs.first().ok_or_else(bad)?;
        let payer = first.from;
        let day = minute / MINUTES_PER_DAY;
        let routine = batch == format!("facility-service:{firm}:{day}");
        if !(routine || batch == format!("upkeep:{firm}:{day}"))
            || !self.accounts.get(first.to).is_some_and(|a| a.role == MARKET_ROLE) {
            return Err(bad());
        }
        let mut bill = 0;
        for leg in legs {
            if leg.from != payer || leg.to != first.to || leg.kind != "goods"
                || leg.id != format!("{batch}:{}", leg.reference)
                || !(1..=MAX_AMOUNT - bill).contains(&leg.amount)
                || !(if routine { matches!(leg.reference, "steel" | "machinery") }
                    else { matches!(leg.reference, "coal" | "pig_iron" | "lumber" | "steel") }) {
                return Err(bad());
            }
            bill += leg.amount;
        }
        if (!routine && legs.len() != 4) || bill > self.factory_limit(payer, firm, minute) {
            return Err(bad());
        }
        let grant = self.factory.0[payer].sites[firm].grant.min(bill);
        let extra = bill - grant;
        let weekly = key(day, payer, firm);
        let cart = format!("{TOP_UP}{batch}");
        let mut releases = BTreeMap::new();
        if grant > 0 { releases.insert(weekly.as_str(), grant); }
        if extra > 0 {
            self.reserve_checked(&cart, payer, extra)?;
            releases.insert(cart.as_str(), extra);
        }
        if let Err(err) = self.commit_batch(batch, legs, minute, &releases) {
            if extra > 0 { self.release_checked(&cart, extra)?; }
            return Err(err);
        }
        let row = self.factory.0.get_mut(payer).unwrap().sites.get_mut(firm).unwrap();
        row.grant -= grant;
        row.cleared -= extra;
        Ok(())
    }

    /// Reconcile a cash-only allowance on one disputed invoice (not a
    /// physical return). The caller must supply real, unencumbered seller
    /// funds. An unresolved dispute keeps the invoice past journal closure.
    pub(crate) fn settle_factory_refund(
        &mut self, seller: &str, free: i64, id: &str, minute: i64,
    ) -> io::Result<()> {
        let bad = || invalid("invalid or already resolved maintenance refund");
        let tx = &self.transactions[*self.transaction_indexes.get(id).ok_or_else(bad)?];
        let batch = id.strip_suffix(&format!(":{}", tx.reference)).ok_or_else(bad)?;
        let firm = batch.strip_prefix("facility-service:").or_else(|| batch.strip_prefix("upkeep:"))
            .and_then(|v| v.strip_suffix(&format!(":{}", tx.minute / MINUTES_PER_DAY)))
            .ok_or_else(bad)?.to_owned();
        let refund = format!("{CREDIT}{id}");
        if &*tx.to != seller || &*tx.kind != "goods" || tx.amount > free || self.payment(&refund).is_some()
            || !self.exceptions.get(id).is_some_and(|s| s.contains(&Exception::RefundPending))
            || !self.has_payment_batch(batch) {
            return Err(bad());
        }
        let payer = tx.from.to_string();
        let amount = tx.amount;
        let day = tx.minute / MINUTES_PER_DAY;
        self.post(Receipt { id: &refund, from: seller, to: &payer, amount, minute, currency: CURRENCY },
            "goods", id)?;
        if let Some(row) = self.factory.0.get_mut(&payer).and_then(|w| w.sites.get_mut(&firm)) {
            if row.since <= day { row.cleared += amount; }
        }
        self.resolve_exception(id, Exception::RefundPending)
    }

    /// Administration is possible after today's factory close, before the
    /// next roster bind. Return the old operator's unused grants to its
    /// estate immediately, never to the acquiring office.
    pub(crate) fn retire_factory_operator(&mut self, operator: &str) -> io::Result<()> {
        let mut releases = Vec::new();
        for (payer, wallet) in &mut self.factory.0 {
            let day = wallet.day;
            wallet.sites.retain(|firm, row| {
                if row.operator != operator { return true; }
                if row.grant > 0 { releases.push((key(day, payer, firm), row.grant)); }
                false
            });
        }
        self.factory.0.retain(|_, wallet| !wallet.sites.is_empty());
        for (id, amount) in releases { self.release_checked(&id, amount)?; }
        Ok(())
    }

    pub(crate) fn retire_legacy_site_permit(
        &mut self, firm:&str, operator:&str, old:&str, sold:i64, today:i64,
    ) -> io::Result<()> {
        let Some(wallet)=self.factory.0.get(old) else {return Ok(())};
        let Some(row)=wallet.sites.get(firm) else {return Ok(())};
        if row.operator!=operator || self.accounts[old].owner!=firm
            || wallet.day>today || row.since<=sold {
            return Err(invalid("legacy factory permit does not match the acquisition"));
        }
        // Reservations were matched exactly in restore_factory_book. Return
        // any unspent grant in place, never credit the new operator for it.
        if row.grant>0 {self.release_checked(&key(wallet.day,old,firm),row.grant)?;}
        let wallet=self.factory.0.get_mut(old).unwrap();
        wallet.sites.remove(firm);
        if wallet.sites.is_empty() {self.factory.0.remove(old);}
        Ok(())
    }

    pub(crate) fn validate_factory_sites(
        &self, day: i64, sites: &BTreeMap<String, (String, String)>,
    ) -> io::Result<()> {
        for (payer, wallet) in &self.factory.0 {
            for (firm, row) in &wallet.sites {
                if wallet.day > day || !sites.get(firm).is_some_and(|(operator, owner)|
                    operator == &row.operator && self.accounts[payer].owner == *owner) {
                    return Err(invalid("factory permit does not belong to the operating firm"));
                }
            }
        }
        Ok(())
    }

    pub(super) fn restore_factory_book(&mut self, saved: Option<&Value>) -> io::Result<()> {
        let bad = || invalid("invalid factory budget or missing site reservation");
        let book: Book = saved.cloned().map(serde_json::from_value).transpose()?.unwrap_or_default();
        let mut holds = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let mut date = None;
        for (payer, wallet) in &book.0 {
            let account = self.accounts.get(payer).ok_or_else(bad)?;
            if !account.firm_role() || account.denomination != CURRENCY
                || !(0..=MAX_AMOUNT).contains(&wallet.wages) || wallet.sites.is_empty()
                || !(0..=MAX_AMOUNT / MINUTES_PER_DAY).contains(&wallet.day)
                || *date.get_or_insert(wallet.day) != wallet.day {
                return Err(bad());
            }
            let mut remaining = account.balance;
            for (firm, row) in &wallet.sites {
                if !firm.starts_with("firm:") || !seen.insert(firm) || row.operator.is_empty()
                    || row.shop.as_ref().is_some_and(|s| s.day <= 0 || !(row.since..=wallet.day).contains(&s.day)
                        || s.posts >= 1400 || s.fractions.iter().any(|p| *p >= 100 || *p % 25 != 0))
                    || !(0..=wallet.day).contains(&row.since) || !(0..=MAX_AMOUNT).contains(&row.requested)
                    || !(0..=remaining).contains(&row.grant)
                    || !(0..=remaining - row.grant).contains(&row.cleared) {
                    return Err(bad());
                }
                remaining -= row.grant + row.cleared;
                if row.grant > 0 {
                    holds.insert(key(wallet.day, payer, firm), (payer, row.grant));
                }
            }
        }
        for (id, hold) in self.regional.iter().flat_map(|r| &r.reservations) {
            if restricted(id) && holds.remove(id) != Some((&hold.account_id, hold.amount)) { return Err(bad()); }
        }
        if !holds.is_empty() { return Err(bad()); }
        self.factory = book;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_ledger::producer_clearing::PlantInvoice;

    const A: &str = "firm:a";
    const B: &str = "firm:b";
    const C: &str = "firm:c";
    const COMPANY: &str = "firm:parent";
    const PAYER: &str = "account:parent";
    const OTHER: &str = "account:other";
    const MARKET: &str = "market:town";
    const SELLER: &str = "account:market_receipts:market:town";
    const D: i64 = MINUTES_PER_DAY;

    fn fixture(cash: i64) -> Ledger {
        let mut ledger = Ledger::initialize_people([("person:buyer", 2000)]).unwrap();
        ledger.open_firm(COMPANY, PAYER, cash).unwrap();
        ledger.open_firm("firm:other", OTHER, 100).unwrap();
        ledger.buy_from_market("person:buyer", MARKET, "sale", 1500, 0).unwrap();
        ledger
    }

    fn open(l: &mut Ledger, day: i64, sites: &[(&str, i64)], wages: u64) {
        let roster = sites.iter().map(|(k,_)| (k.to_string(),"organization:parent".into(),COMPANY.into())).collect();
        let opening = l.open_factory_day(day, roster, |_| wages).unwrap();
        let bids = sites.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        l.plan_factory_week(opening, &bids, &BTreeMap::new()).unwrap();
    }
    fn earn(l: &mut Ledger, minute: i64, site: &str, surplus: i64) {
        let invoice = PlantInvoice { account: PAYER.into(), site: site.into(),
            reference: format!("plant:{site}:{PAYER}:{minute}"), surplus, premium:0 };
        invoice.pay(l, MARKET, minute, surplus).unwrap();
        // An idempotent transfer replay is not a second entitlement.
        invoice.pay(l, MARKET, minute, surplus).unwrap();
    }
    fn charge(l: &mut Ledger, firm: &str, day: i64, amount: i64) -> io::Result<()> {
        let batch = format!("facility-service:{firm}:{day}");
        let id = format!("{batch}:steel");
        l.factory_payment(firm, &batch, &[PaymentLeg {id:&id, from:PAYER, to:SELLER,
            amount, kind:"goods", reference:"steel"}], day*D)
    }
    fn reload(l: &Ledger) -> Ledger {
        let (cash, anchored) = l.cash_conservation();
        assert_eq!(cash, anchored);
        let snapshot = l.snapshot();
        let other = Ledger::restore(&snapshot, true).unwrap();
        assert_eq!(other.snapshot(), snapshot);
        other
    }

    #[test]
    fn legacy_runtime_permit_releases_only_the_original_wallet() {
        let mut l=fixture(100);
        let operator="organization:runtime";
        let day=l.open_factory_day(1,vec![(COMPANY.into(),operator.into(),COMPANY.into())],|_|0).unwrap();
        l.plan_factory_week(day,&BTreeMap::new(),&BTreeMap::from([(COMPANY.to_owned(),75)])).unwrap();
        let mut l=reload(&l);
        let roster=BTreeMap::from([(COMPANY.to_owned(),(operator.to_owned(),"firm:other".to_owned()))]);
        assert!(l.validate_factory_sites(1,&roster).is_err());
        assert!(l.retire_legacy_site_permit(COMPANY,operator,PAYER,1,1).is_err());
        assert!(l.retire_legacy_site_permit(COMPANY,"wrong",PAYER,0,1).is_err());
        assert_eq!(l.default_account(COMPANY).unwrap().reserved,75);
        l.retire_legacy_site_permit(COMPANY,operator,PAYER,0,1).unwrap();
        l.validate_factory_sites(1,&roster).unwrap();
        let l=reload(&l);
        assert_eq!(l.default_account(COMPANY).unwrap().available,100);
        assert_eq!(l.default_account("firm:other").unwrap().cash,100);
    }

    #[test]
    fn same_owner_two_sites_reject_wrong_release_mixed_leg_and_overrun() {
        let mut l = fixture(100);
        open(&mut l, 1, &[(A,10),(B,5)], 0);
        // 70:35 on an underfunded wallet pro-rates to 67:33.
        assert_eq!(l.factory_limit(PAYER,A,D),67);
        assert_eq!(l.factory_limit(PAYER,B,D),33);
        let mut l = fixture(100);
        open(&mut l, 1, &[(A,70),(B,30)], 0);
        let b = l.default_account(COMPANY).unwrap();
        assert_eq!((b.cash,b.reserved,b.available),(100,100,0));
        assert_eq!((l.factory_limit(PAYER,A,D),l.factory_limit(PAYER,B,D)),(70,30));
        let before = l.snapshot();
        let hold = key(1,PAYER,A);
        let leg = PaymentLeg {id:"facility-service:firm:b:1:steel",from:PAYER,to:SELLER,
            amount:40,kind:"goods",reference:"steel"};
        assert!(l.release(&hold,40).is_err());
        assert!(l.reserve(&hold,PAYER,70).is_err());
        assert!(l.batch_payment("other",&[PaymentLeg {id:"other:1",..leg}],D,
            &BTreeMap::from([(hold.as_str(),40)])).is_err());
        assert!(l.factory_payment(A,"facility-service:firm:a:1",&[leg],D).is_err());
        assert!(charge(&mut l,B,1,40).is_err());
        assert!(charge(&mut l,B,2,30).is_err());
        assert_eq!(before,l.snapshot());
        earn(&mut l,D,"site:b",10);
        charge(&mut l,B,1,40).unwrap();
        assert_eq!(l.factory_limit(PAYER,A,D),70);
        assert_eq!(l.factory_limit(PAYER,B,D),0);
        let mut l = reload(&l);
        charge(&mut l,A,1,70).unwrap();
        assert_eq!(l.default_account(COMPANY).unwrap().cash,0);
        assert_eq!(l.market_cash(MARKET),1600);
    }

    fn same_payer_with_three_sites() -> Ledger {
        let mut l = fixture(100);
        open(&mut l,1,&[(A,0),(B,0),(C,0)],0);
        for (site, amount) in [("site:a",10),("site:b",50),("site:c",50)] {
            earn(&mut l,D,site,amount);
        }
        l
    }

    #[test]
    fn failed_retrofit_guarantee_restores_payer_wallet_and_receipts() {
        let mut l = same_payer_with_three_sites();
        let id = "affiliation:guarantee:retrofit:1:kit";
        let batch = "retrofit-service:kit:1";
        let advance = || PaymentLeg { id, from:PAYER, to:OTHER, amount:150,
            kind:"production_subsidy", reference:"organization:other" };
        let loan = |amount| PaymentLeg { id:"private_credit:loan_repayment:kit:1",
            from:OTHER, to:SELLER, amount, kind:"loan_repayment", reference:"kit" };
        let before = l.snapshot();
        let limits = [A,B,C].map(|k| l.factory_limit(PAYER,k,D));
        // The borrower has 100 of its own and the guarantor can furnish 150.
        assert!(l.guaranteed_retrofit_payment(advance(), batch, &[loan(251)], D).is_err());
        assert_eq!(l.snapshot(), before);
        assert_eq!([A,B,C].map(|k| l.factory_limit(PAYER,k,D)), limits);
        assert!(l.payment_minute(id).is_none());
        assert!(!l.has_payment_batch(batch));
        assert!(!l.has_payment_batch(&format!("affiliation-funding:{batch}")));
        assert!(l.personal_receipts("firm:other").all(|r| r.id != id));
        l.guaranteed_retrofit_payment(advance(), batch, &[loan(250)], D).unwrap();
        assert_eq!(l.default_account(COMPANY).unwrap().cash, 60);
        assert_eq!(l.default_account("firm:other").unwrap().cash, 0);
        let mut l = reload(&l);
        let paid = l.snapshot();
        assert!(l.guaranteed_retrofit_payment(advance(), batch, &[loan(250)], D).is_err());
        assert_eq!(l.snapshot(), paid);
    }

    #[test]
    fn atomic_labeled_debits_leave_the_third_sites_provenance_intact() {
        let a = || PaymentLeg { id:"wages:a",from:PAYER,to:"account:personal:buyer",
            amount:50,kind:"wage",reference:"site:a" };
        let b = || PaymentLeg { id:"wages:b",amount:100,reference:"site:b",..a() };
        for legs in [[a(),b()],[b(),a()]] {
            let mut l = same_payer_with_three_sites();
            l.batch_payment("wages", &legs, D, &BTreeMap::new()).unwrap();
            assert_eq!(l.default_account(COMPANY).unwrap().cash,60);
            assert_eq!([A,B,C].map(|key| l.factory_limit(PAYER,key,D)),[0,0,50]);
            let mut l = reload(&l);
            assert!(charge(&mut l,C,1,51).is_err());
            charge(&mut l,C,1,50).unwrap();
            assert_eq!(l.default_account(COMPANY).unwrap().cash,10);
        }
    }

    #[test]
    fn atomic_incoming_cash_cannot_back_debits_or_restore_old_income() {
        let outgoing = || PaymentLeg { id:"wages:a",from:PAYER,to:"account:personal:buyer",
            amount:150,kind:"wage",reference:"site:a" };
        let incoming = || PaymentLeg { id:"loan:new",from:SELLER,to:PAYER,
            amount:100,kind:"loan_issue",reference:"new capital" };
        for legs in [[outgoing(),incoming()],[incoming(),outgoing()]] {
            let mut l = same_payer_with_three_sites();
            let before = l.snapshot();
            assert!(l.batch_payment("unfunded", &[incoming(), PaymentLeg {
                amount:211, ..outgoing()
            }], D, &BTreeMap::new()).is_err());
            assert_eq!(l.snapshot(),before);
            l.batch_payment("funded",&legs,D,&BTreeMap::new()).unwrap();
            assert_eq!(l.default_account(COMPANY).unwrap().cash,160);
            // Of the 150 paid, 10 belonged to A and 100 to its parent.
            // The remaining 40 truly consumed both sibling balances.
            assert_eq!([A,B,C].map(|key| l.factory_limit(PAYER,key,D)),[0,30,30]);
            reload(&l);
        }
    }

    #[test]
    fn weekly_function_grants_use_net_site_gaps_once_and_survive_reload() {
        let mut l = fixture(100);
        l.reserve("loan-due", PAYER, 15).unwrap();
        open(&mut l, 1, &[(A, 0), (B, 0), (C, 20)], 15);
        earn(&mut l, D, "site:a", 35);
        let roster = [C, B, A].map(|firm| (firm.to_owned(), "organization:parent".into(), COMPANY.to_owned()));
        let opening = l.open_factory_day(8, roster.to_vec(), |_| 15).unwrap();
        // Today's 25 belong to B alone and cannot reduce its opening gap.
        earn(&mut l, 8 * D, "site:b", 25);
        let quotes = BTreeMap::from([(A.to_owned(), 10), (B.to_owned(), 10)]);
        let repairs = BTreeMap::from([(C.to_owned(), 40)]);
        let split = |operator: &str, cash: i64, [supply, repair]: [i64; 2]| {
            assert_eq!(operator, "organization:parent");
            if cash == 70 { assert_eq!([supply, repair], [105, 40]); }
            let upkeep = repair.min(cash);
            [(cash - upkeep).min(supply), upkeep]
        };
        l.plan_factory_week_with(opening, &quotes, &repairs, |_, site| site != C, Some(&split)).unwrap();
        // C's stale supplies bid is disabled. Its repair comes first.
        // A:B have net weekly supplies gaps 35:70 after retained income.
        let expected = [45, 45, 40];
        assert_eq!([A, B, C].map(|s| l.factory_limit(PAYER, s, 8 * D)), expected);
        let mut l = reload(&l);
        let prior = l.snapshot();
        let again = l.open_factory_day(8, roster.to_vec(), |_| 15).unwrap();
        assert!(again.is_empty());
        l.plan_factory_week_with(again, &quotes, &repairs, |_, site| site != C, Some(&split)).unwrap();
        assert_eq!(prior, l.snapshot());
        assert_eq!([A, B, C].map(|s| l.factory_limit(PAYER, s, 8 * D)), expected);
        assert_eq!(l.default_account(COMPANY).unwrap().reserved, 85);
        assert!(charge(&mut l, A, 8, 46).is_err());
        charge(&mut l, A, 8, 45).unwrap();
        charge(&mut l, B, 8, 45).unwrap();
        assert_eq!(l.factory_limit(PAYER, C, 8 * D), 40);
        assert_eq!(l.default_account(COMPANY).unwrap().available, 15);
        reload(&l);
    }

    #[test]
    fn opening_day_sales_dont_reallocate_the_parents_weekly_grants() {
        let mut l = fixture(100);
        let sites = [A,B].map(|f| (f.to_string(),"organization:parent".into(),COMPANY.into()));
        let opening = l.open_factory_day(1,sites.to_vec(),|_|0).unwrap();
        earn(&mut l,D,"site:a",70);
        let quotes = BTreeMap::from([(A.to_owned(),10),(B.to_owned(),10)]);
        l.plan_factory_week(opening, &quotes, &BTreeMap::new()).unwrap();
        assert_eq!((l.factory_limit(PAYER,A,D),l.factory_limit(PAYER,B,D)),(120,50));
        assert!(charge(&mut l,B,1,51).is_err());
        open(&mut l,8,&[(A,10),(B,10)],0);
        // Last week's unused 70 now fully covers A. B can claim its own
        // forecast of 70 from the 100 that returned to the parent.
        assert_eq!((l.factory_limit(PAYER,A,8*D),l.factory_limit(PAYER,B,8*D)),(70,70));
        assert_eq!(l.default_account(COMPANY).unwrap().reserved,70);
    }

    #[test]
    fn forward_reverse_and_shuffled_allocation_and_spending_match() {
        for day in [1,8,15] {
            let mut outcomes = Vec::new();
            for sites in [[A,B,C],[C,B,A],[C,A,B],[B,C,A]] {
                let mut l = fixture(101);
                open(&mut l,day,&sites.map(|s|(s,10)),0);
                let planned = [A,B,C].map(|f|l.factory_limit(PAYER,f,day*D));
                assert_eq!(planned.iter().sum::<i64>(),101);
                assert_eq!(planned.iter().filter(|n|**n==34).count(),2);
                for f in sites {
                    let amount = l.factory_limit(PAYER,f,day*D);
                    charge(&mut l,f,day,amount).unwrap();
                }
                outcomes.push((planned, l.market_cash(MARKET), l.default_account(COMPANY).unwrap().available));
            }
            assert!(outcomes.windows(2).all(|v|v[0]==v[1]));
        }
    }

    #[test]
    fn own_proceeds_survive_compaction_but_spent_money_cannot_revive() {
        let mut l = fixture(0);
        open(&mut l,1,&[(A,0),(B,0)],0);
        earn(&mut l,D,"site:a",100);
        earn(&mut l,D,"site:b",80);
        charge(&mut l,A,1,60).unwrap();
        l.transfer("wage-a",PAYER,"account:personal:buyer",5,D,"wage","site:a").unwrap();
        l.transfer("loan",SELLER,PAYER,5,D,"loan_issue","unrelated").unwrap();
        assert_eq!(l.factory_limit(PAYER,A,D),35);
        assert_eq!(l.factory_limit(PAYER,B,D),80);
        open(&mut l,8,&[(A,0),(B,0)],0);
        l.close_history(10*D,Retention::default()).unwrap();
        let mut l = reload(&l);
        open(&mut l,10,&[(A,0),(B,0)],0);
        assert!(charge(&mut l,A,10,36).is_err());
        charge(&mut l,A,10,35).unwrap();
        assert_eq!(l.factory_limit(PAYER,B,10*D),80);
        assert_eq!(l.factory_limit(PAYER,A,10*D),0);
    }

    #[test]
    fn takeover_invalidates_sellers_hold_and_cleared_claim() {
        let mut l = fixture(100);
        open(&mut l,1,&[(A,10)],0);
        earn(&mut l,D,"site:a",100);
        assert_eq!(l.factory_limit(PAYER,A,D),170);
        l.open_factory_day(2,vec![(A.into(),"organization:other".into(),"firm:other".into())],|_|0).unwrap();
        assert_eq!(l.factory_limit(OTHER,A,2*D),0);
        assert_eq!(l.factory_limit(PAYER,A,2*D),0);
        assert_eq!(l.default_account(COMPANY).unwrap().available,200);
        let mut l = reload(&l);
        open(&mut l,3,&[(A,0)],0);
        assert!(charge(&mut l,A,3,1).is_err());
    }

    #[test]
    fn salary_holds_and_sibling_proceeds_senior_to_grants_and_dividends() {
        let mut l = fixture(100);
        l.reserve("loan-due",PAYER,15).unwrap();
        open(&mut l,1,&[(A,8),(B,8)],15);
        assert_eq!(l.factory_limit(PAYER,A,D),35);
        assert_eq!(l.factory_limit(PAYER,B,D),35);
        assert_eq!(l.default_account(COMPANY).unwrap().available,15);
        earn(&mut l,D,"site:b",50);
        assert_eq!(l.dividend_guard(PAYER,A),65);
        assert_eq!(l.dividend_guard(PAYER,B),15);
        assert!(charge(&mut l,A,1,36).is_err());
        charge(&mut l,B,1,85).unwrap();
        assert_eq!(l.default_account(COMPANY).unwrap().available,15);
        charge(&mut l,A,1,35).unwrap();
        assert_eq!(l.default_account(COMPANY).unwrap().cash,30);
        reload(&l);
    }

    #[test]
    fn refund_pending_survives_week_and_replay_then_restores_only_original_site_once() {
        let mut l = fixture(100);
        open(&mut l,1,&[(A,10),(B,5)],0);
        charge(&mut l,A,1,25).unwrap();
        let id = "facility-service:firm:a:1:steel";
        l.mark_exception(id,Exception::RefundPending).unwrap();
        open(&mut l,10,&[(A,0),(B,0)],0);
        l.close_history(10*D,Retention::default()).unwrap();
        let mut l = reload(&l);
        let before = l.snapshot();
        assert!(l.settle_factory_refund(SELLER,24,id,10*D).is_err());
        assert!(l.settle_factory_refund(OTHER,25,id,10*D).is_err());
        assert_eq!(l.snapshot(),before);
        l.settle_factory_refund(SELLER,25,id,10*D).unwrap();
        assert_eq!(l.factory_limit(PAYER,A,10*D),25);
        assert_eq!(l.factory_limit(PAYER,B,10*D),0);
        assert_eq!(l.market_cash(MARKET),1500);
        let mut l = reload(&l);
        assert!(l.settle_factory_refund(SELLER,25,id,10*D).is_err());
        l.close_history(19*D,Retention::default()).unwrap();
        assert!(l.settle_factory_refund(SELLER,25,id,19*D).is_err());
        assert_eq!(l.default_account(COMPANY).unwrap().cash,100);
    }

    #[test]
    fn failed_commit_rolls_back_cart_hold_without_spending_the_grant() {
        let mut l = fixture(70);
        open(&mut l,1,&[(A,10)],0);
        earn(&mut l,D,"site:a",50);
        let id = "facility-service:firm:a:1:steel";
        let steel = || PaymentLeg { id,from:PAYER,to:SELLER,amount:50,kind:"goods",reference:"steel" };
        let before = l.snapshot();
        assert!(l.factory_payment(A,"facility-service:firm:a:1",&[steel(),steel()],D).is_err());
        assert_eq!(l.snapshot(),before);
        charge(&mut l,A,1,100).unwrap();
        let after = l.snapshot();
        assert!(charge(&mut l,A,1,10).is_err());
        assert_eq!(l.snapshot(),after);
        assert_eq!(l.factory_limit(PAYER,A,D),20);
    }

    #[test]
    fn legacy_book_never_infers_cleared_proceeds_and_orphan_hold_is_rejected() {
        let mut l = reload(&fixture(100));
        open(&mut l,2,&[(A,10)],0);
        assert_eq!(l.factory_limit(PAYER,A,2*D),0);
        open(&mut l,8,&[(A,10)],0);
        let mut snapshot = l.snapshot();
        snapshot[1].as_array_mut().unwrap().retain(|p| p[0] != "factory_budgets");
        assert!(Ledger::restore(&snapshot,true).is_err());
    }
}
