//! Routine consumables, separate from the scheduled 28-shift overhaul.
//! No stock means no sale. Only a still-funded, physically missing repair
//! input may reach the next production/transport book as a request.
use super::*;
pub(super) mod upkeep;
pub(super) mod parts;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepairBuyer {
    Factory(String),
    Line(String),
}

/// One accepted checkout request, in thousandths of the listed commodity.
/// Unfilled includes both spending limits and shelf shortages. It is not
/// necessarily the funded quantity subsequently published to suppliers.
#[derive(Debug, Clone)]
pub struct RepairPurchase {
    pub day: i64,
    pub center: String,
    pub buyer: RepairBuyer,
    pub payer: String,
    pub good: String,
    pub delivered_milli: i64,
    pub unfilled_milli: i64,
    pub paid_centimes: i64,
}

pub(super) struct RepairDay {
    upkeep: upkeep::Carts,
    day: i64,
    by_market: BTreeMap<String, Vec<RepairPurchase>>,
    settled: bool,
}

pub(super) struct ServiceRequest {
    center: String,
    owner: String,
    factory: Option<(String, i64)>,
    limit: i64,
    missing: Vec<(String, i64)>,
    parts: Option<(String, i64, i64, Option<u16>)>,
}

impl MacroEconomy {
    pub(crate) fn begin_repairs(&mut self, day: i64) {
        if self.repairs.as_ref().is_none_or(|r| r.day != day) {
            self.repairs = Some(RepairDay { day, by_market: BTreeMap::new(), settled: false,
                upkeep: Default::default() });
        }
    }

    pub(crate) fn repair_book(&self, day: i64) -> Option<&BTreeMap<String, Vec<RepairPurchase>>> {
        Some(&self.repairs.as_ref().filter(|r| r.day == day && r.settled)?.by_market)
    }

    /// No refund can draw on payables to producers, staple protection or
    /// convertible reserves. Only an expressly disputed, paid leg qualifies.
    pub fn refund_factory_charge(
        &self, ledger: &mut Ledger, unit: &str, id: &str, minute: i64,
    ) -> io::Result<()> {
        let market = self.markets.get(unit).ok_or_else(|| invalid("unknown refund market"))?;
        let due = Self::producer_receipts_due(&self.producer_receipts, unit);
        let free = market.available_cash(ledger, due);
        ledger.settle_factory_refund(&Ledger::market_account_id(&market.id), free, id, minute)
    }

    pub(crate) fn cap_service_request(&mut self, reference: &str, retained: i64) {
        if let Some(request) = self.service_requests.get_mut(reference) {
            request.limit = request.limit.min(retained);
        }
    }

    /// This is an indication of demand, not a purchase or a claim on cash.
    /// Recheck the shift's own cash after any other expenses. A shared owner
    /// cannot post its entire cash balance for each of several active lines.
    #[cfg(test)]
    pub(crate) fn publish_service_requests(&mut self, ledger: &Ledger) {
        self.publish_service_orders(ledger, None, &mut BTreeMap::new());
    }

    pub(crate) fn note_shop_parts(&mut self, reference: &str, org: &str, worked: i64, requested: i64,
        prior_posts: Option<u16>) {
        if let Some(q) = self.service_requests.get_mut(reference).filter(|q| requested > 0
            && q.missing.iter().any(|(good, _)| good == "machinery")) {
            q.parts = Some((org.into(), worked, requested, prior_posts));
        }
    }

