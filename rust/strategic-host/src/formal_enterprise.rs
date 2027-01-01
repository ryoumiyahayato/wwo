use crate::formal_bootstrap::market_party::MarketFirm;
use crate::{diagnostics::Diagnostic, formal_bootstrap::ConstructionBook, formal_ledger::Ledger, formal_save::invalid, formal_wages::WageClaims};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io, path::PathBuf};
mod material;
mod industry;
pub(crate) mod branobel;
pub(crate) mod still_cost;
pub(crate) mod yuzovka_hearth;
pub(crate) mod baku_rail_fuel;
mod ventures;
pub use ventures::{Workshop, EnterpriseEquity};
pub use industry::IndustrialPlant;
#[derive(Clone, Debug)]
pub(crate) struct IndustryApplicant {
    pub person: String,
    pub pool: String,
    pub operator: String,
    pub district: crate::administrative::AdminId,
    pub start_minute: i64,
    pub end_minute: i64,
    pub rank: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct IndustryReceipt {
    pub center: String,
    pub person: String,
    pub site: String,
    pub start_minute: i64,
    pub end_minute: i64,
    pub actual_minutes: i64,
}

pub(crate) struct IndustryRoster<'a> {
    pub candidates: Vec<IndustryApplicant>,
    pub receipts: &'a mut Vec<IndustryReceipt>,
    pub hours: i64,
}
pub(crate) use industry::Line;
pub(crate) use material::MaterialOrder;

/// Actual shift readings. The next furnace charge depends on dated production
/// and attendance records, never on this transient display.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct StillFuelShift {
    pub day: i64,
    pub source_day: Option<i64>,
    pub residue_limit_kg: i64,
    pub residue_used_kg: i64,
    pub coal_used_kg: i64,
    pub coal_prepaid_kg: i64,
    pub coal_spot_kg: i64,
    pub crude_kg: i64,
    pub retained_kg: i64,
}

#[derive(Default, Deserialize)]
pub(crate) struct EnterpriseOpening {
    #[serde(skip)]
    pub(crate) city_models: PathBuf,
    #[serde(skip)]
    pub(crate) industry: BTreeMap<String, IndustrialPlant>,
    #[serde(skip)]
    pub(crate) black_town: Option<branobel::works::BlackTown>,
    production_enabled: bool,
    firms: Vec<Firm>,
    retail_sites: Vec<Retail>,
    opening_organizations: Vec<material::Mandate>,
    information: Vec<material::SupplierNotice>,
    stock_horizon: i64,
}

/// Borrowed metadata for enabled opening production; does not settle or alter a site.
pub(crate) struct ProductionSiteReadout<'a> {
    pub firm: &'a str,
    pub place: &'a str,
    pub nominal_daily_batches: i64,
    pub outputs: &'a BTreeMap<String, i64>,
    pub prices: &'a BTreeMap<String, i64>,
}

#[derive(Deserialize)]
struct Firm { id: String, sites: Vec<Site> }

#[derive(Deserialize)]
struct Site {
    id: String,
    place_id: String,
    enabled: bool,
    production_enabled: bool,
    stock: BTreeMap<String, i64>,
    prices: BTreeMap<String, i64>,
    capacity: i64,
    activities: Vec<Recipe>,
    suppliers: Vec<String>,
}

#[derive(Deserialize)]
struct Recipe {
    enabled: bool,
    hours: i64,
    capacity_units: i64,
    outputs: BTreeMap<String, i64>,
    materials: BTreeMap<String, i64>,
}

