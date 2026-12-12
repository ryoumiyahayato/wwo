//! One plant and one local market. One paid shift turns one input kit into
//! one delivered unit. All prices are centimes; a quote is not a receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Agreement,
    Exhaustion,
    Suppression,
    StandDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Dormant,
    Forming,
    Legal,
    Underground,
    Bargaining,
    Strike,
    Return(Outcome),
}

#[derive(Clone, Copy, Debug)]
enum Response {
    Refuse,
    Offer(u64),
    Suppress,
}

#[derive(Clone, Copy, Debug)]
struct Local {
    // Cost of the required quantities for one worker-day, NOT actual purchases.
    food: u64,
    fuel: u64,
    clothing: u64,
    delivered_input: u64,
    sale: u64,
    legal: bool,
    strike_margin_bp: u16,
}

const FIRM: usize = 0;
const SIGNERS: usize = 1;
const OTHERS: usize = 2;
const FUND: usize = 3;
const BUYER: usize = 4;
const SUPPLIER: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Plant {
    people: u64,
    signers: u64,      // A fixed cohort; dissolution ends membership, not employment.
    roster_carry: u64, // Remainder of headcount-weighted scheduling, never a fraction of a person.
    phase: Phase,
    wage: u64,
    kits: u64,
    orders: u64,
    cash: [u64; 6],
}

#[derive(Debug, PartialEq, Eq)]
struct Shift {
    striking: u64,
    sold: u64, // also number of paid workers
    idle: u64,
    payroll: u64,
    relief: u64,
}

type Result<T> = std::result::Result<T, &'static str>;

impl Plant {
    fn total(&self) -> u128 {
        self.cash.iter().map(|&x| u128::from(x)).sum()
    }

    fn transfer(&mut self, src: usize, dst: usize, amount: u64) -> Result<()> {
        let initial = self.total();
        if src == dst {
            return Err("self transfer");
        }
        let debit = self.cash[src]
            .checked_sub(amount)
            .ok_or("insufficient cash")?;
        let credit = self.cash[dst]
            .checked_add(amount)
            .ok_or("wallet overflow")?;
        self.cash[src] = debit;
        self.cash[dst] = credit;
        assert_eq!(self.total() as i128 - initial as i128, 0);
        Ok(())
    }

    fn members(&self) -> u64 {
        use self::Phase::*;
        match self.phase {
            Dormant | Return(Outcome::Suppression) | Return(Outcome::Exhaustion) => 0,
            _ => self.signers,
        }
    }

    fn dues(&mut self, per_member: u64) -> Result<()> {
        if self.members() == 0 {
            return Err("no union");
        }
        let amount = per_member
            .checked_mul(self.members())
            .ok_or("dues overflow")?;
        self.transfer(SIGNERS, FUND, amount)
    }

    // Before any strike: could a real commission pay this wage? A zero
    // replacement margin, even with open orders, cannot launch production.
    fn capacity(&self, m: Local, wage: u64) -> u64 {
        let cost = match m.delivered_input.checked_add(wage) {
            Some(c) if c > 0 && c < m.sale => c,
            _ => return 0,
        };
        self.people
            .min(self.orders)
            .min(self.kits)
            .min(self.cash[BUYER] / m.sale)
            .min(self.cash[FIRM] / cost)
    }

    fn dissolve(&mut self, why: Outcome) -> Result<Phase> {
        self.transfer(FUND, SIGNERS, self.cash[FUND])?;
        Ok(Phase::Return(why))
    }

