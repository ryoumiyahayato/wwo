//! City captions share the existing solid and HUD-atlas batches. No country text,
//! icon sprite, camera transform or simulation data is changed here.
use super::{intersects, Facility, Mesh, Place, World};
use crate::formal_ui::Skin;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::{Arc, Weak},
};
use wwo_map_lab::{
    administrative::AdminStateTable,
    formal_bootstrap::InitialWorld,
    transport::{NodeKind, TransportMode},
};

type Rect = [f32; 4];

// Keep only the place IDs, not a snapshot of the simulation. Market scopes are
// republished through Arc::make_mut. A restore or new world invalidates this
// weak key, even if its date and displayed country happen to be unchanged.
#[derive(Default)]
struct Hubs {
    districts: Weak<AdminStateTable>,
    day: i64,
    ids: HashSet<String>,
}

impl Hubs {
    fn includes(&mut self, sim: &InitialWorld, place: &str) -> bool {
        let state = sim.administration();
        let day = sim.clock().snapshot().total_minutes.div_euclid(1440);
        let network = sim.transport();
        if self.day != day || self.districts.as_ptr() != Arc::as_ptr(state) {
            self.ids.clear();
            self.day = day;
            self.districts = Arc::downgrade(state);
            // City-side ends of the actual port transfers; a coastal position
            // or a regular road connection alone is not evidence of a port.
            for segment in network
                .segments()
                .filter(|s| s.mode == TransportMode::PortTransfer)
            {
                self.ids.insert(segment.from.clone());
                self.ids.insert(segment.to.clone());
            }
            // A market centre serving multiple plants is an industrial hub.
            // Do not assign the entire domestic industry to the capital.
            let mut counts = HashMap::<&str, usize>::new();
            for (plant, _) in sim.industrial_plants() {
                if let Some(center) = state
                    .get(plant.district_id)
                    .and_then(|s| s.market_scope.as_ref())
                    .and_then(|s| s.center_place.as_deref())
                {
                    *counts.entry(center).or_default() += 1;
                }
            }
            self.ids.extend(
                counts
                    .into_iter()
                    .filter(|(_, n)| *n >= 2)
                    .map(|(id, _)| id.to_owned()),
            );
        }
        if self.ids.contains(place) { return true; }
        if network.routing_node(place).is_some_and(|node| {
            self.ids.contains(node) || network.node(node).is_some_and(|n| n.kind == NodeKind::Port)
        }) {
            self.ids.insert(place.to_owned());
            return true;
        }
        false
    }
}