#[derive(Deserialize)]
struct Retail {
    site_id: String,
    firm_id: String,
    daily_limit: i64,
    hours_per_day: i64,
    units_per_hour: i64,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Enterprises {
    // Saved separately so restore can validate the ledger and the registered site first.
    #[serde(skip)]
    pub(crate) lines: BTreeMap<String, industry::Line>,
    #[serde(default)]
    pub(crate) insurance: crate::org_core::labor_law::Insurance,
    settled_day: i64,
    #[serde(default)]
    pub(crate) workshops: BTreeMap<String, Workshop>,
    #[serde(default)]
    pub(crate) equity: BTreeMap<String, EnterpriseEquity>,
    #[serde(default)]
    pub(crate) industry_batches: Option<BTreeMap<String, i64>>,
    /// Unused opening lots by firm and commodity. None only in pre-P72 slots.
    /// Financed purchases remain in the credit book, with their own receipts.
    #[serde(default)]
    pub(crate) industry_materials_milli: Option<BTreeMap<String, BTreeMap<String, i64>>>,
    /// Physical service follows the original site even if its operator changes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) industry_wear: BTreeMap<String, crate::formal_bootstrap::ai::asset_depreciation::AssetWear>,
    /// Actual batches in the latest daily settlement, not nominal capacity.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) industry_daily_batches: BTreeMap<String, i64>,
    #[serde(skip)]
    pub(crate) still_fuel: BTreeMap<String, StillFuelShift>,
    #[serde(skip)]
    pub(crate) branobel_batch: Option<branobel::OriginalBatch>,
    #[serde(skip)]
    pub(crate) still_cost: Option<still_cost::StillCost>,
    // Closing observation only. Never use this snapshot for recruitment.
    #[serde(skip)]
    pub(crate) black_town_free: Option<(i64,i64,i64)>,
    /// Zero-output counterpart of industry_daily_batches, keyed by the original plant firm.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) industry_daily_stops: BTreeMap<String, crate::formal_macro::StoppedPlantAttribution>,
    /// Last observed staffed positions, including production before credit enrollment.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) industry_staffed_positions: BTreeMap<String, i64>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub(crate) stopped: std::collections::BTreeSet<String>,
    /// Temporary batch limits for AI restarts, separate from observed production.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) industry_restart_limits: BTreeMap<String, i64>,
    sites: BTreeMap<String, SiteStock>,
    #[serde(default)]
    deliveries: Vec<material::Delivery>,
    #[serde(default)]
    interrupted_supply: BTreeMap<String, i64>,
    #[serde(default)]
    contested_sales: BTreeMap<String, BTreeMap<String, ContestedSale>>,
    #[serde(default, skip_serializing_if = "ConstructionBook::is_empty")]
    pub(crate) construction: ConstructionBook,
    /// Consecutive closes with a funded net shortage, capped at one week.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) expansion_gaps: BTreeMap<String, BTreeMap<String, u8>>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ContestedSale {
    buyer_account: String,
    pub record: String,
    pub amount: i64,
    pub minute: i64,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SiteStock {
    batches: i64,
    sold: i64,
    retail_remaining: i64,
}

pub struct BreadOffer<'a> {
    pub seller: MarketFirm,
    pub site: &'a str,
    pub firm: &'a str,
    pub quantity: i64,
    pub price: i64,
    rival_firms: Vec<MarketFirm>,
}

impl EnterpriseOpening {
    pub(crate) fn load() -> io::Result<Self> {
        let opening: Self = serde_json::from_slice(include_bytes!(
            "../../../data/formal/paris_employment_opening_r1.json"
        ))?;
        let mut seen = std::collections::BTreeSet::new();
        for firm in &opening.firms {
            if firm.sites.len() != 1 { return Err(invalid("opening firm must have one site")); }
        }
        for (firm, site) in opening.sites() {
            let valid_recipe = site.activities.len() == 1 && site.activities.iter().all(|recipe| {
                (1..=24).contains(&recipe.hours)
                    && (1..=site.capacity).contains(&recipe.capacity_units)
                    && [&recipe.materials, &recipe.outputs].into_iter().all(|goods| {
                        goods.values().any(|&n| n > 0) && goods.iter().all(|(id, &n)|
                            (site.stock.contains_key(id) || site.prices.contains_key(id)) && (0..=10_000).contains(&n))
                    })
                    && quantity(&recipe.materials, "bread") == 0 // bread stock is sold by the retail counter
                    && recipe.materials.iter().all(|(id, &n)| n == 0 || quantity(&recipe.outputs, id) == 0)
            });
            let valid_retail = opening.retail(&firm.id, &site.id).is_some_and(|retail| {
                (1..=24).contains(&retail.hours_per_day)
                    && (1..=10_000).contains(&retail.units_per_hour)
                    && (1..=10_000).contains(&retail.daily_limit)
            });
            if !seen.insert(&site.id) || !valid_recipe || !valid_retail
                || site.stock.values().any(|&n| !(0..=10_000).contains(&n))
                || !(1..=10_000).contains(&quantity(&site.prices, "bread"))
            {
                return Err(invalid("invalid native bread production and retail configuration"));
            }
        }
        Ok(opening)
    }

