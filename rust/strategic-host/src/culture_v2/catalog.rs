//! Deterministic, opt-in demand priors, not national or individual attributes.
//! Raw census labels are preserved: a generic label is not evidence of a sect.
use serde::{
    de::{Error as DeError, MapAccess, Visitor},
    Deserialize, Deserializer, Serialize,
};
use std::collections::{BTreeMap, BTreeSet};

const OPENING: &str = include_str!("../../../../data/culture_v2/spheres_faiths_1900.json");
const GOODS: &str = include_str!("../../../../data/alpha/commodity_market_1900.json");
const POLITIES: &str =
    include_str!("../../../../data/world_map/historical/political_units_1900.json");
const SPHERES: [&str; 18] = [
    "british_dominions",
    "francophone_west",
    "germanic_central",
    "nordic",
    "mediterranean_south",
    "east_slavic",
    "central_east_balkans",
    "north_american",
    "latin_american",
    "north_china",
    "south_china_diaspora",
    "inner_asian",
    "meiji_japan",
    "korean_peninsula",
    "south_asian",
    "southeast_asian",
    "mena_bazaar",
    "subsaharan",
];
const FAITHS: [&str; 14] = [
    "roman_catholic",
    "eastern_orthodox",
    "mainline_protestant",
    "revival_temperance",
    "sunni",
    "shia",
    "sufi_orders",
    "judaism",
    "hindu",
    "theravada",
    "chinese_ritual",
    "shinto",
    "sikh",
    "local_and_secular",
];
const NEUTRAL: u16 = 10_000;

