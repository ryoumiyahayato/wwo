//! Read-only presentation names. Machine identifiers and serialized state never pass
//! through this catalogue on the way back into the simulation.
use serde_json::Value;
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Clone, Default)]
struct Names {
    zh: String,
    en: String,
    fields: BTreeMap<String, String>,
}

#[derive(Default)]
struct Catalogue {
    entities: BTreeMap<String, BTreeMap<String, Names>>,
    enums: BTreeMap<String, BTreeMap<String, Names>>,
}

fn han(value: &str) -> bool {
    value.chars().any(|c| matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{20000}'..='\u{3134f}'))
}

/// Reject legacy labels on input, including names restored from older saves.
pub fn is_placeholder(value: &str) -> bool {
    value.trim().is_empty() || value.contains("未录") || value.contains("未记录")
        || value.contains("待复核") || value.starts_with("Unnamed ")
        || matches!(value.trim(), "未载明政体" | "未载明政区" | "未载明地点" | "未知地点" | "Unknown place")
}

/// Machine syntax, not a test for whether a historical proper name is English.
pub fn is_machine_id(value: &str) -> bool {
    value.contains('_') || value.contains("::") || [
        "state:", "place:", "reba:", "person:", "organization:", "firm:", "site:", "account:",
        "hub:", "water:", "landing:", "area:", "market:", "region:", "river:", "sea:",
        "reach:", "transfer:", "administrative_region:", "political_unit_fallback:",
        "army:", "fleet:", "cell:", "job:", "character-action:", "shipment:", "order:",
    ].iter().any(|prefix| value.starts_with(prefix))
}

/// Use for an existing core display field; long-tail places use `entity_or`.
pub fn safe_label<'a>(original: &'a str, english: bool, fallback: &'a str) -> &'a str {
    if !is_placeholder(original) && !is_machine_id(original) && (english || han(original)) {
        original
    } else { fallback }
}

fn string<'a>(row: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter().find_map(|key| row.get(*key).and_then(Value::as_str).filter(|s| !is_placeholder(s))).unwrap_or("")
}

fn json(source: &str) -> Value {
    serde_json::from_str(source).expect("bundled display-name source must be valid JSON")
}

pub fn opening_place_names() -> &'static BTreeMap<String, String> {
    static NAMES: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names: BTreeMap<String, String> =
            serde_json::from_str(include_str!("../../../data/character/prologue/place-names-zh.json"))
                .expect("invalid opening place translations");
        names.retain(|key, label| !is_placeholder(key) && !safe_label(label, false, "").is_empty());
        names
    })
}

fn slug(value: &str) -> String {
    // Matches transport::historical::key. Only creates lookup aliases; it never
    // changes the transport network or guesses names across national boundaries.
    let key = value.to_lowercase().split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty()).collect::<Vec<_>>().join("_");
    match key.as_str() {
        "saint_petersburg_petrograd" | "saint_petersburg" => "st_petersburg".into(),
        "constantinople" => "istanbul".into(), "calcutta" => "kolkata".into(),
        "canton" => "guangzhou".into(), "nanking" => "nanjing".into(),
        "hankow" => "hankou".into(), "christiania" => "oslo".into(),
        "saint_louis" => "st_louis".into(), _ => key,
    }
}

impl Catalogue {
    fn add(&mut self, kind: &str, id: &str, zh: &str, en: &str) {
        if id.is_empty() { return; }
        let row = self.entities.entry(kind.into()).or_default().entry(id.into()).or_default();
        if !safe_label(zh, false, "").is_empty() { row.zh = zh.into(); }
        if !han(en) && !safe_label(en, true, "").is_empty() { row.en = en.into(); }
    }

    fn rows(&mut self, source: &Value, list: &str, kind: &str, id_keys: &[&str]) {
        if let Some(rows) = source.get(list).and_then(Value::as_array) {
            for row in rows {
                self.add(kind, string(row, id_keys), string(row, &["name_zh", "display_name_zh", "name"]),
                    string(row, &["name_en", "source_name", "name"]));
            }
        }
    }

    fn alias(&mut self, kind: &str, id: &str, to_kind: &str, alias: String) {
        if let Some(row) = self.entities.get(kind).and_then(|rows| rows.get(id)).cloned() {
            let target = self.entities.entry(to_kind.into()).or_default().entry(alias).or_default();
            if target.zh.is_empty() { target.zh = row.zh; }
            if target.en.is_empty() { target.en = row.en; }
            for (key, value) in row.fields { target.fields.entry(key).or_insert(value); }
        }
    }