thread_local! {
    static HUBS: RefCell<Hubs> = RefCell::new(Hubs::default());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Tier {
    Town,
    City,
    Hub,
    Capital,
}

// The political overview uses the catalogue's city observation, never the
// population of the surrounding district or polity. A capital needs no count.
pub(super) struct WorldCity {
    pub tier: Tier,
    pub priority: u32,
    pub limit: f64,
}

impl WorldCity {
    pub(super) fn classify(
        kind: &str,
        population: Option<u64>,
        limit: f64,
        overview_mpp: f64,
    ) -> Option<Self> {
        // Reserve priority for large non-capitals ahead of smaller seats.
        // Otherwise the 24 world slots can be filled entirely by capitals.
        let (tier, priority, limit) = match (kind, population) {
            ("capital", Some(500_000..)) => (Tier::Capital, 100, limit),
            // At 720p the whole globe needs ~21,500 m/px, beyond the
            // fixed 18,000 m/px symbol cutoff. Keep major cities in view.
            ("city", Some(500_000..)) => (Tier::City, 99, limit.max(overview_mpp / 0.82)),
            ("capital", _) => (Tier::Capital, 98, limit),
            ("city", Some(250_000..)) => (Tier::City, 90, limit.min(12_000.)),
            ("city", Some(100_000..)) => (Tier::City, 75, limit.min(9_000.)),
            _ => return None,
        };
        Some(Self {
            tier,
            priority,
            limit,
        })
    }
}

pub(super) fn urban(kind: &str) -> bool {
    matches!(
        kind,
        "capital" | "admin_primary" | "admin_secondary" | "city" | "town" | "village" | "settlement" | "port"
    )
}

impl Tier {
    pub(super) fn classify(
        world: &World,
        sim: Option<&InitialWorld>,
        date: &str,
        place: &Place,
        kind: &str,
        facility: Option<Facility>,
    ) -> Option<Self> {
        if !urban(kind) || kind == "settlement" && facility.is_some() {
            return (facility == Some(Facility::Industrial)).then_some(Self::Hub);
        }
        // Historical exonyms differ between the place and polity catalogues.
        // Require a named capital, the same city name or top urban rank, and
        // a close spherical match. Rank alone never confers a capital emblem.
        if kind == "capital"
            || world.polities.iter().any(|p| {
                !p.display_only
                    && !p.capital.is_empty()
                    && (p.capital == place.name || place.rank == 0)
                    && p.active(date)
                    && (p.capital_coordinates[1] - place.coordinates[1]).abs() < 0.2
                    && crate::camera::dot(
                        crate::camera::frame(place.coordinates)[2],
                        crate::camera::frame(p.capital_coordinates)[2],
                    ) >= (20_000. / crate::camera::EARTH).cos()
            })
        {
            return Some(Self::Capital);
        }
        if kind == "port"
            || facility == Some(Facility::Industrial)
            || HUBS.with(|h| {
                let mut hubs=h.borrow_mut();
                match sim {
                    Some(s) => hubs.includes(s, &place.id),
                    None => hubs.districts.strong_count() > 0 && hubs.ids.contains(&place.id),
                }
            })
        {
            return Some(Self::Hub);
        }
        Some(if matches!(kind, "admin_primary" | "city") {
            Self::City
        } else {
            Self::Town
        })
    }

    fn scale(self) -> f32 {
        match self {
            Self::Town => 0.80,
            Self::City => 0.91,
            Self::Hub => 1.00,
            Self::Capital => 1.09,
        }
    }

    pub(super) fn opacity(self, mpp: f64, limit: f64, chosen: bool) -> f32 {
        if chosen {
            return 1.;
        }
        let end = limit.min(match self {
            Self::Town => 390.,
            Self::City => 1050.,
            Self::Hub => 1950.,
            Self::Capital => 3900.,
        });
        if end <= 0. {
            return 0.;
        }
        (1. - crate::camera::smooth(0.55 * end, end, mpp)) as f32
    }
}

pub(super) fn fade(mut color: [u8; 4], opacity: f32) -> [u8; 4] {
    color[3] = (f32::from(color[3]) * opacity).round() as u8;
    color
}

// HUD cells have an inset, variable bearings and atlas padding. Measuring
// only advance widths clips edge pixels; draw precisely the measured quads.
struct Letter {
    rect: Rect,
    uv: Rect,
    break_after: bool,
}

struct Run {
    letters: Vec<Letter>,
    size: [f32; 2],
}

impl Run {
    fn measure(skin: &Skin, name: &str, available: f32) -> Self {
        let name = skin.country_label_text(name);
        let mut pen = 0.;
        let mut letters = name
            .trim()
            .chars()
            .map(|ch| {
                let glyph = skin.country_label_fallback_glyph(if ch.is_control() { ' ' } else { ch });
                let ([x, y, w, h], uv) = glyph.map_quad();
                let rect = [pen + x, y, w, h];
                pen += glyph.advance;
                Letter {
                    rect,
                    uv,
                    break_after: ch.is_whitespace() || matches!(ch, '-' | '·' | '–'),
                }
            })
            .collect::<Vec<_>>();
        let split = if pen > available && letters.len() > 1 {
            // Prefer a nearby word boundary. An unspaced CJK name is split
            // between characters, never by indexing the UTF-8 bytes.
            (1..letters.len())
                .min_by(|&a, &b| {
                    let cost = |i: usize| {
                        let bias = if letters[i - 1].break_after {
                            0.
                        } else {
                            pen * 0.13
                        };
                        (letters[i].rect[0] - 0.5 * pen).abs() + bias
                    };
                    cost(a).total_cmp(&cost(b))
                })
                .unwrap()
        } else {
            letters.len()
        };
        let mut size = [0_f32; 2];
        let (first, second) = letters.split_at_mut(split);
        for line in [first, second] {
            if line.is_empty() {
                continue;
            }
            let [mut left, mut top] = [f32::INFINITY; 2];
            let [mut right, mut bottom] = [f32::NEG_INFINITY; 2];
            for letter in line.iter() {
                let [x, y, w, h] = letter.rect;
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + w);
                bottom = bottom.max(y + h);
            }
            for letter in line {
                letter.rect[0] -= left;
                letter.rect[1] += size[1] - top;
            }
            size[0] = size[0].max(right - left);
            size[1] += bottom - top;
        }
        Self { letters, size }
    }
}

pub(super) fn station_anchor([x, y]: [f32; 2], stations: &[Rect]) -> Option<Rect> {
    stations.iter().copied().find(|&area| intersects([x - 3., y - 3., 6., 6.], area))
}

// Use the projected symbol, not an assumed map distance. A terminal may be
// offset from its city or be the only visible mark at a sprite-free place.
pub(super) fn caption_anchor([x, y, w, h]: Rect, terminals: &[Rect], mpp: f64) -> Rect {
    let mut bounds = [x, y, x + w, y + h];
    if let Some([u, v, a, b]) = station_anchor([x + w * 0.5, y + h * 0.5], terminals) {
        bounds = [x.min(u), y.min(v), bounds[2].max(u + a), bounds[3].max(v + b)];
    }
    let [left, top, right, bottom] = bounds;
    let radius = (right - left).max(bottom - top) * 0.5;
    let near = 1. - crate::camera::smooth(125., crate::camera::ENTER, mpp) as f32;
    let pad = (radius * (0.12 + near * 0.18)).min(5.);
    [left - pad, top - pad, right - left + 2. * pad, bottom - top + 2. * pad]
}

fn locate(anchor: Rect, size: [f32; 2], screen: [f32; 2], occupied: &[Rect]) -> Option<Rect> {
    locate_inside(anchor, size, screen, occupied, None, None)
}

