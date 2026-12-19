//! Read-only Chinese copy for already-confirmed milestones. Rendering does not consume
//! comet events, publish stories, teach a process, or change any world state.
use super::milestones::{Category, CometColor, MilestoneCatalog};
use serde::Deserialize;
use std::collections::BTreeMap;

const COPY: &str = include_str!("../../../../data/tech_v2/milestone_chronicles_zh.json");
const COUNT: usize = 17;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u16,
    chronicles: Vec<Template>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    pub milestone_id: String,
    pub color: CometColor,
    pub comet_title: String,
    pub chronicle: String,
    pub press: String,
}

pub type Catalog = BTreeMap<String, Template>;

/// The calendar year and names are those of the actual origin, not historical defaults.
#[derive(Clone, Copy)]
pub struct OriginNames<'a> {
    pub year: i32,
    pub city: &'a str,
    pub polity: &'a str,
    pub org: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Rendered {
    pub comet_title: String,
    pub color: CometColor,
    pub chronicle: String,
    pub press: String,
}

fn substitute(s: &str, names: OriginNames<'_>) -> Result<String, String> {
    let mut rest = s;
    let mut result = String::with_capacity(s.len());
    while let Some(at) = rest.find(['{', '}']) {
        result.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with('}') {
            return Err("unmatched closing brace".into());
        }
        let end = rest.find('}').ok_or("unclosed placeholder")?;
        let year = names.year.to_string();
        let value = match &rest[1..end] {
            "year" => year.as_str(),
            "city" => names.city,
            "polity" => names.polity,
            "org" => names.org,
            key => return Err(format!("unknown placeholder {{{key}}}")),
        };
        if value.trim().is_empty() || value.contains(['{', '}']) || value.chars().any(char::is_control) {
            return Err("invalid origin name".into());
        }
        result.push_str(value);
        rest = &rest[end + 1..];
    }
    result.push_str(rest);
    Ok(result)
}

impl Template {
    pub fn render(&self, names: OriginNames<'_>) -> Result<Rendered, String> {
        let title = substitute(&self.comet_title, names)?;
        let chronicle = substitute(&self.chronicle, names)?;
        let press = substitute(&self.press, names)?;
        if title.trim().is_empty() || title.chars().count() > 16 {
            return Err(format!("{}: title out of range", self.milestone_id));
        }
        if !(60..=120).contains(&chronicle.chars().count()) || press.trim().is_empty() {
            return Err(format!("{}: invalid summary length or empty press copy", self.milestone_id));
        }
        Ok(Rendered { comet_title: title, color: self.color, chronicle, press })
    }
}

pub fn load() -> Result<Catalog, String> {
    parse(COPY, &MilestoneCatalog::historical()?)
}

