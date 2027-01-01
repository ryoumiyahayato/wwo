//! Last closed household checkout. All quantities are daily catalogue units.
//! The independently computed household basket is not a sale or a payment.
use super::{HouseholdNeed, HouseholdNeeds};
use crate::{formal_bootstrap::InitialWorld, formal_population::PopulationInspection};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Serialize)]
pub struct DailyHouseholdUse {
    pub daily_demand: f64,
    /// For a mixed or purchase-only lamp scope this legacy sum is not a burn measurement.
    pub actual_consumption: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lamp_basis: Option<&'static str>,
    /// Wallet figures require the original paid checkout in every market.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lamp_purchased_tonnes: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lamp_held_tonnes: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lamp_opening_tonnes: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lamp_drawn_tonnes: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lamp_closing_tonnes: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lamp_pending_tonnes: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lamp_receipt_missing: Option<bool>,
    /// No denominator means no satisfaction observation, rather than full satisfaction.
    pub fulfillment_bp: Option<u16>,
    /// Only for the whole observed market scope; never a per-person attribution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub food_receipt: Option<FoodReceipt>,
}

#[derive(Clone, Copy, Default, Serialize)]
pub struct FoodReceipt {
    /// Checkout quantities for immediate use, excluding purchases into storage.
    /// Arrays use the same five-wallet order as SettledHouseholdGoods.
    pub retail_by_wallet: [f64; 5],
    pub pantry_withdrawn_by_wallet: [f64; 5],
    pub smallholder_own_harvest_eaten: f64,
    /// Issued against meals; no recipient wallet or individual eater was recorded.
    pub public_issued_without_wallet: f64,
}

#[derive(Serialize)]
pub struct SettledHouseholdGoods {
    pub hour: i64,
    pub markets: usize,
    /// Services offered by funded public works, not a household cash receipt or proof of ridership.
    pub municipal_water_litres: u64,
    pub municipal_tram_places: u64,
    /// Includes substitutes not necessarily present in the regional basket.
    pub all: BTreeMap<String, DailyHouseholdUse>,
    /// Sparse by attribution, not by sales: a genuine zero sale remains visible.
    /// Wallet order is manual, smallholder, salaried, proprietor, unclassified.
    /// If public relief lacks a recipient or an old slot lacks wallet detail,
    /// that commodity appears only in 'all'.
    pub wallets: [BTreeMap<String, DailyHouseholdUse>; 5],
}

fn usage([demand, used]: [f64; 2]) -> DailyHouseholdUse {
    DailyHouseholdUse {
        daily_demand: demand, actual_consumption: used, food_receipt: None,
        lamp_basis: None, lamp_purchased_tonnes: None, lamp_held_tonnes: None,
        lamp_opening_tonnes: None, lamp_drawn_tonnes: None, lamp_closing_tonnes: None,
        lamp_pending_tonnes: None, lamp_receipt_missing: None,
        fulfillment_bp: (demand > 0.).then(|| ((used / demand).clamp(0., 1.) * 10_000.).round() as u16),
    }
}

#[derive(Default)]
struct LampDay {
    paid: [f64; 5],
    opening: [f64; 5],
    drawn: [f64; 5],
    closing: [f64; 5],
}

fn read_rows(rows: &mut [HouseholdNeed], goods: &BTreeMap<String, DailyHouseholdUse>) {
    for row in rows {
        // A service specification without a commodity ID is not a delivered
        // service. A yearly quantity is not the denominator of a daily receipt.
        row.last_checkout = row.commodity_id.and_then(|id| goods.get(id).copied());
    }
}

impl SettledHouseholdGoods {
    pub(super) fn apply(&self, needs: &mut HouseholdNeeds) {
        needs.last_checkout_hour = Some(self.hour);
        needs.municipal_supply = Some(super::MunicipalSupply {
            piped_water_litres: self.municipal_water_litres,
            tram_places: self.municipal_tram_places,
        });
        read_rows(&mut needs.needs, &self.all);
        read_rows(&mut needs.unclassified_needs, &self.wallets[4]);
        for class in &mut needs.by_class {
            let wallet = match class.class.as_str() {
                "Manual and service households" | "体力与服务业家庭" => 0,
                "Smallholder and self-employed households" | "小农与自营家庭" => 1,
                "Salaried and professional households" | "受薪与专业家庭" => 2,
                "Proprietor and rentier households" | "业主与食利家庭" => 3,
                _ => continue,
            };
            read_rows(&mut class.needs, &self.wallets[wallet]);
        }
    }
}

