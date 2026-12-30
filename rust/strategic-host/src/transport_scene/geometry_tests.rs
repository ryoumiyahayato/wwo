use super::*;
use wwo_map_lab::{formal_bootstrap::WorldBootstrap, transport::map_data::load_world_network};

fn opening() -> &'static TransportNetwork {
    static NETWORK: std::sync::OnceLock<TransportNetwork> = std::sync::OnceLock::new();
    NETWORK.get_or_init(|| {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let bootstrap = WorldBootstrap::load_from(&data).unwrap();
        load_world_network(bootstrap.sources(), 0).unwrap()
    })
}

fn valid([x, y]: [f64; 2]) -> bool {
    x.is_finite() && y.is_finite() && x.abs() <= 180. && y.abs() <= 90. && [x, y] != [0., 0.]
}

#[test]
fn opening_stations_corridors_and_navigable_reaches() {
    let network = opening();
    let active: BTreeSet<_> = network.segments().flat_map(|s| [&s.from, &s.to]).collect();
    let geometry = network.map_geometry().unwrap();
    // The original stations remain active alongside the local French stops
    // and the two dated market seats added to the domestic network.
    let local = geometry.stations.keys().filter(|id| id.starts_with("station:fr:")).count();
    assert_eq!(local, 41);
    let seats = ["hub:kingdom_of_bhutan:punakha", "hub:moroccan_sultanate:fez"];
    for seat in seats {
        assert!(geometry.stations.contains_key(seat), "{seat}");
    }
    // The permanent 20-endpoint expansion comes from the dated maritime
    // feeders, Kaiser-Wilhelm-Kanal and gauge-interchange registry. Reused
    // cities and piers are not additional stations. Keep the original core
    // count, and check every distinct new physical identity and jurisdiction.
    let expanded = [
        ("hub:austria_hungary:pidvolochysk", "austria_hungary", NodeKind::City),
        ("hub:chile_1900:coronel", "chile_1900", NodeKind::City),
        ("hub:chile_1900:talcahuano", "chile_1900", NodeKind::City),
        ("hub:country_fra:cerbère", "country_fra", NodeKind::City),
        ("hub:country_fra:hendaye", "country_fra", NodeKind::City),
        ("hub:german_empire:eydtkuhnen", "german_empire", NodeKind::City),
        ("hub:kingdom_of_spain:portbou", "kingdom_of_spain", NodeKind::City),
        ("hub:mexican_republic:nuevo_laredo", "mexican_republic", NodeKind::City),
        ("hub:russian_empire:volochysk", "russian_empire", NodeKind::City),
        ("hub:russian_empire:wirballen_kybartai_station", "russian_empire", NodeKind::City),
        ("hub:united_states_1900:laredo", "united_states_1900", NodeKind::City),
        ("water:brazil_1900:recife", "brazil_1900", NodeKind::Port),
        ("water:brazil_1900:salvador", "brazil_1900", NodeKind::Port),
        ("water:chile_1900:coronel", "chile_1900", NodeKind::Port),
        ("water:chile_1900:talcahuano", "chile_1900", NodeKind::Port),
        ("water:cshapes_gw_905:brisbane", "cshapes_gw_905", NodeKind::Port),
        ("water:cshapes_gw_920:dunedin", "cshapes_gw_920", NodeKind::Port),
        ("water:cshapes_gw_920:lyttelton", "cshapes_gw_920", NodeKind::Port),
        ("water:cshapes_gw_920:wellington", "cshapes_gw_920", NodeKind::Port),
        ("water:german_empire:kiel", "german_empire", NodeKind::Port),
    ];
    let mut extra_ids = BTreeSet::new();
    for (id, unit, kind) in expanded {
        assert!(extra_ids.insert(id), "duplicate expanded station {id}");
        assert_eq!(network.node(id).unwrap().kind, kind, "{id}");
        assert_eq!(network.unit_at(id), Some(unit), "{id}");
        let &point = geometry.stations.get(id).unwrap_or_else(|| panic!("missing station {id}"));
        assert!(valid(point), "{id}");
        assert_eq!(network.node_coordinates(id), Some(point), "{id}");
    }
    assert_eq!(extra_ids.len(), 20);
    assert_eq!(geometry.stations.len() - local - seats.len() - extra_ids.len(), 848);
    let mut references = BTreeSet::new();
    for id in &active {
        let (station, point) = geometry.station(id).unwrap();
        assert!(valid(point));
        references.insert(station);
        if station != id.as_str() {
            assert!(id.starts_with("hub:external:"));
            assert_eq!(network.node_coordinates(id), None);
            assert_eq!(network.node_label(id), network.node_label(station));
            assert_eq!(network.node_coordinates(station), Some(point));
            assert!(network
                .segments()
                .filter(|edge| edge.from == **id || edge.to == **id)
                .all(|edge| edge.mode == TransportMode::Domestic));
        }
    }
    assert_eq!(
        geometry
            .stations
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        references
    );
    println!(
        "logical_endpoint_ids={} external_only_aliases={}",
        active.len(),
        active.len() - references.len()
    );
    let areas = active
        .iter()
        .filter(|id| network.node(id).unwrap().kind == NodeKind::Area)
        .count();
    assert_eq!(areas, 151);

    let mut rivers = BTreeSet::new();
    let (mut shipping, mut rail, mut reaches, mut spans) = (0, 0, 0, 0);
    for (id, track) in &geometry.tracks {
        let edge = network.segment(id).unwrap();
        assert_eq!(edge.id, *id);
        match edge.mode {
            TransportMode::Shipping => shipping += 1,
            TransportMode::Rail => rail += 1,
            TransportMode::InlandWaterway => {
                rivers.insert(id.rsplit_once(':').unwrap().0);
                reaches += 1;
            }
            mode => panic!("non-physical track {mode:?} {id}"),
        }
        assert!(
            track.globe_points().count() > 2,
            "straight endpoint fallback for {id}"
        );
        for part in &track.parts {
            assert!(part.len() >= 2 && part.iter().copied().all(valid), "{id}");
            for pair in part.windows(2) {
                let metres = radial(pair[0]).angle_between(radial(pair[1])) * EARTH;
                assert!(metres.is_finite() && metres > 1., "{id} {pair:?}");
                assert!((pair[0][0] - pair[1][0]).abs() <= 180., "{id}");
                spans += 1;
            }
        }
    }
    assert_eq!((shipping, rail, rivers.len(), reaches), (172, 245, 16, 33));
    for id in [
        "river:congo:0",
        "river:nile:1",
        "river:ganges_brahmaputra:2",
        "river:chao_phraya_mekong:1",
    ] {
        assert!(network.segment(id).is_none() && !geometry.tracks.contains_key(id));
    }
    for n in 1..=172 {
        let edge = network.segment(&format!("sea:{n:03}")).unwrap();
        assert!(geometry.tracks.contains_key(&edge.id));
    }
    println!("stations={} areas={areas} shipping={shipping} rail={rail} rivers={} navigable_reaches={reaches} spans={spans} invalid=0 degenerate=0", references.len(), rivers.len());
}