    pub(crate) fn publish_service_orders(&mut self, ledger: &Ledger, day: Option<i64>,
        carts: &mut BTreeMap<String, BTreeMap<String, f64>>) {
        let mut balances = BTreeMap::new();
        let mut receipts = BTreeMap::new();
        for request in self.service_requests.values_mut() {
            let mut site_cash;
            let available = if let Some((firm, minute)) = &request.factory {
                site_cash = ledger.default_account(&request.owner)
                    .map_or(0, |a| ledger.factory_limit(a.account_id, firm, *minute));
                &mut site_cash
            } else {
                balances.entry(request.owner.clone())
                    .or_insert_with(|| ledger.default_account(&request.owner).map_or(0, |a| a.available))
            };
            let mut room = std::mem::take(&mut request.limit).min(*available);
            if room <= 0 { continue; }
            let Some(node) = self.local.get_mut(&request.center) else { continue };
            let before_steel = room;
            for (id, requested) in &request.missing {
                if room <= 0 { break; }
                let shelf = node.goods[id];
                if id == "machinery" && request.factory.is_some() && day.is_some() {
                    let (Some(day), Some((firm, minute)), Some((org, worked, original, prior_posts))) =
                        (day, &request.factory, &request.parts) else { continue };
                    if day.checked_mul(MINUTES_PER_DAY) != Some(*minute) { continue; }
                    let Some(b) = ledger.default_account(&request.owner) else { continue };
                    let seller = receipts.entry(request.center.clone()).or_insert_with(||
                        MAX_AMOUNT - node.receipts_due - node.upkeep.as_deref().map_or(0, |u| u.total_bill()));
                    let prior = before_steel - room + node.upkeep.as_deref().map_or(0, |u| u.site_bill(firm));
                    let milli = parts::Parts::record(&mut node.repair_parts, day, firm, org,
                        &request.owner, b.account_id, *worked, *prior_posts, *original, *requested,
                        shelf.ask_ticks(), room.min(*seller), prior);
                    if milli > 0 {
                        *seller -= crate::formal_household::demand::precise_expense(
                            milli as u64, shelf.ask_ticks() as u64) as i64;
                        *carts.entry(request.center.clone()).or_default()
                            .entry(id.clone()).or_default() += milli as f64 / 1000.;
                    }
                    break;
                }
                let ticks = shelf.ask_ticks() as u64;
                let cost = |milli: i64| crate::formal_household::demand::precise_expense(milli as u64, ticks);
                let stock = (shelf.inventory.max(0.) * 1000.).floor() as i64;
                let (mut low, mut high) = (0, (*requested - stock).max(0));
                while low < high {
                    let trial = low + (high - low + 1) / 2;
                    if cost(trial) <= room as u64 { low = trial; } else { high = trial - 1; }
                }
                if low <= 0 { continue; }
                let value = cost(low) as i64;
                if value <= 0 { continue; }
                room -= value;
                *available -= value;
                *node.input_orders.entry(id.clone()).or_default() += low as f64 / 1000.;
            }
        }
        if let Some(rows) = &mut self.repairs { rows.settled = true; }
    }

    pub(crate) fn line_consumables(
        &mut self, ledger: &mut Ledger, center: &str, owner: &str, budget: i64,
        reference: &str, minute: i64, lots: &[(&str, i64)], line: &str,
    ) -> io::Result<i64> {
        self.checkout_service(ledger, center, owner, budget, reference, minute, lots, None, Some(line))
    }

    #[cfg(test)]
    pub(crate) fn service_consumables(
        &mut self, ledger: &mut Ledger, center: &str, owner: &str, budget: i64,
        reference: &str, minute: i64, lots: &[(&str, i64)],
    ) -> io::Result<i64> {
        self.checkout_service(ledger, center, owner, budget, reference, minute, lots, None, None)
    }

    /// Budget indication only: a stockout cannot prevent the site from
    /// reserving its own repair money. Checkout still needs real stock and
    /// the normal payment authorization. The same posted ticks price both.
    pub(crate) fn factory_service_budget_quote(&self, center: &str, lots: &[(&str, i64)]) -> Option<i64> {
        let node = self.local.get(center)?;
        lots.iter().filter(|(_, milli)| *milli > 0).try_fold(0_i64, |sum, &(good, milli)| {
            let ticks = u64::try_from(node.goods.get(good)?.ask_ticks()).ok()?;
            let cost = crate::formal_household::demand::precise_expense(milli as u64, ticks);
            sum.checked_add(i64::try_from(cost).ok()?).filter(|&total| total <= MAX_AMOUNT)
        })
    }

