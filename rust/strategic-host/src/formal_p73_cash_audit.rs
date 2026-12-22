//! Read the installed world's balances, quotes and executed tape, not estimated order values.
use super::*;
use crate::formal_ledger::{MonetaryVoucherKind, SOURCE};
use crate::formal_macro::MarketScope;

#[derive(Default)]
pub(super) struct Audit {
    last_minute_rows: usize,
    last_vouchers: usize,
    issued_total: i64,
    converted_total: i64,
    retired_total: i64,
    remaining: i64,
    opening: i64,
    days: [u32; 3],
    firm_days: [u32; 3],
    batches: [i64; 3],
    turnover: [f64; 3],
    income: [i64; 3],
    subsistence: [u64; 3],
    purchases: [f64; 3],
    regions: BTreeMap<String, Risk>,
}

#[derive(Default)]
struct Risk {
    exposed_days: usize,
    household_kcal: f64,
    missing_kcal: f64,
    unmet_kcal: f64,
    manual_basic: u64,
    manual_cash: i64,
    low_cash_days: usize,
    crises: usize,
    funded_outages: usize,
    no_inbound: usize,
    no_liquid: usize,
    no_capital: usize,
    reorder_spent: i64,
    // Record where residents of a pooled census market actually experienced
    // undernutrition. These resident-days are diagnostic, not recast deaths.
    origins: BTreeMap<String, u64>,
}