    fn place_aliases(&mut self, kind: &str, id: &str, node: &str) {
        self.alias(kind, id, "places", node.into());
        if let Some(base) = node.strip_prefix("hub:").or_else(|| node.strip_prefix("place:")) {
            for prefix in ["water", "landing"] {
                self.alias(kind, id, "places", format!("{prefix}:{base}"));
            }
        }
    }

    fn load() -> Self {
        let mut result = Self::default();
        let polities = json(include_str!("../../../data/world_map/historical/political_units_1900.json"));
        result.rows(&polities, "units", "political_units", &["id"]);
        if let Some(rows) = polities["units"].as_array() {
            for row in rows {
                result.add("capitals", string(row, &["id"]), string(&row["capital"], &["name_zh", "name"]),
                    string(&row["capital"], &["name"]));
            }
        }
        result.rows(&json(include_str!("../../../data/world_map/cities.json")), "cities", "places", &["id"]);
        result.rows(&json(include_str!("../../../data/world_map/ports.json")), "ports", "ports", &["id"]);
        result.rows(&json(include_str!("../../../data/world_map/shipping_routes.json")), "routes", "shipping_routes", &["id"]);
        result.rows(&json(include_str!("../../../data/world_map/historical/industrial_enterprises_1900.json")),
            "sites", "enterprises", &["key"]);
        // These historical lines are registered by their own opening modules,
        // outside industrial_enterprises_1900. Install both names before
        // deriving organization, firm, site and account aliases below.
        for (key, zh, original) in [
            ("akhverdov_grozny", "伊·阿·阿赫韦尔多夫公司", "И. А. Ахвердов и К°"),
            ("salin_solvay", "索尔维公司", "Solvay et Cie"),
            ("steaua_campina", "罗马尼亚之星公司", "Steaua Română"),
        ] {
            result.add("enterprises", key, zh, original);
        }
        result.rows(&json(include_str!("../../../data/world_map/historical/civic_organizations_1900.json")),
            "organizations", "civic_organizations", &["id"]);
        let market = json(include_str!("../../../data/alpha/commodity_market_1900.json"));
        result.rows(&market, "commodities", "commodities", &["commodity_id"]);
        result.rows(&market, "recipes", "recipes", &["recipe_id"]);
        let technologies = json(include_str!("../../../data/world_map/historical/tech_tree_1900.json"));
        if let Some(rows) = technologies["technologies"].as_object() {
            for (id, row) in rows {
                result.add("technologies", id, string(row, &["name_zh", "name"]), string(row, &["name_en"]));
            }
        }
        let offices = json(include_str!("../../../data/world_map/historical/government_offices_1900.json"));
        if let Some(rows) = offices["governments"].as_array() {
            for row in rows {
                result.add("organizations", string(row, &["organization"]), string(row, &["organization_name"]), "");
                if let Some(people) = row["members"].as_array() {
                    for person in people {
                        result.add("people", string(person, &["person"]), string(person, &["name_zh", "name"]),
                            string(person, &["name_en"]));
                    }
                }
            }
        }
        // Only the compact identity roster is loaded. Village catalogues and
        // polygon geometries are not duplicated in the display cache.
        let identities = json(include_str!("../../../data/alpha/historical_transport_network_1900/map_identities.json"));
        if let Some(rows) = identities["places"].as_array() {
            for row in rows {
                if let (Some(id), Some(en), Some(zh)) = (row[0].as_str(), row[1].as_str(), row[2].as_str()) {
                    result.add("places", id, zh, en);
                }
            }
        }
        for (id, zh) in opening_place_names() {
            result.add("places", id, zh, "");
        }
        // Explicit ID-bound translations override legacy names, never source IDs.
        let display = json(include_str!("../../../data/world_map/historical/display_names_zh.json"));
        if let Some(groups) = display["entities"].as_object() {
            for (kind, rows) in groups {
                if let Some(rows) = rows.as_object() {
                    for (id, row) in rows {
                        result.add(kind, id, string(row, &["name_zh", "title_zh"]), string(row, &["name_en"]));
                        if let Some(fields) = row.as_object() {
                            let entry = result.entities.get_mut(kind).unwrap().get_mut(id).unwrap();
                            entry.fields.extend(fields.iter().filter_map(|(key, value)|
                                value.as_str().filter(|text| !is_placeholder(text)).map(|text| (key.clone(), text.to_owned()))));
                        }
                    }
                }
            }
        }
        if let Some(groups) = display["enums"].as_object() {
            for (group, rows) in groups {
                if let Some(rows) = rows.as_object() {
                    for (id, zh) in rows {
                        if let Some(zh) = zh.as_str().filter(|value| han(value) && !is_placeholder(value)) {
                            result.enums.entry(group.clone()).or_default().insert(id.clone(), Names {
                                zh: zh.into(), en: words(id), fields: BTreeMap::new(),
                            });
                        }
                    }
                }
            }
        }
        for (group, id, zh, en) in EXTRA_LABELS {
            result.enums.entry((*group).into()).or_default().entry((*id).into()).or_insert_with(|| Names {
                zh: (*zh).into(), en: (*en).into(), fields: BTreeMap::new(),
            });
        }
        // Runtime wrappers are aliases only. The catalogue keys remain unchanged.
        let groups: Vec<_> = result.entities.iter().map(|(kind, rows)|
            (kind.clone(), rows.keys().cloned().collect::<Vec<_>>())).collect();
        for (kind, ids) in groups {
            for id in ids {
                match kind.as_str() {
                    "political_units" => {
                        for prefix in ["state:", "area:", "market:legacy_aggregate:", "political_unit_fallback:"] {
                            result.alias(&kind, &id, &kind, format!("{prefix}{id}"));
                        }
                        let row = result.entities[&kind][&id].clone();
                        let government = format!("organization:gov_{id}");
                        let zh = result.entities.get("organizations").and_then(|rows| rows.get(&government))
                            .filter(|entry| !entry.zh.is_empty()).map(|entry| entry.zh.clone())
                            .unwrap_or_else(|| format!("{}政府", row.zh));
                        result.add("organizations", &government, &zh, &format!("Government of {}", row.en));
                    }
                    "places" | "ports" => {
                        let node = if id.starts_with("place:") { id.clone() } else { format!("place:{id}") };
                        result.place_aliases(&kind, &id, &node);
                        if let Some(short) = id.strip_prefix("place:") { result.alias(&kind, &id, "places", short.into()); }
                    }
                    "enterprises" => for prefix in ["organization:", "firm:", "site:", "account:"] {
                        result.alias(&kind, &id, &kind, format!("{prefix}{id}"));
                    },
                    "transport_gateways" => if let Some((scope, original)) = id.split_once("::") {
                        result.add(&kind, &id, "", original);
                        result.place_aliases(&kind, &id, &format!("hub:{scope}:{}", slug(original)));
                    },
                    "admin1" | "historical_admin1" => result.alias(&kind, &id, "places", id.clone()),
                    _ => {},
                }
            }
        }
        if let Some(rows) = polities["units"].as_array() {
            for row in rows {
                let id = string(row, &["id"]);
                let original = string(&row["capital"], &["name"]);
                result.place_aliases("capitals", id, &format!("hub:{id}:{}", slug(original)));
                result.alias("capitals", id, "places", format!("place:government_seat_{id}"));
            }
        }
        // River aliases require the source corridor's jurisdiction or an explicit binding.
        let compact = json(include_str!("../../../data/alpha/historical_transport_network_1900/transport_compact.json"));
        let bindings = json(include_str!("../../../data/alpha/historical_transport_network_1900/river_hub_bindings.json"));
        if let Some(rows) = compact["river_rows"].as_array() {
            for row in rows {
                let Some(corridor) = row[0].as_str() else { continue; };
                let Some(hubs) = row[2].as_array() else { continue; };
                for hub in hubs.iter().filter_map(Value::as_str) {
                    let bound = bindings["bindings"].as_array().and_then(|rows| rows.iter().find(|r|
                        r[0].as_str() == Some(corridor) && r[1].as_str() == Some(hub))).and_then(|r| r[2].as_str());
                    let scope = bound.or_else(|| row[1].as_array().filter(|a| a.len() == 1)
                        .and_then(|a| a[0].as_str())).unwrap_or(corridor);
                    let id = format!("{corridor}::{hub}");
                    result.add("river_hubs", &id, "", hub);
                    result.place_aliases("river_hubs", &id, &format!("hub:{scope}:{}", slug(hub)));
                    result.alias("river_hubs", &id, "places", format!("reach:{corridor}:{}", slug(hub)));
                }
            }
        }
        // P76 keys identify the generated districts. They are distinct from
        // map place IDs. Preserve explicit translations and use the observed
        // city name for districts outside the translated opening roster.
        #[derive(serde::Deserialize)]
        struct CensusName {
            city_key: String,
            name: Option<String>,
            locator_label: Option<String>,
        }
        let places = result.entities.entry("places".into()).or_default();
        for line in include_str!("../../../data/historical_population_1900/gazetteer/cities.jsonl").lines() {
            let Ok(city) = serde_json::from_str::<CensusName>(line) else { continue };
            if is_placeholder(&city.city_key) { continue; }
            let Some(name) = [city.name, city.locator_label].into_iter().flatten()
                .find(|label| !safe_label(label, true, "").is_empty() && label != &city.city_key)
            else { continue };
            let row = places.entry(city.city_key).or_default();
            if row.zh.is_empty() { row.zh = name.clone(); }
            if row.en.is_empty() { row.en = name; }
        }
        result
    }
}