#[test]
fn scene_and_freight_follow_the_same_waypoints() {
    let network = opening();
    let scene = TransportScene::new(network).unwrap();
    let geometry = network.map_geometry().unwrap();
    let freight = crate::freight_overlay::load_geometry(network).unwrap();
    assert_eq!(scene.backbone.len(), 245 + 33);
    assert!(scene
        .terminals
        .iter()
        .all(|terminal| terminal.kind != NodeKind::Area));
    for (id, track) in &geometry.tracks {
        assert!(!scene.schematic.contains_key(id));
        let path = match network.segment(id).unwrap().mode {
            TransportMode::Shipping => {
                assert_eq!(
                    scene.segment_geometry(id),
                    GeometryEvidence::EstimatedSeaTrack
                );
                scene.sea[id].navigation_path().unwrap()
            }
            _ => {
                assert_eq!(
                    scene.segment_geometry(id),
                    GeometryEvidence::EstimatedCorridor
                );
                scene.reference_path(id, "1900-03-12").unwrap()
            }
        };
        let points: Vec<_> = track.globe_points().collect();
        assert_eq!(freight[id].points, points, "cargo diverges on {id}");
        assert_eq!(path.spans.len() + 1, points.len(), "{id}");
        for (span, pair) in path.spans.iter().zip(points.windows(2)) {
            assert!(span.start.distance(radial(pair[0])) < 1e-12, "{id}");
            assert!(span.end.distance(radial(pair[1])) < 1e-12, "{id}");
            assert!(span.end_m > span.start_m);
        }
    }
    // London to Calcutta goes through the canal in sailing order, not across land.
    let mut passage = freight["sea:009"].points.iter();
    for target in [[32.32, 30.91], [32.56, 29.98], [43.3, 12.6], [80.7, 5.5]] {
        assert!(passage.any(|&p| radial(p).angle_between(radial(target)) * EARTH < 20_000.));
    }
    println!("matched_scene_and_freight_tracks={}", geometry.tracks.len());
}

