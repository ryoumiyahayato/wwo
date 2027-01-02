use super::*;

const EVENT: &str = "fleet_subsurface_service";

// Each row is a distinct boat's first completed duty. Only the return of
// the second hull establishes the first, even if more boats return later.
fn second_returns<'a>(day: i64, returns: impl Iterator<Item = (&'a str, &'a str, i64)>)
    -> impl Iterator<Item = (&'a str, &'a str)>
{
    let mut fleets = BTreeMap::<_, Vec<_>>::new();
    for (fleet, port, returned) in returns {
        fleets.entry(fleet).or_default().push((returned, port));
    }
    fleets.into_iter().filter_map(move |(fleet, mut rows)| {
        rows.sort_unstable();
        let &(returned, port) = rows.get(1)?;
        (returned == day).then_some((fleet, port))
    })
}

fn observation(fleet: &str, port: &str, [lon, lat]: [f64; 2]) -> MilestoneObservation {
    MilestoneObservation {
        origin: Origin {
            site_id: port.to_owned(),
            longitude_e6: (lon * 1_000_000.).round() as i32,
            latitude_e6: (lat * 1_000_000.).round() as i32,
        },
        subject_id: fleet.to_owned(),
        fact: ObservedFact::FleetSubsurfaceService {
            active_subsurface_vessels_in_fleet: 2,
            completed_subsurface_fleet_service_periods: 2,
        },
    }
}

impl InitialWorld {
    pub(super) fn observe_subsurface_service(&self, day: i64, facts: &mut Vec<MilestoneObservation>) {
        if self.live_technology_v2().chronicle().entries().iter().any(|e| e.milestone_id == EVENT) {
            return;
        }
        for (fleet, port) in second_returns(day, self.subsurface_returns(day)) {
            let Some(p) = crate::formal_bootstrap::navy::catalogue().ok().and_then(|c| c.ports.get(port))
                else { continue };
            let point = p.lon_lat.or_else(|| self.transport.network().node_coordinates(&p.transport_node_id));
            if let Some(point) = point {
                facts.push(observation(fleet, port, point));
            }
        }
    }
}

#[test]
fn subsurface_service_requires_one_fleet_and_seals_once() {
    let first = ("fleet:a", "port:one", 4);
    let other = ("fleet:b", "port:one", 6);
    let second = ("fleet:a", "port:two", 6);
    assert!(second_returns(6, [first, other].into_iter()).next().is_none());
    let rows = [other, second, first];
    assert!(second_returns(7, rows.into_iter()).next().is_none());
    let mut matched = second_returns(6, rows.into_iter());
    let (fleet, port) = matched.next().unwrap();
    assert_eq!((fleet, port), ("fleet:a", "port:two"));
    assert!(matched.next().is_none());
    let fact = observation(fleet, port, [2., 49.]);
    let catalog = MilestoneCatalog::historical().unwrap();
    let mut state = TechV2State::from_opening_1900().unwrap();
    assert_eq!(state.close_milestone_day(6, std::slice::from_ref(&fact), &catalog).unwrap().len(), 1);
    let mut restored: TechV2State = serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
    assert!(restored.close_milestone_day(7, &[fact], &catalog).unwrap().is_empty());
    assert_eq!(restored.chronicle(), state.chronicle());
    assert_eq!(restored.chronicle().entries()[0].milestone_id, EVENT);
}