fn catalogue() -> &'static Catalogue {
    static CATALOGUE: OnceLock<Catalogue> = OnceLock::new();
    CATALOGUE.get_or_init(Catalogue::load)
}

fn pick(row: &Names, english: bool) -> Option<&str> {
    let name = if english { &row.en } else { &row.zh };
    (!name.is_empty()).then_some(name.as_str())
}

pub fn entity_ref(kind: &str, id: &str, english: bool) -> Option<&'static str> {
    if kind == "places" { return place_ref(id, english); }
    catalogue().entities.get(kind)?.get(id).and_then(|row| pick(row, english))
}

pub fn field_ref(kind: &str, id: &str, field: &str) -> Option<&'static str> {
    catalogue().entities.get(kind)?.get(id)?.fields.get(field).map(String::as_str)
}

pub fn place_ref(id: &str, english: bool) -> Option<&'static str> {
    if let Some(polity) = id.strip_prefix("area:").or_else(|| id.strip_prefix("market:legacy_aggregate:")) {
        return entity_ref("political_units", polity, english);
    }
    if let Some(place) = id.strip_prefix("market:center:") { return place_ref(place, english); }
    ["places", "ports", "admin1", "historical_admin1", "transport_gateways", "river_hubs"]
        .into_iter().find_map(|kind| catalogue().entities.get(kind)?.get(id).and_then(|row| pick(row, english)))
}

