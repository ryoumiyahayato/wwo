//! V10. All three links share the existing 1,344-slot domestic allocation.
//! Add after census and access routing. Yuzovo and the town are separate.
use super::*;

impl Builder {
    pub(super) fn donbas_rail(&mut self) -> io::Result<()> {
        const RU: &str = "russian_empire";
        const KHARKOV: &str = "hub:russian_empire:kharkov";
        const STATION: &str = "hub:russian_empire:yuzovo";
        const TOWN: &str = "hub:russian_empire:yuzovka";
        let fail = || invalid("invalid V10 Moscow–Kharkov–Yuzovo transport binding");
        let moscow = self.cities.get(&(RU.into(), "moscow".into())).ok_or_else(fail)?.clone();
        if self.catalogue.nodes.get(&moscow).and_then(|n| n.unit.as_deref()) != Some(RU)
            || self.kinds.get(&moscow) != Some(&NodeKind::City)
        { return Err(fail()); }
        // Kharkov: reba:chandler:705. Yuzovka: geonames:709717, town proxy.
        for (id, name, point) in [
            (KHARKOV, "Kharkov", [36.230384, 49.9935]),
            (STATION, "Yuzovo", [37.7463, 48.0439]),
            (TOWN, "Yuzovka", [37.80224, 48.023]),
        ] {
            if self.kinds.contains_key(id) || self.catalogue.map_targets.contains_key(id) {
                return Err(fail());
            }
            self.register(id, NodeKind::City, name, Some(RU), Some(point));
        }
        for (id, from, to, mode, minutes, cost, capacity, opened, detail) in [
            ("rail:ru:moscow_kharkov", moscow.as_str(), KHARKOV, TransportMode::Rail,
                1572, 20, 68, Some("1869-12-31"),
                "Moscow–Tula–Kursk–Kharkov, 1524 mm. https://www.istmat.org/node/42966"),
            ("rail:ru:kharkov_yuzovo", KHARKOV, STATION, TransportMode::Rail,
                685, 10, 68, Some("1872-12-31"),
                "Kharkov–Lozovaya–Slavyansk–Konstantinovka–Yasinovataya–Yuzovo, 1524 mm. Model includes 75 minutes for switching. https://infodon.org.ua/uzovka/846 https://infodon.org.ua/uzovka/doneck-passazhirskoe-soobshhenie-chast-1"),
            ("road:ru:yuzovo_yuzovka", STATION, TOWN, TransportMode::Road,
                102, 3, 24, None,
                "Public station to town warehouse, approximate endpoints. Model: 6 km at 5 km/h plus 30 minutes handling. https://en.wikipedia.org/wiki/Donetsk_railway_station https://dongeosociety.ru/2017/06/06/rail-road-station/"),
        ] {
            if self.aliases.contains_key(id) || self.catalogue.evidence.contains_key(id)
                || self.segments.iter().any(|s| s.id == id) { return Err(fail()); }
            let mut source = evidence(NetworkLayer::Detailed, format!(
                "{detail} V10 model: 16 × 74 + 2 × 68 + 24 slots. Rail: 1.23 × endpoint distance at 31 km/h plus 30 minutes."), None);
            source.opened_on = opened.map(str::to_owned);
            self.add(id.into(), from, to, mode, SegmentProfile {
                travel_minutes: minutes, cost_units: cost, capacity_units: capacity, risk_points: 2,
            }, source);
        }
        Ok(())
    }
}
