//! Catalog and receipt-based arithmetic for local practice. An award is only
//! eligibility: this layer has no money, inventory, or blueprint-grant hook.
use super::diffusion::{Activity, ImportedAccess, Observation, Site};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

const RULES: &str = include_str!("../../../../data/tech_v2/learning_and_reverse_1900.json");
const BRIDGE: &str = include_str!("../../../../data/tech_v2/tech_pm_bridge_1900.json");
const GOODS: &str = include_str!("../../../../data/alpha/commodity_market_1900.json");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "measure", rename_all = "snake_case", deny_unknown_fields)]
pub enum Metric {
    MetricTonnes { activity: String, commodity: String },
    CompletedUnits { activity: String, commodity: String },
    AcceptedLots { activity: String, commodity: String },
    FrontDutyDay { activity: String },
}
impl Metric {
    fn fields(&self) -> (&str, Option<&str>) {
        match self {
            Self::MetricTonnes {
                activity,
                commodity,
            }
            | Self::CompletedUnits {
                activity,
                commodity,
            }
            | Self::AcceptedLots {
                activity,
                commodity,
            } => (activity, Some(commodity)),
            Self::FrontDutyDay { activity } => (activity, None),
        }
    }
}

// Asset subtypes discriminate a real, individually identified assembly from a
// broad market category. One standard market lot is not necessarily one asset.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Specimen {
    DairySeparator,
    CentrifugalChiller,
    FarmTractor,
    RowCropTractor,
    PrecisionGaugeSet,
    SelfAligningBearingUnit,
    TurbineGeneratorSet,
    TrunkRepeater,
    AutomaticTrainBrakeSet,
    ElectricTramcar,
    ElectricMetroCar,
}
impl Specimen {
    pub fn commodity(self) -> &'static str {
        match self {
            Self::AutomaticTrainBrakeSet | Self::ElectricTramcar | Self::ElectricMetroCar => {
                "railway_equipment"
            }
            _ => "machinery",
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DoingRule {
    pub blueprint: String,
    pub evidence: Metric,
    pub threshold: NonZeroU32,
    pub skill: String,
    pub min_level: u8,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReverseRule {
    pub blueprint: String,
    pub specimen: Specimen,
    pub commodity: String,
    pub distinct_repairs: NonZeroU32,
    pub skill: String,
    pub min_level: u8,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub version: u8,
    pub learning_by_doing: Vec<DoingRule>,
    pub reverse_engineering: Vec<ReverseRule>,
}

#[derive(Deserialize)]
struct Bridge {
    entries: Vec<Tech>,
}
#[derive(Deserialize)]
struct Tech {
    tech_id: String,
    layer: String,
    trial: Trial,
}
#[derive(Deserialize)]
struct Trial {
    skill: String,
    min_level: u8,
}
#[derive(Deserialize)]
struct Goods {
    commodities: Vec<Good>,
}
#[derive(Deserialize)]
struct Good {
    commodity_id: String,
    trade_class: String,
    unit_name_zh: String,
}

impl Catalog {
    pub fn opening() -> Result<Self, String> {
        Self::load(RULES, BRIDGE, GOODS)
    }
    pub fn load(rules: &str, bridge: &str, goods: &str) -> Result<Self, String> {
        fn parse<'a, T: Deserialize<'a>>(s: &'a str) -> Result<T, String> {
            serde_json::from_str(s).map_err(|e| e.to_string())
        }
        let mut c: Self = parse(rules)?;
        if c.version != 1 || c.learning_by_doing.is_empty() || c.reverse_engineering.is_empty() {
            return Err("missing catalog or unknown version".into());
        }
        let mut tech = BTreeMap::new();
        for t in parse::<Bridge>(bridge)?.entries {
            if tech.insert(t.tech_id.clone(), t).is_some() {
                return Err("duplicate bridge ID".into());
            }
        }
        let mut g = BTreeMap::new();
        for v in parse::<Goods>(goods)?.commodities {
            if g.insert(v.commodity_id.clone(), v).is_some() {
                return Err("duplicate goods ID".into());
            }
        }
        if g.len() != 67 {
            return Err("expected 67 canonical commodities".into());
        }
        let blueprint = |id: &str, skill: &str, level: u8| -> Result<(), String> {
            let t = tech
                .get(id)
                .ok_or_else(|| format!("unknown blueprint {id}"))?;
            if t.layer != "Layer1Blueprint"
                || skill.is_empty()
                || skill != t.trial.skill
                || level == 0
                || level < t.trial.min_level
            {
                return Err(format!("invalid blueprint or skill gate: {id}"));
            }
            Ok(())
        };
        let mut targets = BTreeSet::new();
        let mut activities = BTreeSet::new();
        for r in &c.learning_by_doing {
            blueprint(&r.blueprint, &r.skill, r.min_level)?;
            let (a, good) = r.evidence.fields();
            // This metric counts the accepted furnace OUTPUT; ore belongs
            // in the trial kit, not in the produced-tonnes receipt.
            if r.blueprint == "ironworks" && !matches!(&r.evidence,
                    Metric::MetricTonnes { activity, commodity } if activity == "smelted_furnace_iron" && commodity == "pig_iron") {
                return Err("ironworks: expected settled pig-iron output tonnage".into());
            }
            if !targets.insert(&r.blueprint) || a.trim().is_empty() || !activities.insert(a) {
                return Err(format!("duplicate/missing work activity: {a}"));
            }
            if let Some(id) = good {
                let v = g.get(id).ok_or_else(|| format!("unknown work good {id}"))?;
                if v.trade_class == "local_service"
                    || matches!(r.evidence, Metric::MetricTonnes { .. }) && v.unit_name_zh != "吨"
                {
                    return Err(format!("incompatible throughput unit: {id}"));
                }
            }
        }
        let mut targets = BTreeSet::new();
        let mut kinds = BTreeSet::new();
        for r in &c.reverse_engineering {
            blueprint(&r.blueprint, &r.skill, r.min_level)?;
            let v = g
                .get(&r.commodity)
                .ok_or_else(|| format!("unknown specimen commodity {}", r.commodity))?;
            if !targets.insert(&r.blueprint)
                || !kinds.insert(r.specimen)
                || r.specimen.commodity() != r.commodity
                || v.trade_class != "international_specialty"
            {
                return Err(format!(
                    "invalid or duplicate repair mapping: {}",
                    r.blueprint
                ));
            }
        }
        c.learning_by_doing
            .sort_by(|a, b| a.blueprint.cmp(&b.blueprint));
        c.reverse_engineering
            .sort_by(|a, b| a.blueprint.cmp(&b.blueprint));
        Ok(c)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Holder {
    pub organization: u64,
    pub site: Site,
}

/// Facts about posted work, not bids, scheduled output or elapsed idle days.
/// Ledger identity and amounts are supplied by the caller's settlement adapter.
pub struct WorkReceipt<'a> {
    pub holder: Holder,
    pub receipt: u64,
    pub metric: &'a Metric,
    pub posted: bool,
    pub quantity: u32,
    pub day: u32,
    pub engaged_sector: Option<(i32, i32)>,
    pub skill: &'a str,
    pub level: u8,
}
/// All identity, completed work and local custody are for the *same* asset.
pub struct RepairReceipt<'a> {
    pub holder: Holder,
    pub asset: u64,
    pub source_country: u16,
    pub commodity: &'a str,
    pub specimen: Specimen,
    pub in_custody: bool,
    pub used_here: bool,
    pub repair_complete: bool,
    pub skill: &'a str,
    pub level: u8,
}
#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Counter {
    units: u32,
    evidence: BTreeSet<u64>,
}
#[derive(Default, Copy, Clone, Debug, PartialEq, Eq)]
pub struct Credit {
    pub added: u32,
    pub total: u32,
    pub newly_eligible: bool,
}
impl Counter {
    fn post(&mut self, key: u64, n: u32, threshold: NonZeroU32) -> Credit {
        let old = self.units;
        // No unbounded receipt log for completed projects.
        if old < threshold.get() && self.evidence.insert(key) {
            self.units = old.saturating_add(n).min(threshold.get());
            if self.units == threshold.get() {
                self.evidence.clear();
            }
        }
        Credit {
            added: self.units - old,
            total: self.units,
            newly_eligible: old < threshold.get() && self.units == threshold.get(),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalPractice {
    holder: Holder,
    doing: BTreeMap<String, Counter>,
    reverse: BTreeMap<String, Counter>,
}
impl LocalPractice {
    pub fn new(holder: Holder) -> Self {
        Self {
            holder,
            doing: BTreeMap::new(),
            reverse: BTreeMap::new(),
        }
    }
    pub fn doing_units(&self, id: &str) -> u32 {
        self.doing.get(id).map_or(0, |s| s.units)
    }
    pub fn reverse_units(&self, id: &str) -> u32 {
        self.reverse.get(id).map_or(0, |s| s.units)
    }
    /// Front duty counts at most once per local unit/blueprint/day, even if it
    /// appears on two 5×5 map cells. Non-front work is credited by posted lot.
    pub fn work<'c>(&mut self, c: &'c Catalog, e: &WorkReceipt<'_>) -> Option<(&'c str, Credit)> {
        let r = c
            .learning_by_doing
            .iter()
            .find(|r| &r.evidence == e.metric)?;
        if self.holder != e.holder
            || !e.posted
            || e.quantity == 0
            || e.level < r.min_level
            || e.skill != r.skill
        {
            return None;
        }
        let key = match r.evidence {
            Metric::FrontDutyDay { .. } if e.quantity == 1 && e.engaged_sector.is_some() => {
                u64::from(e.day)
            }
            Metric::FrontDutyDay { .. } => return None,
            Metric::AcceptedLots { .. } if e.quantity != 1 => return None,
            _ => e.receipt,
        };
        let credit =
            self.doing
                .entry(r.blueprint.clone())
                .or_default()
                .post(key, e.quantity, r.threshold);
        Some((r.blueprint.as_str(), credit))
    }
    /// A valid repair emits exactly one practice unit in the existing diffusion
    /// vocabulary. Pass the configured distinct_repairs as Thresholds::reverse
    /// for this blueprint. Replaying the receipt never emits another unit.
    pub fn repair(
        &mut self,
        c: &Catalog,
        e: &RepairReceipt<'_>,
    ) -> Option<(Credit, Option<Observation>)> {
        let r = c
            .reverse_engineering
            .iter()
            .find(|r| r.specimen == e.specimen && r.commodity == e.commodity)?;
        if e.holder != self.holder
            || e.source_country == e.holder.site.country
            || !e.in_custody
            || !e.used_here
            || !e.repair_complete
            || e.skill != r.skill
            || e.level < r.min_level
        {
            return None;
        }
        let credit = self.reverse.entry(r.blueprint.clone()).or_default().post(
            e.asset,
            1,
            r.distinct_repairs,
        );
        let observation = (credit.added != 0).then(|| Observation {
            tech: r.blueprint.clone(),
            at: e.holder.site,
            activity: Activity::ImportedPractice {
                source_country: e.source_country,
                access: ImportedAccess::LocalStock,
                use_units: 0,
                repair_units: 1,
            },
        });
        Some((credit, observation))
    }
}

#[cfg(test)]
mod tests {
    use super::super::diffusion::{DaySnapshot, Diffusion, Path, Thresholds};
    use super::*;
    use serde_json::{json, Value};

    fn holder() -> Holder {
        Holder {
            organization: 44,
            site: Site {
                country: 2,
                locality: 76,
            },
        }
    }
    fn catalog() -> Catalog {
        Catalog::opening().unwrap()
    }
    fn changed(f: impl FnOnce(&mut Value)) -> Result<Catalog, String> {
        let mut v: Value = serde_json::from_str(RULES).unwrap();
        f(&mut v);
        Catalog::load(&v.to_string(), BRIDGE, GOODS)
    }
    fn receipt(asset: u64) -> RepairReceipt<'static> {
        RepairReceipt {
            holder: holder(),
            asset,
            source_country: 3,
            commodity: "machinery",
            specimen: Specimen::DairySeparator,
            in_custody: true,
            used_here: true,
            repair_complete: true,
            skill: "dairy_mechanic",
            level: 2,
        }
    }
    fn work<'a>(r: &'a DoingRule, n: u32) -> WorkReceipt<'a> {
        WorkReceipt {
            holder: holder(),
            receipt: 55,
            metric: &r.evidence,
            posted: true,
            quantity: n,
            day: 12,
            engaged_sector: None,
            skill: &r.skill,
            level: r.min_level,
        }
    }
    #[test]
    fn canonical_catalog_has_all_measure_families_and_real_thresholds() {
        let c = catalog();
        assert_eq!(
            (c.learning_by_doing.len(), c.reverse_engineering.len()),
            (25, 11)
        );
        for id in [
            "ironworks",
            "froth_flotation",
            "grain_grading",
            "steel_helmet",
            "field_hospital",
        ] {
            assert!(c.learning_by_doing.iter().any(|r| r.blueprint == id))
        }
        assert!(c.learning_by_doing.iter().all(|r| r.threshold.get() > 0));
        assert!(c
            .reverse_engineering
            .iter()
            .all(|r| r.distinct_repairs.get() > 0));
    }
    #[test]
    fn zero_or_negative_thresholds_fail_in_both_paths() {
        for (group, key) in [
            ("learning_by_doing", "threshold"),
            ("reverse_engineering", "distinct_repairs"),
        ] {
            for invalid in [json!(0), json!(-1), json!(1.5)] {
                assert!(changed(|v| v[group][0][key] = invalid).is_err())
            }
        }
    }
    #[test]
    fn ids_must_be_actual_blueprints_not_milestones_or_prerequisite_only() {
        for target in ["imaginary", "steam_railway", "civil_telephone"] {
            assert!(changed(|v| v["learning_by_doing"][0]["blueprint"] = json!(target)).is_err());
            assert!(changed(|v| v["reverse_engineering"][0]["blueprint"] = json!(target)).is_err());
        }
    }
    #[test]
    fn no_unknown_or_local_service_goods_and_no_bulk_consumables_as_repair_units() {
        for g in [
            "unknown_widget",
            "electricity_service",
            "freight_service",
            "ammunition",
            "industrial_chemicals",
            "milk",
        ] {
            assert!(changed(|v| v["reverse_engineering"][0]["commodity"] = json!(g)).is_err())
        }
        for g in ["machinery", "unknown_widget", "freight_service"] {
            assert!(changed(|v| {
                let row = v["learning_by_doing"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|x| x["evidence"]["measure"] == "metric_tonnes")
                    .unwrap();
                row["evidence"]["commodity"] = json!(g);
            })
            .is_err())
        }
    }
    #[test]
    fn unknown_fields_ambiguous_routes_and_weakened_skill_fail() {
        assert!(changed(|v| v["learning_by_doing"][0]["historical_basis"] = json!("x")).is_err());
        for group in ["learning_by_doing", "reverse_engineering"] {
            assert!(changed(|v| v[group][0]["min_level"] = json!(0)).is_err());
            assert!(changed(|v| v[group][0]["skill"] = json!("unrelated_skill")).is_err());
            assert!(changed(|v| {
                let a = v[group].as_array_mut().unwrap();
                a.push(a[0].clone());
            })
            .is_err());
        }
    }
    #[test]
    fn throughput_uses_actual_receipts_skill_and_matching_local_operator() {
        let c = catalog();
        let r = c
            .learning_by_doing
            .iter()
            .find(|r| r.blueprint == "froth_flotation")
            .unwrap();
        let mut b = LocalPractice::new(holder());
        let mut e = work(r, r.threshold.get() - 1);
        e.posted = false;
        assert!(b.work(&c, &e).is_none());
        e.posted = true;
        e.holder.organization += 1;
        assert!(b.work(&c, &e).is_none());
        e.holder = holder();
        e.holder.site.locality += 1;
        assert!(b.work(&c, &e).is_none());
        e.holder = holder();
        e.level -= 1;
        assert!(b.work(&c, &e).is_none());
        e.level += 1;
        assert_eq!(b.doing_units(&r.blueprint), 0);
        let a = b.work(&c, &e).unwrap();
        assert_eq!(a.0, r.blueprint);
        assert!(!a.1.newly_eligible);
        assert_eq!(b.work(&c, &e).unwrap().1.added, 0);
        e.receipt += 1;
        e.quantity = 10;
        let a = b.work(&c, &e).unwrap().1;
        assert!(a.newly_eligible);
        assert_eq!(a.added, 1);
        e.receipt += 1;
        assert!(!b.work(&c, &e).unwrap().1.newly_eligible);
    }
    #[test]
    fn one_accepted_lot_receipt_is_not_many_lots() {
        let c = catalog();
        let r = c
            .learning_by_doing
            .iter()
            .find(|r| r.blueprint == "aircrew_parachutes")
            .unwrap();
        let mut b = LocalPractice::new(holder());
        let mut e = work(r, 15);
        assert!(b.work(&c, &e).is_none());
        e.quantity = 1;
        assert_eq!(b.work(&c, &e).unwrap().1.total, 1);
        assert_eq!(b.work(&c, &e).unwrap().1.added, 0);
    }
    #[test]
    fn front_activity_requires_a_real_engaged_day_and_deduplicates_over_sectors() {
        let c = catalog();
        let r = c
            .learning_by_doing
            .iter()
            .find(|r| r.blueprint == "field_hospital")
            .unwrap();
        let mut b = LocalPractice::new(holder());
        let mut e = work(r, 1);
        assert!(b.work(&c, &e).is_none());
        e.engaged_sector = Some((100, -24));
        e.quantity = 18;
        assert!(b.work(&c, &e).is_none());
        e.quantity = 1;
        assert_eq!(b.work(&c, &e).unwrap().1.total, 1);
        e.receipt += 1;
        e.engaged_sector = Some((102, -26));
        assert_eq!(b.work(&c, &e).unwrap().1.added, 0);
        e.day += 1;
        assert_eq!(b.work(&c, &e).unwrap().1.total, 2);
    }
    #[test]
    fn purchases_unfinished_work_wrong_parts_and_domestic_stock_do_not_train() {
        let c = catalog();
        let mut b = LocalPractice::new(holder());
        for i in 0..9 {
            let mut e = receipt(i);
            match i {
                0 => e.in_custody = false,
                1 => e.used_here = false,
                2 => e.repair_complete = false,
                3 => e.source_country = e.holder.site.country,
                4 => e.commodity = "railway_equipment",
                5 => e.level = 1,
                6 => e.skill = "foundry_worker",
                7 => e.specimen = Specimen::TrunkRepeater,
                _ => e.holder.site.locality += 1,
            }
            assert!(b.repair(&c, &e).is_none());
        }
        assert_eq!(b, LocalPractice::new(holder()));
    }
    #[test]
    fn valid_distinct_repairs_monotonically_unlock_once_in_real_diffusion() {
        let c = catalog();
        let r = c
            .reverse_engineering
            .iter()
            .find(|r| r.specimen == Specimen::DairySeparator)
            .unwrap();
        let h = holder();
        let mut b = LocalPractice::new(h);
        let mut d = Diffusion::default();
        let rules = BTreeMap::from([(
            r.blueprint.clone(),
            Thresholds {
                independent: NonZeroU32::MIN,
                contact: NonZeroU32::MIN,
                reverse: r.distinct_repairs,
            },
        )]);
        for day in 1..=r.distinct_repairs.get() + 1 {
            let e = receipt(u64::from(day));
            let (credit, obs) = b.repair(&c, &e).unwrap();
            assert_eq!(credit.total, day.min(r.distinct_repairs.get()));
            assert_eq!(credit.newly_eligible, day == r.distinct_repairs.get());
            assert!(b.repair(&c, &e).unwrap().1.is_none());
            let mut snap = DaySnapshot::default();
            if let Some(o) = obs {
                snap.events.insert(e.asset, o);
            }
            d.advance(day, &rules, &snap).unwrap();
            assert_eq!(
                d.learning(h.site, &r.blueprint)
                    .unwrap()
                    .earned_basis_units(Path::ReversePractice),
                u64::from(credit.total) * 10_000
            );
            assert_eq!(
                d.eligible(h.site, &r.blueprint),
                day >= r.distinct_repairs.get()
            );
            assert!(!d.eligible(
                Site {
                    locality: 77,
                    ..h.site
                },
                &r.blueprint
            ));
        }
    }
    #[test]
    fn ordering_reload_and_receipt_replay_are_deterministic() {
        let c = catalog();
        let cv = changed(|v| {
            v["learning_by_doing"].as_array_mut().unwrap().reverse();
            v["reverse_engineering"].as_array_mut().unwrap().reverse();
        })
        .unwrap();
        assert_eq!(
            serde_json::to_vec(&c).unwrap(),
            serde_json::to_vec(&cv).unwrap()
        );
        let mut a = LocalPractice::new(holder());
        let mut b = LocalPractice::new(holder());
        for id in [8, 1, 4] {
            a.repair(&c, &receipt(id)).unwrap();
        }
        for id in [1, 4, 8] {
            b.repair(&c, &receipt(id)).unwrap();
        }
        let before = serde_json::to_vec(&a).unwrap();
        assert_eq!(before, serde_json::to_vec(&b).unwrap());
        let mut restored: LocalPractice = serde_json::from_slice(&before).unwrap();
        assert!(restored.repair(&cv, &receipt(4)).unwrap().1.is_none());
        assert_eq!(serde_json::to_vec(&restored).unwrap(), before);
    }
}
