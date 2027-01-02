//! Closed-session observations for the independent economic comparison.
use super::{bulk_trade, freight::FreightState, InitialWorld, MINUTES_PER_DAY};
use crate::formal_ledger::Ledger;
use crate::formal_macro::SettlementMode;
use serde_json::{Value, json};
use std::{collections::{BTreeMap, BTreeSet}, io};

const MATERIALS: [&str; 15] = [
    "machinery", "railway_equipment", "copper", "steel", "coke", "coal",
    "iron_ore", "limestone", "pig_iron", "raw_cotton", "industrial_chemicals",
    "rice", "maize", "wheat", "flour",
];

#[derive(Default, serde::Serialize)]
struct Movement<Q> {
    lots: usize,
    quantity: Q,
    #[serde(skip_serializing_if = "Option::is_none")]
    paid_centimes: Option<i128>,
}

impl<Q: std::ops::AddAssign> Movement<Q> {
    fn record(&mut self, quantity: Q, payment: Option<i64>) {
        self.lots += 1;
        self.quantity += quantity;
        if let Some(amount) = payment {
            *self.paid_centimes.get_or_insert(0) += i128::from(amount);
        }
    }
}

type Flows<Q> = BTreeMap<&'static str, Movement<Q>>;

impl InitialWorld {
    fn cycle_freight(&self, minute: i64, equipment: &mut Vec<Value>) -> io::Result<Value> {
        let economy = &self.macro_economy;
        let today = |at: i64| at > 0 && at > minute - MINUTES_PER_DAY && at <= minute;
        let mut public = BTreeMap::<&str, Flows<f64>>::new();
        let mut public_centers = BTreeMap::<String, BTreeMap<&str, Flows<f64>>>::new();
        // The live book includes holds and returns. Only an active inbound ETA
        // can contribute to the intended receiver's supply.
        for (row, arrived) in economy.shipment_rows().map(|s| (s, false))
            .chain(economy.last_arrivals().iter().map(|s| (s, true))) {
            let good = row.commodity.as_str();
            let carriage = row.carriage.as_ref();
            let state = if arrived {
                if !today(carriage.map_or(row.arrival_hour * 60, |c| c.arrival_minute)) { continue; }
                "delivered_today"
            } else if carriage.is_some_and(|c| c.returning) { "returning" }
            else if carriage.is_some_and(|c| c.held) { "held" }
            else if row.delivery_eta(&self.transport).is_some() { "inbound" }
            else { "no_eta" };
            let qty = if arrived { row.received_units() } else { row.units };
            public.entry(good).or_default().entry(state).or_default().record(qty, None);
            if !MATERIALS.contains(&good) { continue; }
            let center = economy.receiving_market(row);
            let flows = public_centers.entry(center).or_default().entry(good).or_default();
            flows.entry(state).or_default().record(qty, None);
            // A domestic warehouse transfer can carry an invoice value without
            // a goods leg. Payment and delivery are separate events.
            if matches!(row.settlement(), SettlementMode::OpenMarket | SettlementMode::InternalReference(_)) {
                if let Some(paid) = self.ledger.payment(&format!("goods:{}", row.id))
                    .filter(|r| today(r.minute) && r.amount == row.value_centimes) {
                    flows.entry("purchased_today").or_default().record(row.units, Some(paid.amount));
                }
            }
        }

        let mut private = BTreeMap::<&str, Flows<i128>>::new();
        let mut private_centers = BTreeMap::<String, BTreeMap<&str, Flows<i128>>>::new();
        let mut owners = BTreeSet::new();
        let mut purchases = BTreeMap::new();
        for lot in self.allocation_lots() {
            let good = lot.good.as_str();
            let is_kit = lot.equipment_order().is_some();
            let kit_row = if is_kit {
                equipment.push(serde_json::to_value(lot).map_err(io::Error::other)?);
                equipment.last()
            } else { None };
            let kit = kit_row.map(|row| &row["equipment"]);
            let installed = kit.and_then(|k| k["installed_minute"].as_i64());
            let state = match &lot.state {
                FreightState::Purchased => Some("awaiting_dispatch"),
                FreightState::InTransit { reservation_id, .. } => Some(
                    if self.transport.held(*reservation_id).is_some() { "held" }
                    else if self.transport.completed(*reservation_id).is_some() { "awaiting_release" }
                    else if self.transport.inbound_eta(*reservation_id).is_some() { "inbound" }
                    else { "no_eta" }),
                FreightState::Interrupted { .. } => Some("interrupted"),
                FreightState::Delivered { .. } if is_kit && installed.is_none() => Some("awaiting_installation"),
                FreightState::Delivered { .. } if !is_kit => Some("delivered_unsold"),
                _ => None,
            };
            let qty = i128::from(lot.quantity_milli);
            if let Some(status) = state.filter(|_| qty > 0) {
                private.entry(good).or_default().entry(status).or_default().record(qty, None);
            }
            if !MATERIALS.contains(&good) { continue; }
            // Preserve signed stock centers even when the physical terminal
            // serves several counters. An interruption is not a delivery.
            let destination = if let Some(k) = kit {
                k["destination_stock"].as_str().map(str::to_owned)
            } else {
                match &lot.state {
                    FreightState::InTransit { destination, .. } | FreightState::Delivered { destination }
                        | FreightState::Sold { destination, .. } =>
                        self.market_center_at(destination),
                    _ => None,
                }
            };
            if let Some(center) = &destination {
                if let Some(event) = state.filter(|_| qty > 0)
                    .or_else(|| installed.filter(|&at| today(at)).map(|_| "installed_today")) {
                    private_centers.entry(center.clone()).or_default().entry(good).or_default()
                        .entry(event).or_default().record(qty, None);
                }
                // The final carrier is paid on acceptance. A sale date or
                // an installation date alone cannot date the unloading.
                if lot.carrier_account_id.is_some()
                    && matches!(lot.state, FreightState::Delivered { .. } | FreightState::Sold { .. }) {
                    let serialized;
                    let row = if let Some(row) = kit_row { row } else {
                        serialized = serde_json::to_value(lot).map_err(io::Error::other)?;
                        &serialized
                    };
                    let paid_at = row["dispatches"].as_array().and_then(|legs| legs.last())
                        .and_then(|d| d["reservation_id"].as_u64())
                        .and_then(|id| self.ledger.payment_minute(&format!("transport:carrier:{id}")));
                    if paid_at.is_some_and(today) {
                        if let Some((_, _, Some(n))) = lot.last_dispatch_quantities() {
                            private_centers.entry(center.clone()).or_default().entry(good).or_default()
                                .entry("carrier_delivery_today").or_default().record(i128::from(n), None);
                        }
                    }
                }
            }
            // Index each payer once. The purchased quantity on the receipt
            // precedes losses and partial sales on the outstanding lot.
            if owners.insert(lot.owner()) {
                for tx in self.ledger.personal_receipts(lot.owner())
                    .filter(|r| !r.incoming && r.kind == "purchase" && today(r.minute)) {
                    if let Some((id, terms)) = tx.reference.strip_prefix("freight-lot:").and_then(|s| s.split_once(':')) {
                        if let Ok(id) = id.parse::<u64>() { purchases.insert(id, (terms, tx.amount)); }
                    }
                }
            }
            if let Some(&(terms, amount)) = purchases.get(&lot.id).filter(|(_, n)| *n == lot.purchase_centimes) {
                let bought = terms.strip_prefix(&format!("{}:{good}:", lot.origin))
                    .and_then(|s| s.split_once(':')).and_then(|(q, _)| q.parse::<i64>().ok());
                let source = kit.and_then(|k| k["source_stock"].as_str()).map(str::to_owned)
                    .or_else(|| self.market_center_at(&lot.origin));
                if let (Some(center), Some(n)) = (source, bought) {
                    let local = destination.as_ref() == Some(&center)
                        && matches!(lot.state, FreightState::Delivered { .. })
                        && kit_row.and_then(|r| r["dispatches"].as_array()).is_some_and(Vec::is_empty)
                        && lot.freight_centimes == 0;
                    let flows = private_centers.entry(center).or_default().entry(good).or_default();
                    flows.entry("purchased_here_today").or_default().record(i128::from(n), Some(amount));
                    if local {
                        flows.entry("local_delivery_today").or_default().record(qty, None);
                    }
                }
            }
        }
        Ok(json!({
            "public_units": public, "public_by_receiving_center_units": public_centers,
            "private_milli": private, "private_by_center_milli": private_centers
        }))
    }

