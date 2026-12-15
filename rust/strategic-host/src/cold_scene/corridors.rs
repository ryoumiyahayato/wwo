//! Cold P77 joins. No simulation writes and no per-frame file access.
use super::*;
use flate2::read::GzDecoder;
use serde::{de::DeserializeOwned, Deserialize};
use std::io::{BufRead, BufReader};

pub(super) const VILLAGE_MPP: f64 = 5000. / camera::SCALE_TARGET_PIXELS;

#[derive(Default)]
pub(super) struct Layout {
    pub(super) anchor: Geo,
    pub(super) villages: Vec<Geo>,
    pub(super) exits: Vec<Geo>,
}
#[derive(Deserialize)]
struct Cluster {
    city_key: String,
    lon_lat: Vec<Geo>,
}
#[derive(Deserialize)]
struct Node {
    anchor_lon_lat: Geo,
    members: Vec<Member>,
    exits: Vec<Exit>,
}
#[derive(Deserialize)]
struct Member {
    kind: String,
    id: String,
}
#[derive(Deserialize)]
struct Exit {
    lon_lat: Geo,
}
#[derive(Deserialize)]
struct Leg {
    mode: String,
    edge_id: String,
    grade_1900: Option<u8>,
    lon_lat: Vec<Geo>,
}

fn rows<T: DeserializeOwned>(bytes: &[u8]) -> impl Iterator<Item = io::Result<T>> + '_ {
    BufReader::new(GzDecoder::new(bytes))
        .lines()
        .map(|line| Ok(serde_json::from_str(&line?)?))
}

pub(super) fn layouts() -> io::Result<BTreeMap<String, Layout>> {
    let mut result = BTreeMap::new();
    for row in rows::<Node>(include_bytes!(
        "../../../../data/world_map/corridors_1900/nodes.jsonl.gz"
    )) {
        let node = row?;
        for member in node.members.into_iter().filter(|m| m.kind == "city") {
            let exits = node.exits.iter().map(|e| e.lon_lat).collect();
            if result
                .insert(
                    member.id,
                    Layout {
                        anchor: node.anchor_lon_lat,
                        exits,
                        ..Default::default()
                    },
                )
                .is_some()
            {
                return Err(invalid("duplicate P77 city"));
            }
        }
    }
    for row in rows::<Cluster>(include_bytes!(
        "../../../../data/world_map/corridors_1900/villages_deterministic.jsonl.gz"
    )) {
        let row = row?;
        let layout = result
            .get_mut(&row.city_key)
            .ok_or_else(|| invalid(&row.city_key))?;
        if !layout.villages.is_empty() {
            return Err(invalid("duplicate village group"));
        }
        layout.villages = row.lon_lat;
    }
    if result.len() != 1662 || result.values().map(|r| r.villages.len()).sum::<usize>() != 5895 {
        return Err(invalid("incomplete P77 settlement join"));
    }
    Ok(result)
}

/// Keyed by the transport segment ID (or synthetic P77 edge ID).
/// Grade is read when rebuilding the cached ground. Live density/closures
/// can be projected from formal_freight and detention without owning them.
pub(crate) trait CorridorState {
    fn grade(&self, _edge: &str, opening: u8) -> u8 {
        opening
    }
    fn density(&self, _edge: &str) -> f64 {
        1.
    }
}
pub(crate) struct Opening;
impl CorridorState for Opening {}
impl CorridorState for TransportNetwork {
    fn density(&self, edge: &str) -> f64 {
        if self
            .availability(edge)
            .is_some_and(|a| a.open && a.capacity_units > 0)
        {
            1.
        } else {
            0.
        }
    }
}

// Relative addresses in the existing city_water buffer. Each occupied
// degree owns 8×8 list heads. A segment is stored once even at cell seams.
pub(crate) fn encode(words: &mut Vec<u32>, state: &dyn CorridorState) -> io::Result<()> {
    let base = words.len();
    words[360 * 180] = base as u32;
    words.resize(base + 360 * 180, 0);
    let mut count = 0;
    for leg in rows::<Leg>(include_bytes!(
        "../../../../data/world_map/corridors_1900/corridors.jsonl.gz"
    )) {
        let leg = leg?;
        if leg.mode != "land" {
            continue;
        }
        let grade = state.grade(
            &leg.edge_id,
            leg.grade_1900.ok_or_else(|| invalid(&leg.edge_id))?,
        );
        if grade > 3 {
            return Err(invalid("bad road grade"));
        }
        for line in leg.lon_lat.windows(2) {
            let [x, y] = line[0];
            let [u, v] = line[1];
            let segment = words.len() as u32;
            words.extend([x, y, u, v].map(|f| (f as f32).to_bits()));
            words.push(u32::from(grade));
            count += 1;
            let dx = 0.002 / y.abs().max(v.abs()).to_radians().cos().max(0.05);
            let cell = |f: f64| (f * 8.).floor() as i32;
            for j in cell(y.min(v) - 0.002)..=cell(y.max(v) + 0.002) {
                for i in cell(x.min(u) - dx)..=cell(x.max(u) + dx) {
                    let col = (i + 1440).rem_euclid(2880) as usize;
                    let row = (j + 720).clamp(0, 1439) as usize;
                    let degree = base + (row / 8) * 360 + col / 8;
                    if words[degree] == 0 {
                        words[degree] = words.len() as u32;
                        words.resize(words.len() + 64, 0);
                    }
                    let head = words[degree] as usize + (row % 8) * 8 + col % 8;
                    let prev = words[head];
                    words[head] = words.len() as u32;
                    words.extend([segment, prev]);
                }
            }
        }
    }
    eprintln!(
        "P77 land segments={count} district+road words={}",
        words.len()
    );
    if count != 134236 {
        return Err(invalid("incomplete land corridor data"));
    }
    Ok(())
}