/// Try each source independently. A blank network label must not mask a
/// valid settlement name, and an ID is never a substitute for a name.
pub fn place_label<'a>(
    id: &str,
    english: bool,
    sources: impl IntoIterator<Item = Option<&'a str>>,
) -> Option<&'a str> {
    if is_placeholder(id) { return None; }
    place_ref(id, english)
        .or_else(|| sources.into_iter().flatten().find(|s| {
            *s != id && !s.contains(':') && !safe_label(s, true, "").is_empty()
        }))
        .or_else(|| place_ref(id, !english))
}

/// Category priority avoids the polity-ID/capital-ID collision in generic lookups.
pub fn name_ref(id: &str, english: bool) -> Option<&'static str> {
    if let Some(place) = id.strip_prefix("market:center:") { return place_ref(place, english); }
    ["political_units", "organizations", "civic_organizations", "enterprises", "people", "places",
        "ports", "admin1", "historical_admin1", "shipping_routes", "maritime_corridors", "river_corridors",
        "commodities", "recipes", "technologies", "events", "transport_gateways", "river_hubs"]
        .into_iter().find_map(|kind| entity_ref(kind, id, english))
}

pub fn entity(kind: &str, id: &str, english: bool) -> String {
    entity_or(kind, id, "", english)
}

pub fn entity_or(kind: &str, id: &str, original: &str, english: bool) -> String {
    entity_ref(kind, id, english).or_else(|| {
        matches!(kind, "organizations" | "civic_organizations" | "enterprises")
            .then(|| name_ref(id, english)).flatten()
    }).or_else(|| {
        let long_tail = matches!(kind, "places" | "admin2");
        (!is_placeholder(original) && !is_machine_id(original) && (english || long_tail || han(original)))
            .then_some(original)
    }).or_else(|| entity_ref(kind, id, !english)).unwrap_or_else(|| {
        // A registered business can have only a source-language name.
        // Keep the same placeholder and machine-ID checks as the catalogue.
        if kind == "enterprises" { safe_label(original.trim(), true, "") } else { "" }
    }).to_owned()
}

pub fn place(id: &str, english: bool) -> String { entity("places", id, english) }

pub fn name(id: &str, english: bool) -> String {
    if let Some(name) = name_ref(id, english) { return name.into(); }
    if let Some(name) = name_ref(id, !english) { return name.into(); }
    safe_label(id, true, "").into()
}