    pub(crate) fn batch_margin(&self, firm: &str, hourly_wage: i64) -> Option<i128> {
        let (_, site) = self.sites().find(|(f, _)| f.id == firm)?;
        let recipe = site.activities.first()?;
        let value = |goods: &BTreeMap<String, i64>| -> Option<i128> {
            goods.iter().filter(|(_, n)| **n > 0).try_fold(0, |sum, (good, &units)| {
                let price = site.prices.get(good).copied()
                    .or_else(|| (good == "grain").then(|| self.grain_budget_price(firm)).flatten())?;
                Some(sum + i128::from(price) * i128::from(units))
            })
        };
        Some(value(&recipe.outputs)? - value(&recipe.materials)? - i128::from(hourly_wage) * i128::from(recipe.hours))
    }

    pub(crate) fn enabled_production_sites(&self) -> impl Iterator<Item = ProductionSiteReadout<'_>> {
        self.sites().filter_map(move |(firm, site)| {
            let recipe = site.activities.first()?;
            (self.production_enabled && site.enabled && site.production_enabled && recipe.enabled).then_some(
                ProductionSiteReadout { firm: &firm.id, place: &site.place_id,
                    nominal_daily_batches: recipe.capacity_units, outputs: &recipe.outputs, prices: &site.prices })
        })
    }

    fn sites(&self) -> impl Iterator<Item = (&Firm, &Site)> {
        self.firms.iter().flat_map(|firm| firm.sites.iter().map(move |site| (firm, site)))
    }

    pub(crate) fn has_firm(&self, firm: &str) -> bool { self.industry.contains_key(firm) || self.firms.iter().any(|row| row.id == firm) }

    fn retail(&self, firm: &str, site: &str) -> Option<&Retail> {
        self.retail_sites.iter().find(|row| row.firm_id == firm && row.site_id == site)
    }
}

impl Enterprises {
    pub(crate) fn set_operating(&mut self, firm: &str, open: bool) {
        self.industry_restart_limits.remove(firm);
        if open { self.stopped.remove(firm); } else {
            self.stopped.insert(firm.to_owned());
        }
    }

    pub(crate) fn initialize(opening: &EnterpriseOpening, day: i64) -> Self {
        Self { settled_day: day, industry_batches: Some(BTreeMap::new()),
            industry_materials_milli: Some(BTreeMap::new()), sites: opening.sites().map(|(_, site)| (site.id.clone(), SiteStock::default())).collect(),
            ..Self::default() }
    }

