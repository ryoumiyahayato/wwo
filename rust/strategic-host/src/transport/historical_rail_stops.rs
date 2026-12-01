//! Documented intermediate stops reuse an existing operating railway service.
//! This imports identities, not the modern display polyline or extra capacity.
use super::*;

#[derive(Deserialize)]
struct StopCatalogue {
    schema_id: String,
    bindings: Vec<StopBinding>,
}
#[derive(Deserialize)]
struct StopBinding {
    parent_segment: String,
    from: String,
    stop: String,
    to: String,
    before_segment: String,
    after_segment: String,
    split_basis_points: u32,
    parent_profile: SegmentProfile,
    source_fact: String,
    source: String,
    profile_basis: String,
}

impl Builder {
    pub(super) fn import_rail_stops(&mut self, sources: &WorldSources) -> io::Result<()> {
        let rows: StopCatalogue = serde_json::from_slice(include_bytes!(
            "../../../../data/alpha/historical_transport_network_1900/rail_intermediate_stops.json"
        ))?;
        if rows.schema_id != "historical_rail_intermediate_stops_v1" {
            return Err(invalid("unknown intermediate rail stop catalogue"));
        }
        let identities: MapRows = serde_json::from_slice(MAP_IDENTITIES)?;
        for row in rows.bindings {
            let parent = self.segments.iter().find(|s| s.id == row.parent_segment)
                .cloned().ok_or_else(|| invalid("intermediate stop has no operating parent railway"))?;
            if parent.mode != TransportMode::Rail || !parent.bidirectional
                || parent.from != row.from || parent.to != row.to
                || parent.profile != row.parent_profile || parent.profile.travel_minutes < 2
                || parent.profile.cost_units < 2 || !(1..10_000).contains(&row.split_basis_points)
                || row.stop == parent.from || row.stop == parent.to
                || row.before_segment == row.after_segment
                || self.segments.iter().any(|s| s.id == row.before_segment || s.id == row.after_segment)
                || self.shared_services.contains_key(&parent.id)
            {
                return Err(invalid("invalid or changed released intermediate railway profile"));
            }
            let (_, _, label, point, kind, from, until, polity) = identities.places.iter()
                .find(|(id, ..)| id == &row.stop)
                .ok_or_else(|| invalid("intermediate railway stop has no dated place identity"))?;
            let unit = self.catalogue.nodes[&parent.from].unit.as_deref()
                .filter(|unit| self.catalogue.nodes[&parent.to].unit.as_deref() == Some(*unit))
                .ok_or_else(|| invalid("intermediate stop must stay within its parent railway jurisdiction"))?
                .to_owned();
            if *kind != MapIdentityKind::Place || from.as_str() > BASELINE || until.as_str() <= BASELINE
                || polity.as_ref().and_then(|p| sources.polity_population_bindings().get(p)).map(String::as_str) != Some(unit.as_str())
                || row.source_fact.is_empty() || row.source.is_empty() || row.profile_basis.is_empty()
                || self.catalogue.nodes.get(&row.stop).is_some_and(|n| n.unit.as_deref().is_some_and(|u| u != unit.as_str()))
            {
                return Err(invalid("intermediate stop lacks matching historical jurisdiction or source"));
            }
            self.register(&row.stop, NodeKind::City, label, Some(&unit), Some(*point));
            // This identity was previously present without an operating connection.
            // The source has now admitted it as a stop on an existing railway.
            self.kinds.insert(row.stop.clone(), NodeKind::City);
            self.catalogue.nodes.get_mut(&row.stop).unwrap().unit = Some(unit.clone());
            self.cities.insert((unit, key(row.stop.trim_start_matches("place:"))), row.stop.clone());
            let split = |total: u32| -> u32 {
                (u64::from(total) * u64::from(row.split_basis_points)).div_ceil(10_000) as u32
            };
            let first = SegmentProfile {
                travel_minutes: split(parent.profile.travel_minutes).clamp(1, parent.profile.travel_minutes - 1),
                cost_units: split(parent.profile.cost_units).clamp(1, parent.profile.cost_units - 1),
                capacity_units: parent.profile.capacity_units,
                risk_points: split(parent.profile.risk_points),
            };
            let second = SegmentProfile {
                travel_minutes: parent.profile.travel_minutes - first.travel_minutes,
                cost_units: parent.profile.cost_units - first.cost_units,
                capacity_units: parent.profile.capacity_units,
                risk_points: parent.profile.risk_points - first.risk_points,
            };
            let source = format!("{}; {}; {}; shared operating service {}",
                row.source_fact, row.source, row.profile_basis, parent.id);
            for (id, from, to, profile) in [
                (&row.before_segment, &parent.from, &row.stop, first),
                (&row.after_segment, &row.stop, &parent.to, second),
            ] {
                self.catalogue.evidence.insert(id.clone(),
                    evidence(NetworkLayer::Detailed, source.clone(), None));
                self.segments.push(TransportSegment {
                    id: id.clone(), from: from.clone(), to: to.clone(), mode: TransportMode::Rail,
                    bidirectional: true, profile, prototype_only: parent.prototype_only,
                });
            }
            self.shared_services.insert(parent.id, vec![row.before_segment, row.after_segment]);
        }
        Ok(())
    }
}