pub fn label(group: &str, id: &str, english: bool) -> String {
    let rows = catalogue().enums.get(group);
    rows.and_then(|rows| rows.get(id).or_else(|| rows.values().find(|row| row.zh == id)))
        .and_then(|row| pick(row, english))
        .or_else(|| (han(id) && !is_placeholder(id) && !is_machine_id(id)).then_some(id))
        .unwrap_or(if english { "Unspecified" } else { "未注明" }).to_owned()
}

/// Formatted diagnostics carry technical identifiers, not entity labels.
/// Keep both complete reports and individual diagnostics intact in UI feedback.
pub fn is_diagnostic_text(value: &str) -> bool {
    value.contains("WWO 诊断 · ")
        || ["[Info/", "[Warning/", "[Error/", "[Fatal/"]
            .iter().any(|prefix| value.contains(prefix))
}

/// Last-mile guard for mixed feedback text. Diagnostics, citations, URLs, paths
/// and numeric clock values stay intact. Semantic callers should prefer category lookups.
pub fn text(value: &str, english: bool) -> String {
    if english || is_diagnostic_text(value) { return value.into(); }
    if let Some(label) = name_ref(value, false) { return label.into(); }
    let mut output = String::with_capacity(value.len());
    let mut start = None;
    for (offset, ch) in value.char_indices().chain(std::iter::once((value.len(), ' '))) {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | ':' | '-' | '.' | '/' | '\\') {
            start.get_or_insert(offset);
            continue;
        }
        if let Some(begin) = start.take() {
            let token = &value[begin..offset];
            let core = token.trim_end_matches([':', '.', '/']);
            let source_path = token.contains('/') || token.contains('\\')
                || [".json", ".jsonl", ".csv", ".tsv", ".rs", ".py", ".md", ".txt", ".png", ".pdf"]
                    .iter().any(|suffix| core.ends_with(suffix));
            if !source_path && is_machine_id(core) {
                output.push_str(&name(core, false));
                output.push_str(&token[core.len()..]);
            } else { output.push_str(token); }
        }
        if offset < value.len() { output.push(ch); }
    }
    output
}

fn words(id: &str) -> String {
    let mut output = String::new();
    for (index, ch) in id.chars().enumerate() {
        if ch == '_' { output.push(' '); }
        else {
            if index > 0 && ch.is_uppercase() { output.push(' '); }
            output.push(ch);
        }
    }
    output
}

const EXTRA_LABELS: &[(&str, &str, &str, &str)] = &[
    ("organization_actions", "MaterialRequest", "申请物资", "Request materials"),
    ("organization_actions", "MaterialDelivery", "交付物资", "Deliver materials"),
    ("organization_actions", "JobReferral", "介绍工作", "Job referral"),
    ("organization_actions", "CharacterInitiative", "人物自主行动", "Character initiative"),
    ("character_action_kinds", "Business", "经营活动", "Business"),
    ("character_action_kinds", "Infiltration", "潜入活动", "Infiltration"),
    ("character_action_kinds", "Campaign", "政治活动", "Campaign"),
    ("character_action_kinds", "Press", "新闻宣传", "Press"),
    ("character_action_kinds", "Organize", "组织活动", "Organize"),
    ("character_action_kinds", "Lobby", "游说", "Lobby"),
    ("character_action_kinds", "Train", "训练", "Train"),
    ("character_action_outcomes", "Pending", "进行中", "Pending"),
    ("character_action_outcomes", "Succeeded", "成功", "Succeeded"),
    ("character_action_outcomes", "Failed", "失败", "Failed"),
    ("character_action_outcomes", "Cancelled", "已取消", "Cancelled"),
    ("city_roles", "rowhouse", "排屋", "Row house"),
    ("city_roles", "tenement", "公寓住宅", "Tenement"),
    ("city_roles", "shop", "商铺", "Shop"),
    ("city_roles", "warehouse", "仓库", "Warehouse"),
    ("city_roles", "workshop", "工场", "Workshop"),
    ("city_roles", "factory", "工厂", "Factory"),
    ("city_roles", "civic", "公共建筑", "Civic building"),
    ("city_roles", "religious", "宗教建筑", "Religious building"),
    ("city_roles", "low_home", "低层民居", "Low-rise home"),
    ("city_roles", "street_row", "沿街排屋", "Street row"),
    ("city_roles", "courtyard_home", "庭院住宅", "Courtyard home"),
    ("city_roles", "transport_auxiliary", "交通附属建筑", "Transport building"),
];