    pub(crate) fn diagnostics(&self, opening: &EnterpriseOpening, day: i64,
        credit: &crate::formal_bootstrap::finance::private_credit::PrivateCredit,
        auctions: &crate::formal_bootstrap::finance::auction::AuctionBook) -> Vec<Diagnostic> {
        let mut errors = self.industry_diagnostics(opening, day, credit, auctions);
        for (firm, wear) in &self.industry_wear {
            let batches = self.industry_batches.as_ref().and_then(|rows| rows.get(firm));
            let plant = opening.industry.get(firm).or_else(|| self.workshops.get(firm).map(|w| &w.plant))
                .or_else(|| self.construction.plant(firm));
            if !plant.zip(batches).is_some_and(|(plant, &total)| {
                let peak = credit.sites.get(&plant.organization()).map_or(plant.daily_capacity, |site| site.peak_capacity);
                wear.valid(day.min(total), peak)
            }) {
                errors.push(enterprise_error(firm, "industry_wear", "设备磨损或维修欠账与工厂生产记录不符"));
            }
        }
        errors.extend(self.delivery_diagnostics(opening));
        if self.settled_day != day {
            errors.push(enterprise_error("enterprises", "settled_day", "企业结算日与世界时钟不一致")
                .with_expected(day.to_string()).with_actual(self.settled_day.to_string()));
        }
        for id in self.sites.keys().filter(|id| !opening.sites().any(|(_, site)| &site.id == *id)) {
            errors.push(enterprise_error(id, "sites", "存档生产地点不在开局企业登记中").with_dependency(id));
        }
        for (firm, site) in opening.sites() {
            let Some(stock) = self.sites.get(&site.id) else {
                errors.push(enterprise_error(&firm.id, "sites", "存档缺少已登记生产地点的库存").with_dependency(&site.id));
                continue;
            };
            let recipe = &site.activities[0];
            let retail = opening.retail(&firm.id, &site.id).expect("validated retail site");
            // Widen arithmetic here: a corrupt delivery or batch count must be
            // reported, rather than overflowing while other records are checked.
            let max_batches = recipe.materials.iter().filter(|(_, count)| **count > 0).map(|(good, count)| {
                let deliveries = if good == "grain" {
                    self.material_deliveries().fold(0i128, |total, (order, quantity, _)| total
                        + if order.buyer == firm.id { i128::from(quantity) } else { 0 }
                        - if order.seller == firm.id { i128::from(quantity) } else { 0 })
                } else { 0 };
                (i128::from(quantity(&site.stock, good)) + deliveries) / i128::from(*count)
            }).min().unwrap_or(0).min(i128::from(day.saturating_mul(recipe.capacity_units)));
            if !(0..=max_batches).contains(&i128::from(stock.batches)) {
                errors.push(enterprise_error(&site.id, "sites.batches", "生产批次数超过材料或日期容量")
                    .with_dependency(&firm.id).with_actual(stock.batches.to_string()));
            }
            let produced = i128::from(quantity(&site.stock, "bread"))
                + i128::from(stock.batches) * i128::from(quantity(&recipe.outputs, "bread"));
            if !(0..=produced).contains(&i128::from(stock.sold)) {
                errors.push(enterprise_error(&site.id, "sites.sold", "销售数量超过已生产库存")
                    .with_actual(stock.sold.to_string()));
            }
            if !(0..=if day == 0 { 0 } else { retail.daily_limit }).contains(&stock.retail_remaining) {
                errors.push(enterprise_error(&site.id, "sites.retail_remaining", "零售余量超过当日限额")
                    .with_actual(stock.retail_remaining.to_string()));
            }
        }
        errors
    }

    #[cfg(test)]
    pub(crate) fn validate(&self, opening: &EnterpriseOpening, day: i64,
        credit: &crate::formal_bootstrap::finance::private_credit::PrivateCredit) -> bool {
        self.diagnostics(opening, day, credit, &Default::default()).is_empty()
    }

    fn material_capacity(&self, firm: &Firm, site: &Site) -> i64 {
        site.activities[0].materials.iter().filter(|(_, per_batch)| **per_batch > 0).map(|(good, per_batch)| {
            let deliveries = if good == "grain" { self.received_grain(&firm.id) - self.shipped_grain(&firm.id) } else { 0 };
            (quantity(&site.stock, good) + deliveries) / per_batch
        }).min().unwrap_or(0)
    }

    pub(crate) fn settle(&mut self, opening: &EnterpriseOpening, wages: &WageClaims, day: i64) {
        debug_assert_eq!(self.settled_day + 1, day);
        self.settled_day = day;
        for (firm, site) in opening.sites() {
            let material_capacity = self.material_capacity(firm, site);
            let stock = self.sites.get_mut(&site.id).expect("registered site");
            let recipe = &site.activities[0];
            let retail = opening.retail(&firm.id, &site.id).expect("validated retail site");
            let hours = wages.completed_firm_work(&firm.id, day).iter().map(|work| work.hours).sum::<i64>();
            let sales_hours = if site.enabled { hours.min(retail.hours_per_day) } else { 0 };
            stock.retail_remaining = (sales_hours * retail.units_per_hour).min(retail.daily_limit);
            if !self.stopped.contains(&firm.id) && opening.production_enabled && site.enabled && site.production_enabled && recipe.enabled {
                stock.batches += ((hours - sales_hours) / recipe.hours).min(recipe.capacity_units)
                    .min((material_capacity - stock.batches).max(0));
            }
        }
    }