impl Audit {
    pub(super) fn sample(&mut self, world: &InitialWorld, day: i64) {
        let book = &world.ledger;
        let mut issued = 0;
        let mut converted = 0;
        let mut retired = 0;
        let end = day * MINUTES_PER_DAY;
        let vouchers = book.monetary_vouchers();
        let start = vouchers.partition_point(|v| v.minute < end - MINUTES_PER_DAY);
        for v in vouchers.iter().skip(start + self.last_vouchers) {
            match v.kind {
                MonetaryVoucherKind::CurrencyIssuance => {
                    issued += v.amount;
                    if v.id.contains("reserve_conversion:") { converted += v.amount; }
                }
                MonetaryVoucherKind::CurrencyRetirement => retired += v.amount,
                MonetaryVoucherKind::BankDepositCreation => (),
            }
        }
        self.last_vouchers = vouchers.iter().rev().take_while(|v| v.minute == end).count();
        self.issued_total += issued;
        self.converted_total += converted;
        self.retired_total += retired;
        assert_eq!(self.issued_total - self.retired_total, book.base_money());
        let remaining: i64 = world.macro_economy.markets().values()
            .map(|m| m.convertible() + m.import_budget()).sum();
        // Official support is a real, once-only expense at minute zero.
        // The pre-debit backing includes that opening redemption; the
        // 90-day report separately subtracts the day-zero marker.
        if day == 0 { self.opening = remaining + converted; } else {
            assert!(remaining + converted <= self.remaining, "day {day}: backing recharged");
        }
        self.remaining = remaining;
        assert!(remaining + self.converted_total <= self.opening);
        eprintln!("B BACKING day={day} issue={} converted={} retired={} remaining={remaining} opening={}",
            self.issued_total, self.converted_total, self.retired_total, self.opening);
        let merchants: BTreeSet<_> = world.organizations()
            .filter(|o| o.is_merchant()).filter_map(|o| o.account.as_deref()).collect();
        let (mut clearing, mut firms, mut owners, mut manual, mut total) = (0,0,0,0,0);
        for (account, role, cash) in book.cash_accounts() {
            total += cash;
            if account == SOURCE { clearing += cash; }
            if matches!(role, "r1_firm" | "organization_fund") && !merchants.contains(account) { firms += cash; }
            if account.starts_with("account:cohort:producers:") {
                if account.ends_with(":0") { manual += cash; }
                if account.ends_with(":3") { owners += cash; }
            }
        }
        let (cash, auth) = book.cash_conservation();
        assert_eq!(cash, auth);
        assert_eq!(cash, i128::from(book.base_money()));
        let (offset, receipts) = book.p73_manual_receipts(day, self.last_minute_rows);
        self.last_minute_rows = offset;
        let e = &world.macro_economy;
        let basic: u64 = e.local.values().filter_map(|n|n.class_accounts)
            .map(|a|a[0].basic_cost_centimes.unwrap_or_default()).sum();
        let spent: f64 = e.local.values().filter_map(|n|n.class_accounts)
            .map(|a|a[0].spending).sum();
        let unpaid: f64 = e.local.values().filter_map(|n|n.class_accounts)
            .flat_map(|accounts| accounts.into_iter().filter_map(|a|a.unpaid_income)).sum();
        let wholesale: f64 = e.markets().values().map(|m|m.gold_reserve_units).sum();
        let producer: f64 = e.local.values().map(|n| n.producer_cash).sum();
        eprintln!("B MONEY day={day} M0={cash} deposits={} issued={issued} reserve_issuance={converted} retired={retired} clearing={clearing} firms={firms} owners={owners} manual={manual} received={receipts} basic={basic} spent={spent} unpaid={unpaid} wholesale={wholesale} producer={producer}", i128::from(total)-cash);
        if day == 0 { return; }
        let (cost, deliveries) = book.p73_consumables(day);
        eprintln!("B REPAIRS day={day} facility_line={cost:?} paid_lots={deliveries:?}");
        let month = ((day - 1) / 30) as usize;
        self.income[month] += receipts;
        self.subsistence[month] += basic;
        self.purchases[month] += spent;
        let reorders = book.p73_reorders(day);
        let mut inbound = BTreeSet::new();
        for shipment in e.fulfillable_shipments() {
            if matches!(shipment.settlement(), crate::formal_macro::SettlementMode::OpenMarket) {
                inbound.insert((e.receiving_market(shipment), shipment.commodity.as_str()));
            }
        }
        eprintln!("B REORDER day={day} centers={} spent={}", reorders.len(), reorders.values().sum::<i64>());
        for (id, node) in &e.local {
            let r = self.regions.entry(id.clone()).or_default();
            r.reorder_spent += reorders.get(id).copied().unwrap_or_default();
            let (need,gap) = food(world, id);
            r.household_kcal += need;
            r.missing_kcal += gap;
            r.exposed_days += usize::from(node.nutrition < 0.8);
            r.crises += usize::from(world.crisis_famine_at(id));
            if let Some(wallet) = node.class_accounts.map(|a|a[0]) {
                let liquid = (wallet.cash+wallet.spending) as i64-wallet.closing_income.unwrap_or(0);
                let basic = wallet.basic_cost_centimes.unwrap_or_default();
                r.manual_basic += basic;
                r.manual_cash += liquid;
                r.low_cash_days += usize::from(liquid < basic as i64);
            }
            let mut out = false;
            let mut restocking = false;
            for (good,kcal) in [("bread",2570.),("flour",3640.),("maize",3640.),
                ("rice",3560.),("rye",3380.),("potatoes",770.),("vegetable_oil",8840.),
                ("wheat",3400.),("pulses",3400.)] {
                let pending = node.funded_household_orders(good)[1];
                r.unmet_kcal += pending * kcal
                    * f64::from(e.household_catalogue_rate(good).unwrap().mass_kg);
                if pending >= 0.001 && node.goods[good].inventory < 0.001 {
                    out = true;
                    restocking |= inbound.contains(&(id.clone(),good));
                }
            }
            // End-of-day indicators, not attribution of death to a single
            // good, credit decision or route. They can co-occur.
            if out {
                r.funded_outages += 1;
                r.no_inbound += usize::from(!restocking);
                r.no_liquid += usize::from(e.trade_budget(&node.unit,book) == 0);
                r.no_capital += usize::from(node.producer_cash < 1.);
            }
        }
        let book = world.administrative_market_book.as_ref().unwrap();
        for (pool, residents) in world.population.resident_pools() {
            let Some(primary) = book.pool_markets.get(pool) else { continue };
            for (id, persons) in book.portions(pool, primary, residents) {
                if persons != 0 && e.local[id].nutrition < 0.8 {
                    *self.regions.entry(primary.clone()).or_default()
                        .origins.entry(id.clone()).or_default() += persons;
                }
            }
        }
        let mut running = [0u32;3];
        let mut count = [0u32;3];
        let mut completed = [0i64;3];
        let mut stops = BTreeMap::new();
        let reasons = world.stopped_plant_attributions();
        for (plant,_) in world.industrial_plants() {
            let i = match plant.recipe.as_str() {
                "steelworks" => 0, "machine_works" => 1, "railway_works" => 2,
                _ => continue,
            };
            count[i] += 1;
            let firm = plant.firm();
            let n = world.enterprises.industry_daily_batches.get(&firm).copied().unwrap_or_default();
            completed[i] += n as i64;
            if n > 0 { running[i] += 1; }
            else if let Some(s)=reasons.get(&firm) {
                *stops.entry((i,format!("{:?}",s.reason))).or_insert(0usize) += 1;
            }
        }
        for (i,good) in ["steel","machinery","railway_equipment"].into_iter().enumerate() {
            self.days[i] += u32::from(running[i] > 0);
            self.firm_days[i] += running[i];
            self.batches[i] += completed[i];
            let tape=e.daily_trades(MarketScope::Global,good);
            let volume=tape.last().and_then(|(_,bar)|bar.as_ref()).map_or(0.,|b|b.volume);
            self.turnover[i] += volume;
            let mut thin = 0u32;
            let mut short = 0.;
            for (center,node) in &e.local {
                let (_, open) = e.commissioned_orders(center,good);
                let deficit = (open - node.goods[good].inventory).max(0.);
                if deficit > 0. {
                    thin += 1;
                    short += deficit;
                }
            }
            eprintln!("B LOCAL day={day} good={good} uncovered_centers={thin} uncovered={short:.6}");
            eprintln!("B SHIFT day={day} good={good} running={} plants={} batches={} traded={volume:.6}",running[i],count[i],completed[i]);
        }
        eprintln!("B STOPS day={day} {stops:?}");
        if day == 90 {
            eprintln!("B TOTAL order=steel,machinery,railway_equipment days={:?} firm_days={:?} batches={:?} volume={:?}",self.days,self.firm_days,self.batches,self.turnover);
            eprintln!("B WORKER by_month_income={:?} basic={:?} spent={:?}",self.income,self.subsistence,self.purchases);
            let mut ranked:Vec<_>=e.local.iter().collect();
            ranked.sort_by_key(|(id,n)|(std::cmp::Reverse(n.famine_deaths),*id));
            for (id,n) in ranked.into_iter().take(10) {
                let r=&self.regions[id];
                let mut origins: Vec<_> = r.origins.iter().collect();
                origins.sort_by_key(|(id, n)| (std::cmp::Reverse(**n), *id));
                for (source, resident_days) in origins.into_iter().take(3) {
                    let s = &self.regions[source];
                    eprintln!("B ROUTING id={id} source={source} funded_outages={} no_inbound={} no_liquid={} no_capital={} reorder_spent={}",
                        s.funded_outages, s.no_inbound, s.no_liquid, s.no_capital, s.reorder_spent);
                    eprintln!("B EXPOSURE id={id} source={source} resident_days={resident_days} below_80={} crisis_days={} manual_short={} need={} gap={} funded_unfilled={}",
                        s.exposed_days, s.crises, s.low_cash_days, s.household_kcal, s.missing_kcal, s.unmet_kcal);
                }
                eprintln!("B RISK id={id} deaths={} nutrition90={} days_below_80={} crisis_days={} manual_short_days={} manual_liquid={} manual_basic={} need_kcal={} gap_kcal={} funded_unfilled_kcal={}",n.famine_deaths,n.nutrition,r.exposed_days,r.crises,r.low_cash_days,r.manual_cash,r.manual_basic,r.household_kcal,r.missing_kcal,r.unmet_kcal);
            }
        }
    }
}
