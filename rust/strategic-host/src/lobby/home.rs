//! Home uses the same hit rectangles as the rendered brass buttons. No map UI shares this layout.
use super::{action, contains, Command, Page, Rect};
use crate::{formal_ui::{Skin, IVORY}, overlay::Mesh, ui::Hit};

const GOLD: [u8; 4] = [235, 199, 128, 255];

struct Layout {
    rail: f32,
    unit: f32,
    top: f32,
}

impl Layout {
    fn new([width, height]: [u32; 2]) -> Self {
        let (w, h) = (width as f32, height as f32);
        // Leave the painting a majority of the frame, even at the 800 × 480 window minimum.
        let rail = (w * 0.32).min(h * 0.60).max(408.).min(w * 0.48).round();
        let unit = (rail / 420.).min(h / 620.);
        let top = ((h - 488. * unit) * 0.5).round();
        Self { rail, unit, top }
    }

    fn button(&self, index: usize) -> Rect {
        let x = (self.rail * 0.09).round();
        let offset = 150. + index as f32 * 68. + if index == 4 { 10. } else { 0. };
        [x, (self.top + offset * self.unit).round(), self.rail - 2. * x, (56. * self.unit).round()]
    }
}

fn entries(ready: bool) -> [(&'static str, Option<Command>); 5] {
    [
        ("开始", ready.then_some(Command::Page(Page::Selection))),
        ("加载", ready.then_some(Command::Page(Page::Load))),
        ("主题管理", Some(Command::Page(Page::Themes))),
        ("设置", Some(Command::Page(Page::Settings))),
        ("退出", Some(Command::Exit)),
    ]
}

// A single interpolated solid quad, no additional texture or render pass.
fn wash(mesh: &mut Mesh, [x, y, w, h]: Rect, top: [u8; 4], bottom: [u8; 4]) {
    let start = mesh.vertices.len();
    mesh.rect(x, y, w, h, top);
    for vertex in &mut mesh.vertices[start + 2..] { vertex.color = bottom; }
}

fn diamond(mesh: &mut Mesh, x: f32, y: f32, r: f32, color: [u8; 4]) {
    mesh.shape(&[[x, y - r], [x + r, y], [x, y + r], [x - r, y]], color);
}

pub(super) fn draw(
    skin: &Skin, size: [u32; 2], cursor: [f64; 2], ready: bool, status: &str,
    panels: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>,
) {
    let layout = Layout::new(size);
    let Layout { rail, unit: u, top } = layout;
    let [w, h] = size.map(|n| n as f32);
    let center = rail * 0.5;
    let stroke = u.round().max(1.);
    wash(panels, [0., 0., rail, h], [41, 31, 18, 209], [13, 15, 18, 228]);
    panels.rect(rail - 9. * stroke, 0., stroke, h, [197, 156, 87, 160]);
    wash(panels, [rail - 4. * stroke, 0., 3. * stroke, h], GOLD, [125, 85, 38, 255]);
    panels.rect(rail, 0., 3. * stroke, h, [13, 10, 6, 110]);

    let title_scale = 3.8 * u;
    let title_width = skin.width("1900", 2) * title_scale;
    let left = center - title_width * 0.5;
    skin.text_scaled(text, "1900", 2, [left, top + 3. * u, title_width + 1.], [6, 4, 2, 215], title_scale, false);
    skin.text_scaled(text, "1900", 2, [left, top, title_width + 1.], GOLD, title_scale, false);
    let rule = top + 119. * u;
    for side in [-1., 1.] {
        let end = center + side * rail * 0.35;
        panels.line([center + side * 15. * u, rule], [end, rule], stroke, GOLD);
        panels.line([center + side * 21. * u, rule + 4. * u],
                    [end - side * 20. * u, rule + 4. * u], stroke, [168, 127, 63, 190]);
        diamond(panels, end, rule, 3. * u, GOLD);
    }
    diamond(panels, center, rule, 10. * u, GOLD);
    diamond(panels, center, rule, 7. * u, [38, 27, 15, 255]);
    diamond(panels, center, rule, 3. * u, GOLD);

    for (index, (label, command)) in entries(ready).into_iter().enumerate() {
        let area @ [x, y, width, height] = layout.button(index);
        let hover = command.is_some() && contains(area, cursor);
        let (edge, face, shade, ink) = if command.is_none() {
            ([115, 98, 72, 190], [43, 38, 33, 210], [23, 23, 23, 210], [162, 152, 134, 255])
        } else if hover {
            ([255, 227, 159, 255], [137, 92, 39, 255], [74, 44, 19, 255], [255, 246, 214, 255])
        } else if index == 0 {
            (GOLD, [101, 54, 37, 238], [57, 26, 23, 238], IVORY)
        } else {
            ([183, 144, 80, 245], [56, 48, 37, 218], [20, 20, 21, 228], IVORY)
        };
        let bevel = if hover { 2. * stroke } else { stroke };
        wash(panels, area, edge, if hover { GOLD } else { [104, 77, 44, 240] });
        wash(panels, [x + bevel, y + bevel, width - 2. * bevel, height - 2. * bevel], face, shade);
        if hover {
            for end in [x + 23. * u, x + width - 23. * u] {
                diamond(panels, end, y + height * 0.5, 5. * u, edge);
            }
        }
        let natural = skin.width(label, 1);
        let scale = u.max(1.).min((width - 60. * u) / natural.max(1.));
        let span = natural * scale;
        skin.text_scaled(text, label, 1,
            [(center - span * 0.5).round(), (y + height * 0.5 - 13. * scale).round(), span + 1.],
            ink, scale, false);
        if let Some(command) = command { hits.push(Hit { area, action: action(command) }); }
    }

    // Reserve the painting's lower-right corner for the build, even with a multiline diagnostic.
    let right = w - 22. * u;
    let available = (right - rail - 24. * u).max(1.);
    let build = crate::build_identity::display();
    let scale = (0.9 * u).clamp(0.9, 1.4).min(available / skin.width(build, 0).max(1.));
    let version = [right, h - 18. * u - 22. * scale, available];
    skin.text_scaled(text, build, 0, [right, version[1] + 1., available], [0, 0, 0, 240], scale, true);
    skin.text_scaled(text, build, 0, version, [235, 226, 207, 226], scale, true);
    if !status.is_empty() {
        let width = available.min(640.);
        let rows = skin.wrapped_lines(status, 0, width - 32., 1.);
        let height = (rows.len() as f32 * 20. + 18.).min((version[1] - 32.).max(0.));
        let y = version[1] - height - 14.;
        panels.rect(right - width, y, width, height, [16, 17, 19, 229]);
        panels.rect(right - width, y, 2., height, GOLD);
        skin.paragraph(text, status, 0, [right - width + 16., y + 8., width - 32., height - 16.], IVORY, 1.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{formal_ui, ui::Action};

    #[test]
    fn home_rows_fit_from_minimum_window_to_ultrawide() {
        for size @ [w, h] in [[800, 480], [1024, 768], [1280, 720], [1920, 1080],
                              [2560, 1440], [3440, 1440], [3840, 2160]] {
            let layout = Layout::new(size);
            assert!(layout.rail < w as f32 * 0.5 && layout.top > 0.);
            let mut bottom = layout.top + 129. * layout.unit;
            for i in 0..5 {
                let [x, y, width, height] = layout.button(i);
                assert!(x > 0. && x + width < layout.rail && y > bottom);
                assert!(width > 302. && height > 32.);
                bottom = y + height;
            }
            assert!(bottom < h as f32 - 1.);
        }
    }

    #[test]
    fn home_commands_keep_original_order_and_readiness_gates() {
        use Command::{Exit, Page as Show};
        let rows = entries(true);
        assert_eq!(rows.map(|(label, _)| label), ["开始", "加载", "主题管理", "设置", "退出"]);
        assert!(matches!(rows.map(|(_, c)| c),
            [Some(Show(Page::Selection)), Some(Show(Page::Load)), Some(Show(Page::Themes)),
             Some(Show(Page::Settings)), Some(Exit)]));
        assert!(matches!(entries(false).map(|(_, c)| c),
            [None, None, Some(Show(Page::Themes)), Some(Show(Page::Settings)), Some(Exit)]));
    }

    #[test]
    #[ignore = "requires WWO_DATA_DIR pointing to the released HUD atlas"]
    fn home_real_atlas_draws_bilingual_labels_hover_and_build_outside_rail() {
        let root = std::path::PathBuf::from(std::env::var_os("WWO_DATA_DIR").unwrap());
        let mut skin = Skin::open(&root).unwrap();
        for english in [false, true] {
            skin.set_english(english);
            for size in [[800, 480], [1920, 1080]] {
                let layout = Layout::new(size);
                let render = |cursor, ready| {
                    let (mut fill, mut text, mut hits) = (Mesh::default(), Mesh::default(), Vec::new());
                    draw(&skin, size, cursor, ready, "第一行\n第二行", &mut fill, &mut text, &mut hits);
                    (fill, text, hits)
                };
                let (fill, text, hits) = render([-1.; 2], true);
                assert_eq!(hits.len(), 5);
                assert!(matches!(hits[0].action, Action::Hud(formal_ui::Command::Lobby(Command::Page(Page::Selection)))));
                assert!(matches!(hits[4].action, Action::Hud(formal_ui::Command::Lobby(Command::Exit))));
                assert!(fill.vertices.iter().any(|v| v.position == [0., 0.] && v.color[3] < 255));
                assert!(fill.vertices.iter().any(|v| v.position == [0., size[1] as f32]));
                assert!(text.vertices.iter().all(|v| v.position.iter().zip(size)
                    .all(|(&n, bound)| n >= 0. && n <= bound as f32)));
                let build = text.vertices.iter().filter(|v| v.color == [235, 226, 207, 226]).collect::<Vec<_>>();
                assert_eq!(build.len(), crate::build_identity::display().chars().count() * 4);
                assert!(build.iter().all(|v| v.position[0] > layout.rail && v.position[1] > size[1] as f32 - 70.));
                for (i, hit) in hits.iter().enumerate() {
                    let area @ [x, y, w, h] = layout.button(i);
                    assert_eq!(hit.area, area);
                    assert!(text.vertices.iter().any(|v| contains(area, v.position.map(f64::from))));
                    let pointer = [(x + w * 0.5) as f64, (y + h * 0.5) as f64];
                    let (hovered, _, active) = render(pointer, true);
                    assert_eq!(active[i].area, area);
                    assert!(hovered.vertices.len() > fill.vertices.len());
                    let (locked, _, disabled) = render(pointer, false);
                    assert_eq!(disabled.len(), 3);
                    assert_eq!(locked.vertices.len() > fill.vertices.len(), i >= 2);
                }
            }
        }
    }
}
