//! V5 onward. The two through services use existing Russian railway slots.
//! Intermediate calls identify the route, without separate capacity or access legs.
use super::*;

const RU: &str = "russian_empire";
const OLD: [(&str, &str); 14] = [
    ("st_petersburg", "moscow"), ("moscow", "nizhny_novgorod"),
    ("moscow", "samara"), ("samara", "ufa"), ("ufa", "chelyabinsk"),
    ("chelyabinsk", "kurgan"), ("kurgan", "omsk"), ("omsk", "novonikolayevsk"),
    ("novonikolayevsk", "krasnoyarsk"), ("krasnoyarsk", "irkutsk"),
    ("vladivostok", "nikolsk_ussuriysky"), ("nikolsk_ussuriysky", "khabarovsk"),
    ("st_petersburg", "vilna"), ("vilna", "warsaw"),
];
const CAPACITY: u32 = 14 * 96 / 16;

#[derive(Deserialize)]
struct Book { nodes: Vec<Station>, edges: Vec<Edge> }
#[derive(Deserialize)]
struct Station { id: String, name_1900: String, coordinate_id: String, lon_lat: [f64; 2] }
#[derive(Deserialize)]
struct Edge {
    id: String, kind: String, path: Vec<String>, jurisdictions_1900: Vec<String>,
    gauge_mm: Vec<u16>, gauge_handling: String, transfer_minutes_model: u32,
}

impl Builder {
    pub(super) fn baku_rail(&mut self, donbas: bool) -> io::Result<()> {
        let capacity = if donbas { 74 } else { CAPACITY };
        let fail = || invalid("invalid V5 Russian rail allocation or station binding");
        for (a, b) in OLD {
            let key = format!("rail:ru:{a}_{b}");
            let id = self.aliases.get(&key).unwrap_or(&key);
            let from = self.cities.get(&(RU.into(), a.into())).ok_or_else(fail)?;
            let to = self.cities.get(&(RU.into(), b.into())).ok_or_else(fail)?;
            let line = self.segments.iter_mut().find(|s| s.id == *id).ok_or_else(fail)?;
            if line.mode != TransportMode::Rail || line.prototype_only || !line.bidirectional
                || line.profile.capacity_units != 96
                || !((&line.from == from && &line.to == to) || (&line.to == from && &line.from == to))
                || [from, to].iter().any(|p| self.catalogue.nodes[*p].unit.as_deref() != Some(RU))
            { return Err(fail()); }
            line.profile.capacity_units = capacity;
            // This opening has no preceding 96-slot contracts or prototype tickets.
            self.catalogue.former_profiles.remove(id);
            self.catalogue.evidence.get_mut(id).ok_or_else(fail)?.source
                .push_str(if donbas { "; V10 domestic allocation: 16 × 74 + 2 × 68 + 24 road slots" }
                    else { "; V5 Russian domestic rail: 1344 slots shared across 16 corridors" });
        }
        let book: Book = serde_json::from_str(crate::transport_v2::RAIL_JSON)?;
        let station = |id: &str| book.nodes.iter().find(|s| s.id == id).ok_or_else(fail);
        let baku = station("az_baku")?;
        let tiflis = station("ge_tiflis")?;
        let batum = station("ge_batumi")?;
        let gateway = self.cities.get(&(RU.into(), "batumi".into())).ok_or_else(fail)?.clone();
        let port = self.catalogue.nodes.get(&gateway).ok_or_else(fail)?;
        if baku.coordinate_id != "geonames:587084" || tiflis.coordinate_id != "geonames:611717"
            || batum.coordinate_id != "geonames:615532" || port.point != Some(batum.lon_lat)
            || port.unit.as_deref() != Some(RU) || self.kinds.get(&gateway) != Some(&NodeKind::City)
            || !self.segments.iter().any(|s| s.mode == TransportMode::Domestic
                && s.from == "area:russian_empire" && s.to == gateway)
        { return Err(fail()); }
        let start = "place:baku";
        let junction = "hub:russian_empire:tiflis";
        for (id, stop) in [(start, baku), (junction, tiflis)] {
            if self.kinds.contains_key(id) || self.catalogue.map_targets.contains_key(id) { return Err(fail()); }
            self.register(id, NodeKind::City, &stop.name_1900, Some(RU), Some(stop.lon_lat));
        }
        for (id, from, to, path, minutes, cost) in [
            ("rail:az_baku__ge_tiflis", start, junction,
                &["az_baku", "az_ganja", "ge_tiflis"][..], 1098, 15),
            ("rail:ge_tiflis__ge_batumi", junction, gateway.as_str(),
                &["ge_tiflis", "ge_khashuri", "ge_samtredia", "ge_batumi"][..], 664, 10),
        ] {
            let edge = book.edges.iter().find(|e| e.id == id).ok_or_else(fail)?;
            if edge.kind != "domestic_connector" || edge.path.iter().map(String::as_str).ne(path.iter().copied())
                || edge.jurisdictions_1900 != [RU, RU] || edge.gauge_mm != [1524]
                || edge.gauge_handling != "continuous" || edge.transfer_minutes_model != 0
                || self.aliases.contains_key(id) || self.catalogue.evidence.contains_key(id)
            { return Err(fail()); }
            let calls = path.iter().map(|p| station(p).map(|s| s.name_1900.as_str())).collect::<io::Result<Vec<_>>>()?;
            let mut source = evidence(NetworkLayer::Detailed, format!(
                "{} ({id}, 1524 mm). https://www.preslib.az/en/historical/page/hgdTjlc https://www.branobelhistory.com/distribution/the-oil-requires-tunnels-to-be-built-through-the-caucasus-mountains/ V5 model: 1.23 × endpoint distance at 31 km/h + 30 min, cost scaled from Samara–Ufa and Chelyabinsk–Kurgan, {} slots.",
                calls.join(" – "), if donbas { "V10: 74" } else { "1344/16" }), None);
            source.opened_on = Some("1883-12-31".into());
            self.add(id.into(), from, to, TransportMode::Rail, SegmentProfile {
                travel_minutes: minutes, cost_units: cost, capacity_units: capacity, risk_points: 2,
            }, source);
        }
        Ok(())
    }
}
