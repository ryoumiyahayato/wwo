use super::*;
use crate::formal_ui::{Hud, Session, Skin};
use wwo_map_lab::negotiation_balance::{
    meeting::{self, Meeting, Participant},
    tuning::DESIGN_SIZE,
    Chip, ChipKind, Pan,
};

fn session() -> Meeting {
    let labels = [
        "维持现有边界",
        "缔结双边同盟 · 第 200 日到期",
        "双边关系 +50",
        "无现行施压条件",
    ];
    Meeting::new(
        ChipKind::ALL.map(|kind| Chip {
            kind,
            label: labels[kind.index()].into(),
            weight: 25.,
        }),
        50.,
        [
            Participant {
                name: "亚历山大·米哈伊洛维奇·戈尔恰科夫".into(),
                office: "特命全权代表".into(),
                ..Participant::default()
            },
            Participant {
                name: "Alexander Mikhailovich Gorchakov".into(),
                office: "Plenipotentiary".into(),
                ..Participant::default()
            },
        ],
        String::new(),
        true,
    )
}

fn released_skin() -> Skin {
    Skin::open(&std::path::PathBuf::from(
        std::env::var_os("WWO_DATA_DIR").unwrap(),
    ))
    .unwrap()
}

#[test]
fn flag_dispatches_one_live_toggle_and_never_enables_observers() {
    let mut player = Session::default();
    let mut flags = Mesh::default();
    let mut hits = Vec::new();
    player_flag(7, Some(&player), true, &mut flags, &mut hits);
    assert_eq!(flags.vertices.len(), 4);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].area, [14., 22., 88., 44.]);
    assert!(matches!(
        hits[0].action,
        Action::Hud(Command::Gameplay(Control::ToggleRegister))
    ));
    let mut desk = Desk::default();
    for expected in [Drawer::Register, Drawer::Closed] {
        desk.toggle_register();
        assert_eq!(desk.drawer, expected);
    }
    desk.open(Drawer::Diplomacy);
    desk.offset = 12;
    desk.toggle_register();
    assert_eq!((desk.drawer, desk.offset), (Drawer::Closed, 0));
    player.observer = true;
    hits.clear();
    for who in [Some(&player), None] {
        player_flag(7, who, true, &mut flags, &mut hits);
        assert!(hits.is_empty());
    }
}

#[test]
fn both_card_columns_stay_in_their_top_halves_and_accept_the_visible_click() {
    for size in [[800, 480], [1120, 700], [1280, 960], [2560, 1080]] {
        let [x, y, width, _] = meeting::viewport(size);
        let scale = width / DESIGN_SIZE[0];
        let [w, h] = size.map(|n| n as f32);
        for side in [Pan::Left, Pan::Right] {
            let mut scene = session();
            for kind in ChipKind::ALL {
                let [l, t, a, b] = scene.card_rect(size, side, kind);
                let left = x + l * scale;
                let top = y + t * scale;
                let bar = side.index() as f32 * 5. * w / 6.;
                assert!(left > bar && left + a * scale < bar + w / 6.);
                assert!(top > 0. && top + b * scale < h * 0.5);
                let screen = [left + a * scale * 0.5, top + b * scale * 0.5];
                let cursor = meeting::logical(size, screen.map(f64::from));
                scene.press(size, cursor);
                scene.release(size, cursor).unwrap();
                assert_eq!(scene.choices()[kind.index()], Some(side));
            }
            assert_eq!(scene.frame().totals[side.index()], 100.);
        }
    }
}