fn locate_inside([x, y, w, h]: Rect, [width, height]: [f32; 2], screen: [f32; 2], occupied: &[Rect],
    globe: Option<super::GlobeEdge>, avoid: Option<Rect>) -> Option<Rect> {
    const GAP: f32 = CAPTION_GAP;
    let [cx, cy] = [x + (w - width) * 0.5, y + (h - height) * 0.5];
    let [right, bottom] = [screen[0] - width - 3., screen[1] - height - 3.];
    if right < 3. || bottom < 3. {
        return None;
    }
    let above = [cx.clamp(3., right), y - GAP - height];
    let below = [cx.clamp(3., right), y + h + GAP];
    let candidates = if w == 0. {
        if occupied
            .iter()
            .any(|&old| intersects([x - 3., y - 3., 6., 6.], old))
        {
            return None;
        }
        // Places without a released sprite keep the plate centred on the site.
        [
            [cx.clamp(3., right), cy],
            below,
            above,
            [x + GAP, cy],
            [x - GAP - width, cy],
        ]
    } else {
        [
            [x + w + GAP, cy],
            [x - GAP - width, cy],
            below,
            above,
            [x + w + GAP, y + h + GAP],
        ]
    };
    candidates.into_iter().find_map(|[u, v]| {
        let [u, v] = [u.round(), v.round()];
        let padded = [u - 2., v - 2., width + 4., height + 4.];
        (u >= 3.
            && v >= 3.
            && u <= right
            && v <= bottom
            && globe.is_none_or(|edge| edge.contains(padded))
            && avoid.is_none_or(|cell| !intersects(padded,cell))
            && !occupied.iter().any(|&old| intersects(padded, old)))
        .then_some([u, v, width, height])
    })
}

fn corners([x, y, w, h]: Rect, cut: f32) -> [[f32; 2]; 8] {
    [
        [x + cut, y],
        [x + w - cut, y],
        [x + w, y + cut],
        [x + w, y + h - cut],
        [x + w - cut, y + h],
        [x + cut, y + h],
        [x, y + h - cut],
        [x, y + cut],
    ]
}

pub(super) fn capital_star(map: &mut Mesh, center: [f32; 2], gold: [u8; 4], rim: Option<[u8; 4]>) {
    // Fan triangles keep the five points concave without a font dependency.
    let points: [[f32; 2]; 10] = std::array::from_fn(|i| {
        let (s, c) = (std::f32::consts::PI * i as f32 * 0.2).sin_cos();
        let r = if i % 2 == 0 { 7. } else { 3.2 };
        [center[0] + s * r, center[1] - c * r]
    });
    // Only the map anchor needs contrast against flag cloth. Keep the
    // outline inside the reserved seven-pixel radius, separate from the fill
    // so they fade together without double blending during the sprite swap.
    let inner = |[x,y]: [f32;2]| [center[0]+(x-center[0])*0.74,center[1]+(y-center[1])*0.74];
    for i in 0..10 {
        let (a,b) = (points[i],points[(i+1)%10]);
        if let Some(color) = rim {
            let (u,v) = (inner(a),inner(b));
            map.shape(&[a,b,v,u],color);
            map.shape(&[center,u,v],gold);
        } else {
            map.shape(&[center,a,b],gold);
        }
    }
}

fn frame(map: &mut Mesh, area: Rect, tier: Tier, selected: bool, opacity: f32) {
    let [x, y, w, h] = area;
    let p=crate::skin1900::palette();
    let edge = fade(
        if tier == Tier::Capital || selected {
            p.gold
        } else {
            crate::skin1900::alpha(p.edge,229)
        },
        opacity,
    );
    let inside = corners([x + 1., y + 1., w - 2., h - 2.], 3.);
    let outside = corners(area, 3.5);
    map.shape(&inside, fade(crate::skin1900::alpha(p.shade,232), opacity));
    for i in 0..8 {
        let j = (i + 1) % 8;
        map.shape(&[outside[i], outside[j], inside[j], inside[i]], edge);
    }
    if tier == Tier::Capital {
        capital_star(map, [x + 12., y + h * 0.5], edge, None);
        map.rect(x + 22., y + 5., 1., h - 10., fade(crate::skin1900::alpha(p.gold,166), opacity));
    }
}