impl InitialWorld {
    pub fn population_household_consumption(&self, report: &PopulationInspection<'_>) -> Option<SettledHouseholdGoods> {
        self.ensure_no_incomplete_day().ok()?;
        let macro_book = self.macro_economy();
        let hour = macro_book.last_settlement_hour();
        if hour <= 0 { return None; }
        let scope = match report.scope_relation {
            "world" => None,
            "statistical_account" | "district_census_account" | "historical_name_alias_of_account" =>
                Some(report.account_id?),
            _ => return None,
        };
        let centers = self.population_receipt_centers(scope)?;
        let markets = centers.len();
        let mut totals = BTreeMap::<&str, ([f64; 2], Option<[[f64; 2]; 5]>)>::new();
        // A missing source record in a participating legacy checkout makes
        // its full-scope breakdown unavailable, not a documented zero.
        let mut food = BTreeMap::<&str, FoodReceipt>::new();
        let mut missing_food = std::collections::BTreeSet::<&str>::new();
        let (mut water, mut tram) = (0_u64, 0_u64);
        let mut split = 0;
        let mut lamp_markets = markets;
        let mut purchased = 0.;
        let mut held = 0.;
        let detail = self.economic_opening.industry_lamp_wallet();
        let mut current = true;
        let mut lamps = Some(LampDay::default());
        let mut pending = Some([0.; 5]);
        for center in centers {
            let node = macro_book.local.get(center)?;
            // Historical-opening numbers on an unvisited/newly migrated market
            // are not observations of that day's checkout.
            if !node.class_accounts.as_ref().is_some_and(|accounts| accounts[0].basic_cost_centimes.is_some()) {
                return None;
            }
            let [litres, _, seats, _, _] = node.active_town_service(hour / 24);
            if self.economic_opening.industry_lamp_imports() {
                purchased += node.funded_household_orders("kerosene")[0];
                if detail {
                    current &= hour % 24 == 0 && node.closed_volumes(hour / 24).is_some();
                }
                if self.economic_opening.kerosene_only_checkout(&node.unit)
                    || self.economic_opening.industry_retail_lamps() && node.settled_retail_lamps()
                        && (node.lighting_oil.as_ref().is_some_and(|o| o.settled && o.day == hour / 24)
                            || node.class_checkout.as_ref().is_some_and(|book| book.contains_key("kerosene"))
                            || node.seasonal.pantry.contains_key("kerosene"))
                    || matches!(node.unit.as_str(), "qing_empire" | "cshapes_gw_750" | "cshapes_gw_850") {
                    split += 1;
                    if detail {
                        let day = hour / 24;
                        let [paid, missing] = node.funded_household_orders("kerosene");
                        let ticket = node.lamp_ticket(day).or_else(|| {
                            // The sparse checkout omits an inactive line. A missing
                            // checkout or an inconsistent positive bid is unknown.
                            (missing == 0. && node.class_checkout.as_ref()
                                .is_some_and(|rows| !rows.contains_key("kerosene"))).then_some([0; 5])
                        });
                        pending = pending.zip(ticket).map(|(mut sum, ticket)| {
                            for c in 0..5 { sum[c] += ticket[c] as f64 / 1000.; }
                            sum
                        });
                        // Live receipts do not survive a reload. Never reconstruct
                        // a purchase or the closing balance from today's pantry.
                        lamps = lamps.and_then(|mut sum| {
                            let oil = node.lighting_oil.as_deref().filter(|o| o.settled && o.day == day)?;
                            let book = oil.household_oil.as_deref()?;
                            if oil.bought_kg_by_class.iter().sum::<u64>() as f64 / 1000. != paid
                                || oil.funded_unfilled_kg as f64 / 1000. != missing { return None; }
                            for c in 0..5 {
                                sum.paid[c] += oil.bought_kg_by_class[c] as f64 / 1000.;
                                sum.opening[c] += book.opening_tonnes[c];
                                // Draw first, separately for each market and wallet.
                                sum.drawn[c] += book.opening_tonnes[c].min(book.burned_tonnes[c]);
                                sum.closing[c] += book.after_checkout_tonnes[c];
                            }
                            Some(sum)
                        });
                    }
                    if let Some(stock) = node.seasonal.pantry.get("kerosene") {
                        held += stock.iter().sum::<f64>();
                    }
                } else if self.economic_opening.industry_retail_lamps() && current
                    && node.settled_retail_lamps() && node.residents_served == 0.
                    && node.funded_household_orders("kerosene") == [0.; 2]
                    && node.goods.get("kerosene").is_some_and(|g| g.demanded == 0. && g.consumed == 0.) {
                    // A closed, empty transit depot contributes no households.
                    // Do not manufacture a five-wallet receipt for it.
                    lamp_markets -= 1;
                }
            }
            water += litres;
            tram += seats;
            for (id, row) in &node.goods {
                let (total, wallets) = totals.entry(id).or_insert(([0.; 2], Some([[0.; 2]; 5])));
                total[0] += row.demanded;
                total[1] += row.consumed;
                let record = node.class_checkout.as_ref().and_then(|book| book.get(id));
                if let Some(s) = record.and_then(|record| record.food_sources.as_ref()) {
                    let sum = food.entry(id).or_default();
                    for c in 0..5 {
                        sum.retail_by_wallet[c] += s.paid_milli[c] as f64 / 1000.;
                        sum.pantry_withdrawn_by_wallet[c] += s.pantry[c];
                    }
                    sum.smallholder_own_harvest_eaten += s.own_harvest;
                    sum.public_issued_without_wallet += s.public_issue;
                } else if row.consumed > 0. {
                    missing_food.insert(id);
                }
                if let Some(acc) = wallets {
                    match node.class_checkout.as_ref().map(|book| book.get(id)) {
                        None => *wallets = None,
                        Some(Some(record)) if record.public_rations => *wallets = None,
                        Some(Some(record)) => {
                            for (sum, [d, u]) in acc.iter_mut().zip(record.amounts) {
                                sum[0] += d;
                                sum[1] += u;
                            }
                        }
                        Some(None) => (), // settled, genuinely no order and no use
                    }
                }
            }
        }
        let mut out = SettledHouseholdGoods { hour, markets, municipal_water_litres: water, municipal_tram_places: tram, all: BTreeMap::new(), wallets: Default::default() };
        for (id, (total, by_wallet)) in totals {
            if id == "kerosene" && detail && (!current
                || self.economic_opening.industry_retail_lamps() && lamp_markets == 0) { continue; }
            let read = |values, wallet: Option<usize>| {
                let mut row = usage(values);
                if id == "kerosene" && self.economic_opening.industry_lamp_imports() {
                    row.lamp_basis = Some(if split == lamp_markets { "burn" }
                        else if split == 0 { "purchase" } else { "mixed" });
                    if split != lamp_markets { row.fulfillment_bp = None; }
                    if detail && split == lamp_markets {
                        let select = |a: &[f64; 5]| wallet.map_or_else(|| a.iter().sum::<f64>(), |c| a[c]);
                        row.lamp_pending_tonnes = pending.as_ref().map(select);
                        if let Some(day) = &lamps {
                            row.lamp_purchased_tonnes = Some(select(&day.paid));
                            row.lamp_opening_tonnes = Some(select(&day.opening));
                            row.lamp_drawn_tonnes = Some(select(&day.drawn));
                            row.lamp_closing_tonnes = Some(select(&day.closing));
                        }
                        if lamps.is_none() || pending.is_none() { row.lamp_receipt_missing = Some(true); }
                    }
                }
                row
            };
            let mut whole = read(total, None);
            if whole.lamp_basis.is_some() {
                // A positive gross sale survives reload independently of the
                // wallet breakdown. Missing records cannot prove a zero sale.
                if !detail || purchased > 0. || by_wallet.is_some() {
                    whole.lamp_purchased_tonnes = Some(purchased);
                }
                if split == lamp_markets && !detail { whole.lamp_held_tonnes = Some(held); }
            }
            if !missing_food.contains(id) { whole.food_receipt = food.remove(id); }
            out.all.insert(id.to_owned(), whole);
            if let Some(rows) = by_wallet {
                for (c, (wallet, values)) in out.wallets.iter_mut().zip(rows).enumerate() {
                    wallet.insert(id.to_owned(), read(values, Some(c)));
                }
            }
        }
        Some(out)
    }
}
