//! One market's live daily kerosene postings. No saved balances, prices,
//! mandates or claims on cargo. An interrupted checkout publishes no receipt.
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Default, Serialize)]
pub(crate) struct RefineryOutput {
    pub(crate) day: i64,
    pub(crate) arrivals_through_boundary_tonnes: f64,
    /// Part of retail checkout, never an additional purchase or a new output.
    pub(crate) shanghai_counter_kg: u64,
    pub(crate) produced_tonnes: f64,
    pub(crate) registered_kg: i64,
    pub(crate) registered_by_firm: BTreeMap<String, StillRun>,
    pub(crate) anonymous_tonnes: f64,
    /// Signed remainder. A duplicated posting must remain visible.
    pub(crate) unclassified_tonnes: f64,
    #[serde(skip)]
    pub(crate) settled: bool,
}

#[derive(Clone, Serialize)]
pub(crate) struct StillRun {
    site: String,
    method: Option<String>,
    batches: i64,
    kerosene_kg: i64,
}

impl super::LocalMarket {
    pub(crate) fn open_refinery_output(&mut self, day: i64) {
        self.refinery_output = Some(Box::new(RefineryOutput {
            day,
            arrivals_through_boundary_tonnes: self.goods["kerosene"].imports,
            ..Default::default()
        }));
    }
}

impl crate::formal_bootstrap::InitialWorld {
    /// Internal production reconciliation only. Markets are the origin of
    /// the lots. Arrivals include domestic transfers and are not imports net
    /// of intra-country trade. A missing receipt must not look like zero work.
    pub(crate) fn refinery_output_in(&self, unit: Option<&str>) -> Option<RefineryOutput> {
        self.ensure_no_incomplete_day().ok()?;
        let day = self.clock().current_day();
        let mut total = RefineryOutput { day, ..Default::default() };
        for node in self.macro_economy().local.values().filter(|n| unit.is_none_or(|u| n.unit == u)) {
            let output = node.refinery_output.as_deref().filter(|r| r.settled && r.day == day)?;
            total.arrivals_through_boundary_tonnes += output.arrivals_through_boundary_tonnes;
            total.shanghai_counter_kg += output.shanghai_counter_kg;
            total.produced_tonnes += output.produced_tonnes;
            total.registered_kg += output.registered_kg;
            total.anonymous_tonnes += output.anonymous_tonnes;
            total.unclassified_tonnes += output.unclassified_tonnes;
            for (firm, run) in &output.registered_by_firm {
                if total.registered_by_firm.insert(firm.clone(), run.clone()).is_some() {
                    return None;
                }
            }
            total.settled = true;
        }
        total.settled.then_some(total)
    }
}

impl RefineryOutput {
    /// Called only at the registered line's physical output posting.
    pub(crate) fn post(&mut self, firm: String, site: String, method: Option<&str>,
        batches: i64, kerosene_kg: i64) {
        if batches <= 0 || kerosene_kg <= 0 { return; }
        let run = self.registered_by_firm.entry(firm).or_insert_with(|| StillRun {
            site: site.clone(), method: method.map(str::to_owned), batches: 0, kerosene_kg: 0,
        });
        // A firm has one line per day. Leave inconsistent receipts unclassified.
        if run.site != site || run.method.as_deref() != method { return; }
        run.batches += batches;
        run.kerosene_kg += kerosene_kg;
        self.registered_kg += kerosene_kg;
    }

    pub(super) fn close(&mut self, produced_tonnes: f64) {
        self.produced_tonnes = produced_tonnes;
        self.unclassified_tonnes = produced_tonnes - self.registered_kg as f64 / 1000.
            - self.anonymous_tonnes;
    }
}
