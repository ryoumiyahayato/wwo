use super::*;

#[test]
fn stacked_counters_avoid_hud_and_each_other_deterministically() {
    let layout = || {
        let hud = [270., 190., 60., 36.];
        let mut rects = vec![hud];
        let l = lod(80.).unwrap();
        for _ in 0..18 {
            if let Some(r) = place([300., 208.], l, [800, 500], &rects) {
                assert!(rects.iter().all(|prior| !overlap(*prior, r)));
                rects.push(r);
            }
        }
        assert!(rects.len() > 4 && rects.len() <= 12);
        assert!(place([1., 1.], l, [20, 20], &[]).is_none());
        rects
    };
    assert_eq!(layout(), layout());
}

#[test]
fn zoom_limits_and_same_zoom_hud_are_stable() {
    assert!(lod(8999.).is_some() && lod(9000.).is_none() && lod(f64::NAN).is_none());
    let a = lod(25.5).unwrap();
    let b = lod(1800.).unwrap();
    let c = lod(5000.).unwrap();
    assert!(a.particles && !b.particles && !c.particles);
    assert!(a.limit > b.limit && b.limit > c.limit && a.width > b.width && b.width > c.width);
    let hud = [[0., 0., 800., 85.], [0., 85., 74., 400.]];
    let camera = Camera::new([800, 600]);
    let same = camera.clone();
    let near = place([110., 100.], a, [800, 600], &hud).unwrap();
    assert_eq!(
        Some(near),
        place([110., 100.], lod(25.5).unwrap(), [800, 600], &hud)
    );
    assert!(hud.iter().all(|r| !overlap(*r, near)));
    assert!(camera == same);
}

#[test]
fn clicks_are_local_not_map_or_command_hits() {
    let mut l = Layer::default();
    let id = Target::Army("army:4".to_owned());
    l.hits.push(([100., 100., 50., 25.], id.clone()));
    l.hits.push(([210., 110., 30., 30.], Target::Contact(4)));
    assert!(!l.click([150., 106.]));
    assert!(l.click([149., 106.]));
    assert_eq!(l.selected, Some(id));
    l.panel = Some([80., 92., 320., 200.]);
    assert!(l.panel_at([143., 114.]));
    assert!(l.click([212., 119.]));
    assert!(matches!(l.selected, Some(Target::Army(_))));
    assert!(!l.click([450., 450.]));
    assert!(l.selected.is_none());
    assert!(l.click([215., 110.]));
    assert_eq!(l.selected, Some(Target::Contact(4)));
    l.panel = Some([80., 92., 320., 200.]);
    assert!(l.click([380., 100.]));
    assert!(l.selected.is_none() && l.hits.is_empty());
    assert!(!l.click([215., 110.]));
}

#[test]
fn p75_desk_counter_selection_rechecks_authority_and_excludes_contacts() {
    let mut layer = Layer::default();
    layer.hits.push(([0., 0., 20., 20.], Target::Army("army:local".into())));
    layer.hits.push(([30., 0., 20., 20.], Target::Contact(1)));
    assert!(layer.click([5., 5.]));
    assert_eq!(layer.selected_army_if(|id| id == "army:local"), Some("army:local"));
    assert_eq!(layer.selected_army_if(|_| false), None);
    assert!(layer.click([40., 5.]));
    assert_eq!(layer.selected_army_if(|_| true), None);
    layer.hide();
    assert_eq!(layer.selected_army_if(|_| true), None);
}

