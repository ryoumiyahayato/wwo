//! Rate changes belong to a single revenue source. A hearing can influence
//! the legislative reading, but cannot change an assessment or a duty itself.
use super::*;
use super::super::{finance::TaxRates, regime::LocalGovernance};
use crate::org_core::parliament::{is_veto, uses_assembly, Bill};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Levy { Domestic, Imports }

impl Levy {
    pub const ALL: [Self; 2] = [Self::Domestic, Self::Imports];

    pub fn label(self) -> &'static str {
        match self { Self::Domestic => "国内税", Self::Imports => "进口关税" }
    }

    fn increment(self) -> u16 {
        match self { Self::Domestic => 10, Self::Imports => 100 }
    }

    pub fn rate(self, rates: TaxRates) -> u16 {
        match self { Self::Domestic => rates.domestic_bp, Self::Imports => rates.import_bp }
    }

    pub(in crate::formal_bootstrap) fn write(self, rates: &mut TaxRates, value: u16) {
        match self { Self::Domestic => rates.domestic_bp = value, Self::Imports => rates.import_bp = value }
    }

    fn bill(self, before: u16, after: u16) -> Bill {
        let delta = i32::from(after) - i32::from(before);
        match self {
            Self::Domestic => Bill::Rates { domestic_delta: delta, customs_delta: 0 },
            Self::Imports => Bill::Rates { domestic_delta: 0, customs_delta: delta },
        }
    }
}

impl InitialWorld {
    pub fn elected_revenue(&self, id: &OrgId) -> Option<bool> {
        let row = self.meeting_body(id).ok()?;
        let government = id.as_str();
        if !row.kind().is_government() || !self.diplomatic_actor(government) { return None; }
        let elected = self.regime_government(government)
            .is_some_and(|g| g.clauses().local == LocalGovernance::ElectedCouncils);
        Some(uses_assembly(row.charter(), elected))
    }

    pub(super) fn levy_agenda(&self, id: &OrgId) -> Vec<Measure> {
        if self.elected_revenue(id).is_none() { return vec![]; }
        let Some(rates) = self.statutory_rates(id.as_str()) else { return vec![] };
        let mut result = Vec::new();
        for axis in Levy::ALL {
            let before = axis.rate(rates);
            for after in [before.saturating_sub(axis.increment()), before.saturating_add(axis.increment()).min(10_000)] {
                if after != before { result.push(Measure::Levy { axis, before, after }); }
            }
        }
        result
    }

    pub(super) fn verify_levy(&self, id: &OrgId, axis: Levy, before: u16, after: u16) -> io::Result<()> {
        if before == after || after > 10_000 || !self.diplomatic_actor(id.as_str())
            || self.statutory_rates(id.as_str()).is_none_or(|r| axis.rate(r) != before) {
            return Err(invalid("税权、原税率或拟议新税率有误"));
        }
        Ok(())
    }

    pub(super) fn levy_preference(&self, id: &OrgId, axis: Levy, before: u16, after: u16, public: bool) -> i32 {
        let under_pressure = self.fiscal_standing(id.as_str()).is_some_and(|r| r.under_pressure);
        let war = self.active_opponent(id.as_str()).is_some();
        let large = before.abs_diff(after) > axis.increment();
        let raising = after > before;
        if public && raising { return if large { -42 } else if under_pressure || war { 6 } else { -12 }; }
        if public { return 42; }
        if raising { return if under_pressure || war { 38 } else if large { -22 } else { 6 }; }
        if under_pressure || war { -32 } else if large { -12 } else { 18 }
    }

    pub(super) fn competing_levy(&self, row: &Org, slot: usize, axis: Levy, before: u16, after: u16) -> Option<Measure> {
        if before.abs_diff(after) < 2 || (slot == 0) != (after > before) { return None; }
        let other = ((u32::from(before) + u32::from(after)) / 2) as u16;
        let preference = |n| self.levy_preference(row.id(), axis, before, n, slot == 0);
        (preference(other) > preference(after)).then_some(Measure::Levy { axis, before, after: other })
    }

    // The statutory reading is part of the decision, taken once for the
    // unique prevailing proposal. Execution does not repeat either vote.
    pub(super) fn hear_levy(&mut self, id: &OrgId, axis: Levy, before: u16, after: u16) -> io::Result<bool> {
        self.verify_levy(id, axis, before, after)?;
        match self.review_budget_bill(id.as_str(), axis.bill(before, after)) {
            Ok(()) => Ok(true),
            Err(e) if is_veto(&e) => Ok(false),
            Err(e) => Err(e),
        }
    }

    pub(super) fn order_levy(&mut self, id: &OrgId, axis: Levy, before: u16, after: u16) -> io::Result<()> {
        if self.elected_revenue(id) != Some(false) || self.org_registry.office_control(id) == 0
            || self.organization_motions(id).iter().any(|m| m.stage.binding() && m.measure.subject() == Subject::Levy(axis)) {
            return Err(invalid("没有现行税令签署权或同一税种已有待履行决定"));
        }
        self.verify_levy(id, axis, before, after)?;
        self.review_budget_bill(id.as_str(), axis.bill(before, after))?;
        self.enact_rate(id.as_str(), axis, before, after)
    }

    pub(in crate::formal_bootstrap) fn refer_budget_rates(&mut self, government: &str, next: TaxRates) -> io::Result<()> {
        let id = OrgId::new(government)?;
        let Some(assembly) = self.elected_revenue(&id) else { return Ok(()) };
        let sponsor = self.meeting_body(&id)?.ruling_faction();
        if !assembly && self.org_registry.office_control(&id) == 0 { return Ok(()); }
        let Some(prior) = self.statutory_rates(government) else { return Ok(()) };
        for axis in Levy::ALL {
            let (before, after) = (axis.rate(prior), axis.rate(next));
            if before == after || self.organization_motions(&id).iter()
                .any(|m| !m.stage.finished() && m.measure.subject() == Subject::Levy(axis)) { continue; }
            if assembly {
                let proposal = Measure::Levy { axis, before, after };
                if let Ok(date) = self.draft_date(&id, sponsor, &proposal) {
                    self.commit_motion(&id, sponsor, proposal, date);
                }
            } else if let Err(error) = self.order_levy(&id, axis, before, after) {
                if !is_veto(&error) { return Err(error); }
            }
        }
        Ok(())
    }
}