    #[cfg(test)]
    pub(crate) fn factory_consumables(
        &mut self, ledger: &mut Ledger, center: &str, owner: &str, firm: &str,
        reference: &str, minute: i64, lots: &[(&str, i64)],
    ) -> io::Result<i64> {
        self.checkout_service(ledger, center, owner, MAX_AMOUNT, reference, minute, lots, Some(firm), None)
    }

    pub(crate) fn allocated_factory_consumables(
        &mut self, ledger: &mut Ledger, center: &str, owner: &str, firm: &str,
        reference: &str, minute: i64, lots: &[(&str, i64)], budget: i64,
    ) -> io::Result<i64> {
        self.checkout_service(ledger, center, owner, budget, reference, minute, lots, Some(firm), None)
    }

    fn checkout_service(
        &mut self, ledger: &mut Ledger, center: &str, owner: &str, budget: i64,
        reference: &str, minute: i64, lots: &[(&str, i64)], firm: Option<&str>, line: Option<&str>,
    ) -> io::Result<i64> {
        let Some(balance) = ledger.default_account(owner) else { return Ok(0) };
        let Some(local) = self.local.get(center) else { return Ok(0) };
        let from = balance.account_id.to_owned();
        let unit = local.unit.clone();
        let market = self.markets[&unit].id.clone();
        let to = Ledger::market_account_id(&market);
        let available = firm.map_or(balance.available, |f| ledger.factory_limit(&from, f, minute));
        let limit = budget.min(available).min(MAX_AMOUNT - local.receipts_due);
        if limit <= 0 || from == to || ledger.has_payment_batch(reference)
            || self.service_requests.contains_key(reference) { return Ok(0); }
        let mut missing = Vec::new();
        let mut room = limit;
        let mut cart = Vec::new();
        for (i, &(good, requested)) in lots.iter().enumerate() {
            if lots[..i].iter().any(|(other, _)| *other == good) {
                return Err(invalid("duplicate service item"));
            }
            if requested <= 0 || room <= 0 { continue; }
            let Some(stock) = local.goods.get(good) else { continue };
            let Some(total) = self.markets[&unit].commodities.get(good) else { continue };
            let physical = (stock.inventory.min(total.inventory) * 1000.).floor() as i64;
            let (mut low, mut high) = (0, requested.min(physical).min(1_000_000_000));
            while low < high {
                let milli = low + (high - low + 1) / 2;
                if self.construction_input_quote(&unit, center, good, milli)
                    .is_ok_and(|cost| cost <= room) {
                    low = milli;
                } else {
                    high = milli - 1;
                }
            }
            if low == physical && requested > low {
                missing.push((good.to_owned(), (requested - low).min(1_000_000_000)));
            }
            if low == 0 { continue; }
            let amount = self.construction_input_quote(&unit, center, good, low)?;
            if amount <= 0 { continue; }
            room -= amount;
            cart.push((format!("{reference}:{good}"), good, low, amount));
        }
        if !cart.is_empty() {
            let legs: Vec<_> = cart.iter().map(|(id, good, _, amount)| PaymentLeg {
                id, from: &from, to: &to, kind: "goods", amount: *amount, reference: good,
            }).collect();
            ledger.with_market_seller(&market,
                |l| match firm {
                    Some(f) => l.factory_payment(f, reference, &legs, minute),
                    None => l.batch_payment(reference, &legs, minute, &BTreeMap::new()),
                })?;
            // All lots are distinct and preflighted at the actual spot quote.
            // As in purchase_construction_inputs, nothing can fail after debit.
            for &(_, good, milli, cost) in &cart {
                self.apply_spot_purchase(&unit, center, good, milli, cost);
            }
        }
        if let Some(day) = self.repairs.as_mut()
            .filter(|d| !d.settled && minute == d.day * MINUTES_PER_DAY)
        {
            for &(good, requested) in lots {
                if requested <= 0 { continue; }
                let buyer = match (firm, line) {
                    (Some(id), _) => RepairBuyer::Factory(id.to_owned()),
                    (_, Some(id)) => RepairBuyer::Line(id.to_owned()),
                    _ => continue,
                };
                let (delivered_milli, paid_centimes) = cart.iter().find(|row| row.1 == good)
                    .map_or((0, 0), |row| (row.2, row.3));
                day.by_market.entry(center.to_owned()).or_default().push(RepairPurchase {
                    day: day.day, center: center.to_owned(), buyer, payer: owner.to_owned(),
                    good: good.to_owned(), delivered_milli, paid_centimes,
                    unfilled_milli: requested - delivered_milli,
                });
            }
        }
        if room > 0 && !missing.is_empty() {
            self.service_requests.insert(reference.into(), ServiceRequest {
                center: center.into(), owner: owner.into(), limit: room, missing,
                parts: None,
                factory: firm.map(|f| (f.to_owned(), minute)),
            });
        }
        Ok(limit - room)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;

    #[test]
    fn site_grant_can_publish_but_empty_inventory_never_debits_or_unfreezes() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let unit = world.player_market_unit().unwrap();
        let mut e = MacroEconomy::initialize(Arc::clone(&world.macro_economy().inputs), world.population_units());
        let center = e.markets[unit].id.clone();
        e.open_local(std::iter::once((center.as_str(),unit,world.population_units()[unit])));
        e.set_test_local_inventory(&center,"steel",0.);
        let mut l = Ledger::initialize_people([]).unwrap();
        let minute = crate::formal_clock::MINUTES_PER_DAY;
        l.open_firm("firm:owner","account:owner",700).unwrap();
        let sites = vec![("firm:mill".into(),"organization:owner".into(),"firm:owner".into())];
        let opening = l.open_factory_day(1,sites,|_|0).unwrap();
        l.plan_factory_week(opening,&BTreeMap::from([("firm:mill".into(),100)]),&BTreeMap::new()).unwrap();
        let id = "facility-service:firm:mill:1";
        let before = l.snapshot();
        assert_eq!(e.factory_consumables(&mut l,&center,"firm:owner","firm:mill",id,minute,&[("steel",10)]).unwrap(),0);
        e.publish_service_requests(&l);
        e.publish_service_requests(&l);
        assert_eq!(e.local[&center].input_orders["steel"],0.010);
        assert_eq!(l.default_account("firm:owner").unwrap().reserved,700);
        assert_eq!(l.snapshot(),before);
        assert!(!l.has_payment_batch(id));
    }

