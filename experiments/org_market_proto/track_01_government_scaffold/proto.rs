//! Isolated fiscal rounds. Compile with: rustc --test proto.rs
use std::collections::BTreeMap;

type Cash = u64; // centimes, never population-scaled
type Result<T> = std::result::Result<T, &'static str>;
const BP: u128 = 10_000;

// Immutable key of the founding geographical feature, not a mutable polity ID.
// A later geometry redraw must resolve back to this origin through a crosswalk.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Geo(u32);

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Office {
    Sovereign,
    Dependency,
    Colony,
    Dominion,
    Occupied,
    Protectorate,
    Contested,
    Condominium,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Terms {
    remit_bp: u16, // share of new tax receipts, not repeated taxation of the same surplus
    grant_cap: Cash,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Administration {
    office: Office,
    regime: String,
    controller: Option<Geo>,
    treaty: Option<Terms>, // control alone does not confer fiscal rights
    treasury: Cash,
    reserve: Cash, // protected debt service + subsistence + other committed cash
    officials: u64,
    wage: Cash,
    payroll_wallet: Cash,
    back_pay: Cash,
    levy_bp: u16,
    fractional_tax: u16, // numerator carried to the next assessment; not cash
    seller_wallet: Cash,
    last_sales: Cash, // previous settled orders, not a second purse
    price: Cash,
    supplier_units: u64,
    store_units: u64,
    store_target: u64,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Receipt {
    tax: Cash,
    salary: Cash,
    purchase: Cash,
    units: u64,
    remitted: Cash,
    grant: Cash,
}

fn pay(from: &mut Cash, to: &mut Cash, n: Cash) -> Result<()> {
    let debit = from.checked_sub(n).ok_or("insufficient funds")?;
    let credit = to.checked_add(n).ok_or("recipient overflow")?;
    assert_eq!(*from as u128 + *to as u128, debit as u128 + credit as u128);
    *from = debit;
    *to = credit;
    Ok(())
}

impl Administration {
    fn free(&self) -> Cash {
        self.treasury.saturating_sub(self.reserve)
    }

    fn domestic(&mut self) -> Result<Receipt> {
        let mut row = Receipt::default();
        let numerator =
            self.last_sales as u128 * self.levy_bp as u128 + self.fractional_tax as u128;
        row.tax = (numerator / BP) as Cash;
        self.fractional_tax = (numerator % BP) as u16;
        pay(&mut self.seller_wallet, &mut self.treasury, row.tax)?;

        let payroll = self
            .officials
            .checked_mul(self.wage)
            .and_then(|bill| bill.checked_add(self.back_pay))
            .ok_or("payroll overflow")?;
        row.salary = payroll.min(self.free());
        pay(&mut self.treasury, &mut self.payroll_wallet, row.salary)?;
        self.back_pay = payroll - row.salary;

        // Whole units; cap the order BEFORE multiplying, even for extreme prices.
        row.units = self
            .store_target
            .saturating_sub(self.store_units)
            .min(self.supplier_units)
            .min(self.free() / self.price);
        row.purchase = row.units * self.price;
        pay(&mut self.treasury, &mut self.seller_wallet, row.purchase)?;
        self.supplier_units -= row.units;
        self.store_units += row.units;
        self.last_sales = row.purchase;
        Ok(row)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Book(BTreeMap<Geo, Administration>);

impl Book {
    fn open(rows: Vec<(Geo, Administration)>) -> Result<Self> {
        let mut offices = BTreeMap::new();
        let mut officials = 0_u64;
        for (id, office) in rows {
            if office.levy_bp as u128 > BP
                || office.fractional_tax as u128 >= BP
                || office.price == 0
                || office.last_sales > office.seller_wallet
            {
                return Err("invalid opening terms");
            }
            if let Some(ref treaty) = office.treaty {
                if office.controller.is_none() || treaty.remit_bp as u128 > BP {
                    return Err("invalid treaty");
                }
            }
            officials = officials
                .checked_add(office.officials)
                .ok_or("staff overflow")?;
            if offices.insert(id, office).is_some() {
                return Err("duplicate geographical key");
            }
        }
        for &id in offices.keys() {
            let mut cursor = Some(id);
            let mut depth = 0;
            while let Some(next) = cursor {
                cursor = offices.get(&next).ok_or("missing controller")?.controller;
                depth += 1;
                if depth > offices.len() {
                    return Err("control cycle");
                }
            }
        }
        Ok(Book(offices))
    }

    fn succeed(&mut self, anchor: Geo, regime: &str, office: Office) -> Result<()> {
        let record = self.0.get_mut(&anchor).ok_or("unknown origin")?;
        record.regime = regime.to_owned();
        record.office = office;
        Ok(())
    }

    fn totals(&self) -> (u128, u64, u128) {
        self.0.values().fold((0, 0, 0), |(cash, people, units), x| {
            (
                cash + x.treasury as u128 + x.seller_wallet as u128 + x.payroll_wallet as u128,
                people + x.officials,
                units + x.supplier_units as u128 + x.store_units as u128,
            )
        })
    }

    fn wire(&mut self, from: Geo, to: Geo, amount: Cash) -> Result<()> {
        if from == to || amount > self.0[&from].free() {
            return Err("invalid fiscal wire");
        }
        let mut sender = self.0[&from].treasury;
        pay(
            &mut sender,
            &mut self.0.get_mut(&to).unwrap().treasury,
            amount,
        )?;
        self.0.get_mut(&from).unwrap().treasury = sender;
        Ok(())
    }

    // Roll back the ENTIRE round on an error, including shipments and tax fractions.
    fn step(&mut self) -> Result<BTreeMap<Geo, Receipt>> {
        let mut next = self.clone();
        let mut receipts = BTreeMap::new();
        let mut requests = BTreeMap::<Geo, Vec<(Geo, Cash)>>::new();
        let mut remittances = Vec::new();
        for (&key, office) in &mut next.0 {
            let mut r = office.domestic()?;
            if let (Some(parent), Some(terms)) = (office.controller, &office.treaty) {
                let gap = office
                    .reserve
                    .saturating_sub(office.treasury)
                    .checked_add(office.back_pay)
                    .ok_or("need overflow")?;
                if gap > 0 && terms.grant_cap > 0 {
                    requests
                        .entry(parent)
                        .or_default()
                        .push((key, gap.min(terms.grant_cap)));
                } else {
                    r.remitted = office
                        .free()
                        .min((r.tax as u128 * terms.remit_bp as u128 / BP) as Cash);
                    if r.remitted > 0 {
                        remittances.push((key, parent, r.remitted));
                    }
                }
            }
            receipts.insert(key, r);
        }
        // Freeze each donor budget net of its own outgoing remittance. No
        // incoming wire can be recycled as another grant in this same round.
        let mut grants = Vec::new();
        for (parent, claims) in requests {
            let available = next.0[&parent].free() - receipts[&parent].remitted;
            for (child, amount) in split_grants(available, claims) {
                receipts.get_mut(&child).unwrap().grant = amount;
                grants.push((parent, child, amount));
            }
        }
        for (a, b, n) in remittances.into_iter().chain(grants) {
            next.wire(a, b, n)?;
        }
        if self.totals() != next.totals() {
            return Err("cash, staff or stock imbalance");
        }
        *self = next;
        Ok(receipts)
    }
}

// Largest remainders, then permanent keys. Never award the same last centime twice.
fn split_grants(budget: Cash, claims: Vec<(Geo, Cash)>) -> Vec<(Geo, Cash)> {
    let total: u128 = claims.iter().map(|x| x.1 as u128).sum();
    if total <= budget as u128 {
        return claims;
    }
    let mut left = budget;
    let mut parts: Vec<_> = claims
        .into_iter()
        .map(|(id, need)| {
            let n = budget as u128 * need as u128;
            let share = (n / total) as Cash;
            left -= share;
            (id, share, n % total)
        })
        .collect();
    parts.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
    parts
        .into_iter()
        .enumerate()
        .map(|(i, (id, n, _))| (id, n + ((i as u64) < left) as u64))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::Office::*;
    use super::*;

    fn office(cash: Cash) -> Administration {
        Administration {
            office: Sovereign,
            regime: "council".into(),
            controller: None,
            treaty: None,
            treasury: cash,
            reserve: 10,
            officials: 1,
            wage: 3,
            payroll_wallet: 0,
            back_pay: 0,
            levy_bp: 2500,
            fractional_tax: 0,
            seller_wallet: 0,
            last_sales: 0,
            price: 4,
            supplier_units: 5,
            store_units: 0,
            store_target: 2,
        }
    }

    fn subject(cash: Cash, parent: u32) -> Administration {
        Administration {
            office: Colony,
            controller: Some(Geo(parent)),
            treaty: Some(Terms {
                remit_bp: 5000,
                grant_cap: 12,
            }),
            ..office(cash)
        }
    }

    fn round(b: &mut Book) -> BTreeMap<Geo, Receipt> {
        let before = b.totals();
        let r = b.step().unwrap();
        let after = b.totals();
        assert_eq!(after.0 as i128 - before.0 as i128, 0);
        assert_eq!(after.1, before.1);
        assert_eq!(after.2, before.2);
        r
    }

    #[test]
    fn purchases_generate_one_levy_not_a_repeating_wallet_tax() {
        let id = Geo(1);
        let mut b = Book::open(vec![(id, office(23))]).unwrap();
        let r = round(&mut b);
        assert_eq!((r[&id].salary, r[&id].units, r[&id].purchase), (3, 2, 8));
        let o = &b.0[&id];
        assert_eq!((o.treasury, o.seller_wallet, o.payroll_wallet), (12, 8, 3));
        assert_eq!((o.supplier_units, o.store_units), (3, 2));
        assert_eq!(round(&mut b)[&id].tax, 2);
        assert_eq!(round(&mut b)[&id].tax, 0);
        assert_eq!((b.0[&id].treasury, b.0[&id].back_pay), (10, 2));
    }

    #[test]
    fn succession_keeps_origin_claims_and_subjects() {
        let mut b = Book::open(vec![(Geo(3), subject(30, 2)), (Geo(2), office(11))]).unwrap();
        round(&mut b);
        let mut expected = b.0[&Geo(2)].clone();
        expected.regime = "assembly".into();
        expected.office = Contested;
        b.succeed(Geo(2), "assembly", Contested).unwrap();
        assert_eq!(b.0[&Geo(2)], expected);
        assert_eq!(b.0[&Geo(3)].controller, Some(Geo(2)));
        assert_eq!(b.0.len(), 2);
        round(&mut b);
    }

    #[test]
    fn empty_and_reserved_treasuries_never_overdraw() {
        let s = Administration {
            officials: 7,
            ..office(0)
        };
        let mut b = Book::open(vec![(Geo(1), s), (Geo(2), office(10))]).unwrap();
        for _ in 0..3 {
            for row in round(&mut b).values() {
                assert_eq!(row, &Receipt::default());
            }
        }
        assert_eq!(b.totals(), (10, 8, 10));
        assert_eq!(b.0[&Geo(1)].back_pay, 63);
        assert_eq!(b.0[&Geo(2)].treasury, 10);
    }

    #[test]
    fn grants_and_remittances_are_not_recursively_spent() {
        let parent = Administration {
            store_target: 0,
            ..office(18)
        };
        let rich = Administration {
            last_sales: 80,
            seller_wallet: 80,
            ..subject(25, 1)
        };
        let poor = subject(4, 1);
        let mut b = Book::open(vec![(Geo(1), parent), (Geo(2), rich), (Geo(3), poor)]).unwrap();
        let r = round(&mut b);
        assert_eq!((r[&Geo(2)].tax, r[&Geo(2)].remitted), (20, 10));
        assert_eq!(r[&Geo(3)].grant, 5); // not 9: parent cannot use the inbound 10 yet
        assert_eq!(b.0[&Geo(1)].treasury, 20);
        assert_eq!(b.0[&Geo(3)].treasury, 9);
        assert_eq!(round(&mut b)[&Geo(3)].grant, 7);
        assert_eq!(round(&mut b)[&Geo(3)].salary, 6);
    }

    #[test]
    fn competing_claims_share_exact_centimes_regardless_of_input_order() {
        let rows = vec![
            (
                Geo(9),
                Administration {
                    store_target: 0,
                    ..office(18)
                },
            ),
            (Geo(7), subject(0, 9)),
            (Geo(3), subject(0, 9)),
        ];
        let mut a = Book::open(rows.clone()).unwrap();
        let mut b = Book::open(rows.into_iter().rev().collect()).unwrap();
        let r = round(&mut a);
        assert_eq!(r, round(&mut b));
        assert_eq!((r[&Geo(3)].grant, r[&Geo(7)].grant), (3, 2));
        assert_eq!(a, b);
    }

    #[test]
    fn one_unit_stock_and_fractional_tax_are_not_rounded_away() {
        let o = Administration {
            supplier_units: 1,
            price: 1,
            fractional_tax: 7500,
            ..office(30)
        };
        let mut b = Book::open(vec![(Geo(1), o)]).unwrap();
        assert_eq!(round(&mut b)[&Geo(1)].units, 1);
        let r = round(&mut b);
        assert_eq!((r[&Geo(1)].tax, r[&Geo(1)].units), (1, 0));
        assert_eq!(b.0[&Geo(1)].fractional_tax, 0);
    }

    #[test]
    fn overflowing_recipient_rolls_back_all_offices() {
        let o = Administration {
            payroll_wallet: u64::MAX,
            ..office(23)
        };
        let mut b = Book::open(vec![(Geo(1), office(23)), (Geo(2), o)]).unwrap();
        let before = b.clone();
        assert_eq!(b.step(), Err("recipient overflow"));
        assert_eq!(b, before);
    }

    #[test]
    fn invalid_affiliation_and_rates_are_rejected_before_posting() {
        assert!(Book::open(vec![(Geo(1), subject(2, 2)), (Geo(2), subject(2, 1))]).is_err());
        assert!(Book::open(vec![(Geo(1), subject(2, 3))]).is_err());
        assert!(Book::open(vec![(Geo(1), office(1)), (Geo(1), office(2))]).is_err());
        assert!(Book::open(vec![(
            Geo(1),
            Administration {
                levy_bp: 10001,
                ..office(1)
            }
        )])
        .is_err());
        assert!(Book::open(vec![(
            Geo(1),
            Administration {
                price: 0,
                ..office(1)
            }
        )])
        .is_err());
    }

    #[test]
    fn fiscal_rights_are_explicit_even_under_control() {
        let child = Administration {
            treaty: None,
            ..subject(0, 1)
        };
        let mut b = Book::open(vec![(Geo(1), office(98)), (Geo(2), child)]).unwrap();
        assert_eq!(round(&mut b)[&Geo(2)].grant, 0);
        assert_eq!(b.0[&Geo(2)].treasury, 0);
    }

    #[test]
    fn historical_snapshot_all_151_anchors_use_the_same_round() {
        // Grouped (status, controller's gwcode, local gwcodes) from political_units_1900.json
        // at 14ab2104, 1900-03-12. Fiscal inputs below are synthetic, not historical estimates.
        let groups: &[(Office, Option<u32>, &[u32])] = &[
            (
                Sovereign,
                None,
                &[
                    2, 41, 42, 70, 90, 91, 92, 93, 94, 100, 101, 130, 135, 140, 145, 150, 155, 160,
                    165, 200, 210, 211, 212, 220, 225, 230, 235, 255, 300, 325, 340, 341, 350, 355,
                    360, 365, 380, 390, 450, 490, 511, 530, 600, 630, 640, 698, 700, 710, 730, 740,
                    760, 790, 800,
                ],
            ),
            (Dependency, Some(2), &[3, 4, 6, 840]),
            (Dominion, Some(200), &[20]),
            (Colony, Some(200), &[21]),
            (
                Dependency,
                Some(200),
                &[
                    31, 51, 52, 53, 80, 110, 338, 420, 451, 452, 552, 553, 561, 562, 590, 651, 750,
                    780, 781, 821, 822, 823, 824, 827, 835, 901, 902, 903, 904, 905, 906, 911, 920,
                    940, 950, 4781, 4783, 4784, 5518, 5519,
                ],
            ),
            (Occupied, Some(2), &[40]),
            (
                Dependency,
                Some(220),
                &[
                    65, 66, 120, 430, 433, 434, 437, 438, 481, 484, 580, 585, 615, 815, 930,
                ],
            ),
            (Dependency, Some(210), &[115, 850]),
            (Dependency, Some(390), &[395]),
            (Dependency, Some(235), &[402, 404, 540, 541, 860]),
            (Dependency, Some(230), &[411, 610]),
            (Dependency, Some(255), &[460, 470, 510, 565, 912]),
            (Protectorate, Some(200), &[500, 501, 521, 570, 571, 696]),
            (Protectorate, Some(220), &[522, 616, 811, 812]),
            (Dependency, Some(325), &[531, 5200]),
            (Contested, None, &[563, 564]),
            (Dependency, None, &[572]),
            (Condominium, Some(200), &[625]),
            (Dependency, Some(740), &[713]),
            (Occupied, Some(300), &[3461, 3462]),
            (Protectorate, Some(365), &[7020, 7030]),
        ];
        let mut rows = Vec::new();
        for &(kind, controller, keys) in groups {
            for &key in keys {
                let o = Administration {
                    office: kind,
                    controller: controller.map(Geo),
                    officials: 1,
                    ..office(23)
                };
                rows.push((Geo(key), o));
            }
        }
        let mut b = Book::open(rows).unwrap();
        assert_eq!(b.0.len(), 151);
        assert_eq!(b.0.values().filter(|o| o.controller.is_some()).count(), 95);
        assert_eq!(b.totals(), (151 * 23, 151, 151 * 5));
        assert!(round(&mut b)
            .values()
            .all(|r| r.salary == 3 && r.purchase == 8));
        assert!(round(&mut b).values().all(|r| r.tax == 2));
    }
}
