use super::*;
use crate::administrative::REGIONAL_MAP_RELEASE;
use serde::Deserialize;
use std::fs::File;

/// Opening country contacts and fixed district contacts. Only geometry is cached.
pub(in crate::formal_bootstrap::ai) struct Borders {
    opening: BTreeSet<(String, String)>,
    districts: BTreeSet<(AdminId, AdminId)>,
}

fn ordered<T: Ord>(a: T, b: T) -> (T, T) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

impl Borders {
    pub(in crate::formal_bootstrap::ai) fn open(
        sources: &WorldSources,
        admin: &AdministrativeOpening,
        models: &Path,
    ) -> io::Result<Self> {
        #[derive(Deserialize)]
        struct Units {
            units: Vec<Feature>,
        }
        #[derive(Deserialize)]
        struct Feature {
            id: String,
            geometry_feature_id: String,
        }
        #[derive(Deserialize)]
        struct Boundaries {
            boundaries: Vec<Boundary>,
        }
        #[derive(Deserialize)]
        struct Boundary {
            source_features: [String; 2],
        }
        let units: Units =
            serde_json::from_slice(include_bytes!("../../../../data/world_map/historical/political_units_1900.json"))?;
        // Use the two provider features sharing each edge, independent of its drawn points.
        let edges: Boundaries =
            serde_json::from_slice(include_bytes!("../../../../data/presentation/political_border_display_r3.json"))?;
        let owners: BTreeMap<_, _> = units
            .units
            .into_iter()
            .filter_map(|feature| {
                let polity = sources.polities().get(&feature.id)?;
                let owner = match polity.relationship.as_str() {
                    "independent_state" | "belligerent_state" => polity,
                    _ => sources.authority(&polity.id)?.0,
                };
                Some((feature.geometry_feature_id, format!("organization:gov_{}", owner.id)))
            })
            .collect();
        let opening = edges
            .boundaries
            .into_iter()
            .filter_map(|edge| {
                let [a, b] = edge.source_features;
                let (a, b) = (owners.get(&a)?, owners.get(&b)?);
                (a != b).then(|| ordered(a.clone(), b.clone()))
            })
            .collect();
        let mut districts = BTreeSet::new();
        if !admin.market_regions.is_empty() {
            if let Some(root) = models.parent() {
                let path = root.join("maps").join(REGIONAL_MAP_RELEASE).join("world.json");
                match File::open(path) {
                    Ok(file) => districts = Self::district_contacts(file)?,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(Self { opening, districts })
    }

    fn district_contacts(file: File) -> io::Result<BTreeSet<(AdminId, AdminId)>> {
        #[derive(Deserialize)]
        struct Map {
            admin: Vec<District>,
        }
        #[derive(Deserialize)]
        struct District {
            admin_id: Option<AdminId>,
            level: Option<u8>,
            #[serde(default)]
            outlines: Vec<Vec<[f64; 2]>>,
        }
        let map: Map = serde_json::from_reader(std::io::BufReader::new(file))?;
        let mut contacts = BTreeSet::new();
        let mut owners = BTreeMap::new();
        for district in map.admin {
            let Some(id) = district.admin_id.filter(|_| district.level == Some(2)) else { continue };
            for ring in district.outlines {
                // An entire shared segment is required. A shared corner or overlapping bounds do not count.
                for edge in ring.windows(2) {
                    let vertices = |point: [f64; 2]| point.map(|v| (v * 1_000_000.).round() as i64);
                    let (a, b) = ordered(vertices(edge[0]), vertices(edge[1]));
                    if a == b {
                        continue;
                    }
                    let other = *owners.entry((a, b)).or_insert(id);
                    if other != id {
                        contacts.insert(ordered(id, other));
                    }
                }
            }
        }
        Ok(contacts)
    }

    pub(super) fn current(&self, world: &InitialWorld) -> BTreeMap<String, BTreeSet<String>> {
        // After a partial cession only identified district edges can locate that country's frontier.
        let mut changed = BTreeSet::new();
        for (&id, region) in &world.administrative_opening.market_regions {
            if region.level != 2 {
                continue;
            }
            if let Some(owner) =
                world.administrative_opening.initial.get(id).and_then(|s| s.controlling_government_org_id.as_deref())
            {
                let current = world.administration().get(id).and_then(|s| s.controlling_government_org_id.as_deref());
                if current != world.government_at(None, Some(owner)) {
                    changed.insert(owner);
                }
            }
        }
        let owner = |opening| (!changed.contains(opening)).then(|| world.government_at(None, Some(opening))).flatten();
        let country_edges = self.opening.iter().filter_map(|(a, b)| Some((owner(a.as_str())?, owner(b.as_str())?)));
        let district = |id| world.administration().get(id)?.controlling_government_org_id.as_deref();
        let district_edges = self.districts.iter().filter_map(|&(a, b)| Some((district(a)?, district(b)?)));
        let mut neighbors = BTreeMap::<String, BTreeSet<String>>::new();
        for (a, b) in country_edges.chain(district_edges).filter(|(a, b)| a != b) {
            neighbors.entry(a.into()).or_default().insert(b.into());
            neighbors.entry(b.into()).or_default().insert(a.into());
        }
        neighbors
    }
}