// serde_json's default map quietly keeps the last repeated JSON key.
// Reject duplicate IDs at every keyed level (including matrix cells).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
struct Index<T>(BTreeMap<String, T>);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Index<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Index<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an object with unique keys")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut m: M) -> Result<Self::Value, M::Error> {
                let mut out = BTreeMap::new();
                while let Some((k, v)) = m.next_entry::<String, T>()? {
                    if out.contains_key(&k) {
                        return Err(M::Error::custom(format!("duplicate key: {k}")));
                    }
                    out.insert(k, v);
                }
                Ok(Index(out))
            }
        }
        d.deserialize_map(V(std::marker::PhantomData))
    }
}
#[derive(Debug, Clone, Copy, PartialOrd, Ord, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Practice {
    Observant,
    Ritual,
    Fast,
    PermittedFastDay,
}
#[derive(Debug, Clone, Copy, PartialOrd, Ord, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum AppliesTo {
    WholeGood,
    Pork,
    Beef,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeatSource {
    Unknown,
    Pork,
    Beef,
    Other,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DietaryCheck {
    NoListedRestriction,
    Excluded,
    NeedsSource,
}
/// Observed census counts and residual unknown; raw labels, not exclusive household identities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CensusView {
    pub rows: Vec<CensusEntry>,
    pub unknown: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Weight {
    commodity: String,
    weight_bp: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    practice: Option<Practice>,
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    commodity: String,
    applies_to: AppliesTo,
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub label: String,
    pub polity_examples: Vec<String>,
    weights: Vec<Weight>,
    dietary_rules: Vec<Rule>,
}
type Matrix = Index<Index<u16>>;
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Data {
    schema_version: u16,
    year: u16,
    spheres: Index<Profile>,
    faiths: Index<Profile>,
    sphere_affinity: Matrix,
    faith_affinity: Matrix,
    census_faith_labels: Index<Option<String>>,
}
#[derive(Deserialize)]
struct Commodity {
    commodity_id: String,
}
#[derive(Deserialize)]
struct Market {
    commodities: Vec<Commodity>,
}
#[derive(Deserialize)]
struct Unit {
    id: String,
    valid_from: String,
    valid_to: String,
}
#[derive(Deserialize)]
struct Polities {
    units: Vec<Unit>,
}
#[derive(Debug, Clone)]
pub struct Catalog {
    data: Data,
    goods: BTreeSet<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CensusEntry {
    pub label: String,
    pub faith: Option<String>,
    pub count: u64,
}
impl Catalog {
    pub fn opening_1900() -> Result<Self, String> {
        Self::from_json(OPENING)
    }
    pub fn from_json(json: &str) -> Result<Self, String> {
        let mut d: Data = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if (d.schema_version, d.year) != (1, 1900) {
            return Err("not v1 opening 1900".into());
        }
        let market: Market = serde_json::from_str(GOODS).map_err(|e| e.to_string())?;
        let n = market.commodities.len();
        let goods: BTreeSet<_> = market
            .commodities
            .into_iter()
            .map(|c| c.commodity_id)
            .collect();
        if n != 67 || goods.len() != n {
            return Err("invalid 67-good catalog".into());
        }
        let p: Polities = serde_json::from_str(POLITIES).map_err(|e| e.to_string())?;
        let ids: BTreeSet<_> = p
            .units
            .into_iter()
            .filter(|u| {
                u.valid_from.as_str() <= "1900-01-01"
                    && (u.valid_to.is_empty() || u.valid_to.as_str() >= "1900-01-01")
            })
            .map(|u| u.id)
            .collect();
        validate_group(&mut d.spheres, &SPHERES, &goods, &ids, false)?;
        validate_group(&mut d.faiths, &FAITHS, &goods, &ids, true)?;
        validate_matrix(&d.sphere_affinity, &SPHERES)?;
        validate_matrix(&d.faith_affinity, &FAITHS)?;
        if d.census_faith_labels.0.len() != 87
            || d.census_faith_labels.0.iter().any(|(k, v)| {
                k.trim().is_empty() || v.as_ref().map_or(false, |id| !d.faiths.0.contains_key(id))
            })
        {
            return Err("incomplete or invalid v42 census concordance".into());
        }
        Ok(Self { data: d, goods })
    }
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(&self.data)
    }
    pub fn spheres(&self) -> &BTreeMap<String, Profile> {
        &self.data.spheres.0
    }
    pub fn faiths(&self) -> &BTreeMap<String, Profile> {
        &self.data.faiths.0
    }
    pub fn sphere_affinity_bp(&self, a: &str, b: &str) -> Option<u16> {
        lookup(&self.data.sphere_affinity, a, b)
    }
    pub fn faith_affinity_bp(&self, a: &str, b: &str) -> Option<u16> {
        lookup(&self.data.faith_affinity, a, b)
    }
    pub fn sphere_weight_bp(&self, id: &str, good: &str) -> Option<u16> {
        self.weight(self.spheres().get(id)?, good, None)
    }
    /// None for practice means no known observance, not that the faith forces compliance.
    pub fn faith_weight_bp(&self, id: &str, good: &str, practice: Option<Practice>) -> Option<u16> {
        let p = self.faiths().get(id)?;
        if practice == Some(Practice::Observant)
            && p.dietary_rules
                .iter()
                .any(|r| r.commodity == good && r.applies_to == AppliesTo::WholeGood)
        {
            return Some(0);
        }
        self.weight(p, good, practice)
    }
    fn weight(&self, p: &Profile, good: &str, context: Option<Practice>) -> Option<u16> {
        self.goods.contains(good).then(|| {
            p.weights
                .iter()
                .find(|w| w.commodity == good && w.practice == context)
                .map_or(NEUTRAL, |w| w.weight_bp)
        })
    }
    /// Apply only for an explicitly selected rule; no nation => religion inference.
    /// This is a veto on a tagged lot, not a certification of other lots. The
    /// caller must exclude a vetoed lot even when its coarse demand weight is positive.
    pub fn dietary_check(
        &self,
        faith: &str,
        adheres: bool,
        commodity: &str,
        source: MeatSource,
    ) -> Option<DietaryCheck> {
        let p = self.faiths().get(faith)?;
        if !self.goods.contains(commodity) {
            return None;
        }
        let mut result = DietaryCheck::NoListedRestriction;
        if adheres {
            for r in p.dietary_rules.iter().filter(|r| r.commodity == commodity) {
                match (r.applies_to, source) {
                    (AppliesTo::WholeGood, _)
                    | (AppliesTo::Pork, MeatSource::Pork)
                    | (AppliesTo::Beef, MeatSource::Beef) => return Some(DietaryCheck::Excluded),
                    (_, MeatSource::Unknown) => result = DietaryCheck::NeedsSource,
                    _ => (),
                }
            }
        }
        Some(result)
    }
    /// Preserve every source label/count, including conflated and unclassified groups.
    /// Does not turn denominations into evidence of specific household practices.
    pub fn census_view(&self, counts: &BTreeMap<String, u64>, unknown: u64) -> CensusView {
        CensusView {
            unknown,
            rows: counts
                .iter()
                .map(|(label, count)| CensusEntry {
                    label: label.clone(),
                    faith: self
                        .data
                        .census_faith_labels
                        .0
                        .get(label)
                        .cloned()
                        .flatten(),
                    count: *count,
                })
                .collect(),
        }
    }
}
fn lookup(m: &Matrix, a: &str, b: &str) -> Option<u16> {
    m.0.get(a)?.0.get(b).copied()
}
fn keys<T>(index: &Index<T>, ids: &[&str]) -> bool {
    index.0.len() == ids.len() && ids.iter().all(|id| index.0.contains_key(*id))
}
fn validate_matrix(m: &Matrix, ids: &[&str]) -> Result<(), String> {
    if !keys(m, ids) {
        return Err("invalid matrix row IDs".into());
    }
    for (a, row) in &m.0 {
        if !keys(row, ids) {
            return Err(format!("invalid matrix columns: {a}"));
        }
        for (b, &n) in &row.0 {
            if n > NEUTRAL || (a == b && n != NEUTRAL) || lookup(m, b, a) != Some(n) {
                return Err(format!("invalid affinity: {a}/{b}"));
            }
        }
    }
    Ok(())
}
fn validate_group(
    ix: &mut Index<Profile>,
    ids: &[&str],
    goods: &BTreeSet<String>,
    units: &BTreeSet<String>,
    faith: bool,
) -> Result<(), String> {
    if !keys(ix, ids) {
        return Err("unexpected profile IDs or missing profiles".into());
    }
    for (id, p) in &mut ix.0 {
        p.polity_examples.sort();
        p.weights
            .sort_by(|a, b| (a.practice, &a.commodity).cmp(&(b.practice, &b.commodity)));
        p.dietary_rules
            .sort_by(|a, b| (&a.commodity, a.applies_to).cmp(&(&b.commodity, b.applies_to)));
        if p.label.trim().is_empty()
            || p.polity_examples.is_empty()
            || p.polity_examples.iter().any(|u| !units.contains(u))
            || p.polity_examples.windows(2).any(|w| w[0] == w[1])
        {
            return Err(format!("invalid 1900 population anchor: {id}"));
        }
        let mut seen = BTreeSet::new();
        for w in &p.weights {
            if !goods.contains(&w.commodity)
                || w.weight_bp > 30_000
                || w.practice.is_some() != faith
                || !seen.insert((w.practice, &w.commodity))
            {
                return Err(format!("invalid/duplicate weight in {id}: {}", w.commodity));
            }
        }
        let mut rules = BTreeSet::new();
        for r in &p.dietary_rules {
            if !faith
                || !goods.contains(&r.commodity)
                // Aggregate meat never proves the animal source. Only catalogue lots
                // specifically identified as alcohol or tobacco may be vetoed whole.
                || match r.applies_to {
                    AppliesTo::WholeGood => !matches!(
                        r.commodity.as_str(), "fine_wine_spirits" | "cigars" | "tobacco"
                    ),
                    AppliesTo::Pork | AppliesTo::Beef => r.commodity != "meat",
                }
                || !rules.insert((&r.commodity, r.applies_to))
            {
                return Err(format!("invalid dietary rule in {id}"));
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn catalog() -> Catalog {
        Catalog::opening_1900().expect("1900 catalog")
    }
    fn doc() -> Value {
        serde_json::from_str(OPENING).unwrap()
    }
    fn load(v: Value) -> Result<Catalog, String> {
        Catalog::from_json(&v.to_string())
    }

    #[test]
    fn opening_rules_are_exact_and_cannot_ban_all_meat_or_unrelated_goods() {
        let c = catalog();
        let (weights, rules) = c.spheres().values().chain(c.faiths().values())
            .fold((0, 0), |(w, r), p| (w + p.weights.len(), r + p.dietary_rules.len()));
        assert_eq!((weights, rules, c.goods.len()), (120, 10, 67));
        for good in ["meat", "rice", "fish", "paper"] {
            let mut v = doc();
            v["faiths"]["sunni"]["dietary_rules"][0] =
                json!({"commodity": good, "applies_to": "whole_good"});
            assert!(load(v).is_err(), "{good}");
        }
    }

    #[test]
    fn culture_metadata_cannot_return_to_the_runtime_catalog() {
        for field in ["calibration", "sources", "historical_basis", "source", "citation",
                      "reference", "dev_note", "audit_note"] {
            let mut v = doc();
            v[field] = json!("editorial");
            assert!(load(v).is_err(), "{field}");
        }
        let mut v = doc();
        v["faiths"]["sunni"]["scope_note"] = json!("按原始普查");
        assert!(load(v).is_err());
        let c = catalog();
        for profile in c.spheres().values().chain(c.faiths().values()) {
            for forbidden in ["仅供参考", "模型估计", "待人工复核", "史实原型",
                              "按原始普查", "未强行细分", "按当年资料"] {
                assert!(!profile.label.contains(forbidden));
            }
        }
    }

    #[test]
    fn exact_named_architecture_and_goods() {
        let c = catalog();
        assert_eq!(
            (c.spheres().len(), c.faiths().len(), c.goods.len()),
            (18, 14, 67)
        );
        assert_eq!(c.spheres()["inner_asian"].label, "内亚草原、绿洲与雪域圈");
        assert_eq!(
            c.faiths()["local_and_secular"].label,
            "本土万物有灵与世俗反教权"
        );
    }
    #[test]
    fn replacement_id_with_same_cardinality_fails() {
        let mut v = doc();
        let x = v["spheres"]
            .as_object_mut()
            .unwrap()
            .remove("korean_peninsula")
            .unwrap();
        v["spheres"]["wrong_id"] = x;
        assert!(load(v).is_err());
        let mut v = doc();
        v["faiths"].as_object_mut().unwrap().remove("sufi_orders");
        assert!(load(v).is_err());
    }
    #[test]
    fn canonical_goods_only_in_weights_and_rules() {
        let mut v = doc();
        v["spheres"]["british_dominions"]["weights"][0]["commodity"] = json!("beer");
        assert!(load(v).is_err());
        let mut v = doc();
        v["faiths"]["sunni"]["dietary_rules"][0]["commodity"] = json!("pork");
        assert!(load(v).is_err());
    }
    #[test]
    fn negative_and_oversized_weights_fail() {
        for n in [-1, 30001] {
            let mut v = doc();
            v["spheres"]["north_china"]["weights"][0]["weight_bp"] = json!(n);
            assert!(load(v).is_err())
        }
    }
    #[test]
    fn same_size_crosswalk_with_wrong_target_fails() {
        let mut v = doc();
        v["census_faith_labels"]["Buddhist"] = json!("not_registered");
        assert!(load(v).is_err())
    }
    #[test]
    fn regional_baskets_and_neutral_defaults() {
        let c = catalog();
        for id in ["british_dominions", "south_china_diaspora", "meiji_japan"] {
            assert!(c.sphere_weight_bp(id, "tea").unwrap() > 10000)
        }
        for id in ["francophone_west", "latin_american", "mena_bazaar"] {
            assert!(c.sphere_weight_bp(id, "coffee").unwrap() > 10000)
        }
        assert_eq!(c.sphere_weight_bp("north_china", "machinery"), Some(10000));
        assert_eq!(c.sphere_weight_bp("north_china", "oolong_tea"), None);
    }
    #[test]
    fn tagged_meat_is_not_a_new_commodity_or_a_blanket_ban() {
        let c = catalog();
        for f in ["sunni", "shia", "sufi_orders", "judaism"] {
            assert_eq!(
                c.dietary_check(f, true, "meat", MeatSource::Pork),
                Some(DietaryCheck::Excluded)
            );
            assert_eq!(
                c.dietary_check(f, true, "meat", MeatSource::Unknown),
                Some(DietaryCheck::NeedsSource)
            );
            assert_eq!(
                c.dietary_check(f, true, "meat", MeatSource::Other),
                Some(DietaryCheck::NoListedRestriction)
            );
            assert_eq!(
                c.dietary_check(f, false, "meat", MeatSource::Pork),
                Some(DietaryCheck::NoListedRestriction)
            );
        }
        assert_eq!(
            c.dietary_check("hindu", true, "meat", MeatSource::Beef),
            Some(DietaryCheck::Excluded)
        );
    }
    #[test]
    fn religious_observance_is_opt_in() {
        let c = catalog();
        for (f, g) in [
            ("sunni", "fine_wine_spirits"),
            ("shia", "fine_wine_spirits"),
            ("sikh", "tobacco"),
            ("sikh", "cigars"),
        ] {
            assert_eq!(c.faith_weight_bp(f, g, None), Some(10000));
            assert_eq!(c.faith_weight_bp(f, g, Some(Practice::Observant)), Some(0));
        }
        assert_eq!(
            c.faith_weight_bp("hindu", "pulses", Some(Practice::Observant)),
            Some(16500)
        );
    }
    #[test]
    fn fasting_and_festival_adjust_only_the_named_context() {
        let c = catalog();
        assert_eq!(
            c.faith_weight_bp("roman_catholic", "fish", Some(Practice::Fast)),
            Some(12500)
        );
        assert_eq!(
            c.faith_weight_bp("roman_catholic", "fish", None),
            Some(10000)
        );
        assert_eq!(
            c.faith_weight_bp("eastern_orthodox", "fish", Some(Practice::Fast)),
            Some(10000)
        );
        assert_eq!(
            c.faith_weight_bp("eastern_orthodox", "fish", Some(Practice::PermittedFastDay)),
            Some(13000)
        );
        assert_eq!(
            c.faith_weight_bp("chinese_ritual", "paper", Some(Practice::Ritual)),
            Some(12000)
        );
    }
    #[test]
    fn both_matrices_cover_every_pair_and_have_valid_diagonals() {
        let c = catalog();
        for &a in &SPHERES {
            for &b in &SPHERES {
                let n = c.sphere_affinity_bp(a, b).unwrap();
                assert!(n <= 10000);
                assert_eq!(Some(n), c.sphere_affinity_bp(b, a));
                if a == b {
                    assert_eq!(n, 10000)
                }
            }
        }
        for &a in &FAITHS {
            for &b in &FAITHS {
                let n = c.faith_affinity_bp(a, b).unwrap();
                assert!(n <= 10000);
                assert_eq!(Some(n), c.faith_affinity_bp(b, a));
                if a == b {
                    assert_eq!(n, 10000)
                }
            }
        }
        assert_eq!(c.faith_affinity_bp("missing", "shinto"), None);
    }
    #[test]
    fn rejects_matrix_holes_asymmetry_and_out_of_range() {
        let mut v = doc();
        v["sphere_affinity"]["north_china"]
            .as_object_mut()
            .unwrap()
            .remove("inner_asian");
        assert!(load(v).is_err());
        for n in [9750, 10001, -1] {
            let mut v = doc();
            v["faith_affinity"]["judaism"]["sikh"] = json!(n);
            assert!(load(v).is_err())
        }
    }
    #[test]
    fn rejects_duplicate_object_keys_including_matrix_and_crosswalk() {
        for k in ["\"Animistic\":", "\"british_dominions\":"] {
            let bad = OPENING.replacen(k, &format!("{k}null,{k}"), 1);
            assert!(Catalog::from_json(&bad).is_err());
        }
        let mut v = doc();
        let w = v["spheres"]["meiji_japan"]["weights"][0].clone();
        v["spheres"]["meiji_japan"]["weights"]
            .as_array_mut()
            .unwrap()
            .push(w);
        assert!(load(v).is_err());
    }
    #[test]
    fn rejects_invalid_polity_or_source_filter_on_wrong_good() {
        let mut v = doc();
        v["faiths"]["shia"]["polity_examples"][0] = json!("fiction");
        assert!(load(v).is_err());
        let mut v = doc();
        v["faiths"]["judaism"]["dietary_rules"][0]["commodity"] = json!("rice");
        assert!(load(v).is_err());
    }
    #[test]
    fn canonical_round_trip_and_permutation_are_byte_identical() {
        let b = catalog().canonical_bytes().unwrap();
        let d = Catalog::from_json(std::str::from_utf8(&b).unwrap()).unwrap();
        assert_eq!(b, d.canonical_bytes().unwrap());
        let mut v = doc();
        v["spheres"]["north_china"]["weights"]
            .as_array_mut()
            .unwrap()
            .reverse();
        v["faiths"]["sunni"]["polity_examples"]
            .as_array_mut()
            .unwrap()
            .reverse();
        assert_eq!(b, load(v).unwrap().canonical_bytes().unwrap());
    }
    #[test]
    fn concordance_matches_entire_v42_snapshot_and_keeps_unresolved_people() {
        let snapshot: Value = serde_json::from_str(include_str!(
            "../../../../data/historical_population_1900/opening_social_v42.json"
        ))
        .unwrap();
        let c = catalog();
        let mut observed = BTreeSet::new();
        let mut checked_nsw = false;
        for r in snapshot["regions"].as_array().unwrap() {
            let rel = &r["marginal_distributions"]["religion"];
            if rel.is_null() {
                continue;
            }
            let counts: BTreeMap<String, u64> =
                serde_json::from_value(rel["counts"].clone()).unwrap();
            observed.extend(counts.keys().cloned());
            let unknown = rel["unknown"].as_u64().unwrap();
            let view = c.census_view(&counts, unknown);
            assert_eq!(
                view.rows.iter().map(|r| r.count).sum::<u64>() + view.unknown,
                r["opening_total"].as_u64().unwrap()
            );
            if r["unit_id"] == "abs_new_south_wales" {
                checked_nsw = true;
                assert_eq!(view.unknown, 103053);
                let buddhist = view.rows.iter().find(|r| r.label == "Buddhist").unwrap();
                assert_eq!((buddhist.count, &buddhist.faith), (3588, &None));
            }
        }
        assert!(checked_nsw);
        assert_eq!(
            observed,
            c.data.census_faith_labels.0.keys().cloned().collect()
        );
        assert_eq!(observed.len(), 87);
        for key in [
            "Muslim",
            "Muhammadans",
            "Buddhists",
            "Christian",
            "Non-Muslim",
        ] {
            assert_eq!(c.data.census_faith_labels.0[key], None)
        }
    }
}