    fn negotiate(&mut self, m: Local, basket: u64, response: Response) -> Result<Phase> {
        use self::Outcome::*;
        use self::Phase::*;
        let registered = if m.legal { Legal } else { Underground };
        let below = self.wage < basket;
        // Legal simple majority vs. two-thirds underground. Counts stay whole.
        let n = u128::from(self.signers);
        let all = u128::from(self.people);
        let quorum = if m.legal {
            2 * n > all
        } else {
            3 * n >= 2 * all
        };
        if self.members() != 0 && matches!(response, Response::Suppress) {
            return self.dissolve(Suppression);
        }
        match self.phase {
            Dormant if below && self.signers > 0 => Ok(Forming),
            Dormant | Return(Exhaustion) | Return(Suppression) => Ok(Dormant),
            Forming | Return(_) => Ok(registered),
            Legal | Underground => Ok(if below && quorum {
                Bargaining
            } else {
                registered
            }),
            Bargaining | Strike => {
                if !below || !quorum {
                    return Ok(Return(StandDown));
                }
                if let Response::Offer(new_wage) = response {
                    if new_wage >= basket && self.capacity(m, new_wage) > 0 {
                        self.wage = new_wage;
                        return Ok(Return(Agreement));
                    }
                }
                if self.capacity(m, self.wage) == 0 {
                    return Ok(Return(StandDown));
                }
                let margin = m.sale - m.delivered_input - self.wage;
                if 10_000 * u128::from(margin) < u128::from(m.strike_margin_bp) * u128::from(m.sale)
                {
                    return Ok(Return(StandDown));
                }
                // Check the whole cohort before multiplying or paying any relief.
                if self.cash[FUND] / basket < self.signers {
                    return self.dissolve(Exhaustion);
                }
                self.transfer(FUND, SIGNERS, self.signers * basket)?;
                Ok(Strike)
            }
        }
    }