    pub(crate) fn bread_offer<'a>(&self, opening: &'a EnterpriseOpening, place: &str, amount: i64,
        resolve: impl Fn(&str) -> Option<MarketFirm>) -> Option<BreadOffer<'a>> {
        let mut offers = opening.sites().filter(|(_, site)| site.place_id == place).filter_map(|(firm, site)| {
            let stock = self.sites.get(&site.id)?;
            let available = (quantity(&site.stock, "bread") + stock.batches * quantity(&site.activities[0].outputs, "bread") - stock.sold)
                .min(stock.retail_remaining);
            if available < amount { return None; }
            Some(BreadOffer {
                seller: resolve(&firm.id)?,
                site: &site.id, firm: &firm.id, quantity: available, price: site.prices["bread"], rival_firms: Vec::new(),
            })
        }).collect::<Vec<_>>();
        offers.sort_unstable_by_key(|offer| (offer.price, offer.site));
        let mut contenders = offers.into_iter();
        let mut chosen = contenders.next()?;
        chosen.rival_firms = contenders.map(|offer| offer.seller).collect();
        Some(chosen)
    }

    pub(crate) fn sell_bread(
        &mut self, offer: BreadOffer<'_>, ledger: &mut Ledger, buyer: &str, requested: i64,
        record: &str, minute: i64,
    ) -> io::Result<i64> {
        if !(1..=offer.quantity).contains(&requested) { return Err(invalid("bread stock changed")); }
        let buyer = ledger.default_account(buyer).ok_or_else(|| invalid("buyer lacks a personal account"))?;
        let seller = ledger.default_account(&offer.seller.firm).filter(|a| a.account_id == offer.seller.account)
            .ok_or_else(|| invalid("firm has no settlement account"))?;
        let from = buyer.account_id.to_owned();
        let to = seller.account_id.to_owned();
        let price = offer.price * requested;
        ledger.transfer(&format!("purchase:{record}"), &from, &to, price, minute, "purchase", record)?;
        let stock = self.sites.get_mut(offer.site).expect("quoted registered site");
        stock.sold += requested;
        stock.retail_remaining -= requested;
        for rival in offer.rival_firms {
            self.contested_sales.entry(offer.seller.firm.clone()).or_default().insert(rival.firm, ContestedSale {
                buyer_account: from.clone(), record: record.into(), amount: price, minute,
            });
        }
        Ok(price)
    }

    pub(crate) fn contested_sale(&self, winner: &str, rival: &str) -> Option<&ContestedSale> {
        self.contested_sales.get(winner)?.get(rival)
    }

    pub(crate) fn contested_records(&self) -> impl Iterator<Item = &str> {
        self.contested_sales.values().flat_map(|sales| sales.values()).map(|s| s.record.as_str())
    }

    pub(crate) fn validate_sales(&self, opening: &EnterpriseOpening, ledger: &Ledger, minute: i64) -> bool {
        self.contested_sales.iter().all(|(winner, rivals)| {
            let Some(winning_site) = opening.sites().find_map(|(f,s)| (f.id == *winner).then_some(s)) else { return false };
            let Some(account) = ledger.default_account(winner) else { return false };
            !rivals.is_empty() && rivals.iter().all(|(rival, sale)| {
                rival != winner && opening.sites().any(|(f, s)| f.id == *rival && s.place_id == winning_site.place_id)
                    && (0..=minute).contains(&sale.minute) && sale.amount > 0
                    && sale.record.starts_with("personal_life:")
                    && ledger.payment_minute(&format!("purchase:{}", sale.record)) == Some(sale.minute)
                    && ledger.has_payment(&format!("purchase:{}", sale.record), &sale.buyer_account, account.account_id,
                        sale.amount, "purchase", &sale.record)
            })
        })
    }
}

fn quantity(stock: &BTreeMap<String, i64>, good: &str) -> i64 {
    stock.get(good).copied().unwrap_or_default()
}

fn enterprise_error(id: &str, field: &str, cause: &str) -> Diagnostic {
    Diagnostic::error("SAVE_ENTERPRISE_INVALID", "formal_enterprise", "save.restore.integrity",
        "企业生产、库存或供料状态无法恢复", cause).with_record(id).with_field(field)
}