    #[test]
    fn p496b_steel_workshop_repairs_can_budget_through_a_stockout_without_spending() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let unit = world.player_market_unit().unwrap();
        let mut e = MacroEconomy::initialize(Arc::clone(&world.macro_economy().inputs), world.population_units());
        let center = e.markets[unit].id.clone();
        e.open_local(std::iter::once((center.as_str(), unit, world.population_units()[unit])));
        e.set_test_local_inventory(&center, "steel", 0.);
        e.set_test_local_inventory(&center, "machinery", 1.);
        let lots = [("steel", 100), ("machinery", 10)];
        assert!(e.construction_input_quote(unit, &center, "steel", 100).is_err());
        let quote = e.factory_service_budget_quote(&center, &lots).unwrap();
        let mut l = Ledger::initialize_people([]).unwrap();
        let minute = crate::formal_clock::MINUTES_PER_DAY;
        l.open_firm("firm:owner", "account:owner", 7 * quote + 100).unwrap();
        let sites = vec![("firm:mill".into(), "organization:owner".into(), "firm:owner".into())];
        let opening = l.open_factory_day(1, sites, |_| 100).unwrap();
        l.plan_factory_week(opening, &BTreeMap::from([("firm:mill".into(), quote)]), &BTreeMap::new()).unwrap();
        let before = l.cash_conservation();
        let machines = e.construction_input_quote(unit, &center, "machinery", 10).unwrap();
        let ref_id = "facility-service:firm:mill:1";
        assert_eq!(e.factory_consumables(&mut l, &center, "firm:owner", "firm:mill", ref_id, minute, &lots).unwrap(), machines);
        assert_eq!(e.local[&center].goods["steel"].inventory, 0.);
        assert!((e.local[&center].goods["machinery"].inventory - 0.99).abs() < 1e-9);
        e.publish_service_requests(&l);
        e.publish_service_requests(&l);
        assert_eq!(e.local[&center].input_orders["steel"], 0.1);
        assert!(!e.local[&center].input_orders.contains_key("machinery"));
        assert_eq!(l.default_account("firm:owner").unwrap().cash, 7 * quote + 100 - machines);
        assert_eq!(l.cash_conservation(), before);
    }

    #[test]
    fn p73b_service_requires_real_budget_and_depletes_stock_once() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let unit = world.player_market_unit().unwrap();
        let mut e = MacroEconomy::initialize(Arc::clone(&world.macro_economy().inputs), world.population_units());
        let center = e.markets[unit].id.clone();
        e.open_local(std::iter::once((center.as_str(),unit,world.population_units()[unit])));
        let mut book = Ledger::initialize_people([]).unwrap();
        book.open_firm("firm:line", "account:line", 2000).unwrap();
        for id in ["steel","machinery","railway_equipment"] {
            e.set_test_local_inventory(&center,id,1.);
        }
        let kit = [("steel",100),("machinery",10),("railway_equipment",5)];
        let funds = book.cash_conservation();
        book.reserve("hold","account:line",2000).unwrap();
        assert_eq!(e.service_consumables(&mut book,&center,"firm:line",2000,"kit",10,&kit).unwrap(),0);
        book.release("hold",2000).unwrap();
        let paid = e.service_consumables(&mut book,&center,"firm:line",2000,"kit",10,&kit).unwrap();
        assert!(paid > 0);
        assert_eq!(book.default_account("firm:line").unwrap().cash,2000-paid);
        assert_eq!(book.market_cash(&center),paid);
        assert_eq!(e.local[&center].receipts_due,paid);
        assert_eq!(e.service_consumables(&mut book,&center,"firm:line",2000,"kit",10,&kit).unwrap(),0);
        for (id,milli) in kit {
            assert!((e.local[&center].goods[id].inventory - (1. - milli as f64/1000.)).abs()<1e-8);
        }
        e.set_test_local_inventory(&center,"steel",0.);
        assert_eq!(e.service_consumables(&mut book,&center,"firm:line",2000,"empty",10,&[("steel",10)]).unwrap(),0);
        assert_eq!(book.cash_conservation(),funds);
        let before = book.snapshot();
        assert_eq!(e.service_consumables(&mut book,&center,"firm:line",2000,"empty",10,&[("steel",10)]).unwrap(),0);
        assert_eq!(e.service_consumables(&mut book,&center,"firm:line",0,"broke",10,&[("steel",10)]).unwrap(),0);
        assert_eq!(e.service_consumables(&mut book,&center,"firm:line",2000,"spent",10,&[("steel",10)]).unwrap(),0);
        e.cap_service_request("spent",0);
        e.publish_service_requests(&book);
        e.publish_service_requests(&book);
        assert_eq!(e.local[&center].input_orders["steel"],0.010);
        assert_eq!(e.local[&center].goods["steel"].inventory,0.);
        assert!(!book.has_payment_batch("empty"));
        assert_eq!(book.snapshot(),before);
        let available = book.default_account("firm:line").unwrap().available;
        assert_eq!(e.service_consumables(&mut book,&center,"firm:line",available,"later",10,&[("steel",10)]).unwrap(),0);
        book.reserve("held-again","account:line",available).unwrap();
        e.publish_service_requests(&book);
        assert_eq!(e.local[&center].input_orders["steel"],0.010);
    }
}
