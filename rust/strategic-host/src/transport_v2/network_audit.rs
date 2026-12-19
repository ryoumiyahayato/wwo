//! Offline catalogue audit for the 1900-01-01 snapshot. No dispatch, capacity or host mutation.
//! Locations are town/port reference points. A great-circle lower bound is **not** track mileage.
//! This module intentionally has no lib.rs or legacy-network registration in this branch.
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub const RAIL_JSON: &str =
    include_str!("../../../../data/transport_v2/international_rail_1900_expanded.json");
pub const SEA_JSON: &str =
    include_str!("../../../../data/transport_v2/maritime_corridors_1900.json");
const GATEWAYS: &str =
    include_str!("../../../../data/alpha/historical_transport_network_1900/gateway_positions.json");
const PLACES: &str =
    include_str!("../../../../data/alpha/historical_transport_network_1900/map_identities.json");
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
    coordinate_basis: String,
    distance_basis: String,
    handling_basis: String,
    sources: Vec<Source>,
    nodes: Vec<Node>,
    edges: Vec<E>,
    excluded: Vec<Exclusion>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    id: String,
    citation: String,
    url: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    id: String,
    name_1900: String,
    coordinate_source: String,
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
    evidence: String,
    note: String,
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
    evidence: Vec<String>,
    route_note: String,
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
    evidence: Vec<String>,
    route_note: String,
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
type UsedSources<'a> = BTreeSet<&'a str>;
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
) -> Result<(Positions<'a>, UsedSources<'a>), String> {
    checked(
        doc.schema == format!("wwo.transport_v2.{suffix}.v1")
            && doc.as_of == "1900-01-01"
            && !doc.coordinate_basis.is_empty()
            && !doc.distance_basis.is_empty()
            && !doc.handling_basis.is_empty(),
        "snapshot/schema metadata",
    )?;
    let mut src = BTreeSet::new();
    for s in &doc.sources {
        checked(
            !s.id.is_empty()
                && src.insert(s.id.as_str())
                && s.citation.trim().len() > 12
                && s.url.starts_with("https://"),
            format!("invalid source {}", s.id),
        )?;
    }
    let mut ids = BTreeSet::new();
    for e in &doc.excluded {
        checked(
            ids.insert(&e.id)
                && !e.id.is_empty()
                && !e.description.is_empty()
                && !e.note.is_empty()
                && src.contains(e.evidence.as_str()),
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
        let field = match n.coordinate_source.as_str() {
            "gateway_positions" => Some("positions"),
            "map_identities" => Some("places"),
            "GeoNames cities500" => None,
            s if s.starts_with("city_detail/") && s.ends_with(".json") => None,
            s => return Err(format!("unknown coordinate source {s}")),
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
                    .is_some_and(|i| i > 0),
                format!("{}: missing gazetteer ID", n.id),
            )?;
        }
    }
    Ok((coords, src))
}
fn provenance(s: &[String], sources: &UsedSources<'_>, note: &str, id: &str) -> Result<(), String> {
    checked(
        !s.is_empty() && s.iter().all(|k| sources.contains(k.as_str())) && !note.trim().is_empty(),
        format!("{id}: missing evidence"),
    )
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
    matches!(g, 762 | 914 | 1000 | 1067 | 1435 | 1524 | 1672)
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
    let r: Book<Rail> = serde_json::from_str(rail).map_err(|e| e.to_string())?;
    let s: Book<Sea> = serde_json::from_str(sea).map_err(|e| e.to_string())?;
    let known = baseline_positions()?;
    let (rn, rs) = book(&r, "rail", &known)?;
    let (sn, ss) = book(&s, "sea", &known)?;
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
            ("fraser", "water_transfer", None),
        ],
    )?;
    excludes(&s, &[("panama_canal", "not_open", Some(1914))])?;
    let mut pairs = BTreeSet::new();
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
        provenance(&e.evidence, &rs, &e.route_note, &e.id)?;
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
        provenance(&e.evidence, &ss, &e.route_note, &e.id)?;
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
    Ok(Counts {
        rail_crossings: cross,
        rail_connectors: r.edges.len() - cross,
        sea_corridors: s.edges.len(),
        excluded_rail: r.excluded.len(),
        excluded_sea: s.excluded.len(),
        breaks_of_gauge: breaks,
    })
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
                rail_connectors: 5,
                sea_corridors: 36,
                excluded_rail: 9,
                excluded_sea: 1,
                breaks_of_gauge: 5
            }
        );
    }
    #[test]
    fn reversing_records_does_not_change_report() {
        let (mut r, mut s) = documents();
        for d in [&mut r, &mut s] {
            for key in ["nodes", "edges", "excluded", "sources"] {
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
        assert_eq!(gauge_transfer_minutes(1435, 1435), Some(0));
        assert_eq!(gauge_transfer_minutes(1, 1524), None);
        let (mut r, s) = documents();
        let e = row(&mut r, "rail:at_vienna__pl_warsaw");
        e["gauge_mm"] = json!([1524]);
        assert!(result(&r, &s).is_err());
    }
    #[test]
    fn missing_evidence_and_empty_topology_fail() {
        let (mut r, s) = documents();
        r["edges"][0]["evidence"] = json!(["future_timetable"]);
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
