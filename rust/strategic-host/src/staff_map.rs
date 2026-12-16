//! Read-only staff-room overlay. One frame in, bounded screen meshes and local
//! hit targets out. The desk owns commands, the map owns drags and shortcuts.
use crate::{
    camera::Camera,
    formal_ui::Skin,
    overlay::Mesh,
    ui::{Action, Hit, Ink},
};
use wwo_map_lab::{
    formal_bootstrap::{
        army::{ArmyComposition, StrategicArmy},
        InitialWorld,
    },
    land_battle::LandTeam,
};

mod lines;
mod report;
#[cfg(test)]
mod tests;

type Rect = [f32; 4];
type Color = [u8; 4];
const NAVY: Color = [16, 34, 54, 247];
const GOLD: Color = [165, 128, 68, 254];
const IVORY: Color = [248, 232, 193, 255];
const SIDE: [LandTeam; 2] = [LandTeam::Friendly, LandTeam::Opposing];

pub(crate) struct View<'a> {
    pub world: &'a InitialWorld,
    pub places: &'a [crate::world::Place],
    pub date: &'a str,
    pub camera: &'a Camera,
    pub size: [u32; 2],
    pub skin: &'a Skin,
    pub phase: f32,
    pub readable: bool,
}
impl View<'_> {
    fn project(&self, ll: [f64; 2]) -> Option<[f32; 2]> {
        let [x, y] = self.camera.project(ll, self.size)?;
        (x >= 0. && y >= 0. && x < self.size[0] as f64 && y < self.size[1] as f64)
            .then_some([x as f32, y as f32])
    }
    fn permitted(&self, a: &StrategicArmy) -> bool {
        self.world.military_counter_public(a)
            && (self.readable || self.world.player_commands_government(&a.government))
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Target {
    Army(String),
    Contact(u64),
}

#[derive(Default)]
pub(crate) struct Layer {
    contours: Option<lines::Contours>,
    hits: Vec<(Rect, Target)>,
    selected: Option<Target>,
    panel: Option<Rect>,
    readings: report::Cache,
}

#[derive(Clone, Copy)]
struct Lod {
    width: f32,
    height: f32,
    limit: usize,
    particles: bool,
}
fn lod(mpp: f64) -> Option<Lod> {
    if !(0.0..9000.).contains(&mpp) {
        return None;
    }
    Some(if mpp < 1800. {
        Lod {
            width: 59.,
            height: 32.,
            limit: 128,
            particles: true,
        }
    } else if mpp < 5000. {
        Lod {
            width: 48.,
            height: 28.,
            limit: 64,
            particles: false,
        }
    } else {
        Lod {
            width: 40.,
            height: 25.,
            limit: 24,
            particles: false,
        }
    })
}

fn contains([x, y, w, h]: Rect, [a, b]: [f32; 2]) -> bool {
    a >= x && b >= y && a < x + w && b < y + h
}
fn overlap([x, y, w, h]: Rect, [a, b, u, v]: Rect) -> bool {
    x < a + u + 2. && a < x + w + 2. && y < b + v + 2. && b < y + h + 2.
}
fn place([x, y]: [f32; 2], lod: Lod, size: [u32; 2], blocked: &[Rect]) -> Option<Rect> {
    let [w, h] = [lod.width, lod.height];
    let [right, bottom] = size.map(|n| n as f32);
    // Local offsets only: never detach a counter from its actual region.
    for [i, j] in [
        [0, 0],
        [0, -1],
        [0, 1],
        [1, 0],
        [-1, 0],
        [1, -1],
        [-1, -1],
        [1, 1],
        [-1, 1],
        [0, 2],
        [0, -2],
    ] {
        let a = (x - w / 2. + i as f32 * (w + 4.)).round();
        let b = (y - h / 2. + j as f32 * (h + 4.)).round();
        let rect = [a, b, w, h];
        if a >= 4.
            && b >= 74.
            && a + w < right - 4.
            && b + h < bottom - 58.
            && blocked.iter().all(|r| !overlap(*r, rect))
        {
            return Some(rect);
        }
    }
    None
}

impl Layer {
    pub fn hide(&mut self) {
        self.hits.clear();
        self.readings.clear();
        self.selected = None;
        self.panel = None;
    }
    pub fn panel_at(&self, p: [f64; 2]) -> bool {
        self.panel.is_some_and(|r| contains(r, p.map(|n| n as f32)))
    }

    /// This is only a selection, never a move order. The host must recheck
    /// visibility and current authority against the live world after a click.
    pub fn selected_army_if(&self, allowed: impl FnOnce(&str) -> bool) -> Option<&str> {
        let Target::Army(id) = self.selected.as_ref()? else { return None };
        allowed(id).then_some(id.as_str())
    }

    /// Called only for a released click, after modal/drawer and before map picks.
    pub fn click(&mut self, p: [f64; 2]) -> bool {
        let p = p.map(|n| n as f32);
        if let Some(r @ [x, y, w, _]) = self.panel {
            if contains(r, p) {
                if contains([x + w - 34., y, 34., 34.], p) {
                    self.hide();
                }
                return true;
            }
        }
        if let Some((_, target)) = self.hits.iter().rev().find(|(r, _)| contains(*r, p)) {
            self.readings.clear();
            self.selected = Some(target.clone());
            return true;
        }
        self.readings.clear();
        self.selected = None;
        self.panel = None;
        false
    }

    pub fn draw(
        &mut self,
        v: View<'_>,
        hud: &[Hit],
        under: &mut Mesh,
        journal: &mut Vec<(Mesh, Ink)>,
        flag: impl Fn(&str) -> Option<u8>,
        water: impl Fn([f64; 2]) -> Option<bool>,
    ) {
        self.hits.clear();
        self.panel = None;
        let Some(lod) = lod(v.camera.mpp) else {
            self.hide();
            return;
        };
        if v.readable {
            lines::draw(&v, &mut self.contours, under, water);
        }
        let mut base = Mesh::default();
        let mut flags = Mesh::default();
        let mut blocked: Vec<_> = hud
            .iter()
            .filter(|h| !matches!(h.action, Action::Select(_)))
            .map(|h| h.area)
            .collect();
        let contact = v
            .world
            .staff_contact()
            .filter(|_| v.readable || v.world.player_commands_land_battle())
            .filter(|_| SIDE.into_iter().all(|side| {
                v.world.staff_force(side).is_none_or(|id| v.world.armies().get(id)
                    .is_some_and(|a| v.world.military_counter_public(a)))
            }));
        if let Some(b) = contact {
            if let Some([x, y]) = b.staff_position().and_then(|p| v.project(p)) {
                let r = [x - 15., y - 15., 30., 30.];
                if blocked.iter().all(|a| !overlap(*a, r)) && y > 75. && y < v.size[1] as f32 - 60.
                {
                    let firing = !b.battle.projectiles.is_empty();
                    pulse(&mut base, [x, y], v.phase, lod.particles && firing);
                    self.hits.push((r, Target::Contact(b.id)));
                    blocked.push(r);
                }
            }
        }
        let mut visible: Vec<_> = v
            .world
            .armies()
            .keys()
            .filter_map(|id| {
                let a = v.world.staff_unit(id)?;
                if !v.permitted(a) {
                    return None;
                }
                Some((id, a, v.project(a.staff_position())?))
            })
            .collect();
        visible.sort_by_key(|(id, a, _)| {
            let selected = matches!(&self.selected,Some(Target::Army(active)) if active==*id);
            (!selected, std::cmp::Reverse(a.strength))
        });
        for (id, a, anchor) in visible {
            if self.hits.len() >= lod.limit {
                break;
            }
            let Some(r) = place(anchor, lod, v.size, &blocked) else {
                continue;
            };
            let target = Target::Army(id.clone());
            let selected = self.selected.as_ref() == Some(&target);
            if !contains(r, anchor) {
                let [x, y, w, h] = r;
                under.line(anchor, [x + w / 2., y + h / 2.], 1., [214, 180, 115, 197]);
            }
            let slot = v
                .world
                .government_scaffolds()
                .find(|g| g.organization == a.government)
                .and_then(|g| flag(&g.polity));
            counter(
                &mut base,
                &mut flags,
                r,
                slot,
                emblem(a.effective_composition()),
                a.ordnance.rail_supported,
                counter_bars(a, v.world.clock().current_day()),
                selected,
            );
            self.hits.push((r, target));
            blocked.push(r);
        }
        journal.extend([(base, Ink::Solid), (flags, Ink::Flag)]);
        if let Some(target) = self
            .selected
            .as_ref()
            .filter(|t| self.hits.iter().any(|(_, found)| found == *t))
        {
            self.panel = report::draw(&v, target, journal, &mut self.readings);
        } else {
            self.readings.clear();
            self.selected = None;
        }
    }
}

// Keep the three counter gauges independent. The report separately
// shows morale, equipment, and food available for future procurement.
fn counter_bars(a: &StrategicArmy, day: i64) -> [Option<f32>; 3] {
    let o = &a.ordnance;
    let fit = status(a)[0];
    if o.last_day != Some(day) { return [fit, None, None]; }
    let ammo = report::ratio(
        o.field_stores_milli.get("ammunition").copied().unwrap_or(0),
        o.last_demand_milli.get("ammunition"),
    );
    let food = o.rations.as_ref().filter(|r| r.linked)
        .and_then(|r| report::ratio(r.issued_milli(), Some(&r.required_milli)));
    [fit, ammo, food]
}

fn status(a: &StrategicArmy) -> [Option<f32>; 3] {
    let service = a.strength as f32 + a.condition.wounded as f32 + a.condition.captured as f32;
    let o = &a.ordnance;
    let supply = (!o.last_demand_milli.is_empty() && o.last_day.is_some())
        .then(|| o.ammunition_bp.min(o.equipment_bp).min(o.maintenance_bp) as f32 / 10000.);
    [
        (service > 0.).then(|| a.strength as f32 / service),
        Some(a.morale as f32 / 100.),
        supply,
    ]
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Emblem {
    Infantry,
    Cavalry,
    Artillery,
    Armor,
    Rail,
    #[allow(dead_code)]
    MachineGun,
}
fn emblem(c: ArmyComposition) -> Emblem {
    let kinds = [
        Emblem::Infantry,
        Emblem::Cavalry,
        Emblem::Artillery,
        Emblem::Armor,
    ];
    let counts = [c.infantry, c.cavalry, c.artillery, c.armor];
    let mut largest = 0;
    for i in 1..4 {
        if counts[i] > counts[largest] {
            largest = i;
        }
    }
    kinds[largest]
}

// A tactical marker represents a group, never a vehicle count.
pub(crate) fn tactical_mark(mesh: &mut Mesh, point: [f32; 2], tint: Color, composition: ArmyComposition) {
    circle(mesh, point, 9., 16, tint);
    mark(mesh, point, 6., emblem(composition));
}

fn circle(m: &mut Mesh, [x, y]: [f32; 2], r: f32, n: usize, c: Color) {
    let point = |i: usize| {
        let a = i as f32 * std::f32::consts::TAU / n as f32;
        [x + r * a.cos(), y + r * a.sin()]
    };
    for i in 0..n {
        m.line(point(i), point(i + 1), 1.2, c);
    }
}
fn mark(m: &mut Mesh, [x, y]: [f32; 2], r: f32, k: Emblem) {
    let p = |a: f32, b: f32| [x + r * a, y + r * b];
    match k {
        Emblem::Infantry => {
            for s in [-1., 1.] {
                m.line(p(-s, 0.9), p(s, -0.9), 1.3, IVORY);
                m.line(p(-s, 0.9), p(-s * 0.55, 0.5), 2.8, IVORY);
            }
        }
        Emblem::Cavalry => m.line(p(-1., 1.), p(1., -1.), 2.2, IVORY),
        Emblem::Artillery | Emblem::Rail => {
            circle(m, [x, y], r * 0.85, 12, IVORY);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let point = |d: f32| p(d * a.cos(), d * a.sin());
                if k == Emblem::Rail {
                    m.line(point(0.65), point(1.22), 1.7, IVORY);
                } else {
                    m.line([x, y], point(0.85), 1., IVORY);
                }
            }
        }
        Emblem::Armor => {
            for i in 0..12 {
                let q = |j: f32| {
                    let a = j * std::f32::consts::TAU / 12.;
                    p(a.cos(), 0.6 * a.sin())
                };
                m.line(q(i as f32), q(i as f32 + 1.), 1.5, IVORY);
            }
        }
        Emblem::MachineGun => {
            for i in -1..=1 {
                m.rect(x + i as f32 * 3. - 1., y - 1., 2., 2., IVORY);
            }
        }
    }
}

fn counter(
    m: &mut Mesh,
    flags: &mut Mesh,
    [x, y, w, h]: Rect,
    slot: Option<u8>,
    k: Emblem,
    rail: bool,
    bars: [Option<f32>; 3],
    selected: bool,
) {
    m.rect(x + 1., y + 2., w, h, [6, 12, 22, 135]);
    m.rect(x, y, w, h, if selected { IVORY } else { GOLD });
    m.rect(x + 1., y + 1., w - 2., h - 2., NAVY);
    let cy = y + (h - 9.) * 0.5;
    let fw = (w * 0.45).min(24.);
    if let Some(slot) = slot {
        flags.flag([x + 4., cy - fw * 0.25, fw, fw * 0.5], slot);
    } else {
        m.line([x + 5., cy], [x + fw, cy], 1., GOLD);
    }
    mark(m, [x + w * 0.74, cy], (h - 12.) * 0.31, k);
    if rail && w > 47. {
        mark(m, [x + w - 6., cy], 3., Emblem::Rail);
    }
    for (i, (value, color)) in bars
        .into_iter()
        .zip([
            [213, 178, 111, 255],
            [124, 185, 212, 255],
            [146, 192, 146, 255],
        ])
        .enumerate()
    {
        let y = y + h - 10. + i as f32 * 3.;
        m.rect(x + 4., y, w - 8., 1.7, [64, 76, 86, 255]);
        if let Some(t) = value {
            if t > 0. {
                m.rect(x + 4., y, (w - 8.) * t.min(1.), 1.7, color);
            }
        } else {
            for j in 0..4 {
                m.rect(
                    x + 5. + j as f32 * (w - 8.) / 4.,
                    y,
                    3.,
                    1.7,
                    [155, 157, 160, 255],
                );
            }
        }
    }
}

fn pulse(m: &mut Mesh, [x, y]: [f32; 2], phase: f32, firing: bool) {
    let t = (phase * 0.9).fract();
    circle(
        m,
        [x, y],
        8. + 6. * t,
        16,
        [246, 157, 79, (220. * (1. - t)) as u8],
    );
    m.shape(
        &[[x, y - 8.], [x + 8., y], [x, y + 8.], [x - 8., y]],
        [150, 49, 35, 248],
    );
    for s in [-1., 1.] {
        m.line([x - 3., y + s * 3.], [x + 3., y - s * 3.], 1.5, IVORY);
    }
    if firing {
        for i in 0..4 {
            let u = (phase * 1.4 + i as f32 * 0.25).fract();
            let size = 1.5 + u * 2.;
            let color = if u < 0.25 {
                [255, 200, 103, 230]
            } else {
                [72, 70, 67, (150. * (1. - u)) as u8]
            };
            m.rect(
                x - 6. + i as f32 * 3. + u * 4.,
                y - 6. - u * 11.,
                size,
                size,
                color,
            );
        }
    }
}
