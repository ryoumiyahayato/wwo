//! V7 shares the existing Black Sea allowance and Russian port budget.
use super::*;

const RU: &str = "russian_empire";
const TR: &str = "ottoman_empire";
const ODESSA: &str = "water:russian_empire:odessa";
const ISTANBUL: &str = "water:istanbul";

#[derive(Deserialize)]
struct Book { nodes: Vec<Gateway>, edges: Vec<Lane> }
#[derive(Deserialize)]
struct Gateway { id: String, coordinate_id: String, coordinate_authority: String, lon_lat: [f64; 2] }
#[derive(Deserialize)]
struct Lane { id: String, from_node: String, to_node: String, region: String }

impl Builder {
    pub(super) fn black_sea(&mut self) -> io::Result<()> {
        let fail = || invalid("invalid V7 Black Sea corridor or gateway");
        let book: Book = serde_json::from_str(crate::transport_v2::SEA_JSON)?;
        let lane = book.edges.iter().find(|e| e.id == BLACK_SEA).ok_or_else(fail)?;
        if lane.region != "black_sea" || lane.from_node != "ge_batumi" || lane.to_node != "tr_istanbul"
            || self.catalogue.evidence.contains_key(BLACK_SEA) || self.aliases.contains_key(BLACK_SEA)
            || self.kinds.contains_key(BATUM_PORT) { return Err(fail()); }
        let ports = crate::formal_bootstrap::navy::catalogue()?;
        let istanbul = ports.ports.get("port_istanbul").ok_or_else(fail)?;
        for (id, geo, name, unit) in [
            (&lane.from_node, "geonames:615532", "Batumi", RU),
            (&lane.to_node, "geonames:745044", "Constantinople", TR),
        ] {
            let port = book.nodes.iter().find(|n| &n.id == id).ok_or_else(fail)?;
            let city = self.cities.get(&(unit.into(), key(name))).ok_or_else(fail)?;
            let node = self.catalogue.nodes.get(city).ok_or_else(fail)?;
            // The city seat and the water gateway have separate coordinates.
            if port.coordinate_id != geo || port.coordinate_authority != "gateway"
                || self.positions.get(&key(name)) != Some(&port.lon_lat)
                || node.unit.as_deref() != Some(unit) || self.kinds.get(city) != Some(&NodeKind::City)
                || (unit == RU && (node.point != Some(port.lon_lat) || self.piers.contains_key(city)))
                || (unit == TR && (istanbul.transport_node_id != ISTANBUL || istanbul.market_unit != TR
                    || istanbul.lon_lat != Some(port.lon_lat) || !self.segments.iter().any(|s|
                        s.mode == TransportMode::PortTransfer && &s.from == city && s.to == ISTANBUL)))
            { return Err(fail()); }
        }
        let old = self.segments.iter_mut().find(|s| s.id == "sea:013").ok_or_else(fail)?;
        if old.from != ODESSA || old.to != ISTANBUL || old.mode != TransportMode::Shipping
            || old.prototype_only || !old.bidirectional || old.profile.capacity_units != 64 * 3
            || old.profile.travel_minutes != 3 * 1440 { return Err(fail()); }
        old.profile.capacity_units = 32 * 3;
        self.catalogue.evidence.get_mut("sea:013").ok_or_else(fail)?.source
            .push_str("; V7 Black Sea split: 192 slots shared equally by Odessa and Batum");
        self.import_sea(Maritime {
            corridor_id: BLACK_SEA.into(), origin_port: "Batumi".into(), destination_port: "Constantinople".into(),
            origin_entity_id: RU.into(), destination_entity_id: TR.into(), duration_days: 5,
            capacity_index: 32, mode: "steamship".into(), confidence_bp: 5200,
        }, "maritime_corridors_1900.json/edges; 1892 postal timetable p.63, Constantinople – Samsun – Giresun – Trabzon – Batum; model 5 days both ways, 14-day interval, 6-day phase difference; 192/2 slots")?;
        let edge = self.segments.last().ok_or_else(fail)?;
        if edge.id != BLACK_SEA || edge.from != BATUM_PORT || edge.to != ISTANBUL
            || edge.profile.capacity_units + 96 != 192 { return Err(fail()); }
        Ok(())
    }

    pub(super) fn seal_black_sea(&mut self) -> io::Result<()> {
        let mut sum = 0u32;
        for edge in &self.segments {
            let port = edge.mode == TransportMode::PortTransfer
                && (edge.to.starts_with("water:") || edge.prototype_only)
                && self.catalogue.nodes[&edge.from].unit.as_deref() == Some(RU);
            if port { sum += edge.profile.capacity_units; }
            if port || edge.id == "sea:013" || edge.id == BLACK_SEA {
                // Earlier allocations cannot be grandfathered into this new opening.
                self.catalogue.former_profiles.remove(&edge.id);
            }
        }
        if sum != self.catalogue.domestic[RU].port_capacity_index {
            return Err(invalid("V7 Russian port budget mismatch"));
        }
        Ok(())
    }
}
