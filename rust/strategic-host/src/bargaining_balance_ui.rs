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

/// The camera is held still during the meeting. Average physical pixels into small
/// tiles, then apply a separable binomial blur before interpolating the glass surface.
pub fn frost(map: crate::compact::Raster) -> wwo_map_lab::negotiation_balance::meeting::Frost {
    use wwo_map_lab::negotiation_balance::meeting::Frost;
    let [w, h] = map.size.map(|n| n as usize);
    let step = (h / 90).max(4);
    let [cols, rows] = [w, h].map(|n| n.div_ceil(step));
    let mut colors = Vec::with_capacity(cols * rows);
    for row in 0..rows {
        for col in 0..cols {
            let (x0, x1) = (col * step, ((col + 1) * step).min(w));
            let (y0, y1) = (row * step, ((row + 1) * step).min(h));
            let mut sum = [0u32; 3];
            for y in y0..y1 {
                for pixel in map.pixels[(y * w + x0) * 4..(y * w + x1) * 4].chunks_exact(4) {
                    for i in 0..3 {
                        sum[i] += u32::from(pixel[i]);
                    }
                }
            }
            let n = ((x1 - x0) * (y1 - y0)) as u32;
            colors.push([
                (sum[0] / n) as u8,
                (sum[1] / n) as u8,
                (sum[2] / n) as u8,
                255,
            ]);
        }
    }
    let mut output = colors.clone();
    for horizontal in [true, false] {
        for y in 0..rows {
            for x in 0..cols {
                let mut sum = [0u32; 3];
                for (i, weight) in [1, 4, 6, 4, 1].into_iter().enumerate() {
                    let offset = i as isize - 2;
                    let xx = if horizontal {
                        x.saturating_add_signed(offset).min(cols - 1)
                    } else {
                        x
                    };
                    let yy = if horizontal {
                        y
                    } else {
                        y.saturating_add_signed(offset).min(rows - 1)
                    };
                    let sample = colors[yy * cols + xx];
                    for c in 0..3 {
                        sum[c] += u32::from(sample[c]) * weight;
                    }
                }
                for c in 0..3 {
                    output[y * cols + x][c] = (sum[c] / 16) as u8;
                }
            }
        }
        std::mem::swap(&mut output, &mut colors);
    }
    Frost {
        viewport: map.size,
        grid: [cols, rows],
        colors,
    }
}

fn draw_frost(mesh: &mut Mesh, map: &wwo_map_lab::negotiation_balance::meeting::Frost) {
    use wwo_map_lab::negotiation_balance::meeting::viewport;
    let [x, y, w, h] = viewport(map.viewport);
    let [cols, rows] = map.grid;
    let [sw, sh] = map.viewport.map(|n| n as f32);
    let scale = w / 1120.;
    for row in 0..rows {
        for col in 0..cols {
            let px = col as f32 * sw / (cols - 1).max(1) as f32;
            let py = row as f32 * sh / (rows - 1).max(1) as f32;
            let edge = (px - x).min(x + w - px).min(py - y).min(y + h - py) / scale - 17.;
            let mut color = map.colors[row * cols + col];
            color[3] = (250. * (edge / 13.).clamp(0., 1.)) as u8;
            mesh.vertices.push(crate::compact::Vertex {
                position: [px, py],
                color,
                uv: [0.; 2],
            });
            if row + 1 < rows && col + 1 < cols {
                let a = (row * cols + col) as u32;
                let b = a + cols as u32;
                mesh.indices.extend([a, a + 1, b, b, a + 1, b + 1]);
            }
        }
    }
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
    if let Some(map) = &meeting.backdrop {
        draw_frost(&mut solid[4].0, map);
    }
    solid[5]
        .0
        .rect(0., 0., size[0] as f32, size[1] as f32, [12, 18, 23, 59]);
    let [x, y, w, _] = wwo_map_lab::negotiation_balance::meeting::viewport(size);
    let scale = w / 1120.;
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
        wwo_map_lab::negotiation_balance::meeting::viewport(size),
        accepted,
        message,
        english,
    );
    layers
}
