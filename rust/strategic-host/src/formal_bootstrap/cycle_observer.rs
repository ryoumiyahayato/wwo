//! Closed-session observations for the independent economic comparison.
use super::InitialWorld;
use serde_json::{Value, json};
use std::{collections::BTreeMap, io};

impl InitialWorld {
    pub fn cycle_observe(&self) -> io::Result<Value> {
        let day = self.clock.current_day();
        let minute = self.clock.snapshot().total_minutes;
        let debug = self.market_debug_snapshot(None)?;
        let economy = &self.macro_economy;
        let mut plants = Vec::new();
        for (p, lifetime) in self.industrial_plants() {
            let firm = p.firm();
            let site = p.site();
            let owner = p.organization();
            let national = &economy.markets()[&p.polity].id;
            let center = self.administrative_market_book().and_then(|b| b.plant_market(p, national));
            let account = self.ledger.default_account(&firm);
            let principal = self.industrial_shift_principal(p);
            let payer = principal.as_ref().and_then(|(_, f)| self.ledger.default_account(f));
            let wages = payer.as_ref().filter(|_| day > 0).map(|a| {
                self.ledger.account_receipts(a).filter(|r| {
                    !r.incoming && r.kind == "wage" && r.minute > minute - 1440 && r.minute <= minute
                }).map(|r| r.amount).sum::<i64>()
            });
            let line = self.enterprises.lines.get(&firm);
            let stop = self.stopped_plant_attributions().get(&firm);
            let batches = self.enterprises.industry_daily_batches.get(&firm).copied()
                .or_else(|| (day > 0 && stop.is_some()).then_some(0));
            let contracts = line.map(|l| l.state.contracts().collect::<Vec<_>>());
            let technology = json!({
                "operating_method": line.and_then(|l| l.state.operating_id()),
                "local_study": self.local_study_evidence(&owner),
                "production_close": self.last_production_close(&owner),
                "retrofits": contracts
            });
            plants.push(json!({
                "firm": firm, "site": site, "recipe": p.recipe, "polity": p.polity, "center": center,
                "output_bill_milli": p.outputs, "input_bill_milli": p.inputs, "operator": principal,
                "owner_org": owner, "current_method": line.map(|l| l.state.current_id()),
                "actual_daily_batches": batches, "lifetime_batches": lifetime,
                "assigned_posts_by_trade": self.settled_industry_posts(&firm, day),
                "last_staffed": self.enterprises.industry_staffed_positions.get(&firm),
                "shift_hours": p.shift_hours(), "direct_wages_posted": wages,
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
        for (center, node) in &economy.local {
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
        let equipment: Vec<_> = self.allocation_lots().filter(|lot| lot.equipment_order().is_some()).collect();
        Ok(json!({
            "day": day, "minute": minute, "economic_opening": self.economic_opening,
            "player_home": self.player_home(), "cash_difference_centimes": self.ledger.cash_difference_centimes(),
            "credit_difference_centimes": debug.credit_reconciliation_difference, "plants": plants,
            "market_debug": debug, "trade_tape": trade_tape, "households": households,
            "consumption_by_class": (!consumption.is_empty()).then_some(consumption), "goods": goods,
            "private_credit": private_credit, "equipment": equipment,
            "acquisitions": self.live_technology_v2().acquisitions()
        }))
    }
}
