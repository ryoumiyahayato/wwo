#![forbid(unsafe_code)]
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const DATA: &str = include_str!("../../../../data/events_v2_wave2/chains_1900_1915.json");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error { Catalog, NotAvailable, Unfunded, OutOfStock, Overflow, InvalidBooks, Replay }

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Copy, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric { ReserveBp, WithdrawalPressureBp, UnpaidBillsBp, StrikePressureBp, OutputLossBp, PortDelayDays, WarehouseFillBp, FreightPriceIndexBp, CommodityPriceIndexBp, StockCoverDays, VisitorOrders, MachineEnquiries }

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Compare { AtMost, AtLeast }

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Gate { metric: Metric, compare: Compare, threshold: u32 }

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog { version: u16, chains: Vec<Chain> }
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Chain { id: String, first_year: u16, last_year: u16, nodes: Vec<Node> }
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Node { title: String, gate: Gate, options: Vec<Choice> }
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice { label: String, payment: Option<Payment>, goods: Option<Goods> }
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Payment { currency: String, units: u64 }
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Goods { id: String, units: u64 }

// Narrow allowlist of game goods used by this catalog. Its membership is tested
// against the complete formal 67-good catalog, which is not embedded at runtime.
const GOODS: &[&str] = &["coal", "lumber", "machinery", "natural_rubber", "nitrates", "rice", "wheat"];
const CURRENCIES: &[&str] = &["gold", "silver"];

fn clean_copy(s: &str) -> bool {
    let compact = s.to_ascii_lowercase().replace(['_', '-', ' ', '\u{200b}', '\u{feff}'], "");
    !compact.is_empty() && !s.chars().any(char::is_control) && ![
        "historicalbasis", "source", "citation", "devnote", "auditnote", "reference",
        "仅供参考", "模型估计", "待人工复核", "史实原型", "按原始普查", "未强行细分",
        "按当年资料", "历史依据", "出处", "考据", "资料来源", "文献来源",
    ].iter().any(|word| compact.contains(word))
}

impl Catalog {
    pub fn opening() -> Result<Self, Error> { Self::load(DATA) }
    pub fn load(data: &str) -> Result<Self, Error> {
        let catalog: Self = serde_json::from_str(data).map_err(|_| Error::Catalog)?;
        if catalog.version != 1 || catalog.chains.len() != 12 { return Err(Error::Catalog); }
        let mut ids = BTreeSet::new();
        for c in &catalog.chains {
            if c.id.is_empty() || !c.id.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') ||
                !ids.insert(c.id.as_str()) || !(1900..=1915).contains(&c.first_year) ||
                c.last_year > 1915 || c.first_year > c.last_year || c.nodes.len() != 3
            { return Err(Error::Catalog); }
            for n in &c.nodes {
                if !clean_copy(&n.title) || n.gate.threshold == 0 || n.options.len() != 2 ||
                    n.options[0].label == n.options[1].label { return Err(Error::Catalog); }
                for o in &n.options {
                    if !clean_copy(&o.label) || o.payment.as_ref().is_some_and(|p|
                        p.units == 0 || !CURRENCIES.contains(&p.currency.as_str())) ||
                        o.goods.as_ref().is_some_and(|g| g.units == 0 ||
                        !GOODS.contains(&g.id.as_str()) || o.payment.is_none())
                    { return Err(Error::Catalog); }
                }
            }
        }
        Ok(catalog)
    }

    fn node<'a>(&'a self, state: &State, snapshot: &Snapshot, id: &str) -> Result<(u8, &'a Node), Error> {
        let c = self.chains.iter().find(|c| c.id == id).ok_or(Error::NotAvailable)?;
        // The host supplies its simulation tick and the year belonging to that tick.
        // Neither a matching year nor a missing/zero measurement can open an event on its own.
        if !(c.first_year..=c.last_year).contains(&snapshot.year) { return Err(Error::NotAvailable); }
        let p = state.progress.get(id).copied().unwrap_or_default();
        if p.next > 0 && snapshot.tick <= p.last_tick { return Err(Error::Replay); }
        let node = c.nodes.get(usize::from(p.next)).ok_or(Error::NotAvailable)?;
        let value = snapshot.regions.get(id).and_then(|r| r.get(&node.gate.metric)).ok_or(Error::NotAvailable)?;
        if !match node.gate.compare { Compare::AtMost => *value <= node.gate.threshold,
            Compare::AtLeast => *value >= node.gate.threshold } { return Err(Error::NotAvailable); }
        Ok((p.next, node))
    }

    pub fn offer<'a>(&'a self, state: &State, snapshot: &Snapshot, id: &str) -> Result<Offer<'a>, Error> {
        let (stage, n) = self.node(state, snapshot, id)?;
        Ok(Offer { stage, title: &n.title, labels: [&n.options[0].label, &n.options[1].label] })
    }

    // The caller supplies the actual local books for the consenting buyer and counterparty.
    // Stage is the token previously shown to the player; retrying an old choice cannot spend again.
    pub fn settle(&self, state: &mut State, snapshot: &Snapshot, id: &str, expected_stage: u8,
        choice: usize, books: &mut Books) -> Result<(), Error> {
        let (stage, n) = self.node(state, snapshot, id)?;
        if stage != expected_stage { return Err(Error::Replay); }
        let o = n.options.get(choice).ok_or(Error::NotAvailable)?;
        if books.buyer == books.seller || books.buyer.trim().is_empty() || books.seller.trim().is_empty() {
            return Err(Error::InvalidBooks);
        }
        let mut next = books.clone();
        if let Some(p) = &o.payment {
            transfer(&mut next.buyer_cash, &mut next.seller_cash, &p.currency, p.units, Error::Unfunded)?;
        }
        if let Some(g) = &o.goods {
            transfer(&mut next.seller_stock, &mut next.buyer_stock, &g.id, g.units, Error::OutOfStock)?;
        }
        *books = next;
        state.progress.insert(id.to_owned(), Progress { next: stage + 1, last_tick: snapshot.tick });
        Ok(())
    }
}

pub struct Offer<'a> { pub stage: u8, pub title: &'a str, pub labels: [&'a str; 2] }
pub struct Snapshot { pub year: u16, pub tick: u64, pub regions: BTreeMap<String, BTreeMap<Metric, u32>> }

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Books {
    pub buyer: String, pub seller: String,
    pub buyer_cash: BTreeMap<String, u64>, pub seller_cash: BTreeMap<String, u64>,
    pub buyer_stock: BTreeMap<String, u64>, pub seller_stock: BTreeMap<String, u64>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State { progress: BTreeMap<String, Progress> }
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Progress { next: u8, last_tick: u64 }

fn transfer(a: &mut BTreeMap<String, u64>, b: &mut BTreeMap<String, u64>, key: &str, units: u64,
    shortfall: Error) -> Result<(), Error> {
    let debit = a.get(key).copied().unwrap_or(0).checked_sub(units).ok_or(shortfall)?;
    let credit = b.get(key).copied().unwrap_or(0).checked_add(units).ok_or(Error::Overflow)?;
    a.insert(key.to_owned(), debit);
    b.insert(key.to_owned(), credit);
    Ok(())
}

#[cfg(test)]
mod tests;
