//! Bounded faction motions and dated amendments for the authoritative charter.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ReformGoal {
    ConstitutionalGovernment,
    ExecutiveConcentration,
    ShareholderGovernance,
    PublicBudget,
    PrivateCapital,
}

impl ReformGoal {
    fn target(self, org: &Org) -> io::Result<Charter> {
        let mut next = org.charter;
        match self {
            Self::ConstitutionalGovernment if org.kind.is_government() => {
                next.power = Power::Members;
                if next.succession == Succession::Appointment { next.succession = Succession::Election; }
            }
            Self::ExecutiveConcentration if org.kind.is_government() => {
                next.power = Power::Command;
                if next.succession == Succession::Election { next.succession = Succession::Appointment; }
            }
            Self::ShareholderGovernance if matches!(org.kind, Kind::Enterprise | Kind::Bank)
                    && org.treasury.is_none() && org.charter.distribution == Distribution::Dividends => {
                next.power = Power::Capital;
                next.succession = Succession::Election;
            }
            Self::PublicBudget if matches!(org.kind, Kind::Enterprise | Kind::Bank)
                    && org.treasury.is_some() => {
                next.power = Power::Command;
                next.distribution = Distribution::Budget { law: None };
            }
            Self::PrivateCapital if matches!(org.kind, Kind::Enterprise | Kind::Bank)
                    && org.treasury.is_none() => {
                next.power = Power::Capital;
                next.distribution = Distribution::Dividends;
            }
            _ => return Err(invalid("reform conflicts with the registered organization or ownership")),
        }
        next.validate(org.kind)?;
        if next == org.charter { return Err(invalid("charter already has the proposed form")); }
        Ok(next)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharterMovement {
    pub slot: u8,
    pub goal: ReformGoal,
    pub opened_day: i64,
    endorsements: u8,
    #[serde(default, skip_serializing_if = "is_false")]
    won: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharterReformReceipt {
    pub org: OrgId,
    pub day: i64,
    pub before: Charter,
    pub after: Charter,
}

impl Org {
    pub fn latest_charter_reform(&self) -> Option<&CharterReformReceipt> {
        self.last_charter_reform.as_ref()
    }
}

fn is_false(value: &bool) -> bool { !*value }

impl Organizations {
    pub(crate) fn enact_article(&mut self, id: &OrgId, change: Amendment, day: i64) -> io::Result<bool> {
        let org = self.live(id)?;
        let next = org.charter.amended(org.kind, change)?;
        Ok(self.record_charter_change(id, next, day).is_some())
    }

    pub(crate) fn load_faction_traits(&mut self, id: &OrgId, input: EthosBridgeInput) -> io::Result<()> {
        self.live(id)?;
        let org = self.row(id);
        let management = if org.kind.is_government() { 1 } else { org.ruling };
        for (i, f) in org.factions.iter_mut().enumerate() {
            if f.traits == Traits::default() {
                let role = if i == management { FactionRole::Management } else { FactionRole::Grassroots };
                f.traits = derive_faction_base_traits(role, input);
            }
        }
        Ok(())
    }

    pub(crate) fn record_faction_result(&mut self, id: &OrgId, slot: usize, success: bool) {
        let Some(row) = self.rows.get_mut(id.as_str()) else { return };
        if row.status == Status::Closed || slot >= row.factions.len() { return; }
        let Some(other) = row.factions.iter().enumerate().filter(|(i, _)| *i != slot)
            .max_by_key(|(_, f)| f.control.get()).map(|(i, _)| i) else { return };
        let (loser, winner) = if success { (other, slot) } else { (slot, other) };
        if row.factions[loser].control.0 > 1 {
            row.factions[loser].control.0 -= 1;
            row.factions[winner].control.0 += 1;
        }
        let f = &mut row.factions[slot];
        if success {
            f.discontent.0 = f.discontent.0.saturating_sub(3);
            f.traits.gratitude.0 = f.traits.gratitude.0.saturating_add(1).min(100);
            // Delivering a transparent budget can erode entrenched self-dealing.
            if row.charter.openness.0 >= 75 { f.traits.greed.0 = f.traits.greed.0.saturating_sub(1); }
        } else {
            f.discontent.0 = f.discontent.0.saturating_add(4).min(100);
            f.traits.gratitude.0 = f.traits.gratitude.0.saturating_sub(2);
        }
    }

    pub fn reform_movement(&self, id: &OrgId) -> Option<CharterMovement> {
        self.charter_movements.get(id.as_str()).copied()
    }

    pub(crate) fn check_reform_pledge(&self, id: &OrgId, slot: usize, supports: bool) -> io::Result<()> {
        let org = self.live(id)?;
        if org.status != Status::Active || slot >= org.factions.len() {
            return Err(invalid("no active faction seat"));
        }
        self.reform_movement(id)
            .filter(|motion| !motion.won && (supports || usize::from(motion.slot) != slot))
            .ok_or_else(|| invalid("no open charter motion or cannot withdraw its sponsor"))?;
        Ok(())
    }

    pub(crate) fn pledge_reform(&mut self, id: &OrgId, slot: usize, supports: bool) -> io::Result<()> {
        self.check_reform_pledge(id, slot, supports)?;
        let motion = self.charter_movements.get_mut(id.as_str()).expect("validated motion");
        if supports { motion.endorsements |= 1 << slot; } else { motion.endorsements &= !(1 << slot); }
        Ok(())
    }

    /// Only the explicit faction endorsements count; pressure is not a vote.
    pub(super) fn civil_reform_outcome(&self, id: &OrgId, slot: usize) -> Option<Outcome> {
        let motion = self.reform_movement(id)?;
        if usize::from(motion.slot) != slot || self.children(id).any(|child| self.armed(child)) { return None; }
        let org = self.live(id).ok()?;
        let votes: u16 = org.factions.iter().enumerate()
            .filter(|(i, _)| motion.endorsements & (1 << i) != 0)
            .map(|(_, f)| u16::from(f.control.0)).sum();
        Some(Outcome::Suppression { winner: if votes > 50 { Side::Challenger } else { Side::Incumbent } })
    }

    pub(super) fn record_reform_showdown(&mut self, id: &OrgId, slot: usize, outcome: &Outcome) {
        let Some(motion) = self.charter_movements.get_mut(id.as_str())
            .filter(|motion| usize::from(motion.slot) == slot) else { return };
        match outcome {
            Outcome::Suppression { winner: Side::Challenger } => motion.won = true,
            // Actual secession has its own registered identity and holdings.
            // An unsuccessful or indecisive fight cannot quietly change the parent.
            _ => { self.charter_movements.remove(id.as_str()); }
        }
    }

    pub(crate) fn reform_sponsors(&self) -> impl Iterator<Item = (&str, &Leader, ReformGoal)> {
        self.charter_movements.iter().filter_map(|(id, motion)| {
            let representative = self.rows.get(id)?.leader(usize::from(motion.slot))?;
            (!motion.won).then_some((id.as_str(), representative, motion.goal))
        })
    }

    pub(crate) fn advance_reform_day(
        &mut self, day: i64, agenda: impl Fn(&str) -> i8,
    ) -> io::Result<Vec<CharterReformReceipt>> {
        if day <= self.charter_reform_day { return Ok(Vec::new()); }
        self.charter_reform_day = day;
        let ids = self.charter_movements.keys().cloned().collect::<Vec<_>>();
        let mut reforms = Vec::new();
        for raw in ids {
            let id = OrgId::new(raw)?;
            let Some(motion) = self.reform_movement(&id) else { continue };
            let slot = usize::from(motion.slot);
            let org = match self.live(&id) {
                Ok(org) if org.status == Status::Active && org.paralyzed.is_none() => org,
                _ => { self.charter_movements.remove(id.as_str()); continue; }
            };
            if !motion.won && day > motion.opened_day {
                if org.ruling == slot || org.demand(slot).is_some_and(|claim| claim.kind != DemandKind::Power) {
                    self.charter_movements.remove(id.as_str());
                    continue;
                }
                let faction = org.factions[slot];
                let pressure = 1 + i16::from(faction.control.0 / 10) + i16::from(faction.discontent.0 / 10);
                let increment = Percent((pressure + i16::from(agenda(id.as_str()).clamp(-2, 2))).max(1) as u8);
                if self.advance(&id, slot, DemandKind::Power, increment)?.progress.0 == 100
                    && self.civil_reform_outcome(&id, slot).is_some()
                {
                    // Do not infer child defections from civil faction votes.
                    // A truly armed case is settled by the existing military host.
                    let children = self.children(&id).map(|child| child.id().clone()).collect::<Vec<_>>();
                    let alignments = children.iter().map(|child| Alignment {
                        child, legitimacy: -1, ideology: 0, economic_leverage: 0,
                    }).collect::<Vec<_>>();
                    self.showdown(&id, slot, &alignments, &mut BTreeMap::new(), None, Percent::default)?;
                }
            }
            if let Some(won) = self.reform_movement(&id).filter(|claim| claim.won) {
                let next = won.goal.target(self.live(&id)?).ok();
                self.charter_movements.remove(id.as_str());
                if let Some(next) = next {
                    if let Some(receipt) = self.record_charter_change(&id, next, day) { reforms.push(receipt); }
                }
            }
        }
        Ok(reforms)
    }

    pub(super) fn record_charter_change(&mut self, id: &OrgId, next: Charter, day: i64) -> Option<CharterReformReceipt> {
        let row = self.row(id);
        if row.charter == next { return None; }
        let receipt = CharterReformReceipt { org: id.clone(), day, before: row.charter, after: next };
        row.charter = next;
        row.last_charter_reform = Some(receipt.clone());
        Some(receipt)
    }

    /// Keep the registered charter aligned with genuinely ratified constitutional
    /// articles. Political actors and civil votes live in the formal regime.
    pub(crate) fn ratified_charter(
        &mut self, id: &OrgId, clauses: crate::formal_bootstrap::regime::GovernanceClauses, day: i64,
    ) -> io::Result<()> {
        let row = self.live(id)?;
        if row.kind != Kind::CentralGovernment { return Err(invalid("ratification requires a central government")); }
        let mut next = government_charter(clauses, row.charter.openness);
        next.distribution = row.charter.distribution;
        self.record_charter_change(id, next, day);
        Ok(())
    }

    pub(super) fn align_transferred_charter(&mut self, id: &OrgId, previously_public: bool, day: i64) {
        let row = self.row(id);
        let public_now = row.treasury.is_some();
        if public_now == previously_public { return; }
        let goal = if public_now { ReformGoal::PublicBudget } else { ReformGoal::PrivateCapital };
        if let Ok(next) = goal.target(row) { self.record_charter_change(id, next, day); }
    }

    pub(super) fn validate_reform_snapshot(&self) -> io::Result<()> {
        if self.charter_reform_day < 0 { return Err(invalid("invalid charter review date")); }
        for (id, motion) in &self.charter_movements {
            let row = self.rows.get(id).ok_or_else(|| invalid("charter motion without an organization"))?;
            let slot = usize::from(motion.slot);
            if row.status == Status::Closed || slot >= row.factions.len() || motion.opened_day < 0
                || motion.endorsements & (1 << slot) == 0 || motion.endorsements >> row.factions.len() != 0
                || motion.won && row.ruling != slot
            {
                return Err(invalid("invalid charter motion in save"));
            }
        }
        for row in self.rows.values() {
            if let Some(receipt) = &row.last_charter_reform {
                if receipt.org != *row.id() || receipt.day < 0 || receipt.before == receipt.after
                    || (receipt.before.openness != receipt.after.openness &&
                        (receipt.before.power != receipt.after.power
                            || receipt.before.succession != receipt.after.succession
                            || receipt.before.distribution != receipt.after.distribution))
                {
                    return Err(invalid("invalid charter reform receipt"));
                }
                receipt.before.validate(row.kind)?;
                receipt.after.validate(row.kind)?;
            }
        }
        Ok(())
    }

    pub(crate) fn validate_reform_clock(&self, day: i64) -> io::Result<()> {
        if self.charter_reform_day > day || self.charter_movements.values().any(|p| p.opened_day > day)
            || self.rows.values().any(|row| row.last_charter_reform.as_ref().is_some_and(|r| r.day > day))
        {
            return Err(invalid("future charter reform record"));
        }
        Ok(())
    }
}
