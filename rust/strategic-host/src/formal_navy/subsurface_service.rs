//! Keep the first completed search and return per hull, even after refuelling.
use super::*;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Completed {
    fleet: String,
    departed: i64,
    searched: i64,
    returned: i64,
    pub(super) bunker: Purchase,
    pub(super) loaded: i64,
}

impl Completed {
    pub(super) fn valid(&self, boat: &Boat, order: &ShipyardOrder, day: i64) -> bool {
        let delivered = boat.service.delivered.unwrap_or(order.completes_day);
        order.completed && order.fleet == self.fleet && order.id == boat.build.batch
            && (boat.daily()..=boat.tank()).contains(&self.loaded) && self.loaded % boat.daily() == 0
            && delivered <= self.bunker.minute / DAY && self.bunker.minute / DAY <= self.departed
            && self.departed < self.searched && self.searched < self.returned && self.returned <= day
            && (boat.ocean || self.searched == self.departed + 1)
            && boat.service.sailed.is_some_and(|d| {
                d > self.returned || (d > self.departed && d <= self.searched)
            })
    }
}

impl Boat {
    pub(super) fn record_return(&mut self, order: &ShipyardOrder, departed: i64, searched: Option<i64>, day: i64) {
        if self.first_service.is_some() { return; }
        let (Some(searched), Some(bunker)) = (searched, &self.fill) else { return };
        let completed = Completed {
            fleet: order.fleet.clone(), departed, searched, returned: day, bunker: bunker.clone(), loaded: self.loaded,
        };
        if completed.valid(self, order, day) {
            self.first_service = Some(completed);
        }
    }
}

impl InitialWorld {
    // One live Boat per contract. A second sortie by this boat cannot
    // stand in for another boat in the same fleet.
    pub(in crate::formal_bootstrap) fn subsurface_returns(&self, day: i64)
        -> impl Iterator<Item = (&str, &str, i64)> + '_
    {
        self.navy.submarines.iter().filter_map(move |(key, boat)| {
            let service = boat.first_service.as_ref()?;
            let order = self.navy.shipyards.get(key)?;
            let fleet = self.navy.fleets.get(&order.fleet)?;
            if fleet.id != order.fleet || !service.valid(boat, order, day) { return None; }
            Some((fleet.id.as_str(), order.port_id.as_str(), service.returned))
        })
    }
}

#[test]
fn subsurface_service_keeps_only_first_completed_search_after_reload() {
    let mut order = ShipyardOrder {
        id: "ss:0:0".into(), fleet: "fleet:a".into(), port_id: "port:one".into(),
        ships: slip(), completes_day: 60, completed: true,
    };
    let mut boat = Boat {
        build: Purchase { batch: order.id.clone(), minute: 0, market: "home".into(), prices: vec![1, 2, 3] },
        ocean: false, expedition: None, patrol: None, last_interception: None,
        service: adoption::Service { delivered: Some(60), sailed: Some(85), escort: None },
        first_service: None, loaded: TANK, fuel: 2 * BURN, readiness: 4000,
        fill: Some(Purchase { batch: "bunker:ss:0:0:115200:0".into(), minute: 80 * DAY,
                              market: "home".into(), prices: vec![5] }),
    };
    boat.record_return(&order, 84, None, 86);
    boat.record_return(&order, 84, Some(85), 85);
    assert!(boat.first_service.is_none());
    let mut boat: Boat = serde_json::from_slice(&serde_json::to_vec(&boat).unwrap()).unwrap();
    assert!(boat.first_service.is_none());
    boat.record_return(&order, 84, Some(85), 86);
    boat.fill.as_mut().unwrap().minute = 89 * DAY;
    boat.service.sailed = Some(91);
    boat.record_return(&order, 90, Some(91), 92);
    let restored: Boat = serde_json::from_slice(&serde_json::to_vec(&boat).unwrap()).unwrap();
    let fact = restored.first_service.as_ref().unwrap();
    assert_eq!((fact.returned, fact.bunker.minute), (86, 80 * DAY));
    assert!(fact.valid(&restored, &order, 92));
    order.fleet = "fleet:b".into();
    assert!(!fact.valid(&restored, &order, 92));
}
