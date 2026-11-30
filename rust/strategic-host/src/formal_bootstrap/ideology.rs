//! Read-only 1900 ideology priors. Load explicitly once and retain the catalogue.
//! No simulation ticks, AI decisions, administrative state or save fields change.
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

const DATA: &[u8] = include_bytes!("../../../../data/world_map/historical/ideologies_1900.json");
const POLITIES: &[u8] = include_bytes!("../../../../data/world_map/historical/political_units_1900.json");
const REGISTRY: &[u8] = include_bytes!("../../../../data/world_map/historical/admin_id_registry.json");
const TOTAL_BPS: u32 = 10_000;

/// This order also breaks ties, independently of JSON/object iteration order.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Ideology { Conservative, Liberal, Nationalist, Socialist, Militarist }

impl Ideology {
    pub fn label(self) -> &'static str {
        match self {
            Self::Conservative => "保守主义",
            Self::Liberal => "自由主义",
            Self::Nationalist => "民族主义",
            Self::Socialist => "社会主义",
            Self::Militarist => "军国主义",
        }
    }
}

pub const IDEOLOGIES: [Ideology; 5] = [
    Ideology::Conservative, Ideology::Liberal, Ideology::Nationalist,
    Ideology::Socialist, Ideology::Militarist,
];

/// Only validated catalogue rows are exposed. Values remain exact integer bps.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Distribution {
    conservative: u16,
    liberal: u16,
    nationalist: u16,
    socialist: u16,
    militarist: u16,
}

impl Distribution {
    pub fn basis_points(self) -> [u16; 5] {
        [self.conservative, self.liberal, self.nationalist, self.socialist, self.militarist]
    }

    /// Unit-sum shares in IDEOLOGIES order; invalid input is rejected, never repaired.
    pub fn normalized(self) -> [f64; 5] {
        self.basis_points().map(|bps| f64::from(bps) / f64::from(TOTAL_BPS))
    }

    pub fn dominant(self) -> Ideology {
        let values = self.basis_points();
        let mut winner = 0;
        for index in 1..values.len() {
            if values[index] > values[winner] { winner = index; }
        }
        IDEOLOGIES[winner]
    }