#[test]
fn live_stores_and_service_roll_do_not_impute_missing_supply() {
    let mut a: StrategicArmy = serde_json::from_value(serde_json::json!({
        "organization":"owner","recruiting_place":"town","district":1,"pool":"pool",
        "strength":80,"morale":61,"supply":"Connected","cell":{"size_km":5,"east":0,"north":0},
        "point":[2.0,4.0],"destination":null
    }))
    .unwrap();
    assert_eq!(a.staff_position(), [2., 4.]);
    assert_eq!(status(&a), [Some(1.), Some(0.61), None]);
    a.condition.wounded = 14;
    a.condition.captured = 6;
    a.ordnance.last_day = Some(13);
    a.ordnance.ammunition_bp = 8100;
    a.ordnance.maintenance_bp = 5400;
    a.ordnance.equipment_bp = 7000;
    a.ordnance
        .last_demand_milli
        .insert("ammunition".into(), 100);
    assert_eq!(status(&a), [Some(0.8), Some(0.61), Some(0.54)]);
    assert_eq!(report::ratio(20, Some(&100)), Some(0.2));
    assert_eq!(report::ratio(190, Some(&100)), Some(1.));
    assert_eq!(report::ratio(0, None), None);
    assert_eq!(report::ratio(10, Some(&0)), None);
}

#[test]
fn counter_has_true_flag_aspect_and_three_distinct_slots() {
    let mut mesh = Mesh::default();
    let mut flags = Mesh::default();
    let kind = emblem(ArmyComposition {
        artillery: 900,
        cavalry: 200,
        ..Default::default()
    });
    assert_eq!(kind, Emblem::Artillery);
    counter(
        &mut mesh,
        &mut flags,
        // At this width the capped 14px flank gives an 11 x 5.5px flag.
        // All four translated corners are representable in f32, so the
        // following exact ratio tests aspect rather than subtraction noise.
        [40., 80., 64., 32.],
        Some(23),
        CounterSide::Own,
        kind,
        true,
        [Some(1.), Some(0.75), Some(0.5)],
        true,
    );
    let f = &flags.vertices;
    assert_eq!(f.len(), 4);
    assert_eq!(
        f[1].position[0] - f[0].position[0],
        2. * (f[2].position[1] - f[0].position[1])
    );
    // Also exercise the original uncapped 59px counter. Compare rounded
    // screen corners directly instead of subtracting two rounded y values.
    let mut fractional = Mesh::default();
    counter(&mut Mesh::default(), &mut fractional, [40., 80., 59., 32.],
        Some(23), CounterSide::Own, kind, true, [Some(1.), Some(0.75), Some(0.5)], true);
    let width = 59_f32 * 0.23 - 3.;
    let height = width / 2.;
    let top = 91.5 - height / 2.;
    let corners = [[43., top], [43. + width, top], [43. + width, top + height], [43., top + height]];
    assert!(fractional.vertices.iter().map(|v| v.position).eq(corners));
    for color in [
        [213, 178, 111, 255],
        [124, 185, 212, 255],
        [146, 192, 146, 255],
    ] {
        assert_eq!(mesh.vertices.iter().filter(|v| v.color == color).count(), 4);
    }
    for k in [
        Emblem::Infantry,
        Emblem::Cavalry,
        Emblem::Armor,
        Emblem::Rail,
        Emblem::MachineGun,
    ] {
        let n = mesh.indices.len();
        mark(&mut mesh, [100., 100.], 6., k);
        assert!(mesh.indices.len() > n);
    }
}

#[test]
fn phase_freezes_and_quiet_contacts_have_no_smoke() {
    let draw = |phase, fire| {
        let mut mesh = Mesh::default();
        pulse(&mut mesh, [100., 100.], phase, fire);
        mesh.vertices
            .into_iter()
            .map(|v| (v.position, v.color))
            .collect::<Vec<_>>()
    };
    assert_eq!(draw(2., true), draw(2., true));
    assert_ne!(draw(2., true), draw(2.1, true));
    assert_eq!(draw(2., true).len() - draw(2., false).len(), 16);
}

#[test]
fn actual_hud_wgsl_has_all_staff_passes() {
    use wgpu::naga::{
        front::wgsl,
        valid::{Capabilities, ValidationFlags, Validator},
    };
    let module = wgsl::parse_str(include_str!("../hud.wgsl")).unwrap();
    Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .unwrap();
    for entry in ["screen_vertex", "solid", "image", "flag"] {
        assert!(module.entry_points.iter().any(|ep| ep.name == entry));
    }
}