    // Use the persisted research book for project identity and completion. A study
    // or a technology acquisition alone does not establish a research payment.
    fn cycle_research(&self) -> io::Result<BTreeMap<&str, Value>> {
        let mut projects = BTreeMap::new();
        for (owner, entry) in &self.technology.research {
            let mut row = serde_json::to_value(entry).map_err(io::Error::other)?;
            if row["active"].is_null() && row["retired_project"].is_null()
                && row["completed"].as_object().is_some_and(|m| m.is_empty())
                && row.get("appropriations").is_none()
            {
                continue;
            }
            if let Some(active) = self.research_progress(owner) {
                row["active"]["elapsed_days"] = json!(active.elapsed_days);
                row["active"]["required_days"] = json!(active.required_days);
            }
            if let Some(funding) = row.get_mut("appropriations").and_then(Value::as_object_mut) {
                for (topic, grant) in funding {
                    let payment = grant["payment"].as_str().and_then(|id| {
                        let market = Ledger::market_account_id(grant["market"].as_str()?);
                        let amount = self.ledger.posted_amount(
                            id, grant["payer"].as_str()?, &market, "research", topic,
                        )?;
                        Some(json!({
                            "minute": self.ledger.payment_minute(id)?, "amount_centimes": amount
                        }))
                    });
                    // Avoid repeating the whole institute placement and attendance history.
                    if let Some(joint) = grant.get_mut("joint") {
                        *joint = Value::Bool(true);
                    }
                    grant["posted"] = json!(payment);
                }
            }
            projects.insert(owner.as_str(), json!({
                "active": row["active"], "retired": row["retired_project"],
                "completed": row["completed"], "appropriations": row["appropriations"]
            }));
        }
        Ok(projects)
    }