#[test]
fn all_four_pacific_crossings_split_and_project_continuously() {
    let network = opening();
    let geometry = network.map_geometry().unwrap();
    let scene = TransportScene::new(network).unwrap();
    let mut crossings = Vec::new();
    for (id, track) in &geometry.tracks {
        if track.parts.len() == 1 {
            continue;
        }
        crossings.push(id.as_str());
        assert_eq!(track.parts.len(), 2);
        let left = *track.parts[0].last().unwrap();
        let right = track.parts[1][0];
        assert_eq!(left[0].abs(), 180.);
        assert_eq!(left, [-right[0], right[1]]);
        assert!(radial(left).distance(radial(right)) < 1e-12);

        let path = scene.sea[id].navigation_path().unwrap();
        let i = track.parts[0].len() - 1;
        assert_eq!(path.spans[i - 1].end_m, path.spans[i].start_m);
        assert!(path.spans[i - 1].end.distance(path.spans[i].start) < 1e-12);
        let size = [1280, 720];
        let mut camera = Camera::new(size);
        camera.focus(left, 900., size);
        let seam = project(&camera, size, radial(left)).unwrap();
        let reach = ViewReach {
            center: radial(left),
            radius: 800_000.,
        };
        let mut mesh = Mesh::default();
        let mut hits = VisiblePath {
            id: id.clone(),
            fragments: Vec::new(),
            dash_strokes: Some(Vec::new()),
        };
        draw_path(
            &mut mesh,
            &camera,
            size,
            &reach,
            path,
            1.1,
            SEA_RELATION_INK,
            &mut hits,
        );
        assert!(!mesh.vertices.is_empty() && !hits.strokes().is_empty());
        assert!(
            hits.fragments
                .windows(2)
                .any(|pair| pair[0].1.distance(seam) < 0.01 && pair[1].0.distance(seam) < 0.01),
            "{id}"
        );
    }
    assert_eq!(crossings, ["sea:023", "sea:047", "sea:048", "sea:142"]);
    println!("continuous_dateline_crossings={crossings:?}");
}

#[test]
fn every_backbone_can_be_drawn_and_picked_at_a_real_bend() {
    let network = opening();
    let mut scene = TransportScene::new(network).unwrap();
    let size = [1280, 720];
    let mut mesh = Mesh::default();
    let mut count = 0;
    for (id, track) in &network.map_geometry().unwrap().tracks {
        let point = track.parts[0][1];
        let mut camera = Camera::new(size);
        camera.focus(point, 400., size);
        let reach = ViewReach {
            center: radial(point),
            radius: 320_000.,
        };
        let mode = network.segment(id).unwrap().mode;
        let path = if mode == TransportMode::Shipping {
            scene.sea[id].navigation_path().unwrap()
        } else {
            &scene.backbone[id]
        };
        assert!(reach.intersects(path.center, path.radius), "{id}");
        mesh.vertices.clear();
        mesh.indices.clear();
        let mut hits = VisiblePath {
            id: id.clone(),
            fragments: Vec::new(),
            dash_strokes: (mode == TransportMode::Shipping).then(Vec::new),
        };
        draw_path(
            &mut mesh,
            &camera,
            size,
            &reach,
            path,
            1.25,
            mode_ink(mode),
            &mut hits,
        );
        assert!(!mesh.indices.is_empty(), "{id}");
        let cursor = camera.project(point, size).unwrap();
        scene.paths.clear();
        scene.paths.push(hits);
        // A dashed gap is 6 pixels, less than twice the picking radius.
        assert_eq!(
            scene.pick(cursor),
            Some(ObjectId::Segment(id.clone())),
            "{id}"
        );
        count += 1;
    }
    assert_eq!(count, 450);
    println!("projected_and_pickable={count}");
}

#[test]
fn overview_fades_routes_before_global_projection() {
    for limit in [1500., 3000., 3800., camera::ENTER] {
        assert_eq!(route_opacity(camera::MIN_MPP, limit), 1.);
        assert!((route_opacity(limit * 0.7, limit) - 0.5).abs() < 1e-10);
        assert_eq!(route_opacity(limit, limit), 0.);
        assert_eq!(route_opacity(20_000., limit), 0.);
    }
}
