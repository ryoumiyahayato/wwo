use super::*;
use crate::formal_macro::assam::{FIELD, STILL, RAIL, MILES};

impl Builder {
    pub(super) fn assam_rail(&mut self) -> io::Result<()> {
        const RAJ: &str = "cshapes_gw_750";
        let fail = || invalid("invalid Assam railway allocation or terminal");
        let key = "rail:in:howrah_patna".to_owned();
        let id = self.aliases.get(&key).unwrap_or(&key);
        let line = self.segments.iter_mut().find(|s| s.id == *id).ok_or_else(fail)?;
        if line.mode != TransportMode::Rail || line.prototype_only || !line.bidirectional
            || line.profile.capacity_units != 96 || self.aliases.contains_key(RAIL)
            || self.catalogue.evidence.contains_key(RAIL)
            || [&line.from, &line.to].iter().any(|p| self.catalogue.nodes[*p].unit.as_deref() != Some(RAJ))
        { return Err(fail()); }
        line.profile.capacity_units = 84;
        self.catalogue.former_profiles.remove(id);
        self.catalogue.evidence.get_mut(id).ok_or_else(fail)?.source
            .push_str("; V40 model allocation: 84 + 12 on the isolated D.S. section");
        for (id,name,point) in [(FIELD,"Digboi",[95.630,27.380]),
            (STILL,"Margherita",[95.66796,27.28482])] {
            if self.kinds.contains_key(id) || self.catalogue.map_targets.contains_key(id) { return Err(fail()); }
            self.register(id, NodeKind::Junction, name, Some(RAJ), Some(point));
        }
        let mut source = evidence(NetworkLayer::Detailed, format!(
            "Dibru–Sadiya Railway, Makum Junction–Dihing Bridge, Indian railway report 1900 Appendix 7 pp.96–97. https://dspace.gipe.ac.in/xmlui/bitstream/handle/10973/17803/GIPE-015952-3.pdf?isAllowed=y&sequence=3 Digboi–Margherita model: {MILES} miles at 31 km/h + 30 minutes. https://iocl.com/mediadetails/11387"), None);
        source.opened_on = Some("1884-05-02".into());
        self.add(RAIL.into(), FIELD, STILL, TransportMode::Rail, SegmentProfile {
            travel_minutes: 62, cost_units: 1, capacity_units: 12, risk_points: 2,
        }, source);
        Ok(())
    }
}
