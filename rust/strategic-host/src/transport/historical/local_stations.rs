use super::*;

#[derive(Deserialize)]
struct Station {
    city: String,
    station: String,
    terminal_anchor: [f64; 2],
    station_ref: String,
    local_limit_km: f64,
    old_km: f64,
}

impl Builder {
    pub(super) fn bind_local_stations(&mut self) -> io::Result<()> {
        let rows: Vec<Station> = serde_json::from_str(include_str!(
            "../../../../../data/formal/build494/station.json"
        ))?;
        let lines: Vec<Vec<String>> = serde_json::from_str(include_str!(
            "../../../../../data/formal/build495/station_lines.json"
        ))?;
        let mut stops = BTreeMap::new();
        // Keep city coordinates for the atlas. Only the freight endpoint moves.
        for row in rows {
            if row.old_km <= row.local_limit_km { continue; }
            let place = format!("place:{}", row.city);
            let point = self.catalogue.nodes.get(&place).and_then(|n| n.point)
                .ok_or_else(|| invalid(format!("missing station town {place}")))?;
            let km = super::super::map_data::distance_km(point, row.terminal_anchor);
            if km > row.local_limit_km {
                return Err(invalid(format!("non-local station {place} ({km} km)")));
            }
            let id = format!("station:fr:{}", row.city);
            self.register(&id, NodeKind::City, &row.station, Some("country_fra"), Some(row.terminal_anchor));
            self.catalogue.no_transport_evidence.remove(&place);
            self.catalogue.notes.remove(&place);
            self.catalogue.map_targets.insert(place, id.clone());
            stops.insert(row.city, (id, row.station_ref));
        }
        for line in lines {
            for pair in line.windows(2) {
                let endpoint = |city: &str| stops.get(city).cloned()
                    .unwrap_or_else(|| {
                        let place = format!("place:{city}");
                        let node = self.catalogue.map_targets.get(&place).cloned().unwrap_or(place);
                        (node, city.to_owned())
                    });
                let (a, a_ref) = endpoint(&pair[0]);
                let (b, b_ref) = endpoint(&pair[1]);
                let point = |id: &str| self.catalogue.nodes.get(id).and_then(|n| n.point)
                    .ok_or_else(|| invalid(format!("missing rail point {id}")));
                // Compressed corridors between represented stops. Use the
                // existing rail tariff and capacity with a detour allowance.
                let km = super::super::map_data::distance_km(point(&a)?, point(&b)?) * 1.2;
                self.add(format!("rail:fr:local:{}:{}", pair[0], pair[1]), &a, &b, TransportMode::Rail,
                    super::super::map_data::prototype_profile(TransportMode::Rail, km),
                    evidence(NetworkLayer::Detailed, format!(
                        "French rail map 1896 https://catalogue.bnf.fr/ark:/12148/cb40688719f {a_ref} - {b_ref}"
                    ), None));
            }
        }
        Ok(())
    }
}
