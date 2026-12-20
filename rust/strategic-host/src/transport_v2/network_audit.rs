//! Validated 1900-01-01 transport snapshot. No dispatch, capacity or host mutation.
//! Locations are town/port reference points. A great-circle lower bound is **not** track mileage.
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

mod commercial;
pub(crate) use commercial::commercial_network;

pub const RAIL_JSON: &str =
    include_str!("../../../../data/transport_v2/international_rail_1900_expanded.json");
pub const SEA_JSON: &str =
    include_str!("../../../../data/transport_v2/maritime_corridors_1900.json");
const GATEWAYS: &str =
    include_str!("../../../../data/alpha/historical_transport_network_1900/gateway_positions.json");
const PLACES: &str =
    include_str!("../../../../data/alpha/historical_transport_network_1900/map_identities.json");
const POLITIES: &str =
    include_str!("../../../../data/world_map/historical/political_units_1900.json");
type Position = [f64; 2]; // longitude first

#[derive(Debug, PartialEq, Eq)]
pub struct Counts {
    pub rail_crossings: usize,
    pub rail_connectors: usize,
    pub sea_corridors: usize,
    pub excluded_rail: usize,
    pub excluded_sea: usize,
    pub breaks_of_gauge: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Book<E> {
    schema: String,
    as_of: String,
    nodes: Vec<Node>,
    edges: Vec<E>,
    excluded: Vec<Exclusion>,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CoordinateAuthority {
    Gateway,
    Place,
    Gazetteer,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    id: String,
    name_1900: String,
    coordinate_authority: CoordinateAuthority,
    coordinate_id: String,
    lon_lat: Position,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Exclusion {
    id: String,
    description: String,
    status: String,
    opens_year: Option<u16>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rail {
    id: String,
    kind: String,
    path: Vec<String>,
    jurisdictions_1900: [String; 2],
    gauge_mm: Vec<u16>,
    gauge_handling: String,
    transfer_minutes_model: u16,
    endpoint_gc_km: f64,
    via_gc_km: f64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sea {
    id: String,
    region: String,
    from_node: String,
    to_node: String,
    schematic_via_lon_lat: Vec<Position>,
    endpoint_gc_km: f64,
    via_gc_km: f64,
}

fn checked(ok: bool, detail: impl Into<String>) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(detail.into())
    }
}
fn valid(p: Position) -> bool {
    (-180.0..=180.0).contains(&p[0]) && (-90.0..=90.0).contains(&p[1])
}
fn gc(a: Position, b: Position) -> f64 {
    let (y, z) = (a[1].to_radians(), b[1].to_radians());
    let h = ((z - y) * 0.5).sin().powi(2)
        + y.cos() * z.cos() * ((b[0] - a[0]).to_radians() * 0.5).sin().powi(2);
    12742.0176 * h.clamp(0.0, 1.0).sqrt().asin()
}
fn geo(
    id: &str,
    points: &[Position],
    reported: f64,
    via: f64,
    min: f64,
    max: f64,
    max_ratio: f64,
) -> Result<(), String> {
    checked(
        points.len() >= 2 && points.iter().copied().all(valid),
        format!("{id}: invalid geographic point"),
    )?;
    let chord = gc(points[0], points[points.len() - 1]);
    let mut sum = 0.0;
    for pair in points.windows(2) {
        let step = gc(pair[0], pair[1]);
        checked(step > 0.01, format!("{id}: coincident successive points"))?;
        sum += step;
    }
    checked(
        chord >= min
            && sum <= max
            && sum <= chord * max_ratio
            && (via * 10.0 - (via * 10.0).round()).abs() <= 1e-7
            && (reported - chord).abs() <= 0.051
            && (via - sum).abs() <= 0.051,
        format!("{id}: implausible span/detour or stale km: calculated {chord:.1}/{sum:.1}"),
    )
}
fn canonical(a: &str, b: &str) -> (String, String) {
    if a < b {
        (a.into(), b.into())
    } else {
        (b.into(), a.into())
    }
}
type Positions<'a> = BTreeMap<&'a str, Position>;
fn baseline_positions() -> Result<BTreeMap<String, Position>, String> {
    // Two baseline tables purposely use different tuple layouts.
    let mut known = BTreeMap::new();
    for (input, field, id, col) in [(GATEWAYS, "positions", 1, 2), (PLACES, "places", 0, 3)] {
        let doc: serde_json::Value = serde_json::from_str(input).map_err(|e| e.to_string())?;
        let rows = doc[field]
            .as_array()
            .ok_or_else(|| format!("missing baseline {field}"))?;
        for r in rows {
            let ident = r[id].as_str().ok_or("malformed baseline ID")?;
            let position: Position =
                serde_json::from_value(r[col].clone()).map_err(|e| e.to_string())?;
            known.insert(format!("{field}/{ident}"), position);
        }
    }
    Ok(known)
}
fn book<'a, E>(
    doc: &'a Book<E>,
    suffix: &str,
    known: &BTreeMap<String, Position>,
) -> Result<Positions<'a>, String> {
    checked(
        doc.schema == format!("wwo.transport_v2.{suffix}.v1")
            && doc.as_of == "1900-01-01",
        "snapshot/schema metadata",
    )?;
    let mut ids = BTreeSet::new();
    for e in &doc.excluded {
        checked(
            ids.insert(&e.id)
                && !e.id.is_empty()
                && !e.description.trim().is_empty(),
            "invalid excluded record",
        )?;
        checked(
            match (e.status.as_str(), e.opens_year) {
                ("not_open", Some(y)) => y > 1900,
                ("wartime_restricted" | "water_transfer", None) => true,
                _ => false,
            },
            format!("bad closure {}", e.id),
        )?;
    }
    let mut coords = BTreeMap::new();
    let mut physical = BTreeSet::new();
    for n in &doc.nodes {
        checked(
            !n.id.is_empty()
                && !n.name_1900.is_empty()
                && !n.coordinate_id.is_empty()
                && physical.insert(n.coordinate_id.as_str())
                && valid(n.lon_lat)
                && coords.insert(n.id.as_str(), n.lon_lat).is_none(),
            format!("invalid node {}", n.id),
        )?;
        let field = match n.coordinate_authority {
            CoordinateAuthority::Gateway => Some("positions"),
            CoordinateAuthority::Place => Some("places"),
            CoordinateAuthority::Gazetteer => None,
        };
        if let Some(field) = field {
            checked(
                known.get(&format!("{field}/{}", n.coordinate_id)) == Some(&n.lon_lat),
                format!("{}: baseline coordinate drift", n.id),
            )?;
        } else {
            checked(
                n.coordinate_id
                    .strip_prefix("geonames:")
                    .and_then(|s| s.parse::<u64>().ok())
                    .is_some_and(|i| i > 0)
                    && ["positions", "places"]
                        .iter()
                        .all(|field| !known.contains_key(&format!("{field}/{}", n.coordinate_id))),
                format!("{}: missing gazetteer ID or superseded coordinate authority", n.id),
            )?;
        }
    }
    Ok(coords)
}
fn point(nodes: &Positions<'_>, n: &str) -> Result<Position, String> {
    nodes
        .get(n)
        .copied()
        .ok_or_else(|| format!("unknown settlement {n}"))
}
fn pin(nodes: &Positions<'_>, id: &str, p: Position) -> Result<(), String> {
    checked(
        gc(point(nodes, id)?, p) < 20.0,
        format!("{id}: wrong historical locality"),
    )
}
fn excludes<E>(doc: &Book<E>, gates: &[(&str, &str, Option<u16>)]) -> Result<(), String> {
    for (id, status, year) in gates {
        checked(
            doc.excluded
                .iter()
                .any(|e| e.id == *id && e.status == *status && e.opens_year == *year),
            format!("missing/nonhistorical gate {id}"),
        )?;
    }
    Ok(())
}
fn gauge(g: u16) -> bool {
    matches!(g, 762 | 914 | 1000 | 1067 | 1435 | 1524 | 1600 | 1672)
}
/// The inter-line rule also applies *within* a city (e.g. Warsaw).
/// This modelling allowance is not an archival freight dwell measurement.
pub fn gauge_transfer_minutes(arriving: u16, departing: u16) -> Option<u16> {
    if !gauge(arriving) || !gauge(departing) {
        None
    } else {
        Some(if arriving == departing { 0 } else { 120 })
    }
}
/// Validates the two isolated data files; never appends records to the old runtime catalogue.
pub fn audit(rail: &str, sea: &str) -> Result<Counts, String> {
    validated_books(rail, sea).map(|(_, _, counts)| counts)
}

fn validated_books(rail: &str, sea: &str) -> Result<(Book<Rail>, Book<Sea>, Counts), String> {
    let r: Book<Rail> = serde_json::from_str(rail).map_err(|e| e.to_string())?;
    let s: Book<Sea> = serde_json::from_str(sea).map_err(|e| e.to_string())?;
    #[derive(Deserialize)]
    struct Polity {
        id: String,
    }
    #[derive(Deserialize)]
    struct Polities {
        units: Vec<Polity>,
    }
    let jurisdictions = serde_json::from_str::<Polities>(POLITIES)
        .map_err(|e| e.to_string())?
        .units
        .into_iter()
        .map(|row| row.id)
        .collect::<BTreeSet<_>>();
    let known = baseline_positions()?;
    let rn = book(&r, "rail", &known)?;
    let sn = book(&s, "sea", &known)?;
    for (id, p) in &rn {
        if let Some(q) = sn.get(id) {
            checked(q == p, format!("inconsistent intermodal node {id}"))?;
        }
    }
    // Coordinates around the named cities, not around a country centroid or a homonym.
    pin(&rn, "us_saint_albans", [-73.08, 44.81])?;
    pin(&rn, "ca_cloverdale", [-122.73, 49.11])?;
    pin(&rn, "dk_vojens", [9.31, 55.25])?;
    pin(&sn, "cl_punta_arenas", [-70.91, -53.16])?;
    excludes(
        &r,
        &[
            ("cer_west", "not_open", Some(1903)),
            ("cer_east", "not_open", Some(1903)),
            ("yalu", "not_open", Some(1911)),
            ("transandine", "not_open", Some(1910)),
            ("rio_plata", "water_transfer", None),
            ("nile", "water_transfer", None),
            ("cape_rand", "wartime_restricted", None),
            ("cape_rhodesia", "wartime_restricted", None),
            ("fraser", "water_transfer", None),
        ],
    )?;
    excludes(&s, &[("panama_canal", "not_open", Some(1914))])?;
    let mut pairs = BTreeSet::new();
    let mut rail_segments = BTreeSet::new();
    let mut rail_terminal_jurisdictions = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut used = BTreeSet::new();
    let (mut cross, mut breaks) = (0, 0);
    let banned = [
        ("ar_mendoza", "cl_los_andes"),
        ("cn_dandong", "kp_sinuiju"),
        ("cn_harbin", "ru_vladivostok"),
        ("ru_chita", "cn_harbin"),
        ("ar_buenos_aires", "uy_montevideo"),
        ("eg_aswan", "sd_wadi_halfa"),
        ("ca_cloverdale", "ca_vancouver"),
    ];
    for e in &r.edges {
        checked(
            e.path.len() >= 2 && e.path.iter().collect::<BTreeSet<_>>().len() == e.path.len(),
            format!("{}: self loop", e.id),
        )?;
        let a = &e.path[0];
        let b = &e.path[e.path.len() - 1];
        checked(
            e.id == format!("rail:{a}__{b}")
                && seen.insert(e.id.as_str())
                && pairs.insert(canonical(a, b)),
            format!("{}: duplicate/invalid edge", e.id),
        )?;
        for segment in e.path.windows(2) {
            checked(
                rail_segments.insert(canonical(&segment[0], &segment[1])),
                format!("{}: duplicate rail segment", e.id),
            )?;
        }
        for (l, h) in banned {
            checked(
                !(e.path.iter().any(|n| n == l) && e.path.iter().any(|n| n == h)),
                format!("{}: non-operating rail connection", e.id),
            )?;
        }
        let pts = e
            .path
            .iter()
            .map(|n| point(&rn, n))
            .collect::<Result<Vec<_>, _>>()?;
        geo(&e.id, &pts, e.endpoint_gc_km, e.via_gc_km, 0.3, 3000.0, 2.5)?;
        used.extend(e.path.iter().map(String::as_str));
        let [j, k] = &e.jurisdictions_1900;
        checked(
            !j.is_empty()
                && !k.is_empty()
                && ((e.kind == "cross_border" && j != k)
                    || (e.kind == "domestic_connector" && j == k)),
            format!("{}: wrong boundary classification", e.id),
        )?;
        for (terminal, jurisdiction) in [(a, j), (b, k)] {
            // Portuguese India has no distinct economic polity in the opening register.
            let portuguese_india = terminal == "in_mormugao" && jurisdiction == "portuguese_india";
            checked(
                portuguese_india || jurisdictions.contains(jurisdiction),
                format!("{}: unknown historical jurisdiction {jurisdiction}", e.id),
            )?;
            checked(
                rail_terminal_jurisdictions
                    .insert(terminal, jurisdiction)
                    .is_none_or(|previous| previous == jurisdiction),
                format!("{}: inconsistent jurisdiction at {terminal}", e.id),
            )?;
        }
        cross += usize::from(j != k);
        let diff = match e.gauge_mm.as_slice() {
            [a] if gauge(*a) => false,
            [a, b] if a != b && gauge(*a) && gauge(*b) => true,
            _ => return Err(format!("{}: invalid gauge", e.id)),
        };
        checked(
            e.gauge_handling == if diff { "transship" } else { "continuous" }
                && e.transfer_minutes_model == if diff { 120 } else { 0 },
            format!("{}: invalid transfer rule", e.id),
        )?;
        breaks += usize::from(diff);
    }
    checked(
        used.len() == rn.len() && cross >= 35,
        "unreferenced rail node / insufficient open cross-border records",
    )?;
    // Guard against a present-day gauge or jurisdiction being pasted into a valid-looking row.
    for (id, g, t) in [
        (
            "rail:de_berlin__ru_saint_petersburg",
            &[1435, 1524][..],
            "russian_empire",
        ),
        ("rail:at_vienna__pl_warsaw", &[1435][..], "russian_empire"),
        (
            "rail:fr_hendaye__es_irun",
            &[1435, 1672][..],
            "kingdom_of_spain",
        ),
        (
            "rail:us_laredo__mx_monterrey",
            &[1435, 914][..],
            "mexican_republic",
        ),
        ("rail:cl_antofagasta__bo_oruro", &[762][..], "bolivia_1900"),
        ("rail:br_sao_paulo__br_santos", &[1600][..], "brazil_1900"),
        ("rail:ch_basel__fr_mulhouse", &[1435][..], "german_empire"),
        (
            "rail:in_londa__in_mormugao",
            &[1000][..],
            "portuguese_india",
        ),
    ] {
        checked(
            r.edges
                .iter()
                .any(|e| e.id == id && e.gauge_mm == g && e.jurisdictions_1900[1] == t),
            format!("required historical crossing {id}"),
        )?;
    }

    // Corridor continuity is between node IDs, never inferred from a shared country.
    // Same-city rail interchanges can still involve a gauge change.
    let has_named_lane = |from: &str, to: &str| pairs.contains(&canonical(from, to));
    for chain in [
        &[
            "fr_paris",
            "be_brussels",
            "de_koln",
            "de_berlin",
            "pl_warsaw",
            "ru_saint_petersburg",
        ][..],
        &[
            "fr_paris",
            "de_munich",
            "at_vienna",
            "hu_budapest",
            "rs_belgrade",
            "bg_sofia",
            "tr_istanbul",
        ][..],
    ] {
        for w in chain.windows(2) {
            checked(
                has_named_lane(w[0], w[1]),
                format!("disconnected trunk {} / {}", w[0], w[1]),
            )?;
        }
    }
    pairs.clear();
    used.clear();
    let mut regions = BTreeSet::new();
    for e in &s.edges {
        let (a, b) = (e.from_node.as_str(), e.to_node.as_str());
        checked(
            a != b
                && e.id == format!("sea:{a}__{b}")
                && seen.insert(&e.id)
                && pairs.insert(canonical(a, b)),
            format!("{}: duplicate/invalid sea edge", e.id),
        )?;
        checked(
            canonical(a, b) != canonical("pa_colon", "pa_panama_city"),
            "Panama Canal not open",
        )?;
        checked(!e.region.is_empty(), "unnamed sea region")?;
        regions.insert(e.region.as_str());
        let mut pts = vec![point(&sn, a)?];
        pts.extend_from_slice(&e.schematic_via_lon_lat);
        pts.push(point(&sn, b)?);
        geo(
            &e.id,
            &pts,
            e.endpoint_gc_km,
            e.via_gc_km,
            10.0,
            14500.0,
            3.0,
        )?;
        used.insert(a);
        used.insert(b);
    }

    for chain in [
        &[
            "it_brindisi",
            "eg_port_said",
            "eg_suez",
            "ye_aden",
            "lk_colombo",
            "sg_singapore",
            "hk_hong_kong",
            "cn_shanghai",
            "jp_nagasaki",
            "jp_kobe",
            "jp_yokohama",
            "ca_victoria",
            "ca_vancouver",
        ][..],
        &[
            "br_recife",
            "br_salvador",
            "br_rio_de_janeiro",
            "uy_montevideo",
            "cl_punta_arenas",
            "cl_coronel",
            "cl_talcahuano",
            "cl_valparaiso",
        ][..],
        &[
            "gb_southampton",
            "pt_funchal",
            "es_santa_cruz_de_tenerife",
            "za_cape_town",
            "za_gqeberha",
            "za_east_london",
            "za_durban",
            "mz_maputo",
        ][..],
    ] {
        for w in chain.windows(2) {
            checked(
                pairs.contains(&canonical(w[0], w[1])),
                format!("disconnected sea corridor {} / {}", w[0], w[1]),
            )?;
        }
    }
    for region in [
        "atlantic",
        "channel",
        "suez",
        "indian",
        "far_east",
        "cape",
        "magellan",
        "pacific",
        "south_atlantic",
        "pacific_coast",
        "australian",
    ] {
        checked(
            regions.contains(region),
            format!("missing {region} service"),
        )?;
    }
    checked(
        used.len() == sn.len() && s.edges.len() >= 25,
        "orphan sea node / insufficient open corridors",
    )?;
    let counts = Counts {
        rail_crossings: cross,
        rail_connectors: r.edges.len() - cross,
        sea_corridors: s.edges.len(),
        excluded_rail: r.excluded.len(),
        excluded_sea: s.excluded.len(),
        breaks_of_gauge: breaks,
    };
    Ok((r, s, counts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn documents() -> (Value, Value) {
        (
            serde_json::from_str(RAIL_JSON).unwrap(),
            serde_json::from_str(SEA_JSON).unwrap(),
        )
    }
    fn result(r: &Value, s: &Value) -> Result<Counts, String> {
        audit(&r.to_string(), &s.to_string())
    }
    fn rows(d: &mut Value) -> &mut Vec<Value> {
        d["edges"].as_array_mut().unwrap()
    }
    fn row<'a>(d: &'a mut Value, id: &str) -> &'a mut Value {
        rows(d).iter_mut().find(|r| r["id"] == id).unwrap()
    }
    #[test]
    fn shipped_snapshot() {
        assert_eq!(
            audit(RAIL_JSON, SEA_JSON).unwrap(),
            Counts {
                rail_crossings: 45,
                rail_connectors: 21,
                sea_corridors: 57,
                excluded_rail: 9,
                excluded_sea: 1,
                breaks_of_gauge: 5
            }
        );
    }
    #[test]
    fn commercial_routes_use_operating_ends_and_shorter_parallel_links() {
        let network = commercial_network();
        assert!(network.endpoint("us_reno").is_none());
        assert!(network.route("us_reno", "us_ogden").is_none());
        assert!(network.route("pa_colon", "pa_panama_city").is_none());
        let rail = network.route("mm_rangoon", "mm_mandalay").unwrap();
        let river = wwo_sim::maritime_backhaul::historic_route("mm_rangoon", "mm_mandalay").unwrap();
        assert_eq!((rail.decikm, river.decikm), (5859, 8561));
        let oil = network.route("ru_astrakhan", "tr_istanbul").unwrap();
        assert_eq!(oil.ports, [
            "ru_astrakhan", "az_baku", "ge_tiflis", "ge_batumi", "tr_istanbul",
        ]);
        assert_eq!(oil.decikm, 8101 + 4704 + 2951 + 10901);
    }
    #[test]
    fn reversing_records_does_not_change_report() {
        let (mut r, mut s) = documents();
        for d in [&mut r, &mut s] {
            for key in ["nodes", "edges", "excluded"] {
                d[key].as_array_mut().unwrap().reverse();
            }
        }
        assert_eq!(result(&r, &s), audit(RAIL_JSON, SEA_JSON));
    }
    #[test]
    fn invalid_latitude_or_longitude_rejected() {
        let (r, mut s) = documents();
        s["nodes"][0]["lon_lat"][1] = json!(91.0);
        assert!(result(&r, &s).is_err());
        let (mut r, s) = documents();
        r["nodes"][1]["lon_lat"][0] = json!(-181.0);
        assert!(result(&r, &s).is_err());
    }
    #[test]
    fn bad_midpoint_and_stale_distances_fail() {
        let (r, mut s) = documents();
        s["edges"][0]["schematic_via_lon_lat"] = json!([[101, 88]]);
        assert!(result(&r, &s).is_err());
        let (mut r, s) = documents();
        r["edges"][0]["endpoint_gc_km"] = json!(0.1);
        assert!(result(&r, &s).is_err());
        let (mut r, s) = documents();
        row(&mut r, "rail:br_sao_paulo__br_santos")["via_gc_km"] = json!(61.801);
        assert!(result(&r, &s).is_err());
    }
    #[test]
    fn dangling_endpoint_and_internal_self_loop_fail() {
        let (mut r, s) = documents();
        r["edges"][0]["path"][1] = json!("unknown");
        assert!(result(&r, &s).is_err());
        let (mut r, s) = documents();
        r["edges"][0]["path"][1] = r["edges"][0]["path"][0].clone();
        assert!(result(&r, &s).is_err());
    }
    #[test]
    fn reversed_duplicate_rail_fails_even_when_id_is_changed() {
        let (mut r, s) = documents();
        let mut dup = r["edges"][0].clone();
        let p = dup["path"].as_array_mut().unwrap();
        p.reverse();
        dup["id"] = json!(format!(
            "rail:{}__{}",
            p[0].as_str().unwrap(),
            p.last().unwrap().as_str().unwrap()
        ));
        rows(&mut r).push(dup);
        assert!(result(&r, &s).is_err());
    }
    #[test]
    fn shared_rail_segment_or_inconsistent_frontier_fails_closed() {
        let (mut r, s) = documents();
        let mut dup = r["edges"][0].clone();
        dup["path"] = json!(["fr_hautmont", "fr_saint_quentin", "fr_paris"]);
        dup["id"] = json!("rail:fr_hautmont__fr_paris");
        rows(&mut r).push(dup);
        assert!(result(&r, &s).unwrap_err().contains("duplicate rail segment"));

        let (mut r, s) = documents();
        row(&mut r, "rail:fr_lille__be_mouscron")["jurisdictions_1900"][1] =
            json!("commonwealth_of_australia_1901");
        assert!(result(&r, &s).unwrap_err().contains("unknown historical jurisdiction"));

        let (mut r, s) = documents();
        row(&mut r, "rail:de_munich__at_vienna")["jurisdictions_1900"][0] =
            json!("kingdom_of_denmark");
        assert!(result(&r, &s).unwrap_err().contains("inconsistent jurisdiction"));
    }
    #[test]
    fn reversed_duplicate_sea_fails_even_when_id_is_changed() {
        let (r, mut s) = documents();
        let mut d = s["edges"][1].clone();
        let (a, b) = (d["from_node"].clone(), d["to_node"].clone());
        d["from_node"] = b.clone();
        d["to_node"] = a.clone();
        d["id"] = json!(format!(
            "sea:{}__{}",
            b.as_str().unwrap(),
            a.as_str().unwrap()
        ));
        rows(&mut s).push(d);
        assert!(result(&r, &s).is_err());
    }
    #[test]
    fn invalid_or_free_gauge_break_fails() {
        let (mut r, s) = documents();
        let e = row(&mut r, "rail:de_berlin__ru_saint_petersburg");
        e["transfer_minutes_model"] = json!(0);
        assert!(result(&r, &s).is_err());
        let (mut r, s) = documents();
        row(&mut r, "rail:de_berlin__ru_saint_petersburg")["gauge_mm"] = json!([1435, 1520]);
        assert!(result(&r, &s).is_err());
    }
    #[test]
    fn historical_gauge_exceptions_and_warsaw_transfer() {
        assert_eq!(gauge_transfer_minutes(1435, 1524), Some(120));
        assert_eq!(gauge_transfer_minutes(1600, 1600), Some(0));
        assert_eq!(gauge_transfer_minutes(1600, 1000), Some(120));
        assert_eq!(gauge_transfer_minutes(1435, 1435), Some(0));
        assert_eq!(gauge_transfer_minutes(1, 1524), None);
        let (mut r, s) = documents();
        let e = row(&mut r, "rail:at_vienna__pl_warsaw");
        e["gauge_mm"] = json!([1524]);
        assert!(result(&r, &s).is_err());
    }
    #[test]
    fn runtime_provenance_and_empty_topology_fail() {
        let (mut r, s) = documents();
        r["edges"][0]["evidence"] = json!(["future_timetable"]);
        assert!(result(&r, &s).is_err());
        let (r, mut s) = documents();
        s["nodes"][0]["coordinate_source"] = json!("archive");
        assert!(result(&r, &s).is_err());
        let (mut r, s) = documents();
        r["sources"] = json!([]);
        assert!(result(&r, &s).is_err());
        let (r, mut s) = documents();
        s["edges"] = json!([]);
        assert!(result(&r, &s).is_err());
    }
    #[test]
    fn no_panama_canal_in_either_direction() {
        let (r, mut s) = documents();
        s["excluded"][0]["opens_year"] = json!(1899);
        assert!(result(&r, &s).is_err());
        for (a, b) in [
            ("pa_colon", "pa_panama_city"),
            ("pa_panama_city", "pa_colon"),
        ] {
            let (r, mut s) = documents();
            let mut sea = s["edges"][0].clone();
            sea["from_node"] = json!(a);
            sea["to_node"] = json!(b);
            sea["id"] = json!(format!("sea:{a}__{b}"));
            rows(&mut s).push(sea);
            assert!(result(&r, &s).unwrap_err().contains("Panama Canal"));
        }
    }
    #[test]
    fn missing_post_1900_and_river_gaps_fail() {
        let (mut r, s) = documents();
        r["excluded"]
            .as_array_mut()
            .unwrap()
            .retain(|x| x["id"] != "nile");
        assert!(result(&r, &s).is_err());
        let (mut r, s) = documents();
        r["excluded"][0]["opens_year"] = json!(1900);
        assert!(result(&r, &s).is_err());
        let (mut r, s) = documents();
        r["excluded"].as_array_mut().unwrap().retain(|x| x["id"] != "cape_rhodesia");
        assert!(result(&r, &s).unwrap_err().contains("cape_rhodesia"));
    }
    #[test]
    fn legacy_coordinates_and_same_name_towns_cannot_drift() {
        let (mut r, s) = documents();
        let n = r["nodes"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|n| n["id"] == "ch_chiasso")
            .unwrap();
        n["lon_lat"] = json!([9.4, 46.1]);
        assert!(result(&r, &s).unwrap_err().contains("coordinate drift"));
        let n = r["nodes"].as_array_mut().unwrap().iter_mut()
            .find(|n| n["id"] == "ch_chiasso").unwrap();
        n["coordinate_authority"] = json!("gazetteer");
        assert!(result(&r, &s).unwrap_err().contains("coordinate authority"));
        let (mut r, s) = documents();
        let n = r["nodes"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|n| n["id"] == "us_saint_albans")
            .unwrap();
        n["lon_lat"] = json!([-81.836, 38.386]);
        assert!(result(&r, &s).is_err());
    }
    #[test]
    fn dateline_uses_short_arc_and_triangle_inequality() {
        assert!((gc([179.0, 0.0], [-179.0, 0.0]) - 222.39016).abs() < 0.01);
        let (r, s) = documents();
        assert!(result(&r, &s).is_ok());
    }

    #[test]
    fn removing_a_trunk_link_fails_despite_sufficient_counts() {
        let (mut r, s) = documents();
        rows(&mut r).retain(|edge| edge["id"] != "rail:hu_budapest__rs_belgrade");
        assert!(result(&r, &s).is_err());
        let (r, mut s) = documents();
        rows(&mut s).retain(|edge| edge["id"] != "sea:cn_shanghai__jp_nagasaki");
        assert!(result(&r, &s)
            .unwrap_err()
            .contains("disconnected sea corridor"));
    }
}