#[test]
#[ignore = "requires WWO_DATA_DIR with the released HUD atlas"]
fn crisis_zero_has_no_mesh_or_hit_and_active_badge_locates() {
    let skin = released_skin();
    let hud = Hud::default();
    let size = [1280, 720];
    let camera = crate::camera::Camera::new(size);
    let view = Display {
        skin: &skin,
        hud: &hud,
        session: None,
        date: crate::timeline::Date::new(1900, 1, 1),
        camera: &camera,
        size,
        mode: Mode::Political,
        flags: None,
        cursor: [0., 0.],
        source: "",
        feedback: "",
        labels: true,
        modern_terrain: false,
        military_grid_km: None,
        saved_battle_feedback: None,
        surveyed_terrain: false,
        sea_relation_visible: false,
        resource_root: std::path::Path::new("."),
        resource_warnings: &[],
        city_sources: &[],
        country: None,
        written_world: None,
        managed: false,
        debug: None,
        population_debug: false,
        search_open: false,
    };
    for count in [0, 1, 1200, 0] {
        let (mut solid, mut text, mut hits) = (Mesh::default(), Mesh::default(), Vec::new());
        view.crisis_badge(count, &mut solid, &mut text, &mut hits);
        assert_eq!(solid.vertices.is_empty(), count == 0);
        assert_eq!(text.vertices.is_empty(), count == 0);
        assert_eq!(hits.len(), usize::from(count != 0));
        if count == 0 {
            continue;
        }
        assert!(matches!(
            hits[0].action,
            Action::Hud(Command::Gameplay(Control::FocusCrisis))
        ));
        let [x, y, w, h] = hits[0].area;
        assert!(y <= 1. && x + w < size[0] as f32 - super::super::clock_radius(1280.));
        assert_eq!(w, h);
        for (dx, dy, expected) in [(28., 28., true), (54., 11., true), (1., 1., false)] {
            assert_eq!(
                crisis_badge_hit(hits[0].area, [(x + dx) as f64, (y + dy) as f64]),
                expected
            );
        }
    }
}

#[test]
#[ignore = "requires WWO_DATA_DIR with the released HUD atlas"]
fn long_name_and_title_keep_every_character_without_ellipsis() {
    let mut skin = released_skin();
    for (english, value) in [
        (false, "大清钦差全权大臣直隶总督兼北洋通商大臣李鸿章"),
        (true, "BaronAlexanderMikhailovichGorchakov"),
    ] {
        skin.set_english(english);
        let mut text = Mesh::default();
        let height = skin.fitted_label(&mut text, value, 1, [10., 20., 156., 56.], IVORY, 1., true);
        assert!(height > 0. && height <= 56.);
        assert_eq!(text.vertices.len(), value.chars().count() * 4);
        assert!(text
            .vertices
            .iter()
            .all(|v| (10. ..=166.).contains(&v.position[0])));
        assert!(text.vertices.last().unwrap().position[1] > text.vertices[2].position[1]);
        for (ch, quad) in value.chars().zip(text.vertices.chunks_exact(4)) {
            let expected = skin.glyph(1, ch).map_quad().1;
            assert_eq!(quad[0].uv[1], expected[1]);
            assert!((quad[0].uv[0] - expected[0]).abs() < 0.002);
        }
    }
}

#[test]
#[ignore = "requires WWO_DATA_DIR with the released HUD atlas"]
fn real_overlay_preserves_the_map_and_has_two_full_height_bars_no_flags_or_top_number() {
    let skin = released_skin();
    for size in [[800, 480], [1120, 700], [1280, 960], [2560, 1080]] {
        let [w, h] = size.map(|n| n as f32);
        let mut scene = session();
        for chosen in 0..=4 {
            let layers =
                crate::bargaining_balance_ui::meeting_layers(size, &skin, &scene, chosen >= 2, "", false);
            assert!(layers
                .iter()
                .all(|(mesh, ink)| !matches!(ink, crate::ui::Ink::Flag) || mesh.vertices.is_empty()));
            let curtain = &layers[5].0.vertices;
            assert_eq!(curtain.len(), 4);
            assert!(curtain.iter().all(|v| v.color[3] > 0 && v.color[3] < 255));
            let solid = &layers[6].0.vertices;
            let bars: Vec<_> = solid.iter().filter(|v| v.color == [23, 25, 28, 166]).collect();
            assert_eq!(bars.len(), 8);
            for (i, bar) in bars.chunks_exact(4).enumerate() {
                let left = i as f32 * w * 5. / 6.;
                assert!((bar[0].position[0] - left).abs() < 0.01 && bar[0].position[1].abs() < 0.01);
                assert!((bar[2].position[0] - left - w / 6.).abs() < 0.01);
                assert!((bar[2].position[1] - h).abs() < 0.01);
            }
            let middle = |x: f32| x > w / 6. && x < w * 5. / 6.;
            assert!(solid
                .iter()
                .any(|v| middle(v.position[0]) && v.color == [237, 211, 146, 255]));
            assert!(!layers[12]
                .0
                .vertices
                .iter()
                .any(|v| middle(v.position[0]) && v.position[1] < h * 0.5));
            if let Some(&kind) = ChipKind::ALL.get(chosen) {
                let [x, y, ..] = scene.card_rect(size, Pan::Left, kind);
                scene.press(size, [x + 4., y + 4.]);
                scene.release(size, [x + 4., y + 4.]).unwrap();
            }
        }
    }
}
