//! V12. Refine the existing Irrawaddy reach. Share steamship and handling budgets.
use super::*;

const INDIA: &str = "cshapes_gw_750";
const STRAITS: &str = "cshapes_gw_827";
const RANGOON: &str = "place:rangoon";
const FIELD: &str = "hub:cshapes_gw_750:yenangyaung";
const SINGAPORE: &str = "sea:mm_rangoon__sg_singapore";
const CALCUTTA: &str = "sea:mm_rangoon__in_kolkata";

#[derive(Deserialize)]
struct Book { nodes: Vec<Gateway>, edges: Vec<Lane> }
#[derive(Deserialize)]
struct Gateway { id: String, coordinate_id: String, lon_lat: [f64; 2] }
#[derive(Deserialize)]
struct Lane { id: String, from_node: String, to_node: String, region: String, via_gc_km: f64 }

impl Builder {
    pub(super) fn rangoon(&mut self) -> io::Result<()> {
        let fail = || invalid("invalid Rangoon feeder or shared berth");
        let book: Book = serde_json::from_str(crate::transport_v2::SEA_JSON)?;
        for (node, geo, point) in [
            ("mm_rangoon", "geonames:1298824", [96.15611, 16.80528]),
            ("sg_singapore", "geonames:1880252", [103.85007, 1.28967]),
            ("in_kolkata", "place:kolkata", [88.369126, 22.569579]),
        ] {
            if !book.nodes.iter().any(|n| n.id == node && n.coordinate_id == geo && n.lon_lat == point) {
                return Err(fail());
            }
        }
        // Split in whole capacity-index units (three slots). An odd unit
        // stays on the trunk. Model 500 km per day along the V2 waypoints.
        for (id, endpoint, port, unit, trunk, index, km, confidence) in [
            (SINGAPORE, "sg_singapore", "Singapore City", STRAITS, "sea:125", 48u32, 2121.4, 4400),
            (CALCUTTA, "in_kolkata", "Calcutta", INDIA, "sea:042", 55u32, 1442.1, 5200),
        ] {
            let lane = book.edges.iter().find(|e| e.id == id).ok_or_else(fail)?;
            if lane.region != "indian" || lane.from_node != "mm_rangoon" || lane.to_node != endpoint
                || lane.via_gc_km != km || self.catalogue.evidence.contains_key(id) || self.aliases.contains_key(id) {
                return Err(fail());
            }
            let city = self.cities.get(&(unit.into(), key(port))).ok_or_else(fail)?;
            let original = self.aliases.get(trunk).map_or(trunk, String::as_str);
            let position = self.segments.iter().position(|s| s.id == original).ok_or_else(fail)?;
            let old = &self.segments[position];
            if old.mode != TransportMode::Shipping || !old.bidirectional || old.prototype_only
                || old.profile.capacity_units != index * 3 { return Err(fail()); }
            let berth = self.segments.iter().find(|s| s.mode == TransportMode::PortTransfer && &s.from == city
                && (s.to == old.to || s.to == old.from)).ok_or_else(fail)?.to.clone();
            let share = index / 2;
            self.segments[position].profile.capacity_units -= share * 3;
            self.catalogue.evidence.get_mut(original).ok_or_else(fail)?.source
                .push_str(&format!("; V12: {} of {} slots reassigned to {id}", share * 3, index * 3));
            self.catalogue.former_profiles.remove(original);
            self.import_sea(Maritime {
                corridor_id: id.into(), origin_port: "Rangoon".into(), destination_port: port.into(),
                origin_entity_id: INDIA.into(), destination_entity_id: unit.into(),
                duration_days: (lane.via_gc_km / 500.).ceil() as u32, capacity_index: share,
                mode: "steamship".into(), confidence_bp: confidence,
            }, &format!("maritime_corridors_1900.json/edges; V12 model 500 km/day, shared with {trunk}"))?;
            let edge = self.segments.last().ok_or_else(fail)?;
            if edge.id != id || edge.to != berth || edge.profile.capacity_units != share * 3 {
                return Err(fail());
            }
        }
        Ok(())
    }

    pub(super) fn seal_rangoon(&mut self) -> io::Result<()> {
        let mut sum = 0;
        for edge in &self.segments {
            if edge.mode == TransportMode::PortTransfer && (edge.to.starts_with("water:") || edge.prototype_only)
                && self.catalogue.nodes[&edge.from].unit.as_deref() == Some(INDIA) {
                sum += edge.profile.capacity_units;
                self.catalogue.former_profiles.remove(&edge.id);
            }
        }
        if sum != self.catalogue.domestic[INDIA].port_capacity_index {
            return Err(invalid("V12 British India port budget mismatch"));
        }
        Ok(())
    }

    pub(super) fn irrawaddy(&mut self, mut river: River) -> io::Result<()> {
        let fail = || invalid("invalid Irrawaddy oil landing");
        if river.entity_ids != [INDIA] || river.hubs != ["Rangoon", "Prome", "Mandalay"]
            || self.kinds.contains_key(FIELD) { return Err(fail()); }
        // district_resources_1900.json, field 6033. Use the well location,
        // not the modern district centroid near Prome. No overland spur.
        let point = [94.880, 20.460];
        let name = "Yenangyaung";
        let station = self.city(INDIA, Some(INDIA), name, Some(point));
        if station != FIELD { return Err(fail()); }
        river.hubs.insert(2, name.into());
        self.import_river(river)?;
        // Keep the landing on the waterway only. The generic domestic
        // component pass must not create an area-to-field access link.
        self.cities.remove(&(INDIA.into(), key(name)));
        Ok(())
    }

    pub(super) fn bind_rangoon(&mut self) -> io::Result<()> {
        let fail = || invalid("unbound Rangoon warehouse or river landing");
        let city = self.cities.get(&(INDIA.into(), key("Rangoon"))).ok_or_else(fail)?.clone();
        let point = self.catalogue.nodes.get(&city).and_then(|n| n.point).ok_or_else(fail)?;
        if point != [96.15611, 16.80528] || !self.kinds.contains_key(FIELD)
            || !self.segments.iter().any(|s| s.from == city && s.to.starts_with("landing:")
                && s.mode == TransportMode::PortTransfer) { return Err(fail()); }
        if city == RANGOON { return Ok(()); }
        self.register(RANGOON, NodeKind::Identity, "Rangoon", Some(INDIA), Some(point));
        let warehouse = self.catalogue.nodes.get(RANGOON).ok_or_else(fail)?;
        if warehouse.point != Some(point) || warehouse.unit.as_deref().is_some_and(|u| u != INDIA)
            || self.catalogue.map_targets.get(RANGOON).is_some_and(|p| p != &city)
            || self.segments.iter().any(|s| s.from == RANGOON || s.to == RANGOON) {
            return Err(fail());
        }
        self.catalogue.map_targets.insert(RANGOON.into(), city);
        self.catalogue.no_transport_evidence.remove(RANGOON);
        Ok(())
    }
}