pub fn parse(source: &str, milestones: &MilestoneCatalog) -> Result<Catalog, String> {
    let file: File = serde_json::from_str(source).map_err(|e| e.to_string())?;
    if file.version != 1 || file.chronicles.len() != COUNT || milestones.definitions().len() != COUNT {
        return Err("unsupported copy version or milestone count".into());
    }
    let mut entries = Catalog::new();
    for row in file.chronicles {
        let id = row.milestone_id.clone();
        if entries.insert(id.clone(), row).is_some() {
            return Err(format!("duplicate copy: {id}"));
        }
    }
    for definition in milestones.definitions() {
        let row = entries.get(&definition.id).ok_or_else(|| format!("missing copy: {}", definition.id))?;
        let expected = match definition.category {
            Category::IndustryEnergy | Category::TransportCommunication => CometColor::Gold,
            Category::Warfare => CometColor::Iron,
            Category::InstitutionsIdeas => CometColor::Red,
        };
        if row.color != expected {
            return Err(format!("wrong color: {}", definition.id));
        }
        // Check syntax and bounds even if a template has not yet been requested for display.
        row.render(OriginNames { year: 1, city: "城", polity: "国", org: "局" })?;
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::milestones::{MilestoneObserver, Observation, Origin};
    use serde_json::{Value, json};
    use std::collections::BTreeSet;

    const EAST: OriginNames<'_> = OriginNames { year: 1907, city: "苏州", polity: "清朝", org: "苏州织造局" };
    const WEST: OriginNames<'_> = OriginNames { year: 1919, city: "芝加哥", polity: "美国", org: "市政公用事业委员会" };
    const LONG: OriginNames<'_> = OriginNames {
        year: 1928, city: "布宜诺斯艾利斯", polity: "阿根廷共和国", org: "布宜诺斯艾利斯市公共事业委员会",
    };

    fn edited(f: impl FnOnce(&mut Value)) -> String {
        let mut json: Value = serde_json::from_str(COPY).unwrap();
        f(&mut json);
        json.to_string()
    }

    #[test]
    fn seventeen_ids_match_exactly() {
        let catalog = MilestoneCatalog::historical().unwrap();
        let source: BTreeSet<_> = catalog.definitions().map(|d| d.id.clone()).collect();
        let copy: BTreeSet<_> = load().unwrap().into_keys().collect();
        assert_eq!(copy.len(), 17);
        assert_eq!(source, copy);
    }

    #[test]
    fn colors_match_actual_comets_not_just_a_second_lookup() {
        let catalog = MilestoneCatalog::historical().unwrap();
        let copy = load().unwrap();
        for def in catalog.definitions() {
            let obs = Observation { origin: Origin { site_id: "site".into(), longitude_e6: 0, latitude_e6: 0 },
                subject_id: "issuer".into(), fact: def.requires.clone() };
            let mut observer = MilestoneObserver::default();
            let first = observer.close_day(1, std::slice::from_ref(&obs), &catalog).unwrap();
            assert_eq!(first.comets.len(), 1, "{}", def.id);
            assert_eq!(first.comets[0].color, copy[&def.id].color);
            assert!(observer.close_day(2, &[obs], &catalog).unwrap().comets.is_empty());
        }
    }

    #[test]
    fn dynamic_origins_leave_no_braces_or_other_cities_behind() {
        for row in load().unwrap().values() {
            for names in [EAST, WEST, LONG] {
                let result = row.render(names).unwrap();
                assert!(result.chronicle.contains(names.org));
                assert!(result.chronicle.contains(names.city));
                assert!(result.chronicle.contains(names.polity));
                assert!(result.chronicle.contains(&format!("{}年", names.year)));
                assert!(result.press.contains(names.city));
                let combined = format!("{}{}{}", result.comet_title, result.chronicle, result.press);
                assert!(!combined.contains(['{', '}']));
                for other in [EAST, WEST, LONG] {
                    if other.city != names.city {
                        assert!(!combined.contains(other.city));
                        assert!(!combined.contains(other.polity));
                        assert!(!combined.contains(other.org));
                        assert!(!combined.contains(&other.year.to_string()));
                    }
                }
                assert_eq!(result, row.render(names).unwrap());
            }
        }
    }

    #[test]
    fn unicode_limits_apply_to_templates_and_rendered_copy() {
        for row in load().unwrap().values() {
            assert!((1..=16).contains(&row.comet_title.chars().count()));
            assert!((60..=120).contains(&row.chronicle.chars().count()));
            for names in [EAST, WEST, LONG] {
                let r = row.render(names).unwrap();
                assert!((1..=16).contains(&r.comet_title.chars().count()));
                assert!((60..=120).contains(&r.chronicle.chars().count()));
            }
        }
    }

    #[test]
    fn missing_duplicate_extra_and_recolored_entries_fail_closed() {
        let catalog = MilestoneCatalog::historical().unwrap();
        for source in [
            edited(|v| { v["chronicles"].as_array_mut().unwrap().pop(); }),
            edited(|v| { v["chronicles"][1]["milestone_id"] = v["chronicles"][0]["milestone_id"].clone(); }),
            edited(|v| { v["chronicles"][1]["milestone_id"] = json!("nonexistent"); }),
            edited(|v| { v["chronicles"][0]["color"] = json!("Iron"); }),
            edited(|v| { v["chronicles"][0]["historical_basis"] = json!("no"); }),
        ] {
            assert!(parse(&source, &catalog).is_err());
        }
    }

    #[test]
    fn unknown_open_nested_and_dangling_placeholders_are_errors() {
        for bad in ["{date}", "{city", "{p{city}}", "城}", "{}"] {
            assert!(substitute(bad, EAST).is_err(), "{bad}");
        }
        assert_eq!(substitute("{city}与{city}", EAST).unwrap(), "苏州与苏州");
        assert!(substitute("{city}", OriginNames { city: "{org}", ..EAST }).is_err());
        assert!(substitute("{org}", OriginNames { org: "  ", ..EAST }).is_err());
    }

    #[test]
    fn excessive_title_and_truncated_summary_cannot_pass() {
        let catalog = MilestoneCatalog::historical().unwrap();
        for source in [
            edited(|v| { v["chronicles"][0]["comet_title"] = json!("城".repeat(17)); }),
            edited(|v| { v["chronicles"][0]["chronicle"] = json!("城".repeat(59)); }),
            edited(|v| { v["chronicles"][0]["chronicle"] = json!("城".repeat(121)); }),
            edited(|v| { v["chronicles"][0]["press"] = json!("  "); }),
        ] {
            assert!(parse(&source, &catalog).is_err());
        }
    }
}
