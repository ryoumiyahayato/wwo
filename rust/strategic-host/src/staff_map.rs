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
        organization_diplomacy::{Conflict, DiplomaticAction, DiplomaticOrder, TreatyKind},
        telegraph::{DispatchQuery, Section},
        InitialWorld,
    },
    land_battle::LandTeam,
};
use std::{collections::BTreeMap, time::{Duration, Instant}};

mod lines;
mod report;
#[cfg(test)]
mod tests;

type Rect = [f32; 4];
type Color = [u8; 4];
const IVORY: Color = [248, 232, 193, 255];
const SIDE: [LandTeam; 2] = [LandTeam::Friendly, LandTeam::Opposing];

pub(crate) struct View<'a> {
    pub world: &'a InitialWorld,
    pub places: &'a [crate::world::Place],
    pub date: &'a str,
    pub camera: &'a Camera,
    pub size: [u32; 2],
    pub skin: &'a Skin,
    pub selected_army: Option<&'a str>,
    pub phase: f32,
}
impl View<'_> {
    fn project(&self, ll: [f64; 2]) -> Option<[f32; 2]> {
        let [x, y] = self.camera.project(ll, self.size)?;
        (x >= 0. && y >= 0. && x < self.size[0] as f64 && y < self.size[1] as f64)
            .then_some([x as f32, y as f32])
    }
    fn permitted(&self, a: &StrategicArmy) -> bool {
        self.world.military_counter_public(a)
    }
    fn command_selected(&self, id: &str) -> bool {
        self.selected_army == Some(id) && self.world.player_commands_army(id)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CounterSide { Own, Enemy, Neutral }

/// Only call after the normal public/deployed visibility filter.
fn counter_side(world: &InitialWorld, commanded: bool, government: &str, viewer: &[&str]) -> CounterSide {
    if viewer.contains(&government) || commanded {
        CounterSide::Own
    } else if viewer.iter().any(|id| world.bilateral_relation(id, government)
        .is_some_and(|r| r.conflict == Conflict::War))
    {
        CounterSide::Enemy
    } else {
        CounterSide::Neutral
    }
}

fn same_pair(order: &DiplomaticOrder, a: &str, b: &str) -> bool {
    (order.issuer == a && order.counterparty == b)
        || (order.issuer == b && order.counterparty == a)
}

/// Only an actual, publicly reported defensive accession can mark a
/// third-party counter. Missing bounded news/history is unknown.
fn confirmed_co_belligerents<'a>(
    world: &'a InitialWorld,
    viewer: &[&str],
) -> BTreeMap<&'a str, Option<CounterSide>> {
    let mut result = BTreeMap::new();
    if viewer.is_empty() || !world.diplomatic_events().iter().any(|e| matches!(&e.order.decision, DiplomaticAction::DefendAlly { .. })) {
        return result;
    }
    use DiplomaticAction::*;
    let delivered: BTreeMap<_, _> = world.player_telegraph(DispatchQuery {
        section: Some(Section::Diplomacy),
        headlines_only: true,
        ..Default::default()
    }).map(|dispatch| (dispatch.source_id.as_str(), &dispatch.organizations)).collect();
    let events = world.diplomatic_events();
    let current_action = |a: &str, b: &str| {
        events.iter().rev().map(|event| &event.order).find(|order| {
            same_pair(order, a, b) && matches!(&order.decision,
                DeclareWar | DefendAlly { .. } | Armistice { .. } | MakePeace { .. }
                | MakePeaceWithReparations { .. } | ConcludePeace { .. })
        })
    };
    let at_war = |a: &str, b: &str| world.bilateral_relation(a, b)
        .is_some_and(|tie| tie.conflict == Conflict::War);
    let today = world.clock().current_day();
    for order in events.iter().map(|event| &event.order) {
        let DefendAlly { declaration, principal } = &order.decision else { continue };
        let ally = order.issuer.as_str();
        let opponent = order.counterparty.as_str();
        if viewer.contains(&ally) || !delivered.get(order.id.as_str()).is_some_and(|parties|
            parties.iter().any(|party| party == ally) && parties.iter().any(|party| party == opponent)) {
            continue;
        }
        let side = if viewer.contains(&principal.as_str()) && !viewer.contains(&opponent) {
            CounterSide::Own
        } else if !viewer.contains(&principal.as_str()) && viewer.contains(&opponent) {
            CounterSide::Enemy
        } else {
            continue;
        };
        if !at_war(ally, opponent) || !at_war(principal, opponent)
            || !current_action(ally, opponent).is_some_and(|current| current.id == order.id)
            || !current_action(principal, opponent).is_some_and(|current|
                current.id == *declaration && matches!(&current.decision, DeclareWar))
            || !world.bilateral_relation(ally, principal).is_some_and(|tie|
                tie.conflict == Conflict::Peace && tie.treaties.iter().any(|t|
                    t.kind == TreatyKind::Alliance && t.until_day.is_none_or(|d| i64::from(d) > today)))
        {
            continue;
        }
        result.entry(ally).and_modify(|existing| {
            if *existing != Some(side) { *existing = None; }
        }).or_insert(Some(side));
    }
    result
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
    panel_layers: Vec<(Mesh, Ink)>,
    readings: report::Cache,
    previous_view: Option<(Camera,[u32;2])>,
    motion: BTreeMap<String,CounterMotion>,
    pending_frame: Option<CounterFrame>,
}

