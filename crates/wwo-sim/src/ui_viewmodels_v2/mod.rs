//! Read-only player projections. Inputs are already authorized by the host; this layer
//! filters hidden technology facts before projecting and never mutates any ledger.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error { InternalText, MissingLabel, UnknownGood, InvalidSnapshot }

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ChineseText(String);

impl ChineseText {
    pub fn new(value: &str) -> Result<Self, Error> {
        let value = value.trim();
        let normalized = value.to_ascii_lowercase();
        let forbidden = [
            "historicalbasis", "source", "citation", "devnote", "auditnote", "reference",
            "仅供参考", "模型估计", "待人工复核", "史实原型", "按原始普查", "未强行细分",
            "按当年资料", "历史依据", "出处", "考据", "资料来源", "文献来源",
        ];
        let compact = normalized.replace(['_', '-', ' ', '\u{200b}', '\u{feff}'], "");
        if value.chars().any(char::is_control)
            || normalized.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .any(|part| part.trim_matches('_').contains('_'))
            || forbidden.iter().any(|word| compact.contains(word))
        { return Err(Error::InternalText); }
        if !value.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
            return Err(Error::MissingLabel);
        }
        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str { &self.0 }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Money<'a> { pub currency_label: &'a str, pub minor_units: u64 }

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct MoneyView { pub currency: ChineseText, pub minor_units: u64 }

impl TryFrom<Money<'_>> for MoneyView {
    type Error = Error;
    fn try_from(value: Money<'_>) -> Result<Self, Error> {
        Ok(Self { currency: ChineseText::new(value.currency_label)?, minor_units: value.minor_units })
    }
}

// The host supplies only canonical commodity IDs and localized labels from its catalogue.
pub const CANONICAL_GOODS: [&str; 67] = ["ammunition", "bread", "butter", "candles_matches", "cement", "cigars", "clothing", "coal", "cocoa", "coffee", "coke", "copper", "copper_ore", "cotton_cloth", "crude_petroleum", "electricity_service", "fine_clothing", "fine_wine_spirits", "fish", "flour", "freight_service", "glass", "hides", "industrial_chemicals", "iron_ore", "jewelry_watches", "jute", "kerosene", "leather_goods", "limestone", "livestock", "lumber", "machinery", "maize", "meat", "milk", "natural_rubber", "nitrates", "oilseeds", "paper", "paper_pulp", "perfume_cosmetics", "phosphate_guano", "pig_iron", "porcelain_fine_glass", "potatoes", "preserved_food", "pulses", "railway_equipment", "raw_cotton", "raw_silk", "rice", "rye", "salt", "silk_goods", "small_arms", "soap", "steel", "sugar", "sulfur", "tea", "timber", "tobacco", "vegetable_oil", "wheat", "wool", "wool_cloth"];

pub struct GoodCatalogue<'a>(&'a [(&'a str, &'a str)]);

impl<'a> GoodCatalogue<'a> {
    pub fn new(rows: &'a [(&'a str, &'a str)]) -> Result<Self, Error> {
        let ids = rows.iter().map(|(id, _)| *id).collect::<BTreeSet<_>>();
        if ids.len() != 67 || rows.len() != 67 || ids != CANONICAL_GOODS.into_iter().collect() {
            return Err(Error::UnknownGood);
        }
        for (_, label) in rows { ChineseText::new(label)?; }
        Ok(Self(rows))
    }
    fn label(&self, id: &str) -> Result<ChineseText, Error> {
        self.0.iter().find(|row| row.0 == id).ok_or(Error::UnknownGood)
            .and_then(|row| ChineseText::new(row.1))
    }
}

#[derive(Clone, Copy)]
pub struct MarketRow<'a> {
    pub good: &'a str, pub unit_price: Option<Money<'a>>, pub demand: u64, pub available: u64,
    pub oldest_lot_days: Option<u32>,
}
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MarketView {
    pub good: ChineseText, pub unit_price: Option<MoneyView>, pub available: u64,
    pub unmet: u64, pub oldest_lot_days: Option<u32>,
}

