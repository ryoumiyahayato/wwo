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

// Adjacent chords share endpoints. A bucket stores runs into that vertex stream,
// not copies of the chords. High two bits hold the grade, low 30 the metre chainage.
pub(crate) fn encode(words: &mut Vec<u32>, state: &dyn CorridorState) -> io::Result<()> {
    let base = words.len();
    words[360 * 180] = base as u32;
    words.resize(base + 360 * 180, 0);
    let mut count = 0;
    let mut bins = std::collections::BTreeMap::<(usize, usize), Vec<(u32, u32)>>::new();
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
        let mut distance = 0.;
        for (i, &[x, y]) in leg.lon_lat.iter().enumerate() {
            let segment = words.len() as u32;
            words.extend([
                (x as f32).to_bits(),
                (y as f32).to_bits(),
                (u32::from(grade) << 30) | (distance as u32),
            ]);
            let Some(&[u, v]) = leg.lon_lat.get(i + 1) else {
                break;
            };
            count += 1;
            let cos = y.abs().max(v.abs()).to_radians().cos().max(0.05);
            distance += ((u - x) * cos).hypot(v - y) * 111195.;
            // Include the outer shoulder of a parallel road at the largest active scale.
            let dx = 0.003 / cos;
            let cell = |f: f64| (f * 16.).floor() as i32;
            for j in cell(y.min(v) - 0.003)..=cell(y.max(v) + 0.003) {
                for i in cell(x.min(u) - dx)..=cell(x.max(u) + dx) {
                    let col = (i + 2880).rem_euclid(5760) as usize;
                    let row = (j + 1440).clamp(0, 2879) as usize;
                    let degree = base + (row / 16) * 360 + col / 16;
                    let runs = bins
                        .entry((degree, (row % 16) * 16 + col % 16))
                        .or_default();
                    if let Some((_, end)) = runs.last_mut().filter(|r| r.1 == segment) {
                        *end += 3;
                    } else {
                        runs.push((segment, segment + 3));
                    }
                }
            }
        }
    }
    for ((degree, cell), runs) in bins {
        if words[degree] == 0 {
            words[degree] = words.len() as u32;
            words.resize(words.len() + 256, 0);
        }
        let head = words[degree] as usize + cell;
        words[head] = words.len() as u32;
        words.push(runs.len() as u32);
        for (start, end) in runs {
            words.extend([start, end]);
        }
    }
    eprintln!(
        "P77 land segments={count} district+road words={}",
        words.len()
    );
    let manifest: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../data/world_map/corridors_1900/manifest.json"
    ))?;
    if manifest["land_segments"] != count || manifest["wet_land_segments"] != 0 {
        return Err(invalid("incomplete land corridor data"));
    }
    Ok(())
}