#[derive(Default)]
struct CounterFrame {
    hits: Vec<(Rect, Target)>,
    motion: BTreeMap<String, CounterMotion>,
}

// Interpolate only successive visible observations. Never consult the march order.
const TRANSITION: Duration = Duration::from_millis(240);
#[derive(Clone,Copy)]
struct CounterMotion {
    from: [f64;2],
    point: [f64;2],
    started: Option<Instant>,
}

impl CounterMotion {
    fn fixed(point:[f64;2]) -> Self { Self {from:point,point,started:None} }
    fn delta(a:f64,b:f64)->f64 { (b-a+180.).rem_euclid(360.)-180. }
    fn sample(self,now:Instant)->[f64;2] {
        let Some(start)=self.started else{return self.from};
        let k=(now.saturating_duration_since(start).as_secs_f64()/TRANSITION.as_secs_f64()).min(1.);
        let t=k*k*(3.-2.*k);
        let lon=self.from[0]+Self::delta(self.from[0],self.point[0])*t;
        [(lon+180.).rem_euclid(360.)-180.,self.from[1]+(self.point[1]-self.from[1])*t]
    }
    fn observe(mut self,point:[f64;2],now:Instant)->Self {
        if self.point!=point {
            let lat=((point[1]-self.point[1]).to_radians()*0.5).sin().powi(2);
            let lon=(Self::delta(self.point[0],point[0]).to_radians()*0.5).sin().powi(2);
            let h=lat+lon*self.point[1].to_radians().cos()*point[1].to_radians().cos();
            if h>0.3_f64.to_radians().sin().powi(2) {return Self::fixed(point);}
            self.from=self.sample(now);
            self.point=point;
            // The first frame is still at the last visible location. Start the clock
            // only after that frame is presented, never while rebuilding the map.
            self.started=None;
        } else if self.started.is_some_and(|start|now.saturating_duration_since(start)>=TRANSITION) {
            return Self::fixed(point);
        }
        self
    }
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
    pub fn detach_projection(&mut self) {
        self.hits.clear();
        self.motion.clear();
        self.pending_frame=None;
        self.previous_view=None;
    }

    pub fn presented(&mut self, now: Instant) {
        let Some(mut frame)=self.pending_frame.take() else{return};
        for motion in frame.motion.values_mut() {
            if motion.started.is_none() && motion.from!=motion.point {
                motion.started=Some(now);
            }
        }
        self.hits=frame.hits;
        self.motion=frame.motion;
    }

    pub fn projection_matches(&self, camera:&Camera, size:[u32;2])->bool {
        self.previous_view.as_ref().is_some_and(|(c,s)|c==camera && *s==size)
    }

    pub fn counter_motion_pending(&self)->bool {
        self.motion.values().any(|item|item.started.is_some())
    }