// Walk from the plate towards the city. Keep only the contiguous part
// before the first projected roof, after all layout decisions are final.
fn leader_tip(edge: [f32;2], tip: [f32;2], roofs: &[Rect]) -> Option<[f32;2]> {
    let delta=[tip[0]-edge[0],tip[1]-edge[1]];
    let mut limit=1.0_f32;
    'roof: for r in roofs {
        let mut enter=0.0_f32;
        let mut exit=limit;
        for i in 0..2 {
            let lo=r[i]-edge[i];
            let hi=lo+r[i+2];
            if delta[i]==0. {
                if lo>0. || hi<0. {continue 'roof;}
                continue;
            }
            let a=lo/delta[i];
            let b=hi/delta[i];
            enter=enter.max(a.min(b));
            exit=exit.min(a.max(b));
            if enter>exit {continue 'roof;}
        }
        limit=enter;
    }
    if limit>=1. {return Some(tip);}
    // The projected bounds already include two pixels of clearance.
    if limit*delta[0].hypot(delta[1])<5. {return None;}
    Some([edge[0]+limit*delta[0],edge[1]+limit*delta[1]])
}

const CAPITAL_REACH:f32=55.;
const MIN_REACH:f32=8.;
const CAPTION_GAP:f32=5.;

// Both side slots in locate_inside are leaderless. The fallback with
// a leader starts at an eight-pixel gap and must stay attached.
pub(super) fn side_after_close([x,y,w,h]:Rect,[left,top,width,height]:Rect,scale:f32)->bool {
    CAPITAL_REACH*scale<MIN_REACH
        && (left==(x+w+CAPTION_GAP).round() || left==(x-CAPTION_GAP-width).round())
        && top==(y+(h-height)*0.5).round()
}

pub(super) fn capital_above([x,y,w,_]:Rect,[side,mid,width,height]:Rect,
    screen:[f32;2],mpp:f64,mut obstacles:impl Iterator<Item=Rect>+Clone)->Option<Rect> {
    // Do not follow left/right slot changes while nearby towns converge.
    // Return to the admitted side only in the last third of the local
    // range, measuring the path around the star rather than across it.
    let cx=(x+(w-width)*0.5).round();
    let above=(y-7.-height).round();
    let across=(side-cx).abs();
    let progress=crate::camera::smooth(625.*2./3.,625.,mpp) as f32;
    let travel=((across+mid-above)*progress).round();
    let left=cx+(side-cx).signum()*travel.min(across);
    let top=above+(travel-across).max(0.);
    if top<4. || top+height>screen[1]-4. {return None;}
    // Slip just past an approaching neighbour. The star must remain
    // under the plate when using this extra clearance.
    let pad=|u|[u-3.,top-3.,width+6.,height+6.];
    let u=obstacles.clone().filter(|&r|intersects(pad(left),r))
        .fold(left,|u,r|u.min((r[0]-width-3.).floor()));
    if u<4. || u+width>screen[0]-4.
        || (u!=left && (top!=above || u+width<x+w*0.5+4. || obstacles.any(|r|intersects(pad(u),r)))) {
        return None;
    }
    Some([u,top,width,height])
}

pub(super) struct Plate {
    pub tier: Tier,
    pub opacity: f32,
    pub anchor: Rect,
    pub chosen: bool,
}

impl Plate {
    // Leave the centre legible when houses are resolved. Only the label
    // moves. Both the icon and its original pick remain at the map anchor.
    fn clear_centre(&self, size: [f32; 2], screen: [f32; 2], occupied: &[Rect],
                    map: &mut Mesh, local_scale: f32, avoid: Option<Rect>, roofs: &[Rect]) -> Option<Rect> {
        let [x,y,w,h]=self.anchor;
        let [cx,cy]=[x+w*0.5,y+h*0.5];
        let radius=match self.tier {
            Tier::Town => 31.,
            Tier::City => 42.,
            Tier::Hub => 48.,
            Tier::Capital => CAPITAL_REACH,
        };
        let reach=radius*local_scale;
        if reach<MIN_REACH {return None;}
        let [width,height]=size;
        for [u,v] in [[0.0f32,-1.0f32],[0.,1.],[1.,0.],[-1.,0.]] {
            let rim=(w*u.abs()+h*v.abs())*0.5;
            let distance=reach.max(rim+7.);
            let left=(cx+u*(distance+width*0.5)-width*0.5).round();
            let top=(cy+v*(distance+height*0.5)-height*0.5).round();
            let pad=[left-3.,top-3.,width+6.,height+6.];
            if avoid.is_some_and(|cell| intersects(pad,cell)) {continue;}
            if left<4. || top<4. || left+width>screen[0]-4. || top+height>screen[1]-4.
                || occupied.iter().any(|&r|intersects(pad,r)) {continue;}
            // A label-only settlement has no icon to stop the leader.
            // Keep a small gap over the roofs even at intermediate zoom.
            let stop=(rim+2.).max(4.+5.*local_scale);
            let from=[cx+u*stop,cy+v*stop];
            let to=[cx.clamp(left,left+width),cy.clamp(top,top+height)];
            let leader=[from[0].min(to[0])-1.,from[1].min(to[1])-1.,
                (from[0]-to[0]).abs()+2.,(from[1]-to[1]).abs()+2.];
            if occupied.iter().any(|&r|intersects(leader,r)) {continue;}
            // Keep the original collision corridor and plate. Trim only the
            // painted segment over the centre, leaving at least 10 px when available.
            let length=(to[0]-from[0]).hypot(to[1]-from[1]);
            let trim=(reach*0.60-stop).clamp(0.,(length-10.).max(0.));
            let from=[from[0]+u*trim,from[1]+v*trim];
            if let Some(from)=leader_tip(to,from,roofs) {
                let palette=crate::skin1900::palette();
                map.line(from,to,2.4,fade(palette.shade,self.opacity*0.77));
                map.line(from,to,1.,fade(palette.gold,self.opacity));
            }
            return Some([left,top,width,height]);
        }
        None
    }

    pub(super) fn draw(
        &self, skin: &Skin, name: &str, screen: [f32; 2], occupied: &[Rect],
        map: &mut Mesh, text: &mut Mesh,
    ) -> Option<Rect> {
        self.draw_local(skin,name,screen,occupied,map,text,0.,None,None,0.,&[],false)
    }

    pub(super) fn draw_local(
        &self,
        skin: &Skin,
        name: &str,
        screen: [f32; 2],
        occupied: &[Rect],
        map: &mut Mesh,
        text: &mut Mesh,
        local_scale: f32,
        globe: Option<super::GlobeEdge>,
        avoid: Option<Rect>,
        orbit: f32,
        roofs: &[Rect],
        snap_text: bool,
    ) -> Option<Rect> {
        if self.opacity <= 0. {
            return None;
        }
        // On a small globe the star is already drawn at the projected
        // capital. A second one inside the caption reads as a false seat.
        let compact = globe.is_some_and(|edge|edge.radius<680.) && self.anchor[2]>0.;
        let badge = if self.tier == Tier::Capital && !compact { 21. } else { 0. };
        let natural = if compact { self.tier.scale().min(0.87) } else { self.tier.scale() };
        let side = if compact { 4. } else { 6. };
        let available = (screen[0] - 8.).min(if compact { 100. } else { 280. }) - badge - 2.*side;
        if available <= 0. {
            return None;
        }
        let run = Run::measure(skin, name, available / natural);
        let [width, height] = run.size;
        if width <= 0. || height <= 0. {
            return None;
        }
        let scale = natural.min(available / width);
        let size = [
            (width * scale).ceil() + badge + 2.*side,
            (height * scale).ceil().max(if compact { 12. } else { 16. }) + 3.,
        ];
        // Only test the plate, not its leader or the original selectable symbol.
        // Keep the original placement if all in-range alternatives are blocked.
        let area = avoid.map(Some).into_iter().chain(std::iter::once(None)).find_map(|avoid| {
            self.clear_centre(size,screen,occupied,map,local_scale,avoid,roofs)
            .or_else(||match globe {
                _ if avoid.is_some() || globe.is_some() => locate_inside(self.anchor, size, screen, occupied, globe,avoid),
                _ => locate(self.anchor, size, screen, occupied),
            }).or_else(|| {
            if self.tier!=Tier::Capital && !(globe.is_some() && self.chosen) {return None;}
            let [x,y,w,h]=self.anchor;
            let [cx,cy]=[x+w*0.5,y+h*0.5];
            // The cap on distance is measured from the actual star. A
            // crowded coast often needs half a line of lateral clearance
            // before a short leader can pass between nearby terminals.
            let short = compact && !self.chosen && orbit > 0.;
            let gaps: &[f32] = if short { &[6.,10.,14.] }
                else if compact { &[8.,14.,20.] } else { &[8.,20.,36.,55.] };
            for &gap in gaps {
                if globe.is_some() && gap>20. {break;}
                let dx=size[0]*0.5+w*0.5+gap;
                let dy=size[1]*0.5+h*0.5+gap;
                let sx=size[0]*0.38;
                let sy=size[1]*0.47;
                let offsets=[[0.,dy],[0.,-dy],[dx,0.],[-dx,0.],[dx,dy],[-dx,dy],[dx,-dy],[-dx,-dy],
                    [dx,-sy],[-dx,-sy],[dx,sy],[-dx,sy],[sx,dy],[-sx,dy],[sx,-dy],[-sx,-dy]];
                // Side-shifted plates can keep a straight leader. Try them
                // before diagonals, whose nearest corner is farther away.
                let order: &[usize] = if short { &[0,1,2,3,8,9,10,11,12,13,14,15,4,5,6,7] }
                    else if compact { &[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15] }
                    else { &[0,1,2,3,4,5,6,7] };
                for &index in order {
                    let [u,v]=offsets[index];
                    let left=(cx+u-size[0]*0.5).round();
                    let top=(cy+v-size[1]*0.5).round();
                    let pad=[left-3.,top-3.,size[0]+6.,size[1]+6.];
                    if globe.is_some_and(|edge| !edge.contains(pad)) {continue;}
                    if avoid.is_some_and(|cell| intersects(pad,cell)) {continue;}
                    if left<4. || top<4. || left+size[0]>screen[0]-4. || top+size[1]>screen[1]-4.
                        || occupied.iter().any(|&r|intersects(pad,r)) {continue;}
                    // Stop the leader at the nearest occupied edge. Do not
                    // paint on top of buildings or another label's lettering.
                    let end=[cx.clamp(left,left+size[0]),cy.clamp(top,top+size[1])];
                    let len=(end[0]-cx).hypot(end[1]-cy).max(1.);
                    let clearance=if short {15.} else {21.};
                    if compact && !self.chosen && len>w.max(h)*0.5+clearance {continue;}
                    let mut start=end;
                    for i in 1..len.floor() as usize {
                        let t=i as f32/len;
                        let point=[end[0]+(cx-end[0])*t,end[1]+(cy-end[1])*t];
                        if occupied.iter().any(|&r|intersects([point[0]-1.,point[1]-1.,2.,2.],r)) {break;}
                        start=point;
                    }
                    let stop=if short {w.max(h)*0.5+3.} else {w.max(h)*0.75+4.};
                    if globe.is_some() && (start[0]-cx).hypot(start[1]-cy)>stop {continue;}
                    if let Some(start)=leader_tip(end,start,roofs).filter(|&p|p!=end) {
                        let p=crate::skin1900::palette();
                        map.line(start,end,2.5,fade(p.shade,self.opacity));
                        map.line(start,end,1.,fade(p.gold,self.opacity));
                    }
                    return Some([left,top,size[0],size[1]]);
                }
            }
            None
        })
        })?;
        if compact {
            let [x,y,w,h]=area;
            let p=crate::skin1900::palette();
            let cover=204+(35.*orbit) as u8;
            map.shape(&corners(area,2.),fade(crate::skin1900::alpha(p.shade,cover),self.opacity));
            if self.chosen && orbit>0. {
                map.rect(x+2.,y+h-2.,w-4.,2.,fade(p.gold,self.opacity));
            } else if self.chosen || self.tier==Tier::Capital {
                let margin=2.+(w-4.)*0.26*orbit;
                map.rect(x+margin,y+h-1.,w-2.*margin,1.,fade(p.gold,self.opacity));
            }
        } else {
            frame(map, area, self.tier, self.chosen, self.opacity);
        }
        let dx = area[0] + side + badge;
        let dy = area[1] + (size[1] - height * scale) * 0.5;
        // Snap the native-size run together, preserving advances and the plate.
        let (dx,dy) = if snap_text && scale==1. { (dx.round(),dy.round()) } else { (dx,dy) };
        let ink = fade(crate::skin1900::palette().ivory, self.opacity);
        for Letter {
            rect: [x, y, w, h],
            uv,
            ..
        } in run.letters
        {
            text.image([dx + x * scale, dy + y * scale, w * scale, h * scale], uv, ink);
        }
        Some(area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        camera::Camera,
        formal_ui::{Display, Hud},
        ui::{place_symbols, Action, Mode, Object, Ui},
    };

    #[test]
    fn logistics_frontend_urban_symbols_include_ports() {
        for kind in ["capital", "admin_primary", "city", "town", "port"] {
            assert!(urban(kind));
        }
        assert!(!urban("station"));
    }

    #[test]
    fn political_world_markers_use_city_counts_and_capital_status() {
        let overview = Camera::overview([1280, 720]);
        let city = |population| WorldCity::classify("city", population, 18_000., overview);
        assert!(city(None).is_none());
        assert!(city(Some(99_999)).is_none());
        let ordinary = city(Some(100_000)).unwrap();
        let large = city(Some(250_000)).unwrap();
        let major = city(Some(500_000)).unwrap();
        let seat = WorldCity::classify("capital", None, 40_000., overview).unwrap();
        let capital = WorldCity::classify("capital", Some(500_000), 40_000., overview).unwrap();
        assert_eq!(seat.tier, Tier::Capital);
        assert_eq!(major.tier, Tier::City);
        assert!(ordinary.limit > crate::camera::EXIT);
        assert!(ordinary.limit < large.limit && large.limit < major.limit);
        assert!(major.limit > overview);
        assert!(seat.limit > Camera::overview([900, 560]));
        assert!(capital.priority > major.priority && major.priority > seat.priority);
        assert!(seat.priority > large.priority && large.priority > ordinary.priority);
        assert_eq!(
            WorldCity::classify("city", Some(250_000), 8000., overview)
                .unwrap()
                .limit,
            8000.
        );
    }

    #[test]
    fn distance_fades_are_ordered_and_never_flicker_back_on() {
        let tiers = [Tier::Town, Tier::City, Tier::Hub, Tier::Capital];
        let alpha = |tier: Tier, mpp| tier.opacity(mpp, 6000., false);
        for tier in tiers {
            let mut previous = 1.;
            for mpp in 25..=4500 {
                let a = alpha(tier, mpp as f64);
                assert!((0.0..=previous).contains(&a));
                previous = a;
            }
            assert_eq!(previous, 0.);
            assert_eq!(tier.opacity(280., 250., false), 0.);
            assert_eq!(tier.opacity(280., 250., true), 1.);
        }
        for (mpp, visible) in [(125., 4), (600., 3), (1250., 2), (2500., 1)] {
            assert_eq!(
                tiers.iter().filter(|&&tier| alpha(tier, mpp) > 0.).count(),
                visible
            );
        }
        let a = alpha(Tier::Town, 300.);
        assert!(a > 0. && a < 1.);
        assert!(tiers.windows(2).all(|pair| pair[0].scale() < pair[1].scale()));
        println!("town opacity 125/300/600 m per px: 1/{a:.3}/0");
    }

    #[test]
    fn logistics_frontend_city_title_clears_station_and_badge() {
        let stations = [[90., 88., 29., 22.], [120., 88., 22., 22.]];
        let anchor = station_anchor([100., 100.], &stations).unwrap();
        let title = locate(anchor, [60., 20.], [300., 200.], &stations).unwrap();
        assert!(stations.iter().all(|&s| !intersects(title, s)));
        assert!(station_anchor([100., 100.], &[]).is_none());
    }

    #[test]
    fn crowded_markers_avoid_one_another_and_blocked_edges() {
        let screen = [360., 200.];
        let anchor = [174., 90., 21., 21.];
        let size = [124., 24.];
        let mut used = vec![[0., 0., 360., 50.], [0., 150., 360., 50.], anchor];
        for _ in 0..4 {
            let area = locate(anchor, size, screen, &used).unwrap();
            assert!(used.iter().all(|&b| !intersects(area, b)));
            used.push(area);
        }
        assert!(locate(anchor, size, screen, &used).is_none());
        let edge = locate([335., 80., 21., 21.], size, screen, &[]).unwrap();
        assert!(edge[0] + edge[2] < 335.);
        assert!(locate(anchor, size, [90., 80.], &[]).is_none());
    }

    #[test]
    fn capital_badge_and_frame_share_the_fade() {
        let mut map = Mesh::default();
        let area = [0., 0., 120., 26.];
        frame(&mut map, area, Tier::Town, false, 1.);
        assert!(map.vertices[0].color[2] > map.vertices[0].color[0]);
        assert!(map.vertices[0].color[3] < 255);
        let mut capital = Mesh::default();
        frame(&mut capital, area, Tier::Capital, false, 0.5);
        assert!(capital.vertices.len() > map.vertices.len());
        assert!(capital.vertices[8].color[0] > map.vertices[8].color[0]);
        assert!(capital.vertices.iter().all(|v| v.color[3] <= 128));
    }

    #[test]
    #[ignore = "requires WWO_DATA_DIR with the released HUD atlas"]
    fn long_bilingual_glyph_runs_keep_every_quad_inside_the_plate() {
        let data = std::path::PathBuf::from(std::env::var_os("WWO_DATA_DIR").unwrap());
        let mut skin = Skin::open(&data).unwrap();
        for (english, name) in [
            (false, "圣彼得堡新港工业区与亚历山大涅夫斯基大街"),
            (true, "Saint Petersburg and the Admiralty Embankment"),
        ] {
            skin.set_english(english);
            assert!(Run::measure(&skin, "WWW", 500.).size[0] > Run::measure(&skin, "iii", 500.).size[0]);
            let plate = Plate {
                tier: Tier::Capital,
                anchor: [263., 86., 21., 21.],
                chosen: false,
                opacity: 1.,
            };
            let mut text = Mesh::default();
            let [x, y, w, h] = plate
                .draw(&skin, name, [288., 176.], &[], &mut Mesh::default(), &mut text)
                .unwrap();
            assert!(x >= 0. && y >= 0. && x + w <= 288. && y + h <= 176.);
            let names = skin.country_label_text(name);
            assert_eq!(text.vertices.len(), names.chars().count() * 4);
            let mut lines = 1;
            let mut previous = [f32::NEG_INFINITY; 2];
            for (quad, ch) in text.vertices.chunks_exact(4).zip(names.chars()) {
                let (_, uv) = skin.country_label_fallback_glyph(ch).map_quad();
                assert_eq!(quad[0].uv, [uv[0], uv[1]]);
                for vertex in quad {
                    let [u, v] = vertex.position;
                    assert!(u >= x + 23. && u <= x + w && v >= y && v <= y + h);
                }
                let [u, v] = quad[0].position;
                if u <= previous[0] {
                    assert!(v > previous[1] + 10.);
                    lines += 1;
                }
                previous = [u, v];
            }
            assert_eq!(lines, 2);
            println!(
                "{}: {} glyphs, {w}x{h} px, {lines} complete lines",
                if english { "EN" } else { "CJK" },
                text.vertices.len() / 4
            );
        }
    }

    #[test]
    #[ignore = "requires WWO_DATA_DIR with the released world, market scopes and HUD"]
    fn local_map_pass_respects_permissions_and_sprite_free_places() {
        use wwo_map_lab::formal_bootstrap::WorldBootstrap;
        let data = std::path::PathBuf::from(std::env::var_os("WWO_DATA_DIR").unwrap());
        let mut world = World::open(&crate::map_release::root(&data).join("world.json")).unwrap();
        world.init_country_labels(Some(
            &data
                .join(crate::terrain::HYDROLOGY_DIRECTORY)
                .join("water-geometry.qwg"),
        ));
        let atlas = crate::overlay::Atlas::open(&data.join("type.json")).unwrap();
        let sim = WorldBootstrap::load_from(&data)
            .unwrap()
            .create("german_empire")
            .unwrap();
        let mut skin = Skin::open(&data).unwrap();
        let hud = Hud::default();
        let size = [1280, 720];
        let mut camera = Camera::new(size);
        let date = "1900-01-01";
        let visible_sprite = |art: &Mesh, [x, y, _, _]: Rect| {
            // Sprite hit areas extend four pixels past the foreground quad.
            art.vertices.iter().any(|v| {
                v.color[3] > 0
                    && (v.position[0] - (x + 4.)).abs() < 0.01
                    && (v.position[1] - (y + 4.)).abs() < 0.01
            })
        };
        let classify = |p: &Place| {
            Tier::classify(
                &world,
                Some(&sim),
                date,
                p,
                &p.symbol,
                Facility::at(p, date),
            )
        };
        let hubs = world
            .places
            .iter()
            .filter(|p| classify(p) == Some(Tier::Hub))
            .count();
        assert!(hubs > 0);
        println!("{hubs} released map hubs classified");
        // The released place and polity catalogues use different exonyms.
        let role = |id: &str| classify(world.places.iter().find(|p| p.id == id).unwrap());
        assert_eq!(role("place:beijing"), Some(Tier::Capital));
        assert_ne!(role("place:new_york"), Some(Tier::Capital));
        for (id, mpp) in [
            ("place:paris", Camera::overview(size)),
            ("place:london", 125.),
            ("place:shanghai", 125.),
            ("place:washington", 125.),
            ("place:sydney", 125.),
            ("place:madrid", 125.),
            ("place:tehran", 125.),
            ("place:kabul", 125.),
            ("place:tsaritsyn", 125.),
            ("place:beijing", Camera::overview(size)),
            ("place:new_york", Camera::overview(size)),
            ("place:new_york", 12_000.),
            ("place:new_york", crate::camera::ENTER),
        ] {
            let index = world.places.iter().position(|p| p.id == id).unwrap();
            let city = &world.places[index];
            if city.symbol == "capital" {
                assert_eq!(classify(city), Some(Tier::Capital));
            }
            if id != "place:paris" {
                camera.focus_at(city.coordinates, mpp, [0., 0.], size);
            }
            let session = crate::formal_ui::Session {
                coordinates: city.coordinates.to_vec(),
                ..Default::default()
            };
            for english in [false, true] {
                skin.set_english(english);
                {
                    let mode = Mode::Political;
                    let formal = Display {
                        skin: &skin,
                        hud: &hud,
                        mode,
                        size,
                        camera: &camera,
                        session: (id == "place:paris").then_some(&session),
                        date: crate::timeline::Date::new(1900, 1, 1),
                        native_session: false, written_world: Some(&sim),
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
                        resource_root: &data,
                        resource_warnings: &[],
                        city_sources: &[],
                        country: None,
                        managed: false,
                        debug: None,
                        population_debug: false,
                        search_open: false,
                    };
                    let ui = Ui {
                        formal,
                        camera: &camera,
                        size,
                        mode,
                        date,
                        selected: None,
                        gameplay_visible: true,
                        admin: "",
                        details: false,
                        country: None,
                        search: None,
                        search_results: &[],
                        econ_label: "",
                        econ_legend: &[],
                        resources: &crate::resource_map::State::default(),
                        resource_controls: false,
                        logistics: &crate::thematic_map::Logistics::default(),
                        logistics_ui: &crate::logistics_ui::State::default(),
                        logistics_station_bounds: &[],
                        caption_cell: None,
                        military_hover_km: None,
                        military_edges: None,
                        landmark_bounds: &[],
                        city_roofs: &[],
                        terminal_bounds: &[],
                        thematic: &crate::thematic_map::State::default(),
                        year: 1900,
                        labels: true,
                        transport_detail: None,
                    };
                    let mut text = Mesh::default();
                    let mut art = Mesh::default();
                    let mut hits = vec![];
                    let mut shown = HashSet::new();
                    if id == "place:paris" {
                        let (layers, hits) = crate::ui::compose(&world, &atlas, ui, &mut shown);
                        let (markers, _) = layers
                            .iter()
                            .find(|(_, ink)| matches!(ink, crate::ui::Ink::HudArt))
                            .unwrap();
                        assert!(!shown.contains(&index), "player marker must keep its space");
                        assert!(shown.len() <= 24);
                        for kind in ["capital", "city"] {
                            assert!(shown.iter().any(|&i| world.places[i].symbol == kind
                                && hits.iter().any(|h| matches!(h.action, Action::Select(Object::Place(j)) if j == i)
                                    && visible_sprite(markers, h.area))),
                                "missing {kind} in default political overview");
                        }
                        let mut visible: Vec<_> =
                            shown.iter().map(|&i| world.places[i].id.as_str()).collect();
                        visible.sort_unstable();
                        println!(
                            "1280×720 default view: {} unselected symbols {visible:?}",
                            shown.len()
                        );
                        continue;
                    }
                    let mut occupied = vec![[0., 0., 1280., 55.], [0., 669., 1280., 51.]];
                    place_symbols(
                        &world,
                        &ui,
                        &mut occupied,
                        0..0,
                        None,
                        &mut shown,
                        None,
                        None,
                        &mut art,
                        &mut text,
                        &mut Mesh::default(),
                        &mut Mesh::default(),
                        &mut hits,
                    );
                    if mpp >= crate::camera::ENTER {
                        assert!(
                            shown.contains(&index),
                            "{id}: unselected world symbol missing"
                        );
                        assert!(
                            shown.len()
                                <= if camera.level == crate::camera::Level::World {
                                    24
                                } else {
                                    160
                                }
                        );
                        let marker = hits.iter().find(|hit|
                            matches!(hit.action, Action::Select(Object::Place(i)) if i == index)
                        ).unwrap();
                        assert!(visible_sprite(&art, marker.area), "{id}: invisible sprite");
                    }
                    // Urban navigation labels remain visible outside the home polity.
                    let name_hit = hits.iter().find(|hit| {
                        matches!(hit.action,Action::Select(Object::Place(i)) if i==index)
                            && occupied.contains(&hit.area)
                    });
                    if mpp < crate::camera::ENTER {
                        assert!(name_hit.is_some(), "{id}: plate should select its own site");
                    }
                    if mpp != crate::camera::ENTER {
                        assert!(!text.vertices.is_empty());
                    }
                    if id == "place:london" {
                        let mut debug_ui = ui;
                        debug_ui.labels = false;
                        debug_ui.formal.labels = false;
                        debug_ui.formal.population_debug = true;
                        let mut debug_hits = vec![];
                        let mut debug_text = Mesh::default();
                        place_symbols(
                            &world,
                            &debug_ui,
                            &mut vec![],
                            0..0,
                            None,
                            &mut HashSet::new(),
                            None,
                            None,
                            &mut Mesh::default(),
                            &mut debug_text,
                            &mut Mesh::default(),
                            &mut Mesh::default(),
                            &mut debug_hits,
                        );
                        assert!(!debug_text.vertices.is_empty());
                        assert!(debug_hits.iter().any(|hit|
                            matches!(hit.action, Action::Select(Object::Place(i)) if i == index)
                                && hit.area[3] == 19.
                        ), "debug-only city must keep its original bare-text hit area");
                    }
                    for (i, &a) in occupied.iter().enumerate() {
                        assert!(!occupied[..i].iter().any(|&b| intersects(a, b)), "{id}");
                    }
                    println!(
                        "{id}: {:?} english={english} plate={:?}",
                        classify(city),
                        name_hit.map(|hit| hit.area)
                    );
                }
            }
        }
    }
}
