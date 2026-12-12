//! Single-denomination organization clearing. Run: rustc --test proto.rs
use std::collections::{BTreeMap, BTreeSet};

type Id = u64;
type Centimes = u64;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Party {
    Person(Id),
    Firm(Id),
    Public(Id),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Party,
    Union,
    Chamber,
    Conglomerate,
    Civic,
    Secret,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Exit {
    Dissolved,
    Banned,
    Bankrupt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Open,
    Frozen,
    Closed(Exit),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expense {
    Office,
    Lobby,
    StrikeRelief,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Dues(Id, Centimes),
    Gift(Party, Centimes),
    Borrow(Centimes),
    Reserve(Centimes),
    Pay(Expense, Party, Centimes),
    Buy {
        seller: Party,
        units: u64,
        unit_price: Centimes,
    },
    Freeze,
    Thaw,
    Close(Exit),
}

// Transferable securities denominated in indivisible one-centime face units.
// Neither face nor purchase price is a second cash balance.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct Holding {
    cash: Centimes,
    units: u64,
}

impl Holding {
    fn send(&mut self, to: &mut Self, value: Self) -> Result<()> {
        let debit = Holding {
            cash: self.cash.checked_sub(value.cash).ok_or("short cash")?,
            units: self
                .units
                .checked_sub(value.units)
                .ok_or("short inventory")?,
        };
        let credit = Holding {
            cash: to.cash.checked_add(value.cash).ok_or("cash overflow")?,
            units: to
                .units
                .checked_add(value.units)
                .ok_or("inventory overflow")?,
        };
        *self = debit;
        *to = credit;
        Ok(())
    }
}

fn money(amount: Centimes) -> Result<Holding> {
    if amount == 0 {
        return Err("zero amount");
    }
    Ok(Holding {
        cash: amount,
        units: 0,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Charter {
    kind: Kind,
    members: BTreeSet<Id>,
    lender: Party,    // Single senior creditor; accepts securities at par.
    successor: Party, // Named beneficiary of an ordinary winding-up.
    authority: Party, // A ban has its own lawful residual recipient.
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Account {
    status: Status,
    assets: Holding,
    reserved: Centimes, // Subset of cash; not a second wallet.
    debt: Centimes,
}

#[derive(Debug, PartialEq, Eq)]
struct Settlement {
    creditor_paid: Holding,
    write_off: Centimes,
    beneficiary: Party,
    residual: Holding,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Ledger {
    outside: BTreeMap<Party, Holding>,
    orgs: BTreeMap<Id, (Charter, Account)>,
}

type Wallets = BTreeMap<Party, Holding>;

// Stage at most two external wallets. Repeated roles alias the same staged row.
fn stage<'a>(original: &Wallets, pending: &'a mut Wallets, who: Party) -> Result<&'a mut Holding> {
    Ok(pending
        .entry(who)
        .or_insert(*original.get(&who).ok_or("unknown payee")?))
}

impl Ledger {
    fn register(&mut self, id: Id, charter: Charter) -> Result<()> {
        if self.orgs.contains_key(&id) {
            return Err("reused id");
        }
        if !matches!(charter.authority, Party::Public(_))
            || ![charter.authority, charter.successor, charter.lender]
                .iter()
                .all(|p| self.outside.contains_key(p))
            || !charter
                .members
                .iter()
                .all(|&m| self.outside.contains_key(&Party::Person(m)))
        {
            return Err("unresolved charter");
        }
        self.orgs.insert(
            id,
            (
                charter,
                Account {
                    status: Status::Open,
                    assets: Holding::default(),
                    reserved: 0,
                    debt: 0,
                },
            ),
        );
        Ok(())
    }

    fn totals(&self) -> (u128, u128) {
        self.outside
            .values()
            .chain(self.orgs.values().map(|(_, a)| &a.assets))
            .fold((0, 0), |(cash, units), h| {
                (cash + u128::from(h.cash), units + u128::from(h.units))
            })
    }

    // Count distinct people, not seats. Closed rosters remain historical only.
    fn active_members(&self) -> u64 {
        self.orgs
            .values()
            .filter(|(_, a)| !matches!(a.status, Status::Closed(_)))
            .flat_map(|(c, _)| c.members.iter().copied())
            .collect::<BTreeSet<Id>>()
            .into_iter()
            .fold(0u64, |n, _| {
                n.checked_add(1).expect("member count overflow")
            })
    }

    fn post(&mut self, id: Id, action: Action) -> Result<Option<Settlement>> {
        let (charter, account) = self.orgs.get_mut(&id).ok_or("unknown organization")?;
        let mut a = *account;
        let mut pending = Wallets::new();
        let mut receipt = None;
        let free = a.assets.cash - a.reserved;
        match (a.status, action) {
            (Status::Closed(_), _) => return Err("already closed"),
            (_, Action::Close(reason)) => {
                // A court order can settle frozen funds. Never create a buyer or
                // credit sale proceeds for an unsold asset.
                let cash = a.debt.min(a.assets.cash);
                let units = (a.debt - cash).min(a.assets.units);
                let paid = Holding { cash, units };
                let beneficiary = if reason == Exit::Banned {
                    charter.authority
                } else {
                    charter.successor
                };
                a.assets
                    .send(stage(&self.outside, &mut pending, charter.lender)?, paid)?;
                let residual = a.assets;
                a.assets
                    .send(stage(&self.outside, &mut pending, beneficiary)?, residual)?;
                receipt = Some(Settlement {
                    creditor_paid: paid,
                    write_off: a.debt - cash - units,
                    beneficiary,
                    residual,
                });
                a.reserved = 0;
                a.debt = 0;
                a.status = Status::Closed(reason);
            }
            (Status::Frozen, Action::Thaw) => a.status = Status::Open,
            (Status::Frozen, _) => return Err("frozen"),
            (Status::Open, Action::Freeze) => a.status = Status::Frozen,
            (Status::Open, Action::Thaw) => return Err("not frozen"),
            (_, Action::Dues(member, n)) | (_, Action::Gift(Party::Person(member), n)) => {
                if !charter.members.contains(&member) {
                    return Err("nonmember");
                }
                stage(&self.outside, &mut pending, Party::Person(member))?
                    .send(&mut a.assets, money(n)?)?;
            }
            (_, Action::Gift(firm @ Party::Firm(_), n)) => {
                stage(&self.outside, &mut pending, firm)?.send(&mut a.assets, money(n)?)?;
            }
            (_, Action::Gift(_, _)) => return Err("ineligible donor"),
            (_, Action::Borrow(n)) => {
                a.debt = a.debt.checked_add(n).ok_or("debt overflow")?;
                stage(&self.outside, &mut pending, charter.lender)?
                    .send(&mut a.assets, money(n)?)?;
            }
            (_, Action::Reserve(n)) => {
                if n == 0 || n > free {
                    return Err("invalid reserve");
                }
                a.reserved += n;
            }
            (_, Action::Pay(purpose, payee, n)) => {
                match purpose {
                    Expense::StrikeRelief => {
                        if !matches!(payee, Party::Person(m) if charter.members.contains(&m)) {
                            return Err("not a member");
                        }
                        a.reserved = a.reserved.checked_sub(n).ok_or("insufficient fund")?;
                    }
                    Expense::Office | Expense::Lobby => {
                        if !matches!(payee, Party::Firm(_)) || free < n {
                            return Err("invalid invoice");
                        }
                    }
                }
                a.assets
                    .send(stage(&self.outside, &mut pending, payee)?, money(n)?)?;
            }
            (
                _,
                Action::Buy {
                    seller,
                    units,
                    unit_price,
                },
            ) => {
                let cost = units.checked_mul(unit_price).ok_or("price overflow")?;
                if cost > free {
                    return Err("insufficient free cash");
                }
                let vendor = stage(&self.outside, &mut pending, seller)?;
                a.assets.send(vendor, money(cost)?)?;
                vendor.send(&mut a.assets, Holding { cash: 0, units })?;
            }
        }
        // All fallible operations ran on scratch rows; commit once.
        *account = a;
        self.outside.extend(pending);
        Ok(receipt)
    }
}

#[cfg(test)]
mod tests {
    use super::Action::*;
    use super::Expense::*;
    use super::Party::*;
    use super::*;

    const KINDS: [Kind; 6] = [
        Kind::Party,
        Kind::Union,
        Kind::Chamber,
        Kind::Conglomerate,
        Kind::Civic,
        Kind::Secret,
    ];
    const DONOR: Party = Firm(1);
    const SHOP: Party = Firm(2);
    const BANK: Party = Firm(3);
    const HEIR: Party = Person(2);
    const COURT: Party = Public(1);

    fn charter(kind: Kind) -> Charter {
        Charter {
            kind,
            members: [1, 2].iter().copied().collect(),
            lender: BANK,
            successor: HEIR,
            authority: COURT,
        }
    }

    fn opening() -> Ledger {
        let mut outside = Wallets::new();
        for p in [Person(1), HEIR, DONOR, SHOP, BANK, COURT].iter() {
            outside.insert(
                *p,
                Holding {
                    cash: 10000,
                    units: if *p == SHOP { 300 } else { 0 },
                },
            );
        }
        Ledger {
            outside,
            orgs: BTreeMap::new(),
        }
    }

    fn fixture() -> Ledger {
        let mut l = opening();
        l.register(1, charter(Kind::Union)).unwrap();
        l
    }

    // Compare both money and securities after every accepted AND rejected event.
    fn step(book: &mut Ledger, id: Id, op: Action) -> Result<Option<Settlement>> {
        let old = book.clone();
        let (cash, units) = old.totals();
        let result = book.post(id, op);
        let (new_cash, new_units) = book.totals();
        assert_eq!(new_cash as i128 - cash as i128, 0);
        assert_eq!(new_units, units);
        if result.is_err() {
            assert_eq!(*book, old);
        }
        for (_, a) in book.orgs.values() {
            assert!(a.reserved <= a.assets.cash);
            if matches!(a.status, Status::Closed(_)) {
                assert_eq!((a.assets, a.reserved, a.debt), (Holding::default(), 0, 0));
            }
        }
        result
    }

    fn run(l: &mut Ledger, ops: &[Action]) {
        for &op in ops {
            step(l, 1, op).unwrap();
        }
    }

    #[test]
    fn overlapping_rosters_count_people_once_and_keep_the_last_single_member() {
        let mut l = opening();
        l.register(1, charter(Kind::Chamber)).unwrap();
        let mut c = charter(Kind::Secret);
        c.members.remove(&1);
        l.register(2, c).unwrap();
        assert_eq!(l.active_members(), 2u64);
        run(&mut l, &[Freeze]);
        assert_eq!(l.active_members(), 2u64);
        run(&mut l, &[Close(Exit::Banned)]);
        assert_eq!(l.active_members(), 1u64);
        step(&mut l, 2, Close(Exit::Dissolved)).unwrap();
        assert_eq!(l.active_members(), 0u64);
        assert!(l.outside.contains_key(&Person(1)) && l.outside.contains_key(&HEIR));
    }

    #[test]
    fn six_kinds_share_one_cash_rule_and_protected_fund() {
        let mut l = opening();
        for (index, &kind) in KINDS.iter().enumerate() {
            let id = index as u64;
            l.register(id, charter(kind)).unwrap();
            for op in [
                Dues(1, 7),
                Gift(HEIR, 2),
                Gift(DONOR, 19),
                Reserve(11),
                Pay(Office, SHOP, 8),
                Pay(Lobby, SHOP, 9),
                Pay(StrikeRelief, Person(1), 10),
            ]
            .iter()
            {
                step(&mut l, id, *op).unwrap();
            }
            let (c, a) = &l.orgs[&id];
            assert_eq!(c.kind, kind);
            assert_eq!((a.assets.cash, a.reserved), (1, 1));
            assert!(step(&mut l, id, Pay(Office, SHOP, 1)).is_err());
            assert!(step(&mut l, id, Pay(StrikeRelief, HEIR, 2)).is_err());
        }
        assert_eq!(l.outside[&SHOP].cash, 10000 + 6 * 17);
        assert_eq!(l.outside[&Person(1)].cash, 10000 + 6 * 3);
    }

    #[test]
    fn frozen_ban_preserves_creditor_then_transfers_residue_once() {
        let mut l = fixture();
        run(
            &mut l,
            &[
                Dues(1, 13),
                Borrow(5),
                Buy {
                    seller: SHOP,
                    units: 3,
                    unit_price: 2,
                },
                Reserve(11),
                Freeze,
            ],
        );
        for &op in &[
            Dues(1, 1),
            Pay(StrikeRelief, HEIR, 1),
            Borrow(1),
            Gift(DONOR, 3),
        ] {
            assert_eq!(step(&mut l, 1, op), Err("frozen"));
        }
        let receipt = step(&mut l, 1, Close(Exit::Banned)).unwrap().unwrap();
        assert_eq!(
            receipt,
            Settlement {
                creditor_paid: Holding { cash: 5, units: 0 },
                write_off: 0,
                beneficiary: COURT,
                residual: Holding { cash: 7, units: 3 }
            }
        );
        assert_eq!(
            l.outside[&COURT],
            Holding {
                cash: 10007,
                units: 3
            }
        );
        assert_eq!(l.outside[&BANK].cash, 10000);
        assert_eq!(step(&mut l, 1, Close(Exit::Banned)), Err("already closed"));
        assert!(l.register(1, charter(Kind::Civic)).is_err());
    }

    #[test]
    fn insolvency_writes_off_the_uncovered_claim_not_cash() {
        let mut l = fixture();
        run(
            &mut l,
            &[
                Borrow(17),
                Buy {
                    seller: SHOP,
                    units: 4,
                    unit_price: 2,
                },
                Pay(Office, SHOP, 8),
            ],
        );
        let receipt = step(&mut l, 1, Close(Exit::Bankrupt)).unwrap().unwrap();
        assert_eq!(receipt.creditor_paid, Holding { cash: 1, units: 4 });
        assert_eq!(receipt.write_off, 12);
        assert_eq!(
            l.outside[&BANK],
            Holding {
                cash: 9984,
                units: 4
            }
        );
        assert_eq!(receipt.residual, Holding::default());
    }

    #[test]
    fn dissolution_transfers_unsold_units_without_inventing_a_buyer() {
        let mut l = fixture();
        run(
            &mut l,
            &[
                Dues(1, 9),
                Buy {
                    seller: SHOP,
                    units: 4,
                    unit_price: 2,
                },
                Freeze,
                Thaw,
                Close(Exit::Dissolved),
            ],
        );
        assert_eq!(
            l.outside[&HEIR],
            Holding {
                cash: 10001,
                units: 4
            }
        );
        assert_eq!(
            l.outside[&SHOP],
            Holding {
                cash: 10008,
                units: 296
            }
        );
    }

    #[test]
    fn creditor_and_successor_can_be_the_same_account() {
        let mut l = opening();
        let mut c = charter(Kind::Civic);
        c.lender = HEIR;
        l.register(1, c).unwrap();
        run(
            &mut l,
            &[Borrow(12), Gift(DONOR, 8), Close(Exit::Dissolved)],
        );
        assert_eq!(l.outside[&HEIR].cash, 10008);
    }

    #[test]
    fn insufficient_stock_invalid_payee_zero_and_overflow_roll_back() {
        let mut l = fixture();
        run(&mut l, &[Dues(1, 500)]);
        for &op in &[
            Buy {
                seller: SHOP,
                units: 301,
                unit_price: 1,
            },
            Buy {
                seller: SHOP,
                units: u64::MAX,
                unit_price: 2,
            },
            Pay(Office, Firm(404), 1),
            Dues(404, 1),
            Dues(1, 0),
            Gift(COURT, 5),
            Borrow(10001),
        ] {
            assert!(step(&mut l, 1, op).is_err());
        }
        assert_eq!(l.orgs[&1].1.assets.cash, 500);
    }

    #[test]
    fn overflow_in_second_payout_never_half_settles() {
        let mut l = fixture();
        l.outside.get_mut(&HEIR).unwrap().cash = u64::MAX;
        run(&mut l, &[Borrow(3), Dues(1, 1)]);
        assert_eq!(
            step(&mut l, 1, Close(Exit::Dissolved)),
            Err("cash overflow")
        );
        assert_eq!(l.outside[&BANK].cash, 9997);
        run(&mut l, &[Pay(Office, SHOP, 1), Close(Exit::Dissolved)]);
        assert_eq!(l.outside[&BANK].cash, 10000);
    }

    #[test]
    fn deterministic_1000_step_lifecycle_keeps_each_centime_and_security() {
        // Seeded, replayable stream. Closed IDs remain tombstones.
        let mut seed = 0xb1c4_8abc_55a2_98d3u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut l = opening();
        let start = l.totals();
        let mut live = [0u64; 6];
        let mut success = [0u64; 14];
        for day in 1u64..=1000 {
            let slot = (next() % 6) as usize;
            let id = &mut live[slot];
            if *id == 0 {
                *id = day;
                l.register(*id, charter(KINDS[slot])).unwrap();
            }
            let n = 1 + next() % 20;
            let (k, op) = match next() % 22 {
                0..=3 => (0, Dues(1, n)),
                4..=5 => (1, Gift(DONOR, n)),
                6 => (2, Gift(HEIR, n)),
                7 => (3, Borrow(n)),
                8 => (4, Reserve(n)),
                9 | 10 => (5, Pay(Office, SHOP, n)),
                11 => (6, Pay(Lobby, SHOP, n)),
                12 => (7, Pay(StrikeRelief, HEIR, 1)),
                13 => (
                    8,
                    Buy {
                        seller: SHOP,
                        units: 1,
                        unit_price: n,
                    },
                ),
                14 | 15 => (9, Freeze),
                16..=18 => (10, Thaw),
                19 => (11, Close(Exit::Dissolved)),
                20 => (12, Close(Exit::Banned)),
                _ => (13, Close(Exit::Bankrupt)),
            };
            if let Ok(settlement) = step(&mut l, *id, op) {
                success[k] += 1;
                if settlement.is_some() {
                    *id = 0;
                }
            }
            assert_eq!(l.totals(), start);
        }
        assert!(
            success.iter().all(|&n| n > 0),
            "missing event: {:?}",
            success
        );
        for &id in live.iter().filter(|&&id| id != 0) {
            step(&mut l, id, Close(Exit::Dissolved)).unwrap();
        }
        assert_eq!(l.totals(), start);
        assert!(l
            .orgs
            .values()
            .all(|(_, a)| matches!(a.status, Status::Closed(_))));
    }
}