    /// Use the final placed rectangle. The tooltip never registers a hit target.
    pub fn draw_meters(&self, world:&InitialWorld, skin:&Skin, size:[u32;2], cursor:[f64;2],
                       hud:&[Hit], journal:&mut Vec<(Mesh,Ink)>) {
        let point=cursor.map(|v|v as f32);
        let counters=self.pending_frame.as_ref().map_or(&self.hits,|frame|&frame.hits);
        let Some((rect,Target::Army(id)))=counters.iter().rev().find(|(r,_)|contains(*r,point)) else {return};
        let [x,y,w,h]=*rect;
        if !contains([x+2.,y+h-14.,w-4.,14.],point) {return;}
        let Some(army)=world.armies().get(id).filter(|a|a.strength>0 && world.military_counter_public(a)
            && world.staff_deployed(id)) else {return;};
        let [sw,sh]=size.map(|v|v as f32);
        let width=(sw-20.).min(if skin.english(){424.}else{382.});
        let height=82.;
        if width<220. || sh<height+116. {return;}
        let candidates=[[x+w+9.,y+h+6.],[x-width-9.,y+h+6.],[x+w+9.,y-height-6.],
            [x-width-9.,y-height-6.],[x+(w-width)*0.5,y+h+9.],[x+(w-width)*0.5,y-height-9.]];
        let Some(area @ [left,top,_,_])=candidates.into_iter()
            .map(|[a,b]|[a.clamp(10.,sw-width-10.),b.clamp(60.,sh-height-56.),width,height])
            .filter(|&a| !overlap(a,*rect) && self.panel.is_none_or(|p|!overlap(a,p)))
            .min_by_key(|&a|hud.iter().filter(|hit|!matches!(hit.action,Action::Select(_)) && overlap(a,hit.area)).count()
                + counters.iter().filter(|(r,_)|overlap(a,*r)).count()) else {return;};
        let mut bg=Mesh::default();
        let mut text=Mesh::default();
        let p=crate::skin1900::palette();
        crate::skin1900::panel(&mut bg,area);
        let labels=[skin.choose("可用兵力","Available strength"),skin.choose("士气","Morale"),
            skin.choose("军需保障（弹药、装备、维护最低值）","Supply (min. ammo, equipment, upkeep)")];
        for (i,(label,value)) in labels.into_iter().zip(status(army)).enumerate() {
            let row=top+7.+i as f32*23.;
            let active=contains([x+4.,y+h-10.+i as f32*3.,w-8.,3.],point);
            if active {bg.rect(left+5.,row-1.,width-10.,23.,p.accent);}
            let amount=value.map_or_else(||skin.choose("未结算或无数据","Unavailable").to_owned(),
                |q|format!("{:.0}%",q*100.));
            let label_width=width-148.;
            let scale=((label_width-1.)/skin.width(label,0).max(1.)).min(1.);
            skin.text_scaled(&mut text,label,0,[left+11.,row+9.*(1.-scale),label_width],p.ivory,scale,false);
            skin.text_scaled(&mut text,&amount,0,[left+width-12.,row,115.],
                if value.is_none(){p.muted}else if active {p.gold}else{p.ivory},1.,true);
        }
        journal.extend([(bg,Ink::Solid),(text,Ink::HudText)]);
    }

    pub fn append_panel(&mut self, journal: &mut Vec<(Mesh, Ink)>, hud: &crate::formal_ui::Hud,
        size: [u32;2], hits: &mut Vec<crate::ui::Hit>) {
        let Some([_,_,w,h])=self.panel else { return; };
        let kind=crate::ui::floating::Kind::Staff;
        let area=hud.floating.bounds(kind,size,[16.,84.,w,h]);
        self.panel=Some(area);
        hits.push(crate::ui::Hit{area,action:crate::ui::Action::Floating(kind)});
        for (layer, ink) in &self.panel_layers {
            let mut mesh = Mesh::default();
            mesh.append(layer);
            crate::ui::floating::shift(&mut mesh.vertices,[area[0]-16.,area[1]-84.]);
            journal.push((mesh, *ink));
        }
    }

