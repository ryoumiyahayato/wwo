//! Label the visible monument at its projected bounds, outside the masonry.
use super::{Mesh, intersects};
use crate::formal_ui::Skin;

pub(super) fn draw(
    skin: &Skin,
    name: &str,
    [width, height]: [f32; 2],
    [x, y, w, h]: [f32; 4],
    selected: bool,
    occupied: &[[f32; 4]],
    plates: &mut Mesh,
    text: &mut Mesh,
) -> Option<[f32; 4]> {
    if name.is_empty() { return None; }
    let palette = crate::skin1900::palette();
    let span = skin.width(name, 0);
    let wide = span.ceil() + 13.;
    let high = 21.;
    let mut backing = palette.shade;
    backing[3] = if selected { 248 } else { 216 };
    // Put the elbow on a corner of the projected model. Leave the whole
    // roofline unobscured even in a steeply pitched view.
    for (right, above) in [(true, true), (false, true), (true, false), (false, false)] {
        let from = [if right { x+w } else { x }, if above { y } else { y+h }];
        let elbow = [
            from[0] + if right { 10. } else { -10. },
            from[1] + if above { -11. } else { 11. },
        ];
        let at = [
            elbow[0] + if right { 5. } else { -wide-5. },
            (elbow[1]-high*0.5).round(),
        ];
        let area = [at[0]-2., at[1]-2., wide+4., high+4.];
        if area[0] < 0. || area[1] < 0. || area[0]+area[2] > width || area[1]+area[3] > height
            || occupied.iter().any(|&old| intersects(area, old))
        { continue; }
        let to = [if right { at[0] } else { at[0]+wide }, elbow[1]];
        for (stroke, color) in [(3., backing), (1.25, palette.gold)] {
            plates.line(from, elbow, stroke, color);
            plates.line(elbow, to, stroke, color);
        }
        plates.rect(at[0], at[1], wide, high, backing);
        plates.rect(to[0]-if right { 0. } else { 2. }, at[1], 2., high, palette.gold);
        if selected { plates.rect(at[0], at[1]+high-1., wide, 1., palette.gold); }
        skin.text(text, name, 0, [at[0]+if right { 8. } else { 5. }, at[1]+3.], span+1., palette.ivory);
        return Some(area);
    }
    None
}