    fn validate(self, id: &str) -> io::Result<()> {
        let values = self.basis_points();
        if values.iter().any(|&v| u32::from(v) > TOTAL_BPS)
            || values.iter().map(|&v| u32::from(v)).sum::<u32>() != TOTAL_BPS
        {
            return Err(invalid(format!("ideology distribution must sum to 10000 bps: {id}")));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MatchLevel { PolityDefault, DistrictOverride }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IdeologyProfile {
    pub distribution: Distribution,
    pub dominant: Ideology,
    pub match_level: MatchLevel,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    polity_id: String,
    #[serde(default)]
    district_id: Option<String>,
    name_zh: String,
    bps: Distribution,
    rationale: String,
    source_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    schema_version: u8,
    snapshot_date: String,
    metadata: serde_json::Value,
    polity_defaults: Vec<Row>,
    district_overrides: Vec<Row>,
}

/// Independent of WorldBootstrap::load, so callers do not load population/map assets.
/// The catalogue is not serialized into world saves.
pub struct IdeologyCatalog {
    defaults: BTreeMap<String, Distribution>,
    overrides: BTreeMap<String, (String, Distribution)>,
}

impl IdeologyCatalog {
    pub fn load() -> io::Result<Self> { Self::decode(DATA) }

    pub fn polity_ids(&self) -> impl Iterator<Item = &str> {
        self.defaults.keys().map(String::as_str)
    }

    pub fn district_override_count(&self) -> usize { self.overrides.len() }

    /// Exact district match within the requested polity, otherwise its baseline.
    /// Unknown polity => None. Empty/unknown district => baseline. No parent walk.
    /// Accepts raw polity IDs or the formal runtime's `state:` prefix.
    pub fn query(&self, polity_id: &str, district_id: &str) -> Option<IdeologyProfile> {
        let polity = polity_id.strip_prefix("state:").unwrap_or(polity_id);
        let default = *self.defaults.get(polity)?;
        let (distribution, match_level) = self.overrides.get(district_id)
            .filter(|(owner, _)| owner == polity)
            .map(|(_, value)| (*value, MatchLevel::DistrictOverride))
            .unwrap_or((default, MatchLevel::PolityDefault));
        Some(IdeologyProfile { distribution, dominant: distribution.dominant(), match_level })
    }

    fn decode(bytes: &[u8]) -> io::Result<Self> {
        let file: File = serde_json::from_slice(bytes)?;
        if file.schema_version != 1 || file.snapshot_date != "1900-01-01" {
            return Err(invalid("unsupported ideology snapshot or schema"));
        }
        let sovereigns = sovereign_ids()?;
        let registry: BTreeMap<String, u16> = serde_json::from_slice(REGISTRY)?;
        let sources = file.metadata.get("sources").and_then(serde_json::Value::as_object)
            .ok_or_else(|| invalid("ideology metadata has no sources"))?;
        let check = |row: &Row| -> io::Result<()> {
            if !sovereigns.contains(&row.polity_id) {
                return Err(invalid(format!("unknown/non-sovereign ideology polity: {}", row.polity_id)));
            }
            if row.name_zh.trim().is_empty() || row.rationale.trim().is_empty()
                || row.source_ids.is_empty() || row.source_ids.iter().any(|s| !sources.contains_key(s))
            {
                return Err(invalid(format!("missing ideology provenance: {}", row.polity_id)));
            }
            row.bps.validate(row.district_id.as_deref().unwrap_or(&row.polity_id))
        };
        let mut defaults = BTreeMap::new();
        for row in file.polity_defaults {
            check(&row)?;
            if row.district_id.is_some() || defaults.insert(row.polity_id.clone(), row.bps).is_some() {
                return Err(invalid(format!("invalid/duplicate ideology baseline: {}", row.polity_id)));
            }
        }
        if defaults.len() != 53 || defaults.keys().cloned().collect::<BTreeSet<_>>() != sovereigns {
            return Err(invalid("ideology baselines must cover exactly the 53 active sovereigns"));
        }
        let mut overrides = BTreeMap::new();
        for row in file.district_overrides {
            check(&row)?;
            let district = row.district_id.ok_or_else(|| invalid("ideology override lacks district_id"))?;
            if !registry.get(&district).is_some_and(|&id| id != 0) {
                return Err(invalid(format!("unregistered ideology district: {district}")));
            }
            if overrides.insert(district.clone(), (row.polity_id, row.bps)).is_some() {
                return Err(invalid(format!("duplicate ideology district: {district}")));
            }
        }
        if !(40..=80).contains(&overrides.len()) {
            return Err(invalid("ideology opening requires 40–80 district overrides"));
        }
        Ok(Self { defaults, overrides })
    }
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn sovereign_ids() -> io::Result<BTreeSet<String>> {
    #[derive(Deserialize)]
    struct Polity { id: String, relationship: String, valid_from: String, valid_to: String }
    #[derive(Deserialize)]
    struct PoliticalFile { units: Vec<Polity> }
    let file: PoliticalFile = serde_json::from_slice(POLITIES)?;
    Ok(file.units.into_iter().filter(|p| p.relationship == "independent_state"
        && p.valid_from.as_str() <= "1900-01-01" && p.valid_to.as_str() >= "1900-01-01")
        .map(|p| p.id).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::{fs, path::PathBuf};

    fn fixture(name: &str) -> Value {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        serde_json::from_slice(&fs::read(root.join(name)).unwrap()).unwrap()
    }

    fn changed(edit: impl FnOnce(&mut Value)) -> io::Result<IdeologyCatalog> {
        let mut value: Value = serde_json::from_slice(DATA).unwrap();
        edit(&mut value);
        IdeologyCatalog::decode(&serde_json::to_vec(&value).unwrap())
    }

    #[test]
    fn ideology_all_53_sovereigns_have_conserved_nonnegative_baselines() {
        let catalog = IdeologyCatalog::load().unwrap();
        let sovereigns = sovereign_ids().unwrap();
        assert_eq!(sovereigns.len(), 53);
        assert_eq!(catalog.polity_ids().collect::<BTreeSet<_>>(), sovereigns.iter().map(String::as_str).collect());
        for polity in sovereigns {
            let row = catalog.query(&polity, "").unwrap();
            assert_eq!(row.match_level, MatchLevel::PolityDefault);
            assert_eq!(row.distribution.basis_points().iter().map(|&v| u32::from(v)).sum::<u32>(), TOTAL_BPS);
            assert!((row.distribution.normalized().iter().sum::<f64>() - 1.).abs() < 1e-12);
        }
    }

    #[test]
    fn ideology_every_override_has_registered_id_and_correct_historical_owner() {
        let catalog = IdeologyCatalog::load().unwrap();
        let mut owners = BTreeMap::new();
        for name in ["britain_historic_counties_identity.json", "france_administrative_identity_1900.json",
            "german_administration_1900_identity.json", "russian_empire_1897_identity.json"]
        {
            let file = fixture(&format!("data/world_map/historical/{name}"));
            for row in file["units"].as_array().unwrap() {
                owners.insert(row["id"].as_str().unwrap().to_owned(),
                    row["polity_id"].as_str().unwrap().trim_start_matches("state:").to_owned());
            }
        }
        let global = fixture("data/world_map/historical/global_admin2_1900.json");
        for row in global["regions"].as_array().unwrap() {
            owners.insert(row["id"].as_str().unwrap().into(), row["polity"].as_str().unwrap().into());
        }
        let qing = fixture("data/world_map/historical/qing_admin2_reference.json");
        for row in qing.as_array().unwrap() {
            owners.insert(format!("administrative_region:qing_reference_{}", row["id"].as_str().unwrap()), "qing_empire".into());
        }
        let registry: BTreeMap<String, u16> = serde_json::from_slice(REGISTRY).unwrap();
        assert_eq!(catalog.district_override_count(), 64);
        for (district, (polity, value)) in &catalog.overrides {
            assert!(registry[district] > 0, "{district}");
            assert_eq!(owners.get(district), Some(polity), "{district}");
            value.validate(district).unwrap();
            let row = catalog.query(polity, district).unwrap();
            assert_eq!(row.distribution, *value);
            assert_eq!(row.match_level, MatchLevel::DistrictOverride);
            assert!((row.distribution.normalized().iter().sum::<f64>() - 1.).abs() < 1e-12);
        }
    }

    #[test]
    fn ideology_query_priority_fallback_prefix_and_cross_polity_isolation() {
        let catalog = IdeologyCatalog::load().unwrap();
        let ireland = "administrative_region:uk_constituent_ireland";
        assert_eq!(catalog.query("british_isles_1900", ireland).unwrap().dominant, Ideology::Nationalist);
        assert_eq!(catalog.query("state:british_isles_1900", ireland), catalog.query("british_isles_1900", ireland));
        let french = catalog.query("country_fra", "").unwrap();
        assert_eq!(catalog.query("country_fra", ireland), Some(french));
        assert_eq!(catalog.query("country_fra", "unknown"), Some(french));
        // A registered district with no override also falls back.
        assert_eq!(catalog.query("country_fra", "administrative_region:france_ain"), Some(french));
        assert_eq!(catalog.query("unknown", ireland), None);
        assert_eq!(catalog.query("dominion_of_canada", ""), None);
    }

    #[test]
    fn ideology_rejects_invalid_bps_instead_of_silently_normalizing() {
        for value in [json!(-1), json!(0.5), json!(true), json!(10001), json!(65535), json!(null)] {
            assert!(changed(|v| v["polity_defaults"][0]["bps"]["conservative"] = value).is_err());
        }
        assert!(changed(|v| v["district_overrides"][0]["bps"]["liberal"] = json!(0)).is_err());
        assert!(changed(|v| {v["polity_defaults"][0]["bps"].as_object_mut().unwrap().remove("liberal");}).is_err());
        assert!(changed(|v| v["polity_defaults"][0]["bps"]["extra"] = json!(0)).is_err());
    }

    #[test]
    fn ideology_rejects_missing_duplicate_unknown_and_wrong_snapshot_records() {
        assert!(changed(|v| {v["polity_defaults"].as_array_mut().unwrap().pop();}).is_err());
        assert!(changed(|v| v["polity_defaults"][1] = v["polity_defaults"][0].clone()).is_err());
        assert!(changed(|v| v["polity_defaults"][0]["polity_id"] = json!("not_a_polity")).is_err());
        assert!(changed(|v| v["district_overrides"][1] = v["district_overrides"][0].clone()).is_err());
        assert!(changed(|v| v["district_overrides"][0]["district_id"] = json!("invented_district")).is_err());
        assert!(changed(|v| v["district_overrides"][0]["polity_id"] = json!("dominion_of_canada")).is_err());
        assert!(changed(|v| v["snapshot_date"] = json!("1901-01-01")).is_err());
    }

    #[test]
    fn ideology_tied_dominant_uses_documented_order() {
        let distribution: Distribution = serde_json::from_value(json!({
            "conservative": 2000, "liberal": 2000, "nationalist": 2000,
            "socialist": 2000, "militarist": 2000
        })).unwrap();
        assert_eq!(distribution.dominant(), Ideology::Conservative);
    }

    #[test]
    fn ideology_policy_mapping_preserves_existing_five_axis_reference_values() {
        let value: Value = serde_json::from_slice(DATA).unwrap();
        let politics = fixture("data/vnext/politics/state_politics_1900.json");
        let mapping = value["metadata"]["policy_reference_mapping"].as_object().unwrap();
        for row in mapping.values() {
            let force = politics["forces"].as_array().unwrap().iter()
                .find(|f| f["kind"] == row["reference_force_kind"]).unwrap();
            for axis in ["trade", "tax", "labor", "social_spending", "public_order"] {
                assert_eq!(row["policy_preferences"][axis].as_f64(), force["policy_preferences"][axis].as_f64());
            }
            assert_eq!(row["policy_preferences"].as_object().unwrap().len(), 5);
        }
    }
}
