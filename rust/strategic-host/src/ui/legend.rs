//! Keys for the existing military and political overlays.
use super::{floating::Kind, Action, Hit, Mesh, Mode, Ui, World};
use crate::{thematic_map::{rgba8, warning}, transport_scene};

const TERMINALS: [(&str, &str); 4] = [
    ("补给港", "Port"),
    ("实体线路", "Direct"),
    ("仅接驳", "Feeder only"),
    ("示意线", "Schematic"),
];

enum Mark {
    Tint([u8; 4]),
    Line([u8; 4]),
    Grid([u8; 4], bool),
    National,
    Control,
    District,
    Hatched,
    Crisis,
    Note,
}

pub(super) struct Key {
    pub(super) area: [f32; 4],
    title: &'static str,
    rows: Vec<(Mark, String)>,
    split: f32,
}

impl Key {
    pub(super) fn new(ui: &Ui<'_>, world: &World, protected: Option<([f32; 4], bool)>,
                      pin: Option<super::PlayerPin>, occupied: &[[f32; 4]]) -> Option<Self> {
        use Mark::*;
        let skin = ui.formal.skin;
        let mut rows = Vec::new();
        let title = match ui.mode {
            Mode::Military if ui.formal.native_session => {
                for (ink, zh, en) in [
                    (transport_scene::SUPPLY_LAND, "陆路补给", "Land supply"),
                    (transport_scene::SUPPLY_SEA, "水路补给", "Sea and river supply"),
                    (transport_scene::RESTRICTED, "运力受限", "Reduced capacity"),
                    (transport_scene::BLOCKED, "中断或无运力", "Closed or no capacity"),
                ] {
                    rows.push((Line(ink), skin.choose(zh, en).to_owned()));
                }
                if let Some(km) = ui.formal.military_grid_km {
                    // Explain the near EdgeV2 site's 5/25 km transition
                    // without deriving a new size from the selection.
                    let local_grid = ui.camera.mpp < 180. && matches!(km, 5 | 25)
                        && ui.formal.written_world.is_some_and(|world|
                            world.military_grid_topology() == wwo_map_lab::military_grid::GridTopology::EdgeV2);
                    // globe.wgsl uses the same pigment for the grid and hover.
                    let hovering = matches!(ui.caption_cell, Some((_, true)));
                    let grid = match (local_grid, hovering) {
                        (true, true) => skin.choose("悬停 · 格距因地而异", "Hover · grid varies by area"),
                        (true, false) => skin.choose("格距随位置变化", "Grid size varies by location"),
                        (false, true) => skin.choose("当前格网 · 悬停中", "Grid · hovering"),
                        (false, false) => skin.choose("当前格网及悬停", "Grid and hover"),
                    };
                    let selected = match ui.caption_cell {
                        Some((cell, false)) => format!("{} · {} km",
                            skin.choose("已选格", "Selected cell"), cell.size_km),
                        _ => skin.choose("未选格", "No cell selected").to_owned(),
                    };
                    rows.push((Grid(rgba8([0.72, 0.81, 0.63, 1.]), false),
                        format!("{km} km · {grid}")));
                    rows.push((Grid(rgba8([0.93, 0.85, 1., 1.]), true),
                        selected));
                }
                skin.choose("图例 · 军事", "Key · Military")
            }
            Mode::Political => {
                let fixed = world.fixed_admin_slots() > 0;
                let visible = World::active_politics(ui.date) && ui.camera.mpp >= crate::flag_territory::FLAG_START_MPP;
                let snapshot = ui.thematic.cache.snapshot();
                let heat = ui.thematic.heat_layer(ui.mode).zip(snapshot).filter(|_| fixed && visible);
                if let Some((layer, data)) = heat {
                    let labels = ["Stable", "Watch", "Tense", "High risk", "Severe"];
                    for (entry, label) in data.legend(layer).iter().zip(labels) {
                        let label = skin.choose(entry.label_zh, label);
                        let lo = f32::from(entry.min_bps) / 100.;
                        let hi = f32::from(entry.max_bps) / 100.;
                        rows.push((Tint(rgba8(entry.rgba)), format!("{lo:.2}% – {hi:.2}%  ·  {label}")));
                    }
                    let no_data = data.no_data_legend();
                    rows.push((Tint(rgba8(no_data.rgba)), skin.choose(no_data.label_zh, "No coverage").to_owned()));
                    rows.push((Note, skin.choose("热力底色叠加在旗色与地形上", "Heat overlays flags and terrain").to_owned()));
                } else if visible {
                    rows.push((Note, skin.choose("旗色示政体 · 旗纹非界", "Flags show polities, not borders").to_owned()));
                    if fixed {
                        rows.push((Hatched, skin.choose("占领区斜纹", "Occupied territory").to_owned()));
                        // Both the vector stroke and the raster outline can be
                        // visible during their transition between 650 and 800 m/px.
                        let mpp=ui.camera.mpp;
                        // local_borders includes the first flag tick. Its national
                        // stroke stops once the projected ink alpha falls below 1.
                        if crate::flag_territory::vector_flags(mpp)
                            && 217.*(1.-crate::camera::smooth(650.,800.,mpp))>=1. {
                            rows.push((National, skin.choose("近景国界 · 金色点划线", "Local border · gold dash-dot").to_owned()));
                        }
                        if mpp > 650. && ui.thematic.layer(ui.mode).is_none() {
                            rows.push((Control,skin.choose("国界或控制权边界", "National or control boundary").to_owned()));
                            let district=if mpp<1550. {
                                skin.choose("内部政区细线", "Internal district line")
                            } else {
                                skin.choose("政区细线 · 仅限本国", "Districts · home polity only")
                            };
                            rows.push((District,district.to_owned()));
                        }
                    }
                }
                if snapshot.is_some() && ui.thematic.markers(ui.mode).is_some() {
                    let label = if fixed && visible {
                        skin.choose("红色斜纹及菱形 · 危机进行中", "Red hatching and diamond · Active crisis")
                    } else { skin.choose("危机进行中", "Active crisis") };
                    rows.push((Crisis, label.to_owned()));
                }
                if rows.is_empty() { return None; }
                if heat.is_some() { skin.choose("图例 · 综合动荡度", "Key · Unrest") }
                else { skin.choose("图例 · 政治", "Key · Political") }
            }
            _ => return None,
        };
        let width = rows.iter().fold(skin.width(title, 0) + 24., |w, (_, value)| {
            w.max(skin.width(value, 0) + 48.)
        }).clamp(212., 340.);
        let (width, split, height) = if ui.mode == Mode::Military {
            let left = rows.iter().take(4).fold(0_f32, |v, (_, label)| v.max(skin.width(label, 0))) + 50.;
            let right = TERMINALS.iter().fold(0_f32, |v, &(zh,en)| v.max(skin.width(skin.choose(zh,en), 0))) + 48.;
            let width = width.max(left + right).min((ui.size[0] as f32 - 60.).max(212.));
            let grid_gap = if rows.len() > 4 { 8. } else { 0. };
            (width, width * left / (left + right), 49. + 24. * rows.len() as f32 + grid_gap)
        } else {
            (width, 0., 45. + 21. * rows.len() as f32)
        };
        let [sw,sh]=ui.size.map(|v|v as f32);
        let right_slot=sw-width-45.;
        let mut left=right_slot;
        let mut top=121.;
        let mut below=top;
        let hud=ui.formal.hud;
        use crate::formal_ui::gameplay::Drawer;
        if ui.mode==Mode::Military && ui.gameplay_visible
            && matches!(hud.desk.drawer, Drawer::Forces | Drawer::Diplomacy) {
            let [x,y,w,h]=hud.drawer_bounds(ui.size);
            let shifted=x+w+6.;
            let handle_y=((116.+20.+sh-120.)*0.5).max(190.);
            let clearance=if top+height<=handle_y-65. || top>=handle_y+65. {8.} else {45.};
            if y<top+height && y+h>top && left<x+w && left+width>x {
                if shifted+width<=sw-clearance {left=shifted;}
                else {below=(y+h+8.).ceil();}
            }
        } else if ui.mode==Mode::Military && hud.desk.drawer==Drawer::Closed {
            // Never chase the pointer. Use only the selected cell, and leave
            // grazes alone. The opposite corner must clear the whole cell.
            if let Some((cell @ [x,y,w,h],false))=protected {
                let dx=(left+width).min(x+w)-left.max(x);
                let dy=(top+height).min(y+h)-top.max(y);
                let alternate=45.;
                let margin=6.;
                let area=[alternate-margin,top-margin,width+2.*margin,height+2.*margin];
                if dx>=8. && dy>=8. && alternate+width+margin<left && top+height+margin<=sh
                    && !super::intersects(area,cell)
                    && !pin.is_some_and(|p|super::intersects(area,p.area))
                    && !occupied.iter().any(|&rect|super::intersects(area,rect)) {
                    left=alternate;
                }
            }
        }
        // Preserve the horizontal drawer / cell placement. Only the default
        // right column leaves room for the edge tab at every height.
        if left==right_slot {
            let selected=protected.and_then(|(cell,hover)|(!hover).then_some(cell));
            let fixed=[selected,pin.map(|p|p.area)];
            let padded=|y:f32| [left-6.,y-6.,width+12.,height+12.];
            let clear=|y:f32| y+height<=sh-98.
                && !fixed.iter().flatten().chain(occupied.iter()).any(|&r|super::intersects(padded(y),r));
            if below>top {
                // A narrow command drawer can end just above the selected
                // cell. Leave the selection and pin intact, never track hover.
                for &rect in fixed.iter().flatten() {
                    if super::intersects(padded(below),rect) {
                        below=(rect[1]+rect[3]+8.).ceil();
                    }
                }
                if clear(below) {top=below;}
            }
            if below==top && ui.thematic.layer(ui.mode).is_none() && ui.thematic.atlas.selected.is_none()
                && !ui.thematic.atlas.open && !ui.formal.population_debug {
                let lunar=super::below_moon(ui,[left,top,width,height]);
                if lunar>top && clear(lunar) {top=lunar;}
            }
        }
        // A saved drag origin always takes precedence over this default.
        let area = hud.floating.bounds(Kind::Legend(ui.mode), ui.size,[left,top,width,height]);
        Some(Self { area, title, rows, split })
    }