pub fn market(rows: &[MarketRow<'_>], goods: &GoodCatalogue<'_>, shortages_only: bool) -> Result<Vec<MarketView>, Error> {
    let mut out = rows.iter().map(|v| Ok(MarketView {
        good: goods.label(v.good)?, unit_price: v.unit_price.map(MoneyView::try_from).transpose()?,
        available: v.available, unmet: v.demand.saturating_sub(v.available), oldest_lot_days: v.oldest_lot_days,
    })).collect::<Result<Vec<_>, Error>>()?;
    if shortages_only { out.retain(|r| r.unmet > 0); }
    out.sort_by(|a,b| b.unmet.cmp(&a.unmet).then(a.cmp(b)));
    Ok(out)
}

#[derive(Clone, Copy)]
pub struct PopulationRow<'a> { pub region: &'a str, pub livelihood: &'a str, pub people: u64, pub needs_unmet: u64 }
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PopulationView { pub region: ChineseText, pub livelihood: ChineseText, pub people: u64, pub needs_unmet: u64 }
pub fn population(rows: &[PopulationRow<'_>], region: Option<&str>) -> Result<Vec<PopulationView>, Error> {
    let filter = region.map(ChineseText::new).transpose()?;
    let mut out = Vec::new();
    for r in rows {
        if r.needs_unmet > r.people { return Err(Error::InvalidSnapshot); }
        let v = PopulationView { region: ChineseText::new(r.region)?, livelihood: ChineseText::new(r.livelihood)?, people: r.people, needs_unmet: r.needs_unmet };
        if filter.as_ref().is_none_or(|f| f == &v.region) { out.push(v); }
    }
    out.sort_by(|a,b| b.people.cmp(&a.people).then(a.cmp(b)));
    Ok(out)
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BankView {
    pub issuer: ChineseText, pub currency: ChineseText, pub reserve_minor: u64, pub outstanding_minor: u64,
    /// Gold-only coverage in basis points; none when no notes are outstanding.
    pub gold_coverage_bp: Option<u128>,
}
pub fn bank(issuer: &str, currency: &str, reserve_minor: u64, outstanding_minor: u64) -> Result<BankView, Error> {
    Ok(BankView { issuer: ChineseText::new(issuer)?, currency: ChineseText::new(currency)?,
        reserve_minor, outstanding_minor,
        gold_coverage_bp: (u128::from(reserve_minor) * 10_000).checked_div(u128::from(outstanding_minor)),
    })
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FlowView { pub firm: ChineseText, pub from: ChineseText, pub to: ChineseText, pub good: ChineseText, pub units: u64 }
pub fn flow(firm: &str, from: &str, to: &str, good: &str, units: u64, goods: &GoodCatalogue<'_>) -> Result<FlowView, Error> {
    Ok(FlowView { firm: ChineseText::new(firm)?, from: ChineseText::new(from)?, to: ChineseText::new(to)?,
        good: goods.label(good)?, units })
}
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ContractView {
    pub supplier: ChineseText, pub buyer: ChineseText, pub good: ChineseText, pub units: u64,
    pub unit_price: MoneyView, pub due_day: u32,
}
pub fn contract(supplier: &str, buyer: &str, good: &str, units: u64, price: Money<'_>, due_day: u32, goods: &GoodCatalogue<'_>) -> Result<ContractView, Error> {
    Ok(ContractView { supplier: ChineseText::new(supplier)?, buyer: ChineseText::new(buyer)?,
        good: goods.label(good)?, units, unit_price: price.try_into()?, due_day })
}
#[derive(Debug, PartialEq, Eq)]
pub struct OrganizationView { pub name: ChineseText, pub assets: Vec<MoneyView>, pub contracts: Vec<ContractView> }
pub fn organization(name: &str, assets: &[Money<'_>], mut contracts: Vec<ContractView>) -> Result<OrganizationView, Error> {
    let mut assets = assets.iter().copied().map(MoneyView::try_from).collect::<Result<Vec<_>,_>>()?;
    assets.sort();
    contracts.sort_by(|a,b| a.due_day.cmp(&b.due_day).then(a.cmp(b)));
    Ok(OrganizationView { name: ChineseText::new(name)?, assets, contracts })
}

#[derive(Clone, Copy)]
pub enum TechFact<'a> {
    Private, Observed { label: &'a str },
    Blueprint { label: &'a str, holder: &'a str },
    Trial { label: &'a str, workshop: &'a str, complete_units: u64, required_units: u64 },
}
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TechView {
    Observed(ChineseText), Blueprint { title: ChineseText, holder: ChineseText },
    Trial { title: ChineseText, workshop: ChineseText, complete_units: u64, required_units: u64 },
}
pub fn technology(rows: &[TechFact<'_>]) -> Result<Vec<TechView>, Error> {
    let mut out = Vec::new();
    for row in rows {
        out.push(match *row {
            TechFact::Private => continue,
            TechFact::Observed { label } => TechView::Observed(ChineseText::new(label)?),
            TechFact::Blueprint { label, holder } => TechView::Blueprint { title: ChineseText::new(label)?, holder: ChineseText::new(holder)? },
            TechFact::Trial { label, workshop, complete_units, required_units } => {
                if required_units == 0 || complete_units > required_units { return Err(Error::InvalidSnapshot); }
                TechView::Trial { title: ChineseText::new(label)?, workshop: ChineseText::new(workshop)?, complete_units, required_units }
            }
        });
    }
    out.sort();
    Ok(out)
}

#[derive(Clone, Copy)]
pub struct ChronicleRow<'a> { pub day: u32, pub category: &'a str, pub place: &'a str, pub title: &'a str, pub account: &'a str }
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ChronicleView { pub day: u32, pub category: ChineseText, pub place: ChineseText, pub title: ChineseText, pub account: ChineseText }
pub fn chronicle(rows: &[ChronicleRow<'_>], category: Option<&str>) -> Result<Vec<ChronicleView>, Error> {
    let filter = category.map(ChineseText::new).transpose()?;
    let mut out = Vec::new();
    for r in rows {
        let v = ChronicleView { day: r.day, category: ChineseText::new(r.category)?, place: ChineseText::new(r.place)?,
            title: ChineseText::new(r.title)?, account: ChineseText::new(r.account)? };
        if filter.as_ref().is_none_or(|f| f == &v.category) { out.push(v); }
    }
    out.sort_by(|a,b| b.day.cmp(&a.day).then(a.cmp(b)));
    Ok(out)
}

#[cfg(test)]
mod tests;
