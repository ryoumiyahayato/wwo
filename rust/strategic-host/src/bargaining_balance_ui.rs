//! Native WWO HUD adapter for the reusable negotiation scale.
//! The bargaining owner supplies validated weights and owns the component lifecycle.
use crate::{formal_ui::Skin, overlay::Mesh};
use wwo_map_lab::negotiation_balance::{
    drawing::{self, Canvas, Color, Labels},
    Balance,
};

struct HudCanvas<'a> {
    solid: &'a mut Mesh,
    text: &'a mut Mesh,
    skin: &'a Skin,
}
/// Select the nearest size already present in the game's Chinese HUD atlas.
fn font_size(size: f32) -> (usize, f32) {
    if size >= 22. {
        (2, 24.)
    } else if size >= 18. {
        (1, 20.)
    } else {
        (0, 15.)
    }
}

impl Canvas for HudCanvas<'_> {
    fn polygon(&mut self, points: &[[f32; 2]], color: Color) {
        self.solid.shape(points, color);
    }
    fn line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: Color) {
        // A one-physical-pixel coverage fringe keeps the fine brass engravings smooth at any DPI.
        let [dx, dy] = [to[0] - from[0], to[1] - from[1]];
        let length = dx.hypot(dy);
        if length < 0.01 {
            return;
        }
        let normal = [-dy / length, dx / length];
        let edge = |p: [f32; 2], d: f32| [p[0] + normal[0] * d, p[1] + normal[1] * d];
        let inner = (width - 0.8).max(0.05) * 0.5;
        let outer = inner + 0.8;
        let mut ink = color;
        ink[3] = (f32::from(ink[3]) * width.clamp(0., 1.)) as u8;
        self.solid.shape(
            &[
                edge(from, inner),
                edge(to, inner),
                edge(to, -inner),
                edge(from, -inner),
            ],
            ink,
        );
        for side in [-1., 1.] {
            let start = self.solid.vertices.len();
            self.solid.shape(
                &[
                    edge(from, side * inner),
                    edge(to, side * inner),
                    edge(to, side * outer),
                    edge(from, side * outer),
                ],
                ink,
            );
            for v in &mut self.solid.vertices[start + 2..] {
                v.color[3] = 0;
            }
        }
    }
    fn wash(&mut self, [x, y, w, h]: [f32; 4], top: Color, bottom: Color) {
        let start = self.solid.vertices.len();
        self.solid.rect(x, y, w, h, top);
        for vertex in &mut self.solid.vertices[start..] {
            if vertex.position[1] > y {
                vertex.color = bottom;
            }
        }
    }
    fn text_right(&mut self, value: &str, end: [f32; 2], size: f32, width: f32, color: Color) {
        let (font, em) = font_size(size);
        let advance = (self.skin.width(value, font) * size / em).min(width);
        self.text(value, [end[0] - advance, end[1]], size, width, color);
    }
    fn text(&mut self, value: &str, origin: [f32; 2], size: f32, width: f32, color: Color) {
        let start = self.text.vertices.len();
        let (font, em) = font_size(size);
        let scale = (size / em).min(width / self.skin.width(value, font).max(1.));
        self.skin
            .text(self.text, value, font, origin, width / scale + 0.01, color);
        for vertex in &mut self.text.vertices[start..] {
            vertex.position[0] = origin[0] + (vertex.position[0] - origin[0]) * scale;
            vertex.position[1] = origin[1] + (vertex.position[1] - origin[1]) * scale;
        }
    }
}

pub fn draw(balance: &Balance, rect: [f32; 4], skin: &Skin, solid: &mut Mesh, text: &mut Mesh) {
    drawing::draw(
        balance,
        &mut HudCanvas { solid, text, skin },
        rect,
        &Labels {
            title: skin.choose("交涉 · 筹码天平", "Negotiation · Balance of offers"),
            left: skin.choose("我方筹码", "Our offer"),
            right: skin.choose("对方筹码", "Their offer"),
        },
    );
}

pub fn meeting_layers(
    size: [u32; 2],
    skin: &Skin,
    meeting: &wwo_map_lab::negotiation_balance::meeting::Meeting,
    flags: [Option<u8>; 2],
    accepted: bool,
    message: &str,
    english: bool,
) -> crate::ui::Layers {
    use crate::ui::Ink;
    let mut layers = std::array::from_fn(|_| (Mesh::default(), Ink::Solid));
    layers[12].1 = Ink::HudText;
    let (solid, text) = layers.split_at_mut(12);
    // Leave the live map visible under a single full-viewport curtain.
    solid[5].0.rect(0., 0., size[0] as f32, size[1] as f32, [17, 19, 24, 158]);
    let viewport = wwo_map_lab::negotiation_balance::meeting::viewport(size);
    let [x, y, w, _] = viewport;
    let scale = w / wwo_map_lab::negotiation_balance::tuning::DESIGN_SIZE[0];
    solid[8].1 = Ink::Flag;
    for (rect, flag) in wwo_map_lab::negotiation_balance::meeting::FLAGS
        .into_iter()
        .zip(flags)
    {
        if let Some(slot) = flag {
            let [fx, fy, fw, fh] = rect;
            solid[8].0.flag(
                [x + fx * scale, y + fy * scale, fw * scale, fh * scale],
                slot,
            );
        }
    }
    let mut canvas = HudCanvas {
        solid: &mut solid[6].0,
        text: &mut text[0].0,
        skin,
    };
    drawing::draw_meeting(
        meeting,
        &mut canvas,
        viewport,
        accepted,
        message,
        english,
    );
    layers
}
