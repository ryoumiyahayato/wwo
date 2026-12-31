//! Dedicated industrial connections. A catchment identifies a market, never
//! the right to draw power. Quantities below are integer kWh (milli-MWh).
use super::{MacroEconomy, market_production::ShiftGrant};
use crate::formal_enterprise::IndustrialPlant;
use crate::formal_ledger::Ledger;
use serde::Serialize;
use std::collections::BTreeMap;

const POWER: &str = "electricity_service";

struct Feeder {
    center: &'static str,
    station: &'static str,
    buyer: &'static str,
    shift_limit_kwh: i64,
}

// No independently documented station / industrial customer pair in the
// opening catalogue. Clichy is residential. Krupp's internal lighting plant
// establishes neither a rolling-mill connection nor a saleable output.
const CONNECTIONS: &[Feeder] = &[];

fn links(center: &str) -> impl Iterator<Item = &'static Feeder> + '_ {
    CONNECTIONS.iter().filter(move |f| f.center == center && f.shift_limit_kwh > 0
        && f.station != "firm:paris_clichy_1890" && f.station != f.buyer)
}

#[derive(Clone, Default, Serialize)]
pub struct FeederReadings {
    pub unconnected_inquiry_kwh: BTreeMap<String, i64>,
    pub source_by_buyer: BTreeMap<String, String>,
    pub retrofit_offer_kwh: BTreeMap<String, i64>,
    pub conditional_bid_kwh: BTreeMap<String, i64>,
    pub scheduled_kwh: BTreeMap<String, i64>,
    #[serde(skip)]
    pub(super) allocated: bool,
}

#[derive(Default)]
pub(crate) struct FeederPlan {
    // Only staffed, material-backed bids. The funding round still has to
    // award the station's batch before any downstream draw can qualify.
    stations: BTreeMap<String, (i64, i64)>,
    buyers: BTreeMap<String, (&'static Feeder, i64)>,
    assigned: BTreeMap<String, i64>,
}

impl FeederPlan {
    pub(crate) fn quote(&self, economy: &mut MacroEconomy, buyer: &str, costs: &[i64]) {
        let Some(&(line, unit)) = self.buyers.get(buyer) else { return };
        let n = costs.iter().rposition(|&cost| cost >= 0).map_or(0, |i| i as i64 + 1);
        if let Some(book) = economy.feeder_book(line.center) {
            book.conditional_bid_kwh.insert(buyer.into(), n.saturating_mul(unit).min(line.shift_limit_kwh));
        }
    }

    pub(super) fn permits(&self, buyer: &str, extra: i64, grants: &BTreeMap<String, ShiftGrant>) -> bool {
        let Some(&(line, unit)) = self.buyers.get(buyer) else { return true };
        let Some(&(batch, ready)) = self.stations.get(line.station) else { return false };
        let funded = grants.get(line.station).map_or(0, |g| g.batches).min(ready);
        let assigned = self.assigned.get(line.station).copied().unwrap_or_default();
        let old = grants.get(buyer).map_or(0, |g| g.batches);
        old.saturating_add(extra).saturating_mul(unit) <= line.shift_limit_kwh
            && extra.saturating_mul(unit) <= funded.saturating_mul(batch).saturating_sub(assigned)
    }

    pub(super) fn assign(&mut self, buyer: &str, extra: i64) {
        if let Some(&(line, unit)) = self.buyers.get(buyer) {
            *self.assigned.entry(line.station.into()).or_default() += extra * unit;
        }
    }

    pub(crate) fn publish(&self, economy: &mut MacroEconomy, grants: &BTreeMap<String, ShiftGrant>) {
        for (buyer, &(line, unit)) in &self.buyers {
            if let Some(book) = economy.feeder_book(line.center) {
                let scheduled = grants.get(buyer).map_or(0, |g| g.batches * unit);
                book.allocated = true;
                book.scheduled_kwh.insert(buyer.clone(), scheduled);
            }
        }
    }
}

impl MacroEconomy {
    fn feeder_book(&mut self, center: &str) -> Option<&mut FeederReadings> {
        let meter = self.local.get_mut(center)?.power.as_mut()?;
        Some(meter.circuits.as_mut()?.feeders.get_or_insert_with(Default::default).as_mut())
    }

    pub(crate) fn industrial_supply_kwh(&self, center: &str, buyer: &str) -> u64 {
        let Some(line) = links(center).find(|f| f.buyer == buyer) else { return 0 };
        let Some(meter) = self.local.get(center).and_then(|n| n.power.as_ref()) else { return 0 };
        let Some(circuits) = &meter.circuits else { return 0 };
        let served = circuits.factory_use_milli_mwh.get(buyer).copied().unwrap_or_default();
        let offer = circuits.feeders.as_ref().and_then(|f| f.retrofit_offer_kwh.get(buyer))
            .copied().unwrap_or_default();
        served.saturating_add(offer).clamp(0, line.shift_limit_kwh) as u64
    }