    pub fn cycle_observe(&self) -> io::Result<Value> {
        let day = self.clock.current_day();
        let minute = self.clock.snapshot().total_minutes;
        let debug = self.market_debug_snapshot(None)?;
        let economy = &self.macro_economy;
        let mut plants = Vec::new();
        let mut operating_accounts = BTreeMap::new();
        // FirmSummary groups by calendar day. A closed session instead includes
        // the closing midnight and excludes the previous midnight.
        let close = day * MINUTES_PER_DAY;
        let in_session = |at: i64| at > close - MINUTES_PER_DAY && at <= close;
        for (p, lifetime) in self.industrial_plants() {
            let firm = p.firm();
            let site = p.site();
            let owner = p.organization();
            let national = &economy.markets()[&p.polity].id;
            let center = self.administrative_market_book().and_then(|b| b.plant_market(p, national));
            let account = self.ledger.default_account(&firm);
            let principal = self.industrial_shift_principal(p);
            let payer = principal.as_ref().and_then(|(_, f)| self.ledger.default_account(f));
            // Match FirmSummary::record's operating kinds once per distinct wallet.
            for a in account.iter().chain(payer.iter()).filter(|_| day > 0) {
                operating_accounts.entry(a.account_id).or_insert_with(|| {
                    self.ledger.account_receipts(a)
                        .filter(|r| in_session(r.minute) && matches!(r.kind,
                            "purchase" | "goods" | "wage" | "freight" | "freight_sale" | "service_fee" | "lease_rent"))
                        .map(|r| if r.incoming { i128::from(r.amount) } else { -i128::from(r.amount) })
                        .sum::<i128>()
                });
            }
            let cash = payer.as_ref().filter(|_| day > 0).map(|a| {
                let mut wages = 0_i128;
                let mut inputs = 0_i128;
                let mut receipts = 0_i128;
                for r in self.ledger.account_receipts(a).filter(|r| in_session(r.minute)) {
                    let at = r.minute;
                    if !r.incoming && r.kind == "wage" && r.reference == site {
                        let wage = format!("private-wage:{site}:{at}");
                        if r.id == wage || r.id.starts_with(&format!("{wage}:worker:")) {
                            wages += i128::from(r.amount);
                        }
                    } else if !r.incoming && r.kind == "goods" && r.id == format!("factory-spot-inputs:{site}:{at}") {
                        inputs += i128::from(r.amount);
                    } else if r.incoming && r.kind == "goods" && r.reference == site
                        && (r.id == format!("plant:{}:{at}", a.account_id)
                            || r.id == format!("plant:{site}:{}:{at}", a.account_id)
                            || r.id == format!("settled-supplier-credit:{site}:{at}")) {
                        receipts += i128::from(r.amount);
                    }
                }
                (wages, inputs, receipts)
            });
            let materials = p.shift_stock(self.enterprises.material_stock(&firm), self.private_credit().sites.get(&owner));
            let credit_due = center.and_then(|c| economy.factory_credit(c, &site))
                .map(|(payee, _, _, remaining)| json!({"account": payee, "centimes": remaining}));
            let line = self.enterprises.lines.get(&firm);
            let stop = self.stopped_plant_attributions().get(&firm);
            let batches = self.enterprises.industry_daily_batches.get(&firm).copied()
                .or_else(|| (day > 0 && stop.is_some()).then_some(0));
            let contracts = line.map(|l| l.state.contracts().collect::<Vec<_>>());
            // The closing operating method may have changed since the paid shift.
            let produced = line.filter(|_| batches.is_some_and(|n| n > 0))
                .and_then(|l| l.method_on(day));
            // Closing rights only. Null means no verified operator, [] means none authorized.
            let retrofit_operator = self.verified_retrofit_operator(p, self.private_credit(), None);
            let authorized_methods = retrofit_operator.as_deref().map(|operator| {
                crate::tech_pm::catalog().methods()
                    .filter(|m| m.recipe == p.recipe && self.can_commission_method(operator, p, &m.id))
                    .map(|m| m.id.as_str())
                    .collect::<Vec<_>>()
            });
            let technology = json!({
                "verified_retrofit_operator": retrofit_operator,
                "authorized_commission_method_ids": authorized_methods,
                "operating_method": line.and_then(|l| l.state.operating_id()),
                "producing_method": produced.map(|m| &m.id),
                "producing_requires": produced.map(|m| m.required_technologies().collect::<Vec<_>>()),
                "local_study": self.local_study_evidence(&owner),
                "production_close": self.last_production_close(&owner),
                "retrofits": contracts
            });
            plants.push(json!({
                "firm": firm, "site": site, "recipe": p.recipe, "polity": p.polity, "center": center,
                "output_bill_milli": p.outputs, "input_bill_milli": p.inputs, "operator": principal,
                "owner_org": owner, "current_method": line.map(|l| l.state.current_id()),
                "workshop_founded_minute": self.enterprises.workshops.get(&firm).map(|w| w.founded_minute),
                "removed": self.enterprises.construction.removed(&firm),
                "lines": self.private_credit().sites.get(&owner).map_or(p.daily_capacity, |s| s.daily_capacity),
                "actual_daily_batches": batches, "lifetime_batches": lifetime,
                "assigned_posts_by_trade": self.settled_industry_posts(&firm, day),
                "last_staffed": self.enterprises.industry_staffed_positions.get(&firm),
                "shift_hours": p.shift_hours(), "direct_wages_posted": cash.map(|v| v.0),
                "spot_inputs_posted_centimes": cash.map(|v| v.1),
                "production_receipts_centimes": cash.map(|v| v.2), "supplier_credit_due": credit_due,
                "prepaid_materials_milli": materials.initial_materials(),
                "paid_commercial_shift": (day > 0).then(|| self.paid_commercial_shift_on(p, day)),
                "available_centimes": account.as_ref().map(|a| a.available),
                "firm_account": account, "payer_account": payer, "stop": stop, "technology": technology
            }));
        }
        let trade_tape = economy.global_trade_day(day).map(|bars| {
            bars.into_iter().map(|(good, bar)| {
                let quote = bar.map(|b| json!({
                    "open": b.open, "high": b.high, "low": b.low, "close": b.close,
                    "volume": b.volume, "turnover_centimes": b.turnover_centimes(), "vwap": b.vwap()
                }));
                (good, quote)
            }).collect::<BTreeMap<_, _>>()
        });
        let mut households = BTreeMap::new();
        let mut consumption = BTreeMap::<&str, [[f64; 2]; 5]>::new();
        let mut goods = BTreeMap::new();
        let machine_shelves = self.machine_shelves(economy.local.keys());
        let mut shelves = BTreeMap::new();
        for (center, node) in &economy.local {
            // One spot invoice is a local stock/price check. Wholesale reserves
            // and machinery export limits precede route and buyer checks.
            let mut listed = BTreeMap::new();
            for good in MATERIALS {
                let Some(stock) = node.goods.get(good) else { continue };
                let funded = node.funded_daily_orders(good);
                let reserve = economy.center_terms(good).filter(|_| day > 0 && center.starts_with("market:center:"))
                    .map(|(_, days, _)| bulk_trade::available_reserve(good, funded, stock.produced, days));
                let mut row = json!({
                    "inventory_units": stock.inventory, "produced_units": stock.produced,
                    "price_centimes": stock.unit_price(),
                    "one_unit_spot_centimes": economy.credit_spot_quote(&node.unit, center, good, 1000).ok().map(|(_, bill)| bill),
                    "funded_daily_units": funded, "open_units": economy.commodity_orders(center, good).1,
                    "bulk_reserve_units": reserve, "seasonal_reserve_units": node.reserve_shelf(good)
                });
                if good == "machinery" {
                    row["exportable_milli"] = json!(machine_shelves.get(center).map(|&s| self.machine_shelf_milli(s)));
                } else if center == &economy.markets()[&node.unit].id && economy.freight_terms(good).is_some() {
                    row["aggregate_surplus_units"] = json!(economy.aggregate_surplus(&node.unit, good));
                }
                listed.insert(good, row);
            }
            if !listed.is_empty() { shelves.insert(center, listed); }
            for good in node.goods.keys() {
                goods.entry(good).or_insert_with(|| json!({
                    "catalog": economy.commodity_info(good),
                    "tonnes_per_unit": economy.freight_tonnes(good, 1.)
                }));
            }
            if day > 0 {
                for (good, row) in node.class_checkout.iter().flatten() {
                    let totals = consumption.entry(good).or_default();
                    for (sum, [demand, used]) in totals.iter_mut().zip(row.amounts) {
                        sum[0] += demand;
                        sum[1] += used;
                    }
                }
            }
            let classes = node.class_accounts.as_ref().map(|rows| {
                rows.iter().map(|a| json!({
                    "cash": a.cash, "income": a.income, "spending": a.spending,
                    "unpaid_income": a.unpaid_income, "closing_income": a.closing_income
                })).collect::<Vec<_>>()
            });
            households.insert(center, json!({
                "unit": node.unit, "classes": classes, "checkout_recorded": node.class_checkout.is_some(),
                "famine_deaths": node.famine_deaths,
                "worked_hours": node.worked_hours, "staffed_jobs": node.staffed_jobs,
                "producer_cash": node.producer_cash, "receipts_due": node.receipts_due,
                "payroll": (day > 0).then(|| node.cycle_payroll(minute))
            }));
        }
        let credit = self.private_credit();
        let private_credit = json!({
            "loans": credit.loans, "retrofits": credit.retrofits, "investments": credit.investments,
            "sites": credit.sites, "flows": credit.flows, "cases": credit.cases
        });
        let mut equipment = Vec::new();
        let freight = self.cycle_freight(minute, &mut equipment)?;
        let pending_kits = self.pending_kit_organizations().into_iter().map(|org| {
            let order = self.pending_kit(&org).map(|k| {
                let site = self.kit_site(&k.key);
                json!({
                    "hold": k.key, "site_org": site, "target": k.target, "lines": k.lines,
                    "machinery_milli": k.machinery, "ready": k.ready,
                    "matches_site": site.as_deref().map(|s| self.kit_manifest_matches_site(s, &k))
                })
            });
            (org, order)
        }).collect::<BTreeMap<_, _>>();
        let construction = self.construction_records().map(|r| {
            let plant = r.economy.as_ref().map(|e| &e.plant);
            (&r.project.id, json!({
                "kind": r.project.kind, "sponsor": r.project.organization,
                "enterprise": r.enterprise_id, "expansion_site": r.expansion_site,
                "firm": plant.map(|p| p.firm()), "recipe": plant.map(|p| &p.recipe),
                "transitions": r.transitions
            }))
        }).collect::<BTreeMap<_, _>>();
        Ok(json!({
            "day": day, "minute": minute, "economic_opening": self.economic_opening,
            "player_home": self.player_home(), "cash_difference_centimes": self.ledger.cash_difference_centimes(),
            "credit_difference_centimes": debug.credit_reconciliation_difference, "plants": plants,
            "market_debug": debug, "trade_tape": trade_tape, "households": households,
            "consumption_by_class": (!consumption.is_empty()).then_some(consumption), "goods": goods,
            "private_credit": private_credit, "equipment": equipment,
            "operating_result_centimes_by_account": operating_accounts,
            "material_shelves": shelves, "freight": freight,
            "research": self.cycle_research()?, "pending_kits": pending_kits,
            "construction": construction,
            "acquisitions": self.live_technology_v2().acquisitions()
        }))
    }
}