    // Commit only a complete day: even a late supplier/buyer credit failure
    // leaves the old wage, inventories, union status and all wallets intact.
    fn day(&mut self, m: Local, response: Response) -> Result<Shift> {
        if self.people == 0
            || self.signers > self.people
            || self.roster_carry >= self.people
            || self.wage == 0
            || m.strike_margin_bp > 10_000
            || (self.members() == 0 && self.cash[FUND] != 0)
        {
            return Err("invalid opening");
        }
        let basket = m
            .food
            .checked_add(m.fuel)
            .and_then(|x| x.checked_add(m.clothing))
            .filter(|&x| x > 0)
            .ok_or("invalid local basket")?;
        let mut next = *self;
        next.phase = next.negotiate(m, basket, response)?;
        let striking = if next.phase == Phase::Strike {
            next.signers
        } else {
            0
        };
        let present = next.people - striking;
        let sold = present.min(next.capacity(m, next.wage));
        let signer_shifts = if striking != 0 {
            0
        } else {
            // A repeated one-shift order must not always bypass the same cohort.
            let weighted =
                u128::from(sold) * u128::from(next.signers) + u128::from(next.roster_carry);
            next.roster_carry = (weighted % u128::from(present)) as u64;
            (weighted / u128::from(present)) as u64
        };
        assert!(signer_shifts <= next.signers - striking);
        assert!(sold - signer_shifts <= next.people - next.signers);
        // The limits above cover each complete purchase, before taking sale cash.
        next.transfer(FIRM, SUPPLIER, sold * m.delivered_input)?;
        next.transfer(FIRM, SIGNERS, signer_shifts * next.wage)?;
        next.transfer(FIRM, OTHERS, (sold - signer_shifts) * next.wage)?;
        next.transfer(BUYER, FIRM, sold * m.sale)?;
        next.kits -= sold;
        next.orders -= sold;
        let report = Shift {
            striking,
            sold,
            idle: present - sold,
            payroll: sold * next.wage,
            relief: striking * basket,
        };
        assert_eq!(next.total() as i128 - self.total() as i128, 0);
        assert_eq!(striking + report.idle + sold, self.people);
        *self = next;
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::Outcome::*;
    use super::Phase::*;
    use super::Response::*;
    use super::*;

    fn market() -> Local {
        Local {
            food: 8,
            fuel: 2,
            clothing: 2,
            sale: 20,
            delivered_input: 5,
            legal: true,
            strike_margin_bp: 2_000,
        }
    }

    fn plant(signers: u64) -> Plant {
        Plant {
            people: 5,
            signers,
            roster_carry: 0,
            phase: Dormant,
            wage: 8,
            kits: 100,
            orders: 100,
            cash: [2_000, 0, 0, 0, 5_000, 0],
        }
    }

    fn tick(p: &mut Plant, m: Local, r: Response) -> Shift {
        let before = *p;
        let s = p.day(m, r).unwrap();
        assert_eq!(p.total() as i128 - before.total() as i128, 0);
        assert_eq!(p.people, before.people);
        assert_eq!(p.people, s.striking + s.sold + s.idle);
        assert_eq!(p.orders + s.sold, before.orders);
        assert_eq!(p.kits + s.sold, before.kits);
        assert_eq!(before.cash[BUYER] - p.cash[BUYER], m.sale * s.sold);
        assert_eq!(
            p.cash[SUPPLIER] - before.cash[SUPPLIER],
            m.delivered_input * s.sold
        );
        s
    }

    fn talks(n: u64, dues: u64, m: Local) -> Plant {
        let mut p = plant(n);
        for expected in [
            Forming,
            if m.legal { Legal } else { Underground },
            Bargaining,
        ] {
            tick(&mut p, m, Refuse);
            assert_eq!(p.phase, expected);
        }
        let cash = p.total();
        p.dues(dues).unwrap();
        assert_eq!(p.total() as i128 - cash as i128, 0);
        p
    }

    #[test]
    fn inflation_reprices_the_basket_then_a_funded_raise_restarts_the_line() {
        let m = market();
        let mut p = plant(5);
        let cheap = Local { food: 4, ..m };
        assert_eq!(tick(&mut p, cheap, Refuse).sold, 5);
        assert_eq!(p.phase, Dormant);
        for expected in [Forming, Legal, Bargaining] {
            tick(&mut p, m, Refuse);
            assert_eq!(p.phase, expected);
        }
        p.dues(24).unwrap();
        let mut control = p;
        assert_eq!(tick(&mut control, cheap, Refuse).sold, 5);
        let held = tick(&mut p, m, Refuse);
        assert_eq!(
            held,
            Shift {
                striking: 5,
                sold: 0,
                idle: 0,
                payroll: 0,
                relief: 60
            }
        );
        assert_eq!(p.phase, Strike);
        let wallet = p.cash[SIGNERS];
        let resumed = tick(&mut p, m, Offer(12));
        assert_eq!(p.phase, Return(Agreement));
        assert_eq!(
            (p.wage, resumed.sold, resumed.payroll, resumed.relief),
            (12, 5, 60, 0)
        );
        assert_eq!(p.cash[SIGNERS] - wallet, 60);
        assert_eq!(p.members(), 5);
        assert_eq!(p.cash[FUND], 60);
    }

    #[test]
    fn empty_fund_ends_the_strike_before_paying_another_day() {
        let m = market();
        let mut p = talks(5, 12, m);
        assert_eq!(tick(&mut p, m, Refuse).relief, 60);
        assert_eq!(p.cash[FUND], 0);
        let s = tick(&mut p, m, Refuse);
        assert_eq!((p.phase, p.members()), (Return(Exhaustion), 0));
        assert_eq!((s.relief, s.sold, p.wage), (0, 5, 8));
        assert!(p.dues(1).is_err());
    }

    #[test]
    fn nonmembers_keep_working_and_suppression_refunds_the_residue_once() {
        let m = Local {
            legal: false,
            ..market()
        };
        let mut p = talks(4, 20, m);
        let other = p.cash[OTHERS];
        let wallet = p.cash[SIGNERS];
        let s = tick(&mut p, m, Refuse);
        assert_eq!((s.striking, s.sold, s.payroll), (4, 1, 8));
        assert_eq!(p.cash[OTHERS], other + 8);
        assert_eq!(p.cash[SIGNERS], wallet + 48);
        let s = tick(&mut p, m, Suppress);
        assert_eq!(
            (p.phase, p.members(), s.sold, p.cash[FUND]),
            (Return(Suppression), 0, 5, 0)
        );
        assert_eq!(p.cash[SIGNERS], wallet + 48 + 32 + 32);
        tick(&mut p, m, Refuse);
        assert_eq!(p.cash[SIGNERS], wallet + 48 + 32 + 32 + 32);
    }

    #[test]
    fn one_signature_changes_the_underground_quorum() {
        let m = Local {
            legal: false,
            ..market()
        };
        let mut p = plant(3);
        for _ in 0..3 {
            tick(&mut p, m, Refuse);
        }
        assert_eq!(p.phase, Underground);
        assert_eq!(talks(4, 0, m).phase, Bargaining);
        assert_eq!(talks(3, 0, market()).phase, Bargaining);
    }

    #[test]
    fn input_costs_and_unfunded_orders_are_not_a_strike() {
        for (cost, output) in [(9, 5), (12, 0)] {
            let mut p = talks(5, 12, market());
            let s = tick(
                &mut p,
                Local {
                    delivered_input: cost,
                    ..market()
                },
                Refuse,
            );
            assert_eq!(p.phase, Return(StandDown));
            assert_eq!((s.sold, s.relief, p.cash[FUND]), (output, 0, 60));
        }
        let mut p = talks(5, 12, market());
        let remaining = p.cash[BUYER];
        p.transfer(BUYER, SUPPLIER, remaining).unwrap();
        let s = tick(&mut p, market(), Offer(12));
        assert_eq!((s.idle, s.striking, p.wage), (5, 0, 8));
    }

    #[test]
    fn an_unfinanceable_offer_cannot_end_a_strike() {
        let m = market();
        let mut p = talks(5, 24, m);
        for offer in [11, 15] {
            // below survival; then zero replacement profit
            assert_eq!(tick(&mut p, m, Offer(offer)).striking, 5);
            assert_eq!(p.wage, 8);
        }
    }

    #[test]
    fn insufficient_fund_returns_every_cent_without_partial_relief() {
        let m = market();
        let mut p = talks(5, 11, m);
        let wallet = p.cash[SIGNERS];
        let s = tick(&mut p, m, Refuse);
        assert_eq!((p.phase, s.sold, s.relief), (Return(Exhaustion), 5, 0));
        assert_eq!((p.cash[FUND], p.cash[SIGNERS]), (0, wallet + 55 + 40));
    }

    #[test]
    fn scarce_one_shift_orders_rotate_without_fractional_workers() {
        let m = Local {
            food: 4,
            ..market()
        };
        let mut p = plant(3);
        p.orders = 0;
        for _ in 0..5 {
            p.orders += 1;
            let s = tick(&mut p, m, Refuse);
            assert_eq!((s.sold, s.idle), (1, 4));
        }
        assert_eq!(
            (p.cash[SIGNERS], p.cash[OTHERS], p.roster_carry),
            (24, 16, 0)
        );
    }

    #[test]
    fn an_extreme_cohort_cannot_wrap_a_relief_invoice_into_a_small_payout() {
        let mut p = Plant {
            people: u64::MAX,
            signers: u64::MAX,
            phase: Bargaining,
            cash: [2_000, 0, 0, 3, 5_000, 0],
            ..plant(5)
        };
        let s = tick(&mut p, market(), Refuse);
        assert_eq!((p.phase, s.striking, s.relief), (Return(Exhaustion), 0, 0));
        assert_eq!(p.cash[SIGNERS], 3 + s.payroll);
    }

    #[test]
    fn dues_and_late_credit_errors_rollback_the_entire_operation() {
        let mut p = talks(5, 12, market());
        let before = p;
        assert!(p.dues(13).is_err());
        assert!(p.dues(u64::MAX).is_err());
        assert_eq!(p, before);
        let mut rich = Plant {
            cash: [u64::MAX, 60, 0, 60, 5_000, 0],
            ..p
        };
        let before = rich;
        assert_eq!(rich.day(market(), Offer(12)), Err("wallet overflow"));
        assert_eq!(rich, before);
        assert!(rich
            .day(
                Local {
                    food: u64::MAX,
                    ..market()
                },
                Refuse
            )
            .is_err());
        assert_eq!(rich, before);
    }
}
