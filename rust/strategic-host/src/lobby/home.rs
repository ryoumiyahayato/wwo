//! Home uses the same hit rectangles as the rendered brass buttons. No map UI shares this layout.
use crate::skin1900;
use super::{action, contains, Command, Page, Rect};
use crate::{formal_ui::Skin, overlay::Mesh, ui::Hit};

struct Layout {
    rail: f32,
    unit: f32,
    top: f32,
}

impl Layout {
    fn new([width, height]: [u32; 2]) -> Self {
        let (w, h) = (width as f32, height as f32);
        // Leave the painting a majority of the frame, even at the 800 × 480 window minimum.
        let rail = (w * 0.25).min(h * 0.46).max(372.).min(w * 0.465).round();
        let unit = (rail / 420.).min(h / 620.);
        let top = ((h - 488. * unit) * 0.5).round();
        Self { rail, unit, top }
    }

    fn button(&self, index: usize) -> Rect {
        let x = (self.rail * 0.09).round();
        let offset = 150. + index as f32 * 68. + if index == 4 { 10. } else { 0. };
        [x, (self.top + offset * self.unit).round(), self.rail - 2. * x, (56. * self.unit).round()]
    }

    fn painting(&self, [w, h]: [f32; 2], aspect: f32) -> (Rect, Rect) {
        // Cover the canvas to the right of the rail. Crop the longer
        // source dimension in UV space, keeping the artwork centred.
        let width = w - self.rail;
        let ratio = width / (h * aspect);
        let u = 0.5 * (1. - ratio.min(1.));
        let v = 0.5 * (1. - ratio.recip().min(1.));
        ([self.rail, 0., width, h], [u, v, 1. - u, 1. - v])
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
    aspect: f32, painting: &mut Mesh, panels: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>,
) {
    let layout = Layout::new(size);
    let Layout { rail, unit: u, .. } = layout;
    let [w, h] = size.map(|n| n as f32);
    let center = rail * 0.5;
    let (canvas, uv) = layout.painting([w, h], aspect);
    painting.image(canvas, uv, [255; 4]);
    let p=skin1900::palette();
    skin1900::cover(panels,[0.,0.,rail,h]);
    let lip=layout.button(0)[1]-14.*u;
    let [x,_,width,_]=layout.button(0);
    let size=(rail*0.49).min(lip-32.*u);
    skin1900::emblem(panels,p.style,center,(lip+size)*0.5,size,1.);
    skin1900::rule(panels,x,lip,width);
    let [_,last,_,height]=layout.button(4);
    let baseline = (last+height+h)*0.5;
    let title = "WWO · 1900";
    let span = skin.width(title,0)*u;
    skin.text_scaled(text,title,0,[center-span*0.5,baseline-10.*u,span+1.],p.gold,u,false);
    for side in [-1.,1.] {
        let edge=center+side*(span*0.5+16.*u);
        panels.line([edge,baseline],[center+side*width*0.44,baseline],1.,p.edge);
        diamond(panels,edge,baseline,2.6*u,p.gold);
    }
    for (index, (label, command)) in entries(ready).into_iter().enumerate() {
        let area @ [x, y, width, height] = layout.button(index);
        let hover = command.is_some() && contains(area, cursor);
        let primary = index == 0 && ready;
        skin1900::button_state(panels,area,primary,command.is_some(),hover);
        let ink=if primary && p.style==skin1900::Style::Staff {
            wash(panels,[x+2.,y+2.,width-4.,height-4.],p.gold,p.edge);
            p.shade
        }else if command.is_none() {p.muted} else {p.ivory};
        for end in [x + 23. * u, x + width - 23. * u] {
            if p.style==skin1900::Style::Walnut || (p.style==skin1900::Style::Enamel && primary) {
                diamond(panels,end,y+height*0.5,2.6*u,p.gold);
            }
            if hover { diamond(panels,end,y+height*0.5,5.*u,ink); }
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
    let span = scale * skin.width(build, 0);
    panels.rect(right - span - 8., version[1] - 2., span + 16., 22. * scale + 5.,
        skin1900::alpha(p.shade, 224));
    skin.text_scaled(text, build, 0, [right, version[1] + 1., available], [0, 0, 0, 240], scale, true);
    skin.text_scaled(text, build, 0, version, p.ivory, scale, true);
    if !status.is_empty() {
        let width = available.min(640.);
        let rows = skin.wrapped_lines(status, 0, width - 32., 1.);
        let height = (rows.len() as f32 * 20. + 18.).min((version[1] - 32.).max(0.));
        let y = version[1] - height - 14.;
        skin1900::panel(panels,[right - width, y, width, height]);
        panels.rect(right - width, y, 2., height, p.gold);
        skin.paragraph(text, status, 0, [right - width + 16., y + 8., width - 32., height - 16.], p.ivory, 1.);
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
            for aspect in [0.8, 1.33, 1.78, 2.4] {
                let (canvas, [u, v, a, b]) = layout.painting([w as f32, h as f32], aspect);
                assert_eq!(canvas, [layout.rail, 0., w as f32 - layout.rail, h as f32]);
                assert!(u >= 0. && v >= 0. && (u == 0. || v == 0.));
                assert!((canvas[2] / canvas[3] - aspect * (a - u) / (b - v)).abs() < 0.001);
            }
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
                    let mut painting = Mesh::default();
                    draw(&skin, size, cursor, ready, "第一行\n第二行", 1.33,
                         &mut painting, &mut fill, &mut text, &mut hits);
                    let (_, [u, v, a, b]) = layout.painting(size.map(|n| n as f32), 1.33);
                    assert_eq!(painting.vertices[0].uv, [u, v]);
                    assert_eq!(painting.vertices[2].uv, [a, b]);
                    let emblem=&fill.vertices[4..8];
                    assert!(emblem.iter().all(|v| v.uv[0]>=4. && v.position[0]<layout.rail
                        && v.position[1]<layout.button(0)[1]));
                    (fill, text, hits)
                };
                let (fill, text, hits) = render([-1.; 2], true);
                assert_eq!(hits.len(), 5);
                assert!(matches!(hits[0].action, Action::Hud(formal_ui::Command::Lobby(Command::Page(Page::Selection)))));
                assert!(matches!(hits[4].action, Action::Hud(formal_ui::Command::Lobby(Command::Exit))));
                assert!(fill.vertices.iter().any(|v| v.position == [0., 0.] && v.uv[0] >= 4.));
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
