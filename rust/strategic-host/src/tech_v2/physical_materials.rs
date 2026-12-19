//! Lot qualifications describe a subset of stock already at the trial site.
//! Recording an identified, received lot never increases standard inventory.
//! Quantities use the parent commodity's milliunits. Spent IDs stay retired.
use super::{
    prototyping::{Block, Definition},
    CoreError, TechV2State,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LotKind {
    ReceivedGrindingAbrasive,
    GradedIronOre,
    MetallurgicalCoke,
    LimestoneFlux,
}

impl LotKind {
    fn good(self) -> &'static str {
        match self {
            Self::ReceivedGrindingAbrasive => "industrial_chemicals",
            Self::GradedIronOre => "iron_ore",
            Self::MetallurgicalCoke => "coke",
            Self::LimestoneFlux => "limestone",
        }
    }
}

fn required(id: &str) -> &'static [LotKind] {
    use LotKind::*;
    match id {
        "abrasive_wheels" => &[ReceivedGrindingAbrasive],
        "ironworks" => &[GradedIronOre, MetallurgicalCoke, LimestoneFlux],
        _ => &[],
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Lot {
    kind: LotKind,
    received: u64,
    remaining: u64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct MaterialLots(BTreeMap<String, Lot>);
impl MaterialLots {
    pub(super) fn retire_untracked_stock(&mut self) {
        // The legacy mutable stock accessor cannot identify which lots moved.
        // Preserve retired receipt IDs but never carry their grade to replacements.
        for lot in self.0.values_mut() {
            lot.remaining = 0;
        }
    }
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub(super) fn ids(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }
    fn usable(&self, kind: LotKind) -> Option<u64> {
        self.0
            .values()
            .filter(|l| l.kind == kind)
            .try_fold(0u64, |s, l| s.checked_add(l.remaining))
    }
    pub(super) fn validate(&self, stock: &BTreeMap<String, u64>) -> Result<(), String> {
        if self.0.iter().any(|(id, l)| {
            id.is_empty()
                || id.trim() != id
                || l.received == 0
                || l.remaining > l.received
                || self
                    .usable(l.kind)
                    .is_none_or(|n| n > stock.get(l.kind.good()).copied().unwrap_or(0))
        }) {
            return Err("invalid identified material lot".into());
        }
        Ok(())
    }
    pub(super) fn insert(
        &mut self,
        id: &str,
        kind: LotKind,
        amount: u64,
        stock: &BTreeMap<String, u64>,
    ) -> Result<(), Block> {
        if id.is_empty()
            || id.trim() != id
            || amount == 0
            || self.0.contains_key(id)
            || self
                .usable(kind)
                .and_then(|n| n.checked_add(amount))
                .is_none_or(|n| n > stock.get(kind.good()).copied().unwrap_or(0))
        {
            return Err(Block::InvalidMaterialLot);
        }
        self.0.insert(
            id.to_owned(),
            Lot {
                kind,
                received: amount,
                remaining: amount,
            },
        );
        Ok(())
    }
    pub(super) fn check(&self, p: &Definition) -> Result<(), Block> {
        for &kind in required(&p.technology_id) {
            let need = p
                .materials
                .get(kind.good())
                .copied()
                .filter(|n| *n > 0)
                .ok_or(Block::InvalidMaterialLot)?;
            if self.usable(kind).is_none_or(|n| n < need) {
                return Err(Block::MissingQualifiedMaterial(kind));
            }
        }
        Ok(())
    }
    fn spend(&mut self, kind: LotKind, mut units: u64) {
        for l in self.0.values_mut().filter(|l| l.kind == kind) {
            let n = units.min(l.remaining);
            l.remaining -= n;
            units -= n;
            if units == 0 {
                break;
            }
        }
    }
    pub(super) fn consume(&mut self, p: &Definition, stock_after: &BTreeMap<String, u64>) {
        // Annotation and parent stock represent one charge, not two withdrawals.
        for &kind in required(&p.technology_id) {
            self.spend(kind, p.materials[kind.good()]);
        }
        // Another project can consume unqualified goods first. If it exhausts
        // those, retire the corresponding qualified units as well.
        for kind in [
            LotKind::ReceivedGrindingAbrasive,
            LotKind::GradedIronOre,
            LotKind::MetallurgicalCoke,
            LotKind::LimestoneFlux,
        ] {
            let excess = self
                .usable(kind)
                .expect("bounded receipts")
                .saturating_sub(stock_after.get(kind.good()).copied().unwrap_or(0));
            self.spend(kind, excess);
        }
    }
}

impl TechV2State {
    /// Host attests a *received, identified* batch at the holder's assigned
    /// trial site. A purchase order, title of a technique or generic supply
    /// balance is not evidence of the grade. IDs cannot move or replay.
    pub fn record_identified_trial_lot(
        &mut self,
        holder: &str,
        receipt: &str,
        kind: LotKind,
        milliunits: u64,
    ) -> Result<(), CoreError> {
        if self
            .0
            .trials
            .values()
            .any(|q| q.material_lots.ids().any(|id| id == receipt))
        {
            return Err(Block::InvalidMaterialLot.into());
        }
        self.edit_trials(holder, |p| {
            p.identify_existing_lot(receipt, kind, milliunits)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tech_v2::{
        blueprints::HolderKind,
        catalog,
        catalog_audit::{self, AuxiliaryKind, ResultClass},
        prototyping::{Actor, Crew, Observation, Site, Update},
    };
    const H: &str = "workshop:sample";
    fn site(id: &str, kits: u64, change: impl FnOnce(&mut Site)) -> TechV2State {
        let p = catalog().unwrap().get(id).unwrap();
        let mut site = Site {
            kind: p.site.clone(),
            tools: [p.tool.clone(), "blast_furnace_and_blast".into()].into(),
            stock: p
                .materials
                .iter()
                .map(|(k, n)| (k.clone(), *n * kits))
                .collect(),
        };
        change(&mut site);
        let mut s = TechV2State::default();
        s.blueprints_mut()
            .register_holder(H, HolderKind::OrganizationWarehouse, "XX")
            .unwrap();
        s.open_trials(H, Actor::FactoryOrServiceUnit, site).unwrap();
        day(&mut s, id, 1);
        s
    }
    fn day(s: &mut TechV2State, id: &str, n: u32) {
        let p = catalog().unwrap().get(id).unwrap();
        s.begin_trial_day(
            H,
            n,
            [(
                p.skill.clone(),
                Crew {
                    level: p.min_level,
                    qualified_workers: p.min_workers,
                    available_hours: p.labour_hours_per_trial,
                },
            )]
            .into(),
        )
        .unwrap();
    }
    fn qualify(s: &mut TechV2State, id: &str, kits: u64) {
        let p = catalog().unwrap().get(id).unwrap();
        for &kind in required(id) {
            s.record_identified_trial_lot(H, kind.good(), kind, p.materials[kind.good()] * kits)
                .unwrap();
        }
    }
    fn snapshot(s: &TechV2State) -> Vec<u8> {
        serde_json::to_vec(s).unwrap()
    }
    fn one_trial(s: &mut TechV2State, id: &str, start: u32) -> Update {
        let p = catalog().unwrap().get(id).unwrap();
        s.advance_trial(H, id, p.labour_hours_per_trial, None, "paper:local")
            .unwrap();
        day(s, id, start + p.minimum_days_per_trial - 1);
        s.advance_trial(H, id, 0, Some(Observation::Passed), "paper:local")
            .unwrap()
    }
    #[test]
    fn finished_iron_is_not_a_charge_and_all_components_are_indispensable() {
        let id = "ironworks";
        for missing in ["iron_ore", "coke", "limestone"] {
            let mut s = site(id, 2, |s| {
                s.stock.remove(missing);
                s.stock.insert("pig_iron".into(), u64::MAX);
            });
            let before = snapshot(&s);
            assert!(
                matches!(s.propose(H,id),Err(CoreError::Trial(Block::MissingMaterial{good,..})) if good==missing)
            );
            assert_eq!(snapshot(&s), before);
        }
        let mut furnace = site(id, 2, |s| {
            s.tools.remove("blast_furnace_and_blast");
        });
        qualify(&mut furnace, id, 2);
        assert_eq!(
            furnace.propose(H, id),
            Err(CoreError::Trial(Block::MissingTool))
        );
        let mut s = site(id, 2, |_| {});
        assert!(matches!(
            s.propose(H, id),
            Err(CoreError::Trial(Block::MissingQualifiedMaterial(_)))
        ));
        qualify(&mut s, id, 2);
        s.propose(H, id).unwrap();
        assert_eq!(one_trial(&mut s, id, 1), Update::RepeatRequired);
        day(&mut s, id, 16);
        assert_eq!(
            one_trial(&mut s, id, 16),
            Update::Verified {
                technology_id: id.into()
            }
        );
        assert!(s.load_trials(H).unwrap().stock().values().all(|n| *n == 0));
        assert_eq!(
            s.blueprints().item("paper:local").unwrap().technology_id,
            id
        );
    }
    #[test]
    fn generic_stock_and_tools_do_not_unlock_sealed_feedstocks() {
        let mut s = site("ironworks", 2, |s| {
            for id in ["steel", "electricity_service", "industrial_chemicals"] {
                s.stock.insert(id.into(), u64::MAX);
            }
            for id in ["electrolytic_plant", "alloy_furnace"] {
                s.tools.insert(id.into());
            }
        });
        for id in ["electrolytic_aluminium", "stainless_steel"] {
            let before = snapshot(&s);
            assert_eq!(
                s.propose(H, id),
                Err(CoreError::Trial(Block::SealedFeedstock))
            );
            assert_eq!(
                s.advance_trial(H, id, 1, None, "no-paper"),
                Err(CoreError::Trial(Block::SealedFeedstock))
            );
            assert_eq!(snapshot(&s), before);
            assert!(s.blueprints().item("no-paper").is_err());
        }
    }
    #[test]
    fn abrasive_lot_is_not_created_by_identifying_it_and_cannot_be_respended() {
        let id = "abrasive_wheels";
        let mut s = site(id, 2, |_| {});
        assert_eq!(
            s.propose(H, id),
            Err(CoreError::Trial(Block::MissingQualifiedMaterial(
                LotKind::ReceivedGrindingAbrasive
            )))
        );
        assert!(s
            .record_operation(H, "grinding_work", 1000)
            .unwrap()
            .is_empty());
        let base = s.load_trials(H).unwrap().stock().clone();
        assert!(s
            .record_identified_trial_lot(
                H,
                "bad",
                LotKind::ReceivedGrindingAbrasive,
                base["industrial_chemicals"] + 1
            )
            .is_err());
        qualify(&mut s, id, 1);
        assert_eq!(s.load_trials(H).unwrap().stock(), &base);
        s.propose(H, id).unwrap();
        assert_eq!(one_trial(&mut s, id, 1), Update::RepeatRequired);
        day(&mut s, id, 4);
        let mut s: TechV2State = serde_json::from_slice(&snapshot(&s)).unwrap();
        let prior = snapshot(&s);
        assert!(s
            .record_identified_trial_lot(
                H,
                "industrial_chemicals",
                LotKind::ReceivedGrindingAbrasive,
                160
            )
            .is_err());
        assert_eq!(
            s.advance_trial(H, id, 1, None, "paper:local"),
            Err(CoreError::Trial(Block::MissingQualifiedMaterial(
                LotKind::ReceivedGrindingAbrasive
            )))
        );
        assert_eq!(snapshot(&s), prior);
        s.record_identified_trial_lot(H, "lot:second", LotKind::ReceivedGrindingAbrasive, 160)
            .unwrap();
        assert_eq!(
            one_trial(&mut s, id, 4),
            Update::Verified {
                technology_id: id.into()
            }
        );
        assert!(s.load_trials(H).unwrap().stock().values().all(|n| *n == 0));
        assert!(
            !s.blueprints()
                .knowledge_eligibility(H, "XX", "abrasive_synthesis")
                .unwrap()
                .retained_knowledge
        );
    }
    #[test]
    fn replacing_generic_stock_does_not_requalify_the_replacement() {
        let id = "abrasive_wheels";
        let mut s = site(id, 1, |_| {});
        qualify(&mut s, id, 1);
        s.propose(H, id).unwrap();
        let mut p = s.load_trials(H).unwrap();
        p.stock_mut().insert("industrial_chemicals".into(), 160);
        assert_eq!(
            p.advance(id, 1, None),
            Err(Block::MissingQualifiedMaterial(
                LotKind::ReceivedGrindingAbrasive
            ))
        );
        assert_eq!(
            p.identify_existing_lot(
                "industrial_chemicals",
                LotKind::ReceivedGrindingAbrasive,
                160
            ),
            Err(Block::InvalidMaterialLot)
        );
        p.identify_existing_lot("replacement:lot", LotKind::ReceivedGrindingAbrasive, 160)
            .unwrap();
        assert_eq!(p.advance(id, 1, None), Ok(Update::InProgress));
    }
    #[test]
    fn old_ungraded_work_is_readable_but_not_a_free_success() {
        let id = "abrasive_wheels";
        let mut s = site(id, 3, |_| {});
        qualify(&mut s, id, 1);
        s.propose(H, id).unwrap();
        assert_eq!(one_trial(&mut s, id, 1), Update::RepeatRequired);
        day(&mut s, id, 4);
        let mut wire = serde_json::to_value(&s).unwrap();
        wire["trials"][H]
            .as_object_mut()
            .unwrap()
            .remove("material_lots");
        wire["trials"][H]["attempts"][id]
            .as_object_mut()
            .unwrap()
            .remove("charge_scoped");
        let mut restored: TechV2State = serde_json::from_value(wire).unwrap();
        assert_eq!(
            restored.advance_trial(H, id, 1, None, "paper:local"),
            Err(CoreError::Trial(Block::PriorChargeUnverified))
        );
        let remaining = restored.load_trials(H).unwrap().stock().clone();
        qualify(&mut restored, id, 2);
        restored.propose(H, id).unwrap(); // requalification is explicit; no kit is refunded
        assert_eq!(restored.load_trials(H).unwrap().stock(), &remaining);
        assert_eq!(one_trial(&mut restored, id, 4), Update::RepeatRequired);
        assert!(restored.blueprints().item("paper:local").is_err());
    }
    #[test]
    fn timber_result_resolves_on_both_retained_knowledge_and_paper_without_a_core_slot() {
        let id = "timber_testing";
        assert_eq!(
            catalog_audit::verified_trial_result(id),
            Ok((
                ResultClass::Auxiliary(AuxiliaryKind::StructuralTimberTestMethod),
                id
            ))
        );
        assert!(catalog_audit::verified_trial_result("invented_result").is_err());
        let counts = catalog_audit::audit_catalog(catalog_audit::BRIDGE).unwrap();
        assert_eq!(
            (
                counts.blueprints,
                counts.fact_links,
                counts.references,
                counts.goods
            ),
            (83, 5, 21, 67)
        );
        let mut s = site(id, 2, |_| {});
        s.propose(H, id).unwrap();
        assert_eq!(one_trial(&mut s, id, 1), Update::RepeatRequired);
        day(&mut s, id, 4);
        assert_eq!(
            one_trial(&mut s, id, 4),
            Update::Verified {
                technology_id: id.into()
            }
        );
        let resumed: TechV2State = serde_json::from_slice(&snapshot(&s)).unwrap();
        let k = resumed
            .blueprints()
            .knowledge_eligibility(H, "XX", id)
            .unwrap();
        assert!(k.retained_knowledge && k.legible_copies.contains("paper:local"));
        let paper = &resumed
            .blueprints()
            .item("paper:local")
            .unwrap()
            .technology_id;
        assert_eq!(
            catalog_audit::verified_trial_result(paper).unwrap().0,
            ResultClass::Auxiliary(AuxiliaryKind::StructuralTimberTestMethod)
        );
    }
}