    pub(super) fn station_connected(&self, center: &str, station: &str) -> bool {
        links(center).any(|line| line.station == station)
    }

    pub(super) fn station_orders(&self, center: &str, station: &str) -> (f64, f64) {
        let Some(meter) = self.local.get(center).and_then(|node| node.power.as_ref()).filter(|p| !p.released)
            else { return (0., 0.) };
        let Some(book) = meter.circuits.as_ref().and_then(|c| c.feeders.as_ref())
            else { return (0., 0.) };
        let requests = if book.allocated { &book.scheduled_kwh } else { &book.conditional_bid_kwh };
        let orders = links(center).filter(|line| line.station == station)
            .filter_map(|line| requests.get(line.buyer)).sum::<i64>();
        let generated = meter.generation_milli_mwh.get(station).copied().unwrap_or_default();
        (orders as f64 / 1000., (orders - generated).max(0) as f64 / 1000.)
    }

    /// None selects legacy inventory. During measurement the cable rating
    /// only bounds a conditional bid. Dispatch needs both a funded allocation
    /// and real undrawn generation by the correct station.
    pub(super) fn feeder_limit(&self, center: &str, buyer: &str, measuring: bool) -> Option<i64> {
        if !self.inputs.industrial_feeders { return None; }
        let Some(line) = links(center).find(|f| f.buyer == buyer) else { return Some(0) };
        if measuring { return Some(line.shift_limit_kwh); }
        let Some(meter) = self.local.get(center).and_then(|n| n.power.as_ref()).filter(|p| !p.released)
            else { return Some(0) };
        let Some(circuits) = &meter.circuits else { return Some(0) };
        let scheduled = circuits.feeders.as_ref().and_then(|f| f.scheduled_kwh.get(buyer))
            .copied().unwrap_or_default();
        let used: i64 = links(center).filter(|f| f.station == line.station)
            .filter_map(|f| circuits.factory_use_milli_mwh.get(f.buyer)).sum();
        let generated = meter.generation_milli_mwh.get(line.station).copied().unwrap_or_default();
        Some(scheduled.min((generated - used).max(0)))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_feeder(&mut self, plan: &mut FeederPlan, plant: &IndustrialPlant,
        center: &str, capacity: i64, crew: i64, wage_bp: u16, ledger: &Ledger, measuring: bool,
    ) {
        if !self.inputs.industrial_feeders || capacity <= 0 { return; }
        if !plant.inputs.contains_key(POWER) && !plant.outputs.contains_key(POWER) { return; }
        let firm = plant.firm();
        if let Some(&unit) = plant.inputs.get(POWER) {
            let wire = links(center).find(|f| f.buyer == firm);
            if measuring {
                if let Some(line) = wire { plan.buyers.insert(firm, (line, unit)); }
            } else if let Some(book) = self.feeder_book(center) {
                if let Some(line) = wire {
                    book.source_by_buyer.insert(firm, line.station.into());
                } else {
                    book.unconnected_inquiry_kwh.insert(firm, capacity.saturating_mul(unit));
                }
            }
            return;
        }
        if !self.station_connected(center, &firm) { return; }
        let unit = plant.outputs[POWER];
        let node = &self.local[center];
        let ready = plant.inputs.iter().fold(capacity, |limit, (id, qty)| {
            let shelf = (node.goods[id].inventory.max(0.) * 1000.).floor() as i64;
            limit.min(plant.remaining_material_milli(id).saturating_add(shelf) / qty)
        });
        if measuring {
            plan.stations.insert(firm, (unit, ready));
            return;
        }
        // A nonbinding conversion quote does not issue a grant or consume
        // material. Only the station's own liquid balance can back idle lots.
        let cash = ledger.operating_cash(&plant.account(), &firm);
        let pay = self.shift_pay(plant, center, crew, wage_bp);
        let replacement = plant.inputs.iter().map(|(id, q)|
            *q as f64 * node.goods[id].input_price() / 1000.).sum::<f64>();
        let sale = node.goods[POWER].unit_price() * unit as f64 / 1000.;
        let ready = (1..=ready).rev().find(|&n| {
            let wages = pay.total(n);
            let cost = n as f64 * replacement;
            wages > 0. && sale * n as f64 > cost + wages
                && cost.ceil() + wages.ceil() <= cash as f64
        }).unwrap_or(0);
        let mut offered = ready.saturating_mul(unit);
        if let Some(book) = self.feeder_book(center) {
            for line in links(center).filter(|f| f.station == firm) {
                let committed = book.scheduled_kwh.get(line.buyer).copied().unwrap_or_default();
                offered = offered.saturating_sub(committed).max(0);
            }
            for line in links(center).filter(|f| f.station == firm) {
                let committed = book.scheduled_kwh.get(line.buyer).copied().unwrap_or_default();
                let extra = offered.min((line.shift_limit_kwh - committed).max(0));
                book.retrofit_offer_kwh.insert(line.buyer.into(), extra);
                offered -= extra;
            }
        }
    }
}
