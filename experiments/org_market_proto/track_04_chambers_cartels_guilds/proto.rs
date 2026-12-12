//! One destination, industry and input per clearing book. All balances in centimes.
//! rustc --test proto.rs
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

type Id = u64;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Role {
    Factory,
    Merchant,
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct Firm {
    role: Role,
    willing: bool,
    cash: u64,
    protected: u64,
    pledge_limit: u64,
    lot: u64, // one production batch or one merchant inventory target
    raw: u64,
    finished: u64,
    missed: u64,
}

impl Firm {
    fn free(&self) -> u64 {
        self.cash.saturating_sub(self.protected)
    }
    fn pledge(&self) -> u64 {
        self.free().min(self.pledge_limit)
    }
    fn gap(&self) -> u64 {
        self.lot.saturating_sub(self.raw)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Charter {
    Guild,
    Chamber,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Pricing {
    Independent,
    Syndicate,
    UnderOrder,
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct Group {
    charter: Charter,
    members: BTreeSet<Id>,
    // Acquiring a real plant creates a capital group. Stakes are not cash.
    holding: Option<(Id, BTreeMap<Id, u64>)>,
    pricing: Pricing,
    complaints: u64,
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct Route {
    origin: Id,
    destination: Id,
    capacity: u64,
    fixed: u64,
    per_unit: u64,
    raw_price: u64,
    // A paid shipment occupies today's capacity and lands next morning.
    cargo: BTreeMap<Id, u64>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct Book {
    firms: BTreeMap<Id, Firm>,
    group: Option<Group>,
    route: Route,
    source_raw: u64,
    supplier_cash: u64,
    carrier_cash: u64,
    kits: u64,
    builder_cash: u64,
    buyer_cash: u64,
    buyer_goods: u64,
}

#[derive(Clone, Copy)]
struct Rule {
    competitive: u64,
    trigger_bp: u64,
    markup_bp: u64,
    legal_bp: u64,
    complaint_limit: u64,
}

// Cumulative apportionment: deterministic final centime, no floating-point loss.
fn slice(total: u64, start: u64, width: u64, span: u64) -> u64 {
    let through = |x| u128::from(total) * u128::from(x) / u128::from(span);
    (through(start + width) - through(start)) as u64
}

impl Book {
    fn cash(&self) -> i128 {
        self.firms
            .values()
            .map(|f| i128::from(f.cash))
            .sum::<i128>()
            + i128::from(self.supplier_cash)
            + i128::from(self.carrier_cash)
            + i128::from(self.builder_cash)
            + i128::from(self.buyer_cash)
    }

    fn raw(&self) -> u128 {
        u128::from(self.source_raw)
            + self.firms.values().map(|f| u128::from(f.raw)).sum::<u128>()
            + self
                .route
                .cargo
                .values()
                .map(|&v| u128::from(v))
                .sum::<u128>()
    }

    // No half-posted invoice, even if the last counterparty would overflow.
    fn post<T>(&mut self, op: impl FnOnce(&mut Book) -> Option<T>) -> Option<T> {
        let mut next = self.clone();
        let receipt = op(&mut next)?;
        assert_eq!(next.cash() - self.cash(), 0);
        *self = next;
        Some(receipt)
    }

    fn organize(&mut self) -> Option<Charter> {
        if self.group.is_some() {
            return None;
        }
        let candidates = |f: &Firm| f.willing && f.free() > 0;
        let shortage = |f: &Firm| self.route.fixed > 0 && f.gap() > 0;
        let count = |accept: &dyn Fn(&Firm) -> bool| {
            self.firms
                .values()
                .filter(|f| candidates(f) && accept(f))
                .map(|_| 1u64)
                .sum::<u64>()
        };
        let pool = count(&shortage) >= 2;
        let invest = count(&|f| f.pledge() > 0) >= 2;
        if !pool && !invest {
            return None;
        }
        let mut members = BTreeSet::new();
        let mut charter = Charter::Guild;
        for (&id, firm) in &self.firms {
            if candidates(firm) && ((pool && shortage(firm)) || (invest && firm.pledge() > 0)) {
                members.insert(id);
                if firm.role == Role::Merchant {
                    charter = Charter::Chamber;
                }
            }
        }
        self.group = Some(Group {
            charter,
            members,
            holding: None,
            pricing: Pricing::Independent,
            complaints: 0,
        });
        Some(charter)
    }

    // None = common order. A solo order faces the same prices, stock and route.
    fn ship(&mut self, solo: Option<Id>) -> Option<u64> {
        self.post(|b| {
            let r = &b.route;
            if r.origin == r.destination || r.raw_price == 0 {
                return None;
            }
            let free_space = r.capacity.checked_sub(r.cargo.values().sum::<u64>())?;
            let unit = r.raw_price.checked_add(r.per_unit)?;
            let mut queue = Vec::new();
            for (&id, f) in &b.firms {
                let included = match solo {
                    Some(who) => who == id,
                    None => b.group.as_ref()?.members.contains(&id),
                };
                if included
                    && !r.cargo.contains_key(&id)
                    && f.gap() > 0
                    && f.gap()
                        .checked_mul(unit)
                        .is_some_and(|cost| cost <= f.free())
                {
                    queue.push((Reverse(f.missed), f.gap(), id));
                }
            }
            queue.sort_unstable();
            // Fill whole batches; if a share of freight is unaffordable, release
            // that allocation and retry before moving any money or stock.
            let mut orders = BTreeMap::new();
            let mut shipped;
            loop {
                orders.clear();
                shipped = 0u64;
                let mut room = free_space.min(b.source_raw);
                for &(_, q, id) in &queue {
                    if q <= room {
                        orders.insert(id, q);
                        room -= q;
                        shipped += q;
                    }
                }
                if shipped == 0 {
                    return None;
                }
                let mut start = 0;
                let mut rejected = None;
                let mut payments = Vec::new();
                for (&id, &q) in &orders {
                    let fee = slice(r.fixed, start, q, shipped);
                    start += q;
                    let price = q.checked_mul(unit)?.checked_add(fee)?;
                    if price > b.firms[&id].free() {
                        rejected = Some(id);
                        break;
                    }
                    payments.push((id, price));
                }
                if let Some(id) = rejected {
                    queue.retain(|&(_, _, who)| who != id);
                    continue;
                }
                for (id, price) in payments {
                    b.firms.get_mut(&id)?.cash -= price;
                }
                break;
            }
            let before = b.raw();
            b.supplier_cash = b
                .supplier_cash
                .checked_add(shipped.checked_mul(r.raw_price)?)?;
            let freight = r.fixed.checked_add(shipped.checked_mul(r.per_unit)?)?;
            b.carrier_cash = b.carrier_cash.checked_add(freight)?;
            b.source_raw -= shipped;
            b.route.cargo.extend(orders);
            assert_eq!(b.raw(), before);
            Some(freight)
        })
    }

    fn land(&mut self) -> Option<()> {
        self.post(|b| {
            let before = b.raw();
            for (id, q) in std::mem::take(&mut b.route.cargo) {
                let f = b.firms.get_mut(&id)?;
                f.raw = f.raw.checked_add(q)?;
            }
            assert_eq!(b.raw(), before);
            Some(())
        })
    }

    // Other production gates are held constant here; a merchant isn't a mill.
    fn shift(&mut self) -> Option<u64> {
        self.post(|b| {
            let mut batches = 0u64;
            for f in b.firms.values_mut().filter(|f| f.role == Role::Factory) {
                if f.lot == 0 {
                    return None;
                }
                if f.gap() > 0 {
                    f.missed = f.missed.saturating_add(1);
                } else {
                    f.raw -= f.lot;
                    f.finished = f.finished.checked_add(1)?;
                    f.missed = 0;
                    batches += 1;
                }
            }
            Some(batches)
        })
    }

    fn build(&mut self, id: Id, price: u64, seed: u64, lot: u64) -> Option<()> {
        self.post(|b| {
            let group = b.group.as_mut()?;
            if group.holding.is_some()
                || b.firms.contains_key(&id)
                || price == 0
                || lot == 0
                || b.kits == 0
            {
                return None;
            }
            let total = price.checked_add(seed)?;
            let mut offered = 0u64;
            for who in &group.members {
                offered = offered.checked_add(b.firms[who].pledge())?;
            }
            if offered < total {
                return None;
            }
            let mut start = 0;
            let mut shares = BTreeMap::new();
            for who in &group.members {
                let investor = b.firms.get_mut(who)?;
                let pledge = investor.pledge();
                let paid = slice(total, start, pledge, offered);
                start += pledge;
                if paid > 0 {
                    investor.cash -= paid;
                    shares.insert(*who, paid);
                }
            }
            if shares.keys().map(|_| 1u64).sum::<u64>() < 2 {
                return None;
            }
            b.builder_cash = b.builder_cash.checked_add(price)?;
            b.kits -= 1;
            b.firms.insert(
                id,
                Firm {
                    role: Role::Factory,
                    cash: seed,
                    lot,
                    willing: true,
                    protected: 0,
                    pledge_limit: 0,
                    raw: 0,
                    finished: 0,
                    missed: 0,
                },
            );
            group.holding = Some((id, shares));
            Some(())
        })
    }

    // A funded downstream order for one unit. Refusal is recorded, not a sale.
    fn offer(&mut self, seller: Id, law: Rule) -> Option<(u64, bool)> {
        self.post(|b| {
            if law.competitive == 0
                || law.trigger_bp > 10_000
                || law.complaint_limit == 0
                || b.firms.get(&seller)?.finished == 0
            {
                return None;
            }
            let group = b.group.as_mut()?;
            let mut total = 0u64;
            let mut controlled = 0u64;
            let mut sellers = 0u64;
            for (&id, f) in &b.firms {
                total = total.checked_add(f.finished)?;
                if f.finished > 0 && group.members.contains(&id) {
                    controlled += f.finished;
                    sellers += 1;
                }
            }
            let dominant = sellers >= 2
                && u128::from(controlled) * 10_000
                    >= u128::from(total) * u128::from(law.trigger_bp);
            if group.pricing != Pricing::UnderOrder {
                group.pricing = if dominant {
                    Pricing::Syndicate
                } else {
                    Pricing::Independent
                };
            }
            let mut quote = law.competitive;
            if group.pricing == Pricing::Syndicate && group.members.contains(&seller) {
                quote = quote.checked_add(quote.checked_mul(law.markup_bp)? / 10_000)?;
                let over_limit = u128::from(quote - law.competitive) * 10_000
                    > u128::from(law.competitive) * u128::from(law.legal_bp);
                if over_limit && b.buyer_cash >= law.competitive && b.buyer_cash < quote {
                    group.complaints += 1;
                    if group.complaints >= law.complaint_limit {
                        group.pricing = Pricing::UnderOrder;
                    }
                }
            }
            if b.buyer_cash < quote {
                return Some((quote, false));
            }
            let f = b.firms.get_mut(&seller)?;
            f.cash = f.cash.checked_add(quote)?;
            f.finished -= 1;
            b.buyer_goods = b.buyer_goods.checked_add(1)?;
            b.buyer_cash -= quote;
            Some((quote, true))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn factory(cash: u64) -> Firm {
        Firm {
            role: Role::Factory,
            willing: true,
            cash,
            protected: 0,
            pledge_limit: 0,
            lot: 2,
            raw: 0,
            finished: 0,
            missed: 0,
        }
    }

    fn market(cash: u64) -> Book {
        Book {
            firms: vec![(1, factory(cash)), (2, factory(cash))]
                .into_iter()
                .collect(),
            group: None,
            route: Route {
                origin: 8,
                destination: 17,
                capacity: 4,
                fixed: 8,
                per_unit: 1,
                raw_price: 4,
                cargo: BTreeMap::new(),
            },
            source_raw: 4,
            supplier_cash: 0,
            carrier_cash: 0,
            kits: 1,
            builder_cash: 0,
            buyer_cash: 10,
            buyer_goods: 0,
        }
    }

    const LAW: Rule = Rule {
        competitive: 10,
        trigger_bp: 6000,
        markup_bp: 5000,
        legal_bp: 2000,
        complaint_limit: 2,
    };

    #[test]
    fn shared_incentive_and_consent_not_location_determine_membership() {
        for region in 1..=151u64 {
            let mut b = market(14);
            b.route.destination = region;
            b.route.origin = region + 1;
            b.firms.get_mut(&2).unwrap().role = Role::Merchant;
            b.firms.get_mut(&2).unwrap().willing = false;
            assert_eq!(b.organize(), None);
            b.firms.get_mut(&2).unwrap().willing = true;
            b.route.fixed = 0;
            assert_eq!(b.organize(), None);
            b.route.fixed = 8;
            let opening = b.cash();
            assert_eq!(b.organize(), Some(Charter::Chamber));
            assert_eq!(b.ship(None), Some(12));
            b.land().unwrap();
            assert_eq!(b.shift(), Some(1));
            assert_eq!(b.firms[&2].raw, 2);
            assert_eq!(b.cash() - opening, 0);
        }
    }

    #[test]
    fn identical_scarcity_and_cash_pooling_restarts_both_mills_only_after_arrival() {
        let mut pool = market(14);
        let opening = pool.cash();
        let mut solo = pool.clone();
        assert_eq!(solo.ship(Some(1)), None);
        assert_eq!(solo.ship(Some(2)), None);
        solo.land().unwrap();
        assert_eq!(solo.shift(), Some(0));
        assert_eq!(pool.organize(), Some(Charter::Guild));
        assert_eq!(pool.ship(None), Some(12));
        assert_eq!(
            (pool.source_raw, pool.supplier_cash, pool.carrier_cash),
            (0, 16, 12)
        );
        assert_eq!(pool.shift(), Some(0));
        assert_eq!(pool.ship(None), None);
        pool.land().unwrap();
        pool.land().unwrap();
        assert_eq!(pool.shift(), Some(2));
        assert_eq!(pool.shift(), Some(0));
        assert_eq!((solo.cash() - opening, pool.cash() - opening), (0, 0));
    }

    #[test]
    fn odd_fixed_fee_is_paid_once_not_twice() {
        let mut pool = market(20);
        pool.route.fixed = 7;
        let mut solo = pool.clone();
        let opening = pool.cash();
        assert_eq!(solo.ship(Some(1)), Some(9));
        assert_eq!(solo.ship(Some(2)), Some(9));
        pool.organize().unwrap();
        assert_eq!(pool.ship(None), Some(11));
        assert_eq!(pool.route.cargo, solo.route.cargo);
        assert_eq!((pool.firms[&1].cash, pool.firms[&2].cash), (7, 6));
        assert_eq!(solo.carrier_cash - pool.carrier_cash, 7);
        assert_eq!((solo.cash() - opening, pool.cash() - opening), (0, 0));
    }

    #[test]
    fn deficient_member_is_replaced_without_consuming_capacity_or_reserves() {
        let mut b = market(20);
        b.firms.insert(3, factory(20));
        b.firms.get_mut(&1).unwrap().protected = 8;
        b.source_raw = 7;
        let opening = b.cash();
        b.organize().unwrap();
        b.ship(None).unwrap();
        assert_eq!(b.firms[&1].cash, 20);
        assert_eq!(b.source_raw, 3);
        assert_eq!(b.route.cargo, vec![(2, 2), (3, 2)].into_iter().collect());
        assert_eq!(b.ship(Some(1)), None);
        b.land().unwrap();
        assert_eq!(b.shift(), Some(2));
        assert_eq!(b.cash() - opening, 0);
    }

    #[test]
    fn scarce_input_fills_oldest_complete_batch_not_two_unusable_halves() {
        let mut b = market(20);
        b.source_raw = 2;
        b.firms.get_mut(&2).unwrap().missed = 1;
        let opening = b.cash();
        b.organize().unwrap();
        b.ship(None).unwrap();
        b.land().unwrap();
        assert_eq!(b.shift(), Some(1));
        assert_eq!(b.firms[&2].finished, 1);
        assert_eq!(b.cash() - opening, 0);
    }

    #[test]
    fn capital_is_pledged_not_created_and_includes_working_cash() {
        let mut b = market(19);
        for f in b.firms.values_mut() {
            f.protected = 4;
            f.pledge_limit = 19;
        }
        let opening = b.cash();
        b.organize().unwrap();
        let before = b.clone();
        assert_eq!(b.build(3, 13, 18, 2), None);
        assert_eq!(b.build(1, 10, 18, 2), None);
        assert_eq!(b, before);
        b.build(3, 11, 18, 2).unwrap();
        let (id, shares) = b.group.as_ref().unwrap().holding.as_ref().unwrap();
        assert_eq!((*id, shares[&1], shares[&2]), (3, 14, 15));
        assert_eq!((b.firms[&1].cash, b.firms[&2].cash), (5, 4));
        assert_eq!((b.kits, b.builder_cash, b.firms[&3].cash), (0, 11, 18));
        assert_eq!(b.build(4, 1, 0, 2), None);
        b.ship(Some(3)).unwrap();
        b.land().unwrap();
        assert_eq!(b.shift(), Some(1));
        assert_eq!(b.firms[&3].finished, 1);
        assert_eq!(b.cash() - opening, 0);
    }

    #[test]
    fn merchant_and_factory_can_invest_without_a_shipping_shortage() {
        let mut b = market(10);
        b.route.fixed = 0;
        b.firms.get_mut(&2).unwrap().role = Role::Merchant;
        for f in b.firms.values_mut() {
            f.raw = f.lot;
            f.pledge_limit = 6;
        }
        let opening = b.cash();
        assert_eq!(b.organize(), Some(Charter::Chamber));
        assert_eq!(b.ship(None), None);
        b.build(3, 8, 4, 1).unwrap();
        assert_eq!((b.firms[&1].cash, b.firms[&2].cash), (4, 4));
        assert_eq!((b.builder_cash, b.firms[&3].cash), (8, 4));
        assert_eq!(b.cash() - opening, 0);
    }

    #[test]
    fn repeated_unaffordable_markup_triggers_an_order_not_a_subsidy() {
        let mut b = market(14);
        let opening = b.cash();
        b.organize().unwrap();
        b.ship(None).unwrap();
        b.land().unwrap();
        b.shift().unwrap();
        assert_eq!(b.offer(1, LAW), Some((15, false)));
        assert_eq!(b.group.as_ref().unwrap().pricing, Pricing::Syndicate);
        assert_eq!(b.offer(2, LAW), Some((15, false)));
        assert_eq!(b.group.as_ref().unwrap().pricing, Pricing::UnderOrder);
        assert_eq!(b.buyer_goods, 0);
        assert_eq!(b.offer(1, LAW), Some((10, true)));
        assert_eq!((b.buyer_cash, b.buyer_goods, b.firms[&1].cash), (0, 1, 10));
        assert_eq!(b.cash() - opening, 0);
    }

    #[test]
    fn competing_inventory_prevents_cartel_and_poverty_is_not_markup_harm() {
        let mut b = market(20);
        b.firms.insert(
            3,
            Firm {
                willing: false,
                finished: 2,
                ..factory(0)
            },
        );
        b.buyer_cash = 9;
        let opening = b.cash();
        b.organize().unwrap();
        b.ship(None).unwrap();
        b.land().unwrap();
        b.shift().unwrap();
        assert_eq!(b.offer(1, LAW), Some((10, false)));
        assert_eq!(
            b.offer(
                1,
                Rule {
                    trigger_bp: 5000,
                    ..LAW
                }
            ),
            Some((15, false))
        );
        assert_eq!(b.group.as_ref().unwrap().complaints, 0);
        assert_eq!(b.cash() - opening, 0);
    }

    #[test]
    fn overflowing_carrier_or_missing_kit_rolls_back_all_debits() {
        let mut b = market(20);
        b.carrier_cash = u64::MAX;
        b.kits = 0;
        for f in b.firms.values_mut() {
            f.pledge_limit = 10;
        }
        b.organize().unwrap();
        let before = b.clone();
        assert_eq!(b.ship(None), None);
        assert_eq!(b.build(3, 10, 1, 2), None);
        assert_eq!(b, before);
        assert_eq!(b.cash() - before.cash(), 0);
    }
}