    pub(super) fn draw(self, ui: &Ui<'_>, panels: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>) {
        let skin = ui.formal.skin;
        let theme = crate::skin1900::palette();
        let [x, y, width, _] = self.area;
        hits.push(Hit { area: self.area, action: Action::Floating(Kind::Legend(ui.mode)) });
        crate::skin1900::panel(panels, self.area);
        skin.text(text, self.title, 0, [x + 12., y + 8.], width - 24., theme.gold);
        crate::skin1900::rule(panels, x + 11., y + 31., width - 22.);
        // Pair route and terminal keys inside the existing draggable bounds.
        let military = ui.mode == Mode::Military;
        let split = self.split;
        if military {
            use crate::map_markers::{diamond, GOLD};
            panels.rect(x + split, y + 39., 1., 90., theme.line);
            if self.rows.len() > 4 {
                panels.rect(x + 12., y + 136., width - 24., 1., theme.line);
            }
            for (i, (zh, en)) in TERMINALS.into_iter().enumerate() {
                let cy = y + 48. + 24. * i as f32;
                let cx = x + split + 18.;
                match i {
                    0 => {
                        diamond(panels, [cx, cy], crate::map_markers::DIAMOND_RADIUS + 2., transport_scene::SUPPLY_SEA, true);
                        diamond(panels, [cx, cy], 3., [255; 4], true);
                    }
                    1 | 2 => diamond(panels, [cx, cy], crate::map_markers::DIAMOND_RADIUS, GOLD, i == 1),
                    _ => for dx in [-8., 2.] {
                        panels.rect(cx + dx, cy - 1., 6., 2., theme.ivory);
                    },
                }
                let label = skin.choose(zh, en);
                let span = width - split - 44.;
                let scale = (span / (skin.width(label, 0) + 1.)).min(1.);
                skin.text_scaled(text, label, 0, [cx + 14., cy - 9. * scale, span],
                    theme.ivory, scale, false);
            }
        }
        for (i, (mark, label)) in self.rows.into_iter().enumerate() {
            let top = if military {
                y + 39. + i as f32 * 24. + if i >= 4 { 8. } else { 0. }
            } else { y + 36. + i as f32 * 21. };
            let note = matches!(mark, Mark::Note);
            match mark {
                Mark::Tint(mut ink) => {
                    // Same unrest swatch as thematic_admin_color on a
                    // neutral midtone, independent of the panel material.
                    for channel in &mut ink[..3] {
                        *channel = (0.92 * f32::from(*channel) + 0.08 * 127.5).round() as u8;
                    }
                    ink[3] = 255;
                    panels.rect(x + 12., top + 4., 16., 11., ink);
                }
                Mark::National => {
                    // Use the border strip UVs from flag_territory::borders.
                    // hud.wgsl supplies the same dash-dot pattern and gold rim.
                    panels.image([x + 9., top + 7., 22., 4.], [0., -10., 22., -6.], [107, 40, 42, 255]);
                }
                Mark::Control | Mark::District => {
                    // admin_color: both boundaries use the same dark and
                    // paper inks. The control rule alone gains an outer rim.
                    let dark=rgba8([0.062,0.045,0.036,1.]);
                    let paper=rgba8([0.996,0.908,0.702,1.]);
                    panels.rect(x+10.,top+4.,21.,11.,[156,145,121,255]);
                    if matches!(mark,Mark::Control) {
                        if ui.camera.mpp>1025. {
                            panels.rect(x+10.,top+7.,21.,5.,paper);
                            panels.rect(x+10.,top+8.,21.,3.,dark);
                        } else {
                            panels.rect(x+10.,top+7.,21.,2.,paper);
                            panels.rect(x+10.,top+9.,21.,2.,dark);
                        }
                    } else {
                        panels.rect(x+10.,top+8.,21.,1.,crate::skin1900::alpha(paper,100));
                        panels.rect(x+10.,top+9.,21.,1.,crate::skin1900::alpha(dark,100));
                    }
                }
                Mark::Hatched => {
                    panels.rect(x+10.,top+3.,21.,13.,[156,145,121,255]);
                    for i in 0..3 {
                        let dx=x+10.+i as f32*6.;
                        panels.line([dx+1.,top+15.],[dx+8.,top+4.],3.,rgba8([0.19,0.20,0.18,0.65]));
                        panels.line([dx+2.,top+15.],[dx+9.,top+4.],1.,rgba8([0.95,0.84,0.63,0.80]));
                    }
                }
                Mark::Grid(ink, selected) => {
                    let (cx, cy) = (x + 20., top + 9.);
                    panels.rect(cx - 8., cy - 7., 16., 14., ink);
                    let border = if selected { 2. } else { 1. };
                    panels.rect(cx - 8. + border, cy - 7. + border,
                        16. - 2. * border, 14. - 2. * border,
                        if selected { rgba8([0.25, 0.18, 0.56, 1.]) } else { theme.shade });
                    if !selected {
                        panels.rect(cx - 0.5, cy - 7., 1., 14., ink);
                        panels.rect(cx - 8., cy - 0.5, 16., 1., ink);
                    }
                }
                Mark::Line(ink) => {
                    let dark=u16::from(ink[0])+u16::from(ink[1])+u16::from(ink[2])<300;
                    panels.rect(x+10.,top+6.,21.,6.,if dark {theme.muted} else {theme.shade});
                    panels.rect(x+10.,top+7.5,21.,3.,ink);
                }
                Mark::Crisis => warning(panels, [x + 20., top + 9.], 7.),
                Mark::Note => {}
            }
            let inset = if note { 12. } else if military { 39. } else { 36. };
            let span = if military && i < 4 { split - inset - 9. } else { width - inset - 12. };
            let scale = (span / (skin.width(&label, 0) + 1.)).min(1.);
            skin.text_scaled(text, &label, 0, [x + inset, top + 8. * (1. - scale), span],
                if note { theme.muted } else { theme.ivory }, scale, false);
        }
    }
}