    pub fn hide(&mut self) {
        self.detach_projection();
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
        self.panel = None;
        let Some(lod) = lod(v.camera.mpp) else {
            self.hide();
            return;
        };
        if !self.projection_matches(v.camera,v.size) {
            self.detach_projection();
            self.previous_view=Some((v.camera.clone(),v.size));
        }
        let mut frame=CounterFrame::default();
        let now=Instant::now();
        lines::draw(&v, &mut self.contours, under, water);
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
                    frame.hits.push((r, Target::Contact(b.id)));
                    blocked.push(r);
                }
            }
        }
        let mut visible: Vec<_> = v
            .world
            .armies()
            .iter()
            .filter_map(|(id, a)| {
                if a.strength == 0 || !v.permitted(a) || !v.world.staff_deployed(id) {
                    return None;
                }
                Some((id, a, v.project(a.staff_position())?))
            })
            .collect();
        visible.sort_by_key(|(id, a, _)| {
            let selected = matches!(&self.selected,Some(Target::Army(active)) if active==*id);
            (!selected, std::cmp::Reverse(a.strength))
        });
        // Only consult bounded public diplomacy for frames that actually place counters.
        let viewer: Vec<_> = if visible.is_empty() { Vec::new() } else {
            v.world.government_scaffolds().filter(|g| v.world.player_commands_government(&g.organization))
                .map(|g| g.organization.as_str()).collect()
        };
        let allies = confirmed_co_belligerents(v.world, &viewer);
        for (id, a, observed) in visible {
            if frame.hits.len() >= lod.limit {
                break;
            }
            let point=a.staff_position();
            let mut motion=self.motion.get(id.as_str()).map_or_else(||CounterMotion::fixed(point),|m|m.observe(point,now));
            let anchor=if motion.from!=motion.point {
                v.project(motion.sample(now)).unwrap_or_else(||{motion=CounterMotion::fixed(point);observed})
            } else {observed};
            let Some(r) = place(anchor, lod, v.size, &blocked) else {
                continue;
            };
            frame.motion.insert(id.clone(),motion);
            let target = Target::Army(id.clone());
            let selected = self.selected.as_ref() == Some(&target);
            if !contains(r, anchor) {
                let [x, y, w, h] = r;
                under.line(anchor, [x + w / 2., y + h / 2.], 1., [214, 180, 115, 197]);
            }
            let commanded = v.world.player_commands_army(id);
            let side = counter_side(v.world, commanded, &a.government, &viewer);
            let ally = allies.get(a.government.as_str()).copied().flatten()
                .filter(|candidate| !commanded && (side == CounterSide::Neutral || *candidate == side));
            let slot = ally.and_then(|_| v.world.government_scaffolds()
                .find(|g| g.organization == a.government)
                .and_then(|g| flag(&g.polity)));
            counter(
                &mut base,
                &mut flags,
                r,
                slot,
                ally.unwrap_or(side),
                emblem(a.effective_composition()),
                a.ordnance.rail_supported,
                status(a),
                selected,
            );
            // The gold corners belong to inspection. This blue tab follows
            // the player's command selection without adding a hit target.
            if v.command_selected(id) {
                let [x, y, w, _] = r;
                let cx = x + w * 0.5;
                base.rect(cx-8., y, 16., 4., [8, 34, 65, 255]);
                base.rect(cx-7., y, 14., 3., [101, 203, 255, 255]);
            }
            frame.hits.push((r, target));
            blocked.push(r);
        }
        journal.extend([(base, Ink::Solid), (flags, Ink::Flag)]);
        if let Some(target) = self
            .selected
            .as_ref()
            .filter(|t| frame.hits.iter().any(|(_, found)| found == *t))
        {
            self.panel_layers.clear();
            self.panel = report::draw(&v, target, &mut self.panel_layers, &mut self.readings);
        } else {
            self.readings.clear();
            self.selected = None;
        }
        self.pending_frame=Some(frame);
    }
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
    let field = std::array::from_fn::<_, 16, _>(|i| {
        let a = i as f32 * std::f32::consts::TAU / 16.;
        [point[0] + 9. * a.cos(), point[1] + 9. * a.sin()]
    });
    mesh.shape(&field, crate::skin1900::palette().shade);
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
    let stroke = (r * 0.23).clamp(1.3, 1.8);
    let brass = crate::skin1900::palette().gold;
    match k {
        Emblem::Infantry => {
            for s in [-1., 1.] {
                m.line(p(-s * 0.85, 0.86), p(s * 0.91, -0.94), stroke, IVORY);
                m.line(p(-s * 0.92, 0.94), p(-s * 0.43, 0.45), 2.6, brass);
                if r >= 6. {
                    m.line(p(s * 0.42, -0.7), p(s * 0.7, -0.42), 1.15, brass);
                }
            }
        }
        Emblem::Cavalry => {
            m.shape(&[p(-0.64,0.38), p(0.36,-0.52), p(0.92,-1.),
                p(0.78,-0.35), p(-0.36,0.67)], IVORY);
            m.line(p(-0.86,0.16), p(-0.13,0.9), stroke, brass);
            m.line(p(-0.5,0.51), p(-0.93,0.96), 2., IVORY);
        }
        Emblem::Artillery => {
            let hub = p(-0.27, 0.28);
            circle(m, hub, r * 0.61, 12, IVORY);
            m.line(p(-0.8,-0.24), p(0.96,-0.82), stroke * 1.45, brass);
            m.line(p(0.82,-1.05), p(0.97,-0.55), stroke, IVORY);
            if r > 5. {
                m.line(p(-0.88,0.28), p(0.34,0.28), 1., IVORY);
                m.line(p(-0.27,-0.33), p(-0.27,0.89), 1., IVORY);
            }
        }
        Emblem::Rail => {
            for dy in [-0.85, 0., 0.85] {
                m.line(p(-1., dy), p(1., dy), 1.15, brass);
            }
            for dx in [-0.54, 0.54] {
                m.line(p(dx,-1.1), p(dx,1.1), 1.25, IVORY);
            }
        }
        Emblem::Armor => {
            let track = [p(-1.,0.02), p(1.,0.02), p(0.72,0.66), p(-0.72,0.66)];
            for i in 0..4 {
                m.line(track[i], track[(i+1)%4], stroke, IVORY);
            }
            m.shape(&[p(-0.64,-0.09), p(-0.42,-0.62), p(0.23,-0.62), p(0.49,-0.09)], brass);
            m.line(p(0.,-0.45), p(1.,-0.54), stroke, IVORY);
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
    side: CounterSide,
    k: Emblem,
    rail: bool,
    bars: [Option<f32>; 3],
    selected: bool,
) {
    let p = crate::skin1900::palette();
    if selected {
        for (d, alpha) in [(3., 55), (2., 130), (1., 235)] {
            let glow = [p.ivory[0], p.ivory[1], p.ivory[2], alpha];
            m.rect(x - d, y - d, w + 2. * d, 1., glow);
            m.rect(x - d, y + h + d - 1., w + 2. * d, 1., glow);
            m.rect(x - d, y - d + 1., 1., h + 2. * d - 2., glow);
            m.rect(x + w + d - 1., y - d + 1., 1., h + 2. * d - 2., glow);
        }
    }
    let edge = match side {
        CounterSide::Own => [123, 198, 222, 255],
        CounterSide::Enemy => [225, 178, 79, 255],
        CounterSide::Neutral => p.edge,
    };
    m.rect(x, y, w, h, edge);
    m.rect(x+1., y+1., w-2., h-2., p.shade);
    m.rect(x+2., y+2., w-4., h-13., p.face);
    let cy = y + (h - 9.) * 0.5;
    let flank = (w * 0.23).min(14.);
    if let Some(slot) = slot {
        let fw = flank - 3.;
        flags.flag([x + 3., cy - fw * 0.25, fw, fw * 0.5], slot);
    }
    // A missing special-unit/formation identifier stays blank. Never infer rank.
    let radius = ((w - 2.*flank - 4.)*0.46).min((h - 13.) * 0.43);
    mark(m, [x+w*0.5, cy], radius, k);
    // Keep the existing source-backed rail badge; reserve the rest of this flank.
    if rail && w > 47. {
        mark(m, [x + w - flank*0.5, cy], 3.2, Emblem::Rail);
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
        m.rect(x + 4., y, w - 8., 2., p.raised);
        if let Some(t) = value {
            if t > 0. {
                m.rect(x + 4., y, (w - 8.) * t.min(1.), 2., color);
            }
        } else {
            for j in 0..4 {
                m.rect(
                    x + 5. + j as f32 * (w - 8.) / 4.,
                    y,
                    3.,
                    2.,
                    p.muted,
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
