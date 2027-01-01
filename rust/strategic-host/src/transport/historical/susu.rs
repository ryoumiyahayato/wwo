//! A reserved share of the Straits service. No domestic access or public timetable.
use super::*;
use crate::formal_macro::susu::{POINT, SHORE};

pub(crate) const SEA: &str = "sea:sg_singapore__id_pangkalan_susu";
pub(in crate::transport) const SINGAPORE: &str = crate::formal_macro::susu::SG;
pub(in crate::transport) const STOPS: [&str; 4] = [
    SINGAPORE, "water:cshapes_gw_827:singapore_city", "water:cshapes_gw_850:pangkalan_susu", SHORE,
];
pub(in crate::transport) const LINES: [&str; 3] = [
    "transfer:water:cshapes_gw_827:singapore_city", SEA, "transfer:water:cshapes_gw_850:pangkalan_susu",
];
pub(in crate::transport) fn restricted(id: &str) -> bool { id == SEA || id == LINES[2] }

// Reverse sea:125 from Singapore to the Malacca Strait. The final approach uses
// KM 83/2022, Lampiran I, p.9 as a water reference only, not a historical draft.
pub(super) const VIA: &[[f64; 2]] = &[
    [103.84,1.24],[103.81,1.2],[103.65,1.15],[103.37,1.22],[102.58,1.66],
    [101.87,2.05],[101.15,2.61],[99.73,3.7],[99.0,4.25],[98.50,4.32],
    [98.39053,4.22022],[98.37012,4.19147],[98.33552,4.16436],[98.32296,4.14272],
    [98.31759,4.13692],[98.30999,4.13130],[98.30112,4.12741],[98.29136,4.12516],
    [98.27823,4.12463],[98.27124,4.12558],[98.25507,4.13015],[98.25109,4.13212],
    [98.24968,4.13337],[98.24588,4.13775],[98.24210,4.14042],[98.23828,4.14161],
    [98.23473,4.14172],[98.22973,4.14069],[98.22389,4.13811],[98.21861,4.13501],
    [98.20402,4.11789],
];

impl Builder {
    pub(super) fn susu(&mut self) -> io::Result<()> {
        let priok = "water:cshapes_gw_850:tanjong_priok";
        let main = self.aliases.get("sea:137").map_or("sea:137", String::as_str);
        if !self.segments.iter().any(|e| e.id == LINES[0] && e.from == SINGAPORE && e.to == STOPS[1]
            && e.mode == TransportMode::PortTransfer && e.bidirectional && !e.prototype_only)
            || self.kinds.contains_key(SHORE) || self.kinds.contains_key(STOPS[2]) {
            return Err(invalid("invalid Singapore or Susu terminal"));
        }
        for (id, mode, from, total, share) in [
            (main, TransportMode::Shipping, STOPS[1], 96, 12),
            ("transfer:water:cshapes_gw_850:tanjong_priok", TransportMode::PortTransfer,
                "hub:cshapes_gw_850:tanjong_priok", 0, 8),
        ] {
            let edge = self.segments.iter_mut().find(|e| e.id == id && e.mode == mode
                && e.from == from && e.to == priok && e.bidirectional && !e.prototype_only
                && (total == 0 || total == e.profile.capacity_units) && e.profile.capacity_units > share)
                .ok_or_else(|| invalid("missing Priok capacity for Susu"))?;
            edge.profile.capacity_units -= share;
            self.catalogue.former_profiles.remove(id);
            let record = self.catalogue.evidence.get_mut(id).ok_or_else(|| invalid("missing Priok source"))?;
            record.source.push_str(&format!("; V18: {share} reassigned to Susu, {} retained", edge.profile.capacity_units));
        }
        // An industrial quay is not a residential or civic service center.
        for (id,kind) in [(SHORE, NodeKind::Junction), (STOPS[2], NodeKind::Port)] {
            self.register(id,kind,"Pangkalan Susu",Some("cshapes_gw_850"),Some(POINT));
        }
        self.add(LINES[2].into(),SHORE,STOPS[2],TransportMode::PortTransfer,
            SegmentProfile { travel_minutes:90,cost_units:4,capacity_units:8,risk_points:1 },
            evidence(NetworkLayer::Transfer,"Pangkalan Susu: 8 handling slots from Tanjong Priok".into(),None));
        let mut previous = self.catalogue.nodes[STOPS[1]].point.ok_or_else(|| invalid("missing Singapore position"))?;
        let mut km = 0.0;
        for &point in VIA.iter().chain(std::iter::once(&POINT)) {
            km += crate::transport::map_data::distance_km(previous,point);
            previous = point;
        }
        // Conservative six-knot effective passage; catalogue sea profiles use whole days.
        let days = (km / (6.0 * 1.852 * 24.0)).ceil() as u32;
        self.add(SEA.into(),STOPS[1],STOPS[2],TransportMode::Shipping,
            SegmentProfile { travel_minutes:days * 1440,cost_units:days * 8,capacity_units:12,risk_points:5 },
            evidence(NetworkLayer::Maritime,format!("V18: sea:137 share 12, {km:.1} km at model 6 kn, {days} days"),None));
        let mut handling = 0;
        for edge in &self.segments {
            if edge.mode == TransportMode::PortTransfer && (edge.to.starts_with("water:") || edge.prototype_only)
                && self.catalogue.nodes[&edge.from].unit.as_deref() == Some("cshapes_gw_850") {
                handling += edge.profile.capacity_units;
                self.catalogue.former_profiles.remove(&edge.id);
            }
        }
        if handling != self.catalogue.domestic["cshapes_gw_850"].port_capacity_index {
            return Err(invalid("Susu handling exceeds or loses the original port allocation"));
        }
        Ok(())
    }
}
