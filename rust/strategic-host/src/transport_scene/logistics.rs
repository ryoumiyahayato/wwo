//! Scope, data and screen projection have separate lifetimes. Only geometry
//! and dates come from the physical transport scene.
pub(crate) mod network;
use network::Lens;
use super::*;
use crate::{
    freight_overlay::{self, DirectionalLoad, Lod},
    transport_ribbons::{logistics_opacity, logistics_width, MAX_RIBBON_QUADS},
};
use std::cmp::Reverse;
use wwo_map_lab::formal_bootstrap::freight::logistics::{
    LogisticsEdge, LogisticsMapSnapshot, LogisticsQuery, NodeStatus, ViewerScope,
};

const CLEAR: [u8;4] = [44, 184, 154, 255];
const BUSY: [u8;4] = [236, 176, 79, 236];
const FULL: [u8;4] = [62, 201, 255, 255];
const CLOSED: [u8;4] = [232, 67, 61, 255];
const IDLE: [u8;4] = [145, 199, 227, 255];
const PAPER: [u8;4] = [248, 231, 189, 255];
const UNREPORTED: [u8;4] = [152, 177, 185, 255];
const SURPLUS: [u8;4] = [76, 207, 167, 255];
const DEFICIT: [u8;4] = [239, 115, 84, 255];
const ZERO_NET: [u8;4] = [237, 218, 159, 255];

#[derive(Clone, PartialEq)]
struct Source {
    actor: String,
    place: Option<String>,
    alive: bool,
    debug: bool,
    good: Option<String>,
    refresh_minute: i64,
    movement: u64,
    booking: u64,
    access: u64,
    network_geometry_revision: Option<u64>,
    administration: u64,
}

#[derive(Default)]
pub(crate) struct Logistics {
    network: network::Network,
    source: Option<Source>,
    stale: bool,
    data: Option<LogisticsMapSnapshot>,
    pub(crate) price_range: Option<crate::administrative::MarketPriceRange>,
    cargo: Option<freight_overlay::State>,
    registered: BTreeMap<String, Path>,
    loads: BTreeMap<String, DirectionalLoad>,
    station: Option<String>,
    edges: Vec<usize>,
    nodes: Vec<usize>,
    projection: Option<(Camera, [u32;2], String, Vec<String>)>,
    model_rails: BTreeSet<String>,
    clearance: TrafficInk,
    summary_access: bool,
    paths: Vec<VisiblePath>,
    dots: Vec<(String, Vec2, f32)>,
    station_bounds: Vec<[f32;4]>,
    lines: Mesh,
    symbols: Mesh,
    revision: u64,
    symbol_revision: u64,
    dynamic: Mesh,
    dynamic_key: Option<(u64, Option<u64>, Option<ObjectId>)>,
    dynamic_revision: u64,
}

struct Ribbon {
    path: usize,
    vertices: std::ops::Range<usize>,
    water: bool,
}

struct WaterArrow {
    path: usize,
    center: Vec2,
    side: Vec2,
    radius: f32,
    shift: f32,
    originals: std::ops::Range<usize>,
}

#[derive(PartialEq)]
struct Gap {
    path: Option<usize>,
    train: bool,
    center: Vec2,
    radius: f32,
}

// Within each vehicle class the gaps are sorted by projected path index.
fn same_path(gaps: &[Gap], path: usize) -> &[Gap] {
    let first = gaps.partition_point(|g| g.path < Some(path));
    let count = gaps[first..].partition_point(|g| g.path == Some(path));
    &gaps[first..first+count]
}

// Sea and inland legs can share the same course. Rail gaps belong only
// to the installed track carrying the authorised train.
fn gaps_for<'a>(gaps: &'a [Gap], ribbon: &Ribbon) -> &'a [Gap] {
    let water_end = gaps.partition_point(|g| !g.train);
    if ribbon.water { return &gaps[..water_end]; }
    same_path(&gaps[water_end..],ribbon.path)
}

#[derive(Default)]
struct TrafficInk {
    ribbons: Vec<Ribbon>,
    arrows: Vec<WaterArrow>,
    gaps: Vec<Gap>,
    next: Vec<Gap>,
    cuts: Vec<(f32, f32)>,
    original: (usize, usize),
    lines: Vec<(usize, [f32; 2])>,
    symbols: Vec<(usize, [f32; 2])>,
}

impl TrafficInk {
    fn reset(&mut self) {
        self.ribbons.clear();
        self.arrows.clear();
        self.gaps.clear();
        self.next.clear();
        self.lines.clear();
        self.symbols.clear();
    }

    fn update(&mut self, markers: &[freight_overlay::Marker], paths: &[VisiblePath],
        camera: &Camera, size: [u32;2], lines: &mut Mesh) -> bool {
        use freight_overlay::VehicleKind;
        let projection = camera.point_projection(size);
        // Match Fleet::project and View::matrix, including longitudinal
        // scaling and foreshortening of a north/south train in a tilted view.
        let train_half = 0.5 * (1080. / camera.mpp).min(30.) * (1. + 0.28 * camera::smooth(28.,62.5,camera.mpp));
        self.next.clear();
        for marker in markers {
            let center = Vec2::from_array(marker.position);
            let Some(heading) = marker.model_heading else {continue;};
            if !marker.admitted || !visible(center,size,0.) {continue;}
            let ribbon = self.ribbons.binary_search_by(|r| paths[r.path].id.cmp(&marker.segment_id))
                .ok().map(|i| &self.ribbons[i]);
            let radius = match marker.kind {
                VehicleKind::RiverBoat | VehicleKind::Ship => {
                    let length = match marker.reduced_hull_length {
                        Some(metres) => metres / camera.mpp,
                        None if marker.kind == VehicleKind::RiverBoat => (550. / camera.mpp).min(19.),
                        None => (1090. / camera.mpp).min(28.),
                    };
                    length * 0.5 + 1.5
                }
                VehicleKind::Train if ribbon.is_some_and(|r| !r.water) => {
                    let x = camera::dot(projection.axes[0],heading);
                    let y = camera::dot(projection.axes[1],heading) * projection.pitch_cos;
                    train_half * x.hypot(y) + 2.
                }
                _ => continue,
            };
            self.next.push(Gap {path:ribbon.map(|r|r.path),train:marker.kind==VehicleKind::Train,
                center,radius:radius as f32});
            if matches!(marker.kind, VehicleKind::RiverBoat | VehicleKind::Ship) && marker.wash_reach > 0. {
                // Project the admitted strip on the same axes as the hull.
                // A second overlapping cut extends only aft. It has no path
                // key so direction arrows still respond to the hull alone.
                let aft = Vec2::new(-camera::dot(projection.axes[0],heading) as f32,
                    (camera::dot(projection.axes[1],heading) * projection.pitch_cos) as f32)
                    * (marker.wash_reach / camera.mpp as f32);
                let end = aft.length();
                if end > radius as f32 {
                    let r = 1.5 + (end - radius as f32) * 0.5;
                    self.next.push(Gap {path:None,train:false,
                        center:center + aft * (1. - r / end),radius:r});
                }
            }
        }
        self.next.sort_unstable_by_key(|g| (g.train,g.path));
        if self.gaps == self.next {return false;}
        std::mem::swap(&mut self.gaps,&mut self.next);
        // Undo only the previous frame's changes, even on loss of admission.
        lines.vertices.truncate(self.original.0);
        lines.indices.truncate(self.original.1);
        for (i,p) in self.lines.drain(..) { lines.vertices[i].position = p; }
        if self.gaps.is_empty() {return true;}
        for ribbon in &self.ribbons {
            let gaps = gaps_for(&self.gaps,ribbon);
            if !gaps.is_empty() {
                clear_ribbon(lines,ribbon.vertices.clone(),gaps,&mut self.cuts,Some(&mut self.lines));
            }
        }
        true
    }

    fn shift_arrows(&mut self, symbols: &mut Mesh) -> bool {
        let mut changed = false;
        let hulls = &self.gaps[..self.gaps.partition_point(|g| !g.train)];
        for arrow in &mut self.arrows {
            // Each direction keeps its own normal. Measure from the original
            // arrow, so a passing ship cannot feed back into its next offset.
            let mut shift = 0_f32;
            for hull in same_path(hulls,arrow.path) {
                let clearance = hull.radius + arrow.radius;
                let d2 = arrow.center.distance_squared(hull.center);
                if d2 >= (clearance + 36.).powi(2) {continue;}
                let u = ((clearance + 36. - d2.sqrt()) / 36.).min(1.);
                shift = shift.max(9. * u*u * (3.-2.*u));
            }
            if shift == arrow.shift {continue;}
            for &(i,p) in &self.symbols[arrow.originals.clone()] {
                symbols.vertices[i].position = (Vec2::from_array(p) + arrow.side * shift).to_array();
            }
            arrow.shift = shift;
            changed = true;
        }
        changed
    }
}

// These ranges contain only Mesh::line quads (start+, end+, end-, start-).
// Reuse the original quad for the first surviving span. Usually a passing
// vehicle splits just one stroke per layer. Overlapping cuts share the same gap.
fn clear_ribbon(mesh: &mut Mesh, range: std::ops::Range<usize>, gaps: &[Gap],
    cuts: &mut Vec<(f32,f32)>, mut restore: Option<&mut Vec<(usize,[f32;2])>>) {
    for i in range.step_by(4) {
        let quad = [0usize,1,2,3].map(|k| Vec2::from_array(mesh.vertices[i+k].position));
        let [a,b,c,d] = quad;
        let start = (a+d)*0.5;
        let delta = b-a;
        let length = delta.length();
        if length <= 0. {continue;}
        let axis = delta / length;
        cuts.clear();
        for gap in gaps {
            let (p,r) = (gap.center,gap.radius);
            let along = (p-start).dot(axis);
            if along <= -r || along >= length+r {continue;}
            let reach = r*r - (p-start).perp_dot(axis).powi(2);
            if reach <= 0. {continue;}
            let span = reach.sqrt();
            if along+span > 0. && along-span < length {
                cuts.push(((along-span).max(0.)/length, (along+span).min(length)/length));
            }
        }
        if cuts.is_empty() {continue;}
        cuts.sort_unstable_by(|x,y| x.0.total_cmp(&y.0));
        if let Some(saved) = &mut restore {
            // At capacity leave the stroke intact rather than dropping
            // everything beyond the first gap.
            if mesh.vertices.len()+cuts.len()*4 > MAX_RIBBON_QUADS*4 {continue;}
            saved.extend(quad.into_iter().enumerate().map(|(k,v)|(i+k,v.to_array())));
        }
        let mut from = 0_f32;
        let mut first = true;
        for (to,next) in cuts.iter().copied().chain(std::iter::once((1.,1.))) {
            if to > from {
                let span = [a.lerp(b,from),a.lerp(b,to),d.lerp(c,to),d.lerp(c,from)].map(|v|v.to_array());
                if first {
                    for (v,p) in mesh.vertices[i..i+4].iter_mut().zip(span) { v.position = p; }
                    first = false;
                } else {
                    let ink = mesh.vertices[i].color;
                    mesh.shape(&span,ink);
                }
            }
            from = from.max(next);
        }
        if first {
            for v in &mut mesh.vertices[i..i+4] { v.position = a.to_array(); }
        }
    }
}

fn edge_color(edge: &LogisticsEdge, moving: u64) -> [u8;4] {
    if !edge.open || edge.capacity_slots == 0 { CLOSED }
    else if edge.load_bp == Some(10_000) { FULL }
    else if edge.load_bp.is_some_and(|bp|bp>=7_500) { BUSY }
    else if moving > 0 { CLEAR }
    else { IDLE }
}

fn flow_anchor(path: &VisiblePath, ground_rail: bool) -> Option<(Vec2, Vec2)> {
    let strokes = path.strokes();
    if !ground_rail || path.dash_strokes.is_some() {
        let &(a,b) = strokes.get(strokes.len()/2)?;
        return Some(((a+b)*0.5, (b-a).try_normalize()?));
    }
    // Clipping and rail simplification change the stroke count during a pan.
    // Measure the longest continuous visible run, excluding gaps and re-entry.
    let mut longest = &strokes[..0];
    let mut length = 0.;
    for run in strokes.chunk_by(|left,right| left.1 == right.0) {
        let pixels = run.iter().map(|&(a,b)| f64::from(a.distance(b))).sum::<f64>();
        if pixels > length {
            longest = run;
            length = pixels;
        }
    }
    let mut remaining = length * 0.5;
    for &(a,b) in longest {
        let pixels = f64::from(a.distance(b));
        if remaining <= pixels {
            return Some((a.lerp(b, (remaining/pixels) as f32), (b-a).try_normalize()?));
        }
        remaining -= pixels;
    }
    None
}

impl Logistics {
    pub(crate) fn snapshot(&self) -> Option<&LogisticsMapSnapshot> { self.data.as_ref() }
    pub(crate) fn station_bounds(&self) -> &[[f32;4]] { &self.station_bounds }
    pub(crate) fn hub_labels(&self) -> impl Iterator<Item=(&str,[f32;2],f32,usize,bool)> + '_ {
        self.dots.iter().map(|(id,point,r)| (id.as_str(),point.to_array(),*r,
            self.visible_links(id),self.station.as_ref()==Some(id)))
    }
    pub(crate) fn has_summary_access(&self) -> bool { self.summary_access }

    pub(crate) fn cargo_markers(&self) -> &[freight_overlay::Marker] {
        self.cargo.as_ref().map_or(&[], |state| state.frame().markers.as_slice())
    }

    pub(crate) fn cargo_markers_mut(&mut self) -> &mut [freight_overlay::Marker] {
        match &mut self.cargo {Some(state) => state.markers_mut(), None => &mut []}
    }

    pub(crate) fn selected_progress(&self, reservation: u64, edge: &str, reversed: bool, ground_rail: bool) -> Option<f64> {
        self.cargo.as_ref()?.selected_progress(reservation, edge, reversed, ground_rail)
    }

    #[cfg(windows)]
    pub(crate) fn publish_cargo(&mut self, world: &InitialWorld) -> bool {
        let (Some(data), Some(layer)) = (&self.data, &mut self.cargo) else { return false; };
        if self.stale || world.clock().snapshot().total_minutes >= data.refresh_minute { return false; }
        layer.publish_snapshot(world, data);
        true
    }

    pub(crate) fn published_for(&self, session: &crate::formal_ui::Session, good: Option<&str>,
        administration: u64) -> bool {
        let (Some(source),Some(data),Some(layer)) = (&self.source,&self.data,&self.cargo) else {return false;};
        !self.stale && source.debug == session.observer && (session.observer || source.actor == session.player)
            && source.good.as_deref() == good && source.administration == administration
            && source.network_geometry_revision == data.network_geometry_revision
            && layer.published_at(data,session.total_minutes)
    }

    pub(crate) fn cargo_projected_for(&self, camera:&Camera, size:[u32;2]) -> bool {
        self.cargo.as_ref().is_some_and(|layer|layer.projected_for(camera,size))
    }

    pub(crate) fn reproject_published(&mut self, session: &crate::formal_ui::Session, good: Option<&str>,
        administration: u64, camera: &Camera, size: [u32;2], scene: &TransportScene,
        display_minute: Option<f64>, water: Option<&crate::hydrology::WaterPages>) -> bool {
        if !self.published_for(session,good,administration) {return false;}
        let Some(layer)=&mut self.cargo else {return false;};
        layer.reproject_published(camera,size,scene,display_minute,water);
        true
    }

    pub(crate) fn discard_projection(&mut self) {
        self.projection=None;
        self.clearance.reset();
        self.dots.clear();
        self.paths.clear();
        self.station_bounds.clear();
        self.dynamic.vertices.clear();
        self.dynamic.indices.clear();
        self.dynamic_key=None;
    }

    pub(crate) fn edge_visible(&self, id:&str) -> bool {
        self.paths.iter().any(|p|p.id == id) || self.cargo.as_ref().is_some_and(|state|
            state.frame().markers.iter().any(|m| m.segment_id == id) ||
            state.frame().warnings.iter().any(|w| w.segment_id == id))
    }

    #[cfg(test)]
    pub(crate) fn prepare_cargo(&mut self, world:&InitialWorld, scene:&TransportScene,
        camera:&Camera, size:[u32;2]) -> io::Result<()> {
        self.prepare_cargo_at(world, scene, camera, size, None, None)
    }

    pub(crate) fn prepare_cargo_at(&mut self, world:&InitialWorld, scene:&TransportScene,
        camera:&Camera, size:[u32;2], display_minute:Option<f64>, water:Option<&crate::hydrology::WaterPages>) -> io::Result<()> {
        let Some(data)=&self.data else { self.cargo=None; return Ok(()); };
        if self.cargo.is_none() {
            let layer = freight_overlay::State::new(world)?;
            self.registered = layer.registered_links()
                .filter(|(id,_)| !scene.backbone.contains_key(*id) && !scene.schematic.contains_key(*id))
                .map(|(id, points)| (id.to_owned(), Path::new(points))).collect();
            self.cargo = Some(layer);
            self.projection = None;
        }
        if let Some(layer) = self.cargo.as_mut() {layer.update_map(world,data,camera,size,Some(scene),display_minute,water);}
        Ok(())
    }

    // Only carry invalidation keys across a tick. Route geometry and the last
    // complete projection stay on screen while the worker computes new facts.
    #[cfg(windows)]
    pub(crate) fn refresh_job(&self, debug: bool, good: Option<String>)
        -> impl FnOnce(&InitialWorld, u64) -> Option<Self> + Send + 'static {
        let source = self.source.clone();
        let stale = self.stale;
        move |world, administration| {
            let mut next = Self { source, stale, ..Default::default() };
            next.update(world, debug, good.as_deref(), administration).then_some(next)
        }
    }

    #[cfg(windows)]
    pub(crate) fn publish(&mut self, mut next: Self, debug: bool, good: Option<&str>) -> bool {
        next.network.lens = self.network.lens;
        if next.source.as_ref().is_none_or(|s| s.debug != debug || s.good.as_deref() != good) {
            return false;
        }
        if self.data.as_ref().zip(next.data.as_ref()).is_some_and(|(old, new)|
            old.revision == new.revision && old.network_geometry_revision == new.network_geometry_revision)
            && self.source.as_ref().zip(next.source.as_ref()).is_some_and(|(old, new)|
                old.actor == new.actor && old.place == new.place && old.alive == new.alive
                && old.debug == new.debug && old.good == new.good) {
            let detail = self.stale || self.source.as_ref().zip(next.source.as_ref()).is_some_and(|(old, new)|
                old.access != new.access || old.administration != new.administration);
            self.stale = false;
            self.source = next.source;
            self.data = next.data;
            self.price_range = next.price_range;
            if detail {
                self.network = next.network;
                self.projection = None;
            }
            return detail;
        }
        next.cargo = self.cargo.take();
        next.registered = std::mem::take(&mut self.registered);
        *self = next;
        true
    }

    pub(crate) fn invalidate(&mut self) { self.stale = true; }

    pub(crate) fn update(&mut self, world: &InitialWorld, debug: bool, good: Option<&str>, administration: u64) -> bool {
        let actor = world.player().id.as_str();
        let place = world.player_current_place();
        let alive = world.player_alive();
        let minute = world.clock().snapshot().total_minutes;
        let movement = world.freight_movement_revision();
        let booking = world.logistics_booking_revision();
        let access = world.transport().availability_revision();
        let network_geometry_revision = debug.then(|| world.network_geometry_revision());
        // The projection schedules its next relevant receipt or daily close.
        // Dispatch and other same-minute user mutations explicitly invalidate.
        if !self.stale && self.source.as_ref().is_some_and(|s| s.actor == actor && s.place.as_deref() == place
            && s.alive == alive && s.debug == debug && s.good.as_deref() == good && minute < s.refresh_minute
            && s.movement == movement && s.booking == booking && s.access == access
            && s.network_geometry_revision == network_geometry_revision && s.administration == administration)
        { return false; }
        // Directional rates and interruption causes are queried on demand.
        // A change can affect the detail without changing the projected mesh.
        let refresh_detail = self.stale || self.source.as_ref().is_none_or(|s|
            s.administration != administration || s.access != access || s.alive != alive);
        self.stale = false;
        let changed_scope = self.source.as_ref().is_none_or(|s|
            s.actor != actor || s.place.as_deref()!=place || s.debug != debug || s.good.as_deref() != good);
        if changed_scope { self.cargo = None; }
        let scope = if debug { ViewerScope::DebugGlobal } else { ViewerScope::Player { actor_id: actor } };
        let data = world.logistics_map_snapshot(scope, LogisticsQuery { good }).ok();
        let refresh_minute = data.as_ref().map_or(i64::MAX,|s|s.refresh_minute);
        self.source = Some(Source { actor: actor.into(), place: place.map(str::to_owned), alive, debug,
            good: good.map(str::to_owned), refresh_minute, movement, booking, access,
            network_geometry_revision, administration });
        let key = |s: &LogisticsMapSnapshot| (s.revision, s.network_geometry_revision);
        if changed_scope || refresh_detail || self.data.as_ref().map(key) != data.as_ref().map(key) {
            self.network.refresh(world, data.as_ref(), scope, LogisticsQuery { good });
            self.projection = None;
        }
        if !changed_scope && self.data.as_ref().map(key) == data.as_ref().map(key) {
            if let Some(snapshot) = &mut self.data {snapshot.refresh_minute=refresh_minute;}
            return refresh_detail;
        }
        // Both the palette and its legend must use the same delivered quotes.
        // Compute their range only when replacing the visible snapshot.
        self.price_range = data.as_ref().and_then(|snapshot| {
            let prices = &snapshot.market_prices;
            Some(crate::administrative::MarketPriceRange {
                lowest: *prices.values().min()?,
                highest: *prices.values().max()?,
                unit: good.and_then(|id| world.macro_economy().commodity_info(id)).map_or("", |v| v.2).to_owned(),
            })
        });
        self.data = data;
        self.projection = None;
        self.summary_access = false;
        self.paths.clear();
        self.dots.clear();
        self.station_bounds.clear();
        self.lines = Mesh::default();
        self.symbols = Mesh::default();
        self.edges.clear();
        self.nodes.clear();
        self.loads.clear();
        self.station = place.and_then(|p|world.transport().routing_node(p)).map(str::to_owned);
        if let Some(snapshot) = &self.data {
            self.loads = freight_overlay::logistics_loads(snapshot);
            let mut links = BTreeMap::<&str, usize>::new();
            for e in &snapshot.edges {
                *links.entry(&e.from).or_default() += 1;
                *links.entry(&e.to).or_default() += 1;
            }
            self.edges.extend(0..snapshot.edges.len());
            self.edges.sort_by_cached_key(|&i| {
                let e = &snapshot.edges[i];
                let n = self.loads.get(&e.id).copied().unwrap_or_default().total();
                (n == 0, e.open, Reverse(n), !matches!(e.mode,TransportMode::Shipping|TransportMode::Rail))
            });
            self.nodes.extend(0..snapshot.nodes.len());
            self.nodes.sort_by_cached_key(|&i| {
                let n = &snapshot.nodes[i];
                let balance = n.balance.as_ref().map_or(0., |b| b.net_units_per_day.abs());
                (self.station.as_ref()!=Some(&n.id), !n.has_interruption(), Reverse(n.throughput_slots),
                    n.balance.is_none(), Reverse(balance.to_bits()), Reverse(links.get(n.id.as_str()).copied().unwrap_or(0)))
            });
        }
        true
    }

    pub(crate) fn traffic(&self, id: &str) -> Option<(bool, u64)> {
        let data = self.data.as_ref()?;
        let i = data.edges.binary_search_by(|e|e.id.as_str().cmp(id)).ok()?;
        let e = &data.edges[i];
        Some((e.open && e.capacity_slots > 0, self.loads.get(id).copied().unwrap_or_default().total()))
    }

    fn update_clearance(&mut self, camera: &Camera, size: [u32;2]) {
        if self.clearance.ribbons.is_empty() {return;}
        let markers = self.cargo.as_ref().filter(|layer|layer.projected_for(camera,size))
            .map_or(&[][..],|layer|layer.frame().markers.as_slice());
        if self.clearance.update(markers,&self.paths,camera,size,&mut self.lines) {
            self.revision = next_revision();
            if self.clearance.shift_arrows(&mut self.symbols) {
                self.symbol_revision = self.revision;
            }
        }
    }

    pub(crate) fn prepare(&mut self, scene: &TransportScene, camera: &Camera, size: [u32;2],
        date: &str, preview: &[String]) {
        // Only the authorised representatives on the installed rail bed
        // can displace ink. Padded off-screen hits and arrivals do not.
        // Reproject the network only on entry or exit, then cut cached ink.
        let mut rails = BTreeSet::new();
        let close = camera.mpp <= crate::cold_scene::consignments::HANDOFF && logistics_opacity(camera.mpp) > 0.01;
        if close && self.cargo_projected_for(camera,size) {
            for marker in self.cargo_markers() {
                if marker.kind != freight_overlay::VehicleKind::Train || !marker.admitted
                    || marker.model_heading.is_none()
                    || !visible(Vec2::from_array(marker.position),size,0.) || preview.contains(&marker.segment_id)
                { continue; }
                let Some(data) = self.data.as_ref() else { break; };
                let Ok(i) = data.edges.binary_search_by(|edge|edge.id.cmp(&marker.segment_id)) else { continue; };
                let edge = &data.edges[i];
                if edge.mode == TransportMode::Rail && edge.open && edge.capacity_slots > 0 && !edge.restricted
                    && self.loads.get(&edge.id).is_some_and(|load|load.total() > 0)
                { rails.insert(marker.segment_id.as_str()); }
            }
        }
        let same_rails = self.model_rails.iter().map(String::as_str).eq(rails.iter().copied());
        if same_rails && self.projection.as_ref().is_some_and(|(c,s,d,p)| c == camera && *s == size && p == preview && (d == date ||
            scene.regions.iter().filter_map(|region| region.geometry.as_ref().ok())
                .all(|g| g.period.contains(d) == g.period.contains(date)))) {
            self.update_clearance(camera,size);
            return;
        }
        if !same_rails { self.model_rails = rails.into_iter().map(str::to_owned).collect(); }
        self.projection = Some((camera.clone(), size, date.into(), preview.to_vec()));
        self.summary_access = self.data.is_some() && preview.iter().any(|id|scene.summary_access.contains_key(id));
        self.revision = next_revision();
        self.symbol_revision = self.revision;
        self.clearance.reset();
        self.lines.vertices.clear();
        self.lines.indices.clear();
        self.symbols.vertices.clear();
        self.symbols.indices.clear();
        self.paths.clear();
        self.dots.clear();
        self.station_bounds.clear();
        let alpha = logistics_opacity(camera.mpp);
        let Some(data) = self.data.as_ref().filter(|_|alpha > 0.01) else { return; };
        let lod = Lod::logistics(camera);
        let far = lod == Lod::Far;
        let center = size.map(|x| f64::from(x)*0.5);
        let reach = ViewReach {
            center: DVec3::from_array(camera.vector(center,size).unwrap_or(camera.projection(size).0[2])),
            radius: camera.extent(size,0.)*EARTH + camera.mpp*24.,
        };
        let cap = if far { 384 } else { 1536 };
        let mut cells = BTreeSet::new();
        let mut arrow_cells = BTreeSet::new();
        // Quoted area access is not added to the operating map, vehicle
        // geometry, station list or hit index. Preserve each booked leg.
        for path in preview.iter().filter_map(|id|scene.summary_access.get(id)) {
            if reach.intersects(path.center,path.radius) {
                draw_summary_access(&mut self.lines,camera,size,path);
            }
        }
        // Share geometry selection across both paths, never their permissions.
        // Only the physical endpoints of this exact leg can supply a dashed
        // fallback. Historical geometry wins throughout its validity period.
        let registered = &self.registered;
        let course = |id: &str| {
            if let Some(sea) = scene.sea.get(id) {
                return Some((&sea.path, sea.navigation_path().is_none()));
            }
            scene.backbone.get(id).map(Arc::as_ref)
                .or_else(|| scene.regions.iter().filter_map(|r|r.geometry.as_ref().ok())
                    .filter(|g|g.period.contains(date)).find_map(|g|g.routes.get(id)))
                .map(|p|(p,false))
                .or_else(|| scene.schematic.get(id).or_else(||registered.get(id)).map(|p|(p,true)))
        };
        // A legitimate quote may cross lanes outside the observer's
        // operating area. Draw only the quoted physical course. Do not add
        // those segments to the operating map, hover index or detail cache.
        for id in preview.iter().filter(|id|data.edges.binary_search_by(|e|e.id.cmp(id)).is_err()) {
            let Some((path, schematic)) = course(id) else {continue;};
            if !reach.intersects(path.center,path.radius) {continue;}
            let mut projected = VisiblePath { id:id.clone(), fragments:Vec::new(), dash_strokes:schematic.then(Vec::new) };
            draw_path(&mut self.lines,camera,size,&reach,path,4.2,SELECTED,&mut projected);
        }
        let selected = preview.iter().filter_map(|id| data.edges.binary_search_by(|e|e.id.cmp(id)).ok());
        for i in selected.chain(self.edges.iter().copied().filter(|&i| !preview.contains(&data.edges[i].id))) {
            let e = &data.edges[i];
            let highlighted = preview.contains(&e.id);
            let loads = self.loads.get(&e.id).copied().unwrap_or_default();
            let moving = loads.total();
            let Some((path, schematic)) = course(&e.id) else {continue;};
            if !reach.intersects(path.center,path.radius) { continue; }
            let local = self.station.as_ref().is_some_and(|s|*s==e.from || *s==e.to);
            if !highlighted && !local && far && e.open && moving == 0 &&
                (path.length < camera.mpp * 15. || !matches!(e.mode, TransportMode::Shipping|TransportMode::Rail|TransportMode::InlandWaterway))
            { continue; }
            let mut visible = VisiblePath { id:e.id.clone(), fragments:Vec::new(),
                dash_strokes:(schematic || (self.network.lens==Lens::Freight && (!e.open || e.restricted))).then(Vec::new) };
            let ink = if highlighted { SELECTED } else { self.network.color(e,moving) };
            let width = if highlighted { 4.2 } else if self.network.lens == Lens::Hubs { 1.6 }
                else { logistics_width(e.mode,moving,far) + 0.7 };
            let model_rail = path.ground_rail && self.model_rails.contains(&e.id);
            let width = if model_rail { (width * 0.53).max(1.4) } else { width };
            let edged = !far || self.network.lens != Lens::Freight || highlighted;
            let border = if model_rail { 0.7 } else { 1.6 };
            let (base, casing) = if edged { (DARK, width+border) } else { (ink, width) };
            let start = (self.lines.vertices.len(), self.lines.indices.len());
            if path.ground_rail && visible.dash_strokes.is_none() {
                draw_rail(&mut self.lines,camera,size,&reach,path,casing,base,&mut visible);
            } else {
                draw_path(&mut self.lines,camera,size,&reach,path,casing,base,&mut visible);
            }
            if visible.strokes().is_empty() { continue; }
            if edged {
                for &(a,b) in visible.strokes() {
                    self.lines.line(a.to_array(),b.to_array(),width,ink);
                }
            }
            if self.lines.vertices.len() > MAX_RIBBON_QUADS*4 {
                self.lines.vertices.truncate(start.0);
                self.lines.indices.truncate(start.1);
                break;
            }
            let water = close && !path.ground_rail
                && matches!(e.mode, TransportMode::Shipping | TransportMode::InlandWaterway);
            if water || (model_rail && visible.dash_strokes.is_none()) {
                self.clearance.ribbons.push(Ribbon {path:self.paths.len(),
                    vertices:start.0..self.lines.vertices.len(),water});
            }
            // The marks denote directions on the visible line, never the
            // presumed real-time position of a particular shipment.
            if moving > 0 && arrow_cells.len() < lod.marker_limit() {
                if let Some((at,dir)) = flow_anchor(&visible, path.ground_rail) {
                    let heading = (dir.y.atan2(dir.x)*4./std::f32::consts::PI).round() as i32;
                    for (sign, n) in [1.,-1.].into_iter().zip(loads.moving) {
                        if n == 0 {continue;}
                        let cell = (at / lod.cell_pixels() as f32).floor().as_ivec2();
                        let bucket = (heading + if sign < 0. {4} else {0}).rem_euclid(8);
                        if arrow_cells.insert((cell.x,cell.y,bucket)) {
                            let off = if model_rail { 9. } else if loads.moving.iter().all(|&n| n>0) {4.} else {0.};
                            let center = at+dir.perp()*off*sign;
                            let radius = flow_radius(n.min(u32::MAX as u64) as u32);
                            let first = self.symbols.vertices.len();
                            arrow(&mut self.symbols,center,dir*sign,radius);
                            if water {
                                let start = self.clearance.symbols.len();
                                self.clearance.symbols.extend(self.symbols.vertices[first..].iter()
                                    .enumerate().map(|(i,v)|(first+i,v.position)));
                                self.clearance.arrows.push(WaterArrow {path:self.paths.len(),center,
                                    side:dir.perp()*sign,radius,shift:0.,originals:start..self.clearance.symbols.len()});
                            }
                        }
                    }
                }
            }
            self.paths.push(visible);
            if self.paths.len() >= cap { break; }
        }
        let single = self.source.as_ref().is_some_and(|s|s.good.is_some());
        let projection = camera.point_projection(size);
        for &i in &self.nodes {
            let n = &data.nodes[i];
            let Some(coords) = n.coordinates else {continue;};
            let Some(pos) = projection.project(radial(coords).to_array()) else {continue;};
            let point = Vec2::new(pos[0] as f32,pos[1] as f32);
            if !visible(point,size,0.) {continue;}
            let volume = n.throughput_slots;
            let degree = self.visible_links(&n.id);
            let local = self.station.as_ref()==Some(&n.id);
            if far && !local && volume == 0 && degree < 2 && n.status == NodeStatus::NoData
                && n.balance.is_none() && !n.has_interruption() {continue;}
            let cell = (point / lod.cell_pixels() as f32).floor().as_ivec2();
            if !cells.insert((cell.x,cell.y)) {continue;}
            let radius = (if local {8.} else {5.6}) + if single {
                n.balance.as_ref().map_or(0., |b| (b.net_units_per_day.abs().ln_1p() as f32 * 0.55).min(6.))
            } else { ((volume as f32).ln_1p()*0.75).min(6.) };
            let ink = if single {
                match n.balance.as_ref().map(|b| b.net_units_per_day) {
                    Some(v) if v>0. => SURPLUS,
                    Some(v) if v<0. => DEFICIT,
                    Some(_) => ZERO_NET,
                    None => UNREPORTED,
                }
            } else { match n.status {
                NodeStatus::Normal => CLEAR,
                NodeStatus::Shortage => DEFICIT,
                NodeStatus::Congested => BUSY,
                NodeStatus::NoData => UNREPORTED,
            }};
            let radius = if self.network.lens == Lens::Hubs {
                self.network.station(&mut self.symbols,&n.id,point,volume,local)
            } else if self.network.lens != Lens::Freight {
                let r=if local {5.} else {2.5};
                dot(&mut self.symbols,point,r+1.5,DARK);
                dot(&mut self.symbols,point,r,PAPER);
                if local {dot(&mut self.symbols,point,2.8,DARK);}
                r
            } else {
                dot(&mut self.symbols,point,radius+2.4,DARK);
                dot(&mut self.symbols,point,radius+1.2,PAPER);
                dot(&mut self.symbols,point,radius,ink);
                if local || ink==UNREPORTED {
                    dot(&mut self.symbols,point,if local {3.3} else {2.6},DARK);
                    if local {dot(&mut self.symbols,point,1.8,PAPER);}
                }
                radius
            };
            if n.has_interruption() {
                selection_corners(&mut self.symbols,point,radius+3.);
            }
            self.dots.push((n.id.clone(),point,radius+3.));
            // Reserve the visible marker plus its selection corners. Keeping
            // this envelope stable avoids displacing labels on every hover.
            let extent = radius + 3. + 3. + 0.7;
            self.station_bounds.push([point.x-extent,point.y-extent,extent*2.,extent*2.]);
            if self.dots.len()>=lod.marker_limit() {break;}
        }
        if alpha < 1. {
            for v in self.lines.vertices.iter_mut().chain(&mut self.symbols.vertices) {
                v.color[3] = (f64::from(v.color[3])*alpha).round() as u8;
            }
        }
        self.clearance.original = (self.lines.vertices.len(),self.lines.indices.len());
        self.clearance.ribbons.sort_unstable_by(|a,b|self.paths[a.path].id.cmp(&self.paths[b.path].id));
        self.update_clearance(camera,size);
    }

    pub(crate) fn node_at(&self, cursor:[f64;2]) -> Option<&str> {
        let p=Vec2::new(cursor[0] as f32,cursor[1] as f32);
        self.dots.iter().rev().find(|(_,at,r)|p.distance_squared(*at)<=(r+2.).powi(2))
            .map(|(id,_,_)|id.as_str())
    }

    pub(crate) fn pick(&self, cursor: [f64;2]) -> Option<ObjectId> {
        let p = Vec2::new(cursor[0] as f32,cursor[1] as f32);
        if !p.is_finite() {return None;}
        if let Some(id) = self.node_at(cursor) {
            return Some(ObjectId::Node(id.to_owned()));
        }
        if let Some(layer) = &self.cargo {
            if let Some(m) = layer.hit_test(cursor) {return Some(ObjectId::Segment(m.segment_id.clone()));}
            if let Some(w) = layer.frame().warnings.iter().find(|w|w.strokes.iter().any(|&[a,b]|
                distance_to_stroke(p,Vec2::from_array(a),Vec2::from_array(b))<=16.)) {
                return Some(ObjectId::Segment(w.segment_id.clone()));
            }
        }
        self.paths.iter().filter_map(|path| {
            let d = path.strokes().iter().map(|&(a,b)|distance_to_stroke(p,a,b)).min_by(f32::total_cmp)?;
            (d<=16.).then_some((d,&path.id))
        }).min_by(|a,b|a.0.total_cmp(&b.0)).map(|(_,id)| ObjectId::Segment(id.clone()))
    }

    pub(crate) fn highlight(&mut self, target:Option<&ObjectId>) {
        let layer = self.cargo.as_ref().filter(|layer|self.projection.as_ref()
            .is_some_and(|(camera,size,..)|layer.projected_for(camera,*size)));
        let cargo = layer.map(freight_overlay::State::mesh_revision);
        if self.dynamic_key.as_ref().is_some_and(|(revision,frame,selection)|
            *revision == self.revision && *frame == cargo && selection.as_ref() == target)
        { return; }
        self.dynamic_key = Some((self.revision,cargo,target.cloned()));
        self.dynamic_revision = next_revision();
        let mesh = &mut self.dynamic;
        mesh.vertices.clear();
        mesh.indices.clear();
        let Some((camera, size, ..)) = &self.projection else { return; };
        let alpha = logistics_opacity(camera.mpp);
        if alpha <= 0.01 {
            if let Some(layer) = layer { mesh.append(layer.mesh()); }
            return;
        }
        // Like vessels, the short train glyph needs the selection stroke
        // underneath it. Only a visible train on this very track qualifies.
        let water = matches!(target,Some(ObjectId::Segment(id)) if self.data.as_ref().is_some_and(|data|
            data.edges.binary_search_by(|edge|edge.id.cmp(id)).is_ok_and(|i|
                matches!(data.edges[i].mode,TransportMode::Shipping|TransportMode::InlandWaterway))));
        let train = camera.mpp > crate::cold_scene::consignments::HANDOFF && camera.mpp < 60.
            && matches!(target,Some(ObjectId::Segment(id)) if layer.is_some_and(|layer|
                layer.frame().markers.iter().any(|m|m.kind == freight_overlay::VehicleKind::Train
                    && m.model_heading.is_some() && &m.segment_id == id && visible(Vec2::from_array(m.position),*size,0.))));
        if let Some(layer) = layer.filter(|_| !(water || train)) {mesh.append(layer.mesh());}
        let first = mesh.vertices.len();
        match target {
            Some(ObjectId::Node(id)) => if let Some((_,p,r)) = self.dots.iter().find(|(key,_,_)|key==id) {
                selection_corners(mesh,*p,r+3.);
            },
            Some(ObjectId::Segment(id)) => if let Some((index,path)) = self.paths.iter().enumerate().find(|(_,p)|p.id==*id) {
                let width = if self.model_rails.contains(id) { 1.2 } else { 2.8 };
                for &(a,b) in path.strokes() {mesh.line(a.to_array(),b.to_array(),width,SELECTED);}
                if let Some(ribbon) = self.clearance.ribbons.iter().find(|r|r.path==index) {
                    let gaps = gaps_for(&self.clearance.gaps,ribbon);
                    if !gaps.is_empty() {
                        let end = mesh.vertices.len();
                        clear_ribbon(mesh,first..end,gaps,&mut self.clearance.cuts,None);
                    }
                }
            },
            _ => {}
        }
        // Cargo is already faded by freight_overlay. Apply the same curve
        // once to the additional selection ink, including all node corners.
        if alpha < 1. {
            for vertex in &mut mesh.vertices[first..] {
                vertex.color[3] = (f64::from(vertex.color[3]) * alpha).round() as u8;
            }
        }
        if let Some(layer) = layer.filter(|_| water || train) {mesh.append(layer.mesh());}
    }

    pub(crate) fn overlay(&self) -> crate::render::TransportOverlay<'_> {
        crate::render::TransportOverlay {
            logistics:true,
            network: (!self.lines.indices.is_empty()).then_some((self.revision,&self.lines)),
            economy: (!self.symbols.indices.is_empty()).then_some((self.symbol_revision,&self.symbols)),
            vehicles: (!self.dynamic.indices.is_empty()).then_some((self.dynamic_revision,&self.dynamic)),
        }
    }

    pub(crate) fn price_legend(&self, english: bool) -> (String,Vec<(String,[u8;4])>) {
        let Some(id)=self.source.as_ref().and_then(|source| source.good.as_deref()) else {return Default::default()};
        let name=wwo_map_lab::display_names::entity("commodities", id, english);
        let mut title=format!("{name} · {}", if english {"Last traded price"} else {"已送达成交价"});
        let mut entries=Vec::new();
        if let Some(range)=&self.price_range {
            // The price ramp spans markets in different countries. Use the
            // original francs to keep adjacent centimes distinct.
            let money=wwo_map_lab::display_currency::currency("france");
            title.push_str(" · Fr");
            if !range.unit.is_empty() {title.push('/'); title.push_str(&range.unit);}
            for (lo,hi,color) in crate::state::price_bands(range) {
                let label=if lo==hi {money.number(lo)} else {format!("{} – {}",money.number(lo),money.number(hi))};
                entries.push((label,color));
            }
        }
        entries.push(((if english {"No traded quote · no tint"} else {"无成交报价 · 不着色"}).to_owned(),[0;4]));
        (title,entries)
    }

    pub(crate) fn legend_bounds(&self, formal:&crate::formal_ui::Display<'_>,
        prices:&[(String,[u8;4])]) -> Option<[f32;4]> {
        if self.data.is_none() || logistics_opacity(formal.camera.mpp) <= 0.01 { return None; }
        let kind=crate::ui::floating::Kind::LogisticsLegend;
        let english=formal.skin.english();
        let regular=if english {310.} else {270.};
        let width=if formal.size[1]<580 {
            formal.hud.floating.placement_width(kind,if english {264.} else {234.},regular)
        } else {regular};
        let base=if english || width<270. {185.} else {165.};
        // Leave the no-quote key on its own line below the paired price bands.
        let rows=if formal.size[1]<580 && prices.len()>2 {
            (prices.len()-1).div_ceil(2)+1
        } else {prices.len()};
        let extra=if rows==0 {0.} else {49.+rows as f32*20.};
        Some(formal.hud.floating.bounds(kind,formal.size,[15.,116.,width,base+extra]))
    }

    pub(crate) fn legend(&self, formal:&crate::formal_ui::Display<'_>, price_title:&str,
        prices:&[(String,[u8;4])], panels:&mut Mesh, text:&mut Mesh,
        hits:&mut Vec<crate::ui::Hit>) {
        let Some(area @ [x,y,w,h])=self.legend_bounds(formal,prices) else { return; };
        let kind=crate::ui::floating::Kind::LogisticsLegend;
        hits.push(crate::ui::Hit{area,action:crate::ui::Action::Floating(kind)});
        let single = self.source.as_ref().is_some_and(|s|s.good.is_some());
        let style = crate::skin1900::palette();
        let skin=formal.skin;
        crate::skin1900::panel(panels,area);
        let mut label=|value:&str,left:f32,dy:f32,width:f32,color| {
            let scale=(width/(skin.width(value,0)+1.)).min(1.);
            skin.text_scaled(text,value,0,[x+left,y+dy+8.*(1.-scale),width],color,scale,false);
        };
        let narrow=w<(if skin.english() {310.} else {270.});
        let title=if single && narrow {skin.choose("图例 · 日净值 = 产量减需求","Daily net = output - demand")}
            else if single {skin.choose("图例 · 日净值 = 产量减需求","Key · Daily net = output minus demand")}
            else {skin.choose("图例 · 节点大小为在途吞吐量","Key · Node size by throughput")};
        label(title,11.,7.,w-22.,style.ivory);
        // Net output and reported unmet demand are independent readings.
        let nodes = if single {
            [(SURPLUS,"产>需","Net > 0"),(ZERO_NET,"产=需","Net = 0"),
             (DEFICIT,"产<需","Net < 0"),(UNREPORTED,"无资料","No data")]
        } else {
            [(CLEAR,"未报短缺","No shortage reported"),(DEFICIT,"缺货","Shortage"),
             (BUSY,"压港","Queue"),(UNREPORTED,"无站报","No report")]
        };
        let columns=if skin.english() || narrow {2} else {4};
        let first=if single || !skin.english() && narrow {(w-22.)/columns as f32}
            else if narrow {151.} else if skin.english() {174.} else {78.};
        let rest=(w-22.-first)/(columns-1) as f32;
        let shift=if columns==2 {20.} else {0.};
        for (i,(ink,zh,en)) in nodes.into_iter().enumerate() {
            let col=i%columns;
            let (dx,cell)=if col==0 {(15.,first)} else {(15.+first+(col-1) as f32*rest,rest)};
            let dy=31.+(i/columns) as f32*20.;
            dot(panels,Vec2::new(x+dx,y+dy+9.),4.,ink);
            let padding=if single && skin.english() {24.} else {13.};
            label(skin.choose(zh,en),dx+8.,dy,cell-padding,style.ivory);
        }
        let load = if self.source.as_ref().is_some_and(|s|s.debug) {skin.choose("线路 · 在途负荷","Routes · In transit")}
            else {skin.choose("线路 · 可见负荷","Routes · Visible load")};
        label(load,11.,53.+shift,w-22.,style.muted);
        let lanes=[(IDLE,"未见在途","No flow seen"),(CLEAR,"在途 <75%","Moving <75%"),
            (BUSY,"75% – <100%","75% – <100%"),(FULL,"满载","Full"),
            (CLOSED,"中断","Closed"),(SELECTED,"选中或预览","Selected / preview")];
        for (i,(ink,zh,en)) in lanes.into_iter().enumerate() {
            let split=if narrow {if skin.english() {111.} else {107.}}
                else if skin.english() {132.} else {125.};
            let dx=11.+(i%2) as f32*split;
            let dy=74.+shift+(i/2) as f32*20.;
            if ink == IDLE {
                panels.rect(x+dx-1.,y+dy+7.,15.,5.,DARK);
            }
            panels.rect(x+dx,y+dy+8.,13.,3.,ink);
            let span=if i%2==0 {split-21.} else {w-split-40.};
            label(skin.choose(zh,en),dx+18.,dy,span,style.ivory);
        }
        for i in 0..3 {
            panels.rect(x+11.+i as f32*9.,y+145.+shift,6.,2.,style.muted);
        }
        label(skin.choose("示意、受限或停运","Schematic, restricted or closed"),
            41.,136.+shift,w-52.,style.muted);
        if prices.is_empty() {return;}
        let base=165.+shift;
        crate::skin1900::rule(panels,x+10.,y+base-4.,w-20.);
        label(price_title,11.,base+2.,w-22.,style.gold);
        let paired=formal.size[1]<580 && prices.len()>2;
        for (i,(amount,color)) in prices.iter().enumerate() {
            let (row,col,span)=if paired && i+1<prices.len() {
                (i/2,i%2,(w-22.)*0.5)
            } else if paired {
                (i.div_ceil(2),0,w-22.)
            } else {(i,0,w-22.)};
            let dx=12.+col as f32*span;
            let dy=base+25.+row as f32*20.;
            if color[3]>0 {
                panels.rect(x+dx,y+dy+4.,16.,11.,*color);
            } else {
                panels.line([x+dx,y+dy+15.],[x+dx+16.,y+dy+4.],1.5,style.muted);
            }
            label(amount,dx+22.,dy,span-25.,style.ivory);
        }
        label(skin.choose("色块为原色 · 叠加地形后随缩放淡出","Base colors · Terrain and zoom affect tint"),
            11.,h-24.,w-22.,style.muted);
    }
}

fn draw_summary_access(mesh: &mut Mesh, camera: &Camera, size: [u32;2], path: &Path) {
    // Follow the same bounded globe interpolation as the physical overlay.
    // Keep the dot phase anchored to the area when panning across the leg.
    let Some(span) = path.spans.first() else { return; };
    let steps = (path.length / 240_000.).ceil() as u32;
    let mut previous = project(camera, size, span.start);
    let mut phase = 0_f32;
    const SPACING: f32 = 11.;
    for step in 1..=steps {
        let at = path.length * f64::from(step) / f64::from(steps);
        let next = project(camera, size, span.at(at).0);
        if let (Some(a), Some(b)) = (previous, next) {
            let delta = b-a;
            let length = delta.length();
            if let Some((start, end)) = clip_line(a,b,size).filter(|_|length > 0.02) {
                let mut offset = start*length + (-phase-start*length).rem_euclid(SPACING);
                while offset < end*length {
                    if mesh.vertices.len()+20 > MAX_RIBBON_QUADS*4 { return; }
                    let p = a + delta*(offset/length);
                    dot(mesh,p,3.1,DARK);
                    dot(mesh,p,2.2,SELECTED);
                    offset += SPACING;
                }
            }
            phase = (phase+length).rem_euclid(SPACING);
        }
        previous = next;
    }
}

// Same rings as a non-local station, at the base radius for its group.
pub(crate) fn hub_key(mesh:&mut Mesh, center:[f32;2], group:usize, ink:[u8;4]) {
    let point=Vec2::from_array(center);
    let r=if group==0 {3.} else {5.};
    dot(mesh,point,r+2.,DARK);
    dot(mesh,point,r+1.,PAPER);
    dot(mesh,point,r,ink);
    if group==0 || group>=2 {dot(mesh,point,r*0.54,DARK);}
    if group==3 {dot(mesh,point,r*0.32,ink);}
}

fn dot(mesh:&mut Mesh, p:Vec2, r:f32, color:[u8;4]) {
    let points: [[f32;2];10] = std::array::from_fn(|i| {
        let a = i as f32 * std::f32::consts::TAU / 10.;
        (p + r * Vec2::new(a.cos(),a.sin())).to_array()
    });
    mesh.shape(&points,color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logistics_frontend_london_dover_summary_access_is_preview_only() {
        use wwo_map_lab::transport::{map_data::load_world_network, ModeSet, TransportRequest};
        let bootstrap = crate::load_binary_test_bootstrap().unwrap();
        let mut network = load_world_network(bootstrap.sources(), 0).unwrap();
        let route = network.route(&TransportRequest {
            from:"place:london".into(), to:"place:dover".into(),
            allowed_modes:ModeSet::ALL, capacity_units:1,
        }).unwrap();
        let legs: Vec<_> = route.legs.iter().map(|leg|leg.segment_id.clone()).collect();
        let world = bootstrap.create("british_isles_1900").unwrap();
        let scene = TransportScene::new(world.transport()).unwrap();
        let area = "area:british_isles_1900";
        let last = route.legs.last().unwrap();
        assert_eq!(last.mode,TransportMode::Domestic);
        assert_eq!(last.from,area);
        let span = &scene.summary_access[&last.segment_id].spans[0];
        let geometry = network.map_geometry().unwrap();
        assert_eq!(span.start,radial(geometry.station(area).unwrap().1));
        assert_eq!(span.end,radial(geometry.station("place:dover").unwrap().1));
        assert_ne!(span.start,radial(geometry.station("place:london").unwrap().1));
        let size = [1920,1080];
        let mut camera = Camera::new(size);
        camera.focus([-0.1276,51.5072],625.,size);
        let mut layer = Logistics::default();
        assert!(layer.update(&world,false,None,0));
        layer.prepare_cargo(&world,&scene,&camera,size).unwrap();
        layer.prepare(&scene,&camera,size,"1900-01-01",&[]);
        let base = layer.lines.vertices.len();
        let stops = layer.dots.clone();
        assert!(!layer.has_summary_access());
        layer.prepare(&scene,&camera,size,"1900-01-01",&legs);
        assert!(layer.has_summary_access());
        assert!(layer.lines.vertices.len()>base);
        assert!(layer.lines.vertices.iter().filter(|v|v.color==SELECTED).count()>20);
        assert_eq!(layer.dots,stops);
        assert!(!layer.edge_visible(&last.segment_id));
        assert!(layer.dots.iter().all(|(id,_,_)|id!=area));
        let revision = layer.revision;
        layer.prepare(&scene,&camera,size,"1900-01-01",&legs);
        assert_eq!(revision,layer.revision);
        camera.mpp = crate::camera::MIN_MPP;
        layer.prepare(&scene,&camera,size,"1900-01-01",&legs);
        assert!(layer.lines.vertices.is_empty() && layer.has_summary_access());
        layer.prepare(&scene,&camera,size,"1900-01-01",&[]);
        assert!(!layer.has_summary_access());
    }

    #[test]
    fn logistics_frontend_london_transfer_and_frozen_vehicle_cache() {
        let mut world = crate::load_binary_test_bootstrap().unwrap()
            .create("british_isles_1900").unwrap();
        let scene = TransportScene::new(world.transport()).unwrap();
        let mut layer = Logistics::default();
        let size = [1920,1080];
        let mut camera = Camera::new(size);
        camera.focus([-0.06,51.5],96.,size);
        let id = "transfer:port_london".to_owned();
        let leg = std::slice::from_ref(&id);
        let target = ObjectId::Segment(id.clone());
        assert!(layer.update(&world,true,None,0));
        layer.prepare_cargo(&world,&scene,&camera,size).unwrap();
        layer.prepare(&scene,&camera,size,"1900-01-01",leg);
        assert!(layer.registered[&id].length > 0.);
        let path = layer.paths.iter().find(|p| p.id==id).unwrap();
        assert!(path.dash_strokes.is_some() && path.strokes().len()>2);
        assert!(path.strokes().iter().any(|&(a,b)|
            layer.pick(((a+b)*0.5).as_dvec2().to_array()).as_ref()==Some(&target)));
        assert!(layer.lines.vertices.iter().any(|v|v.color==SELECTED));
        assert!(layer.cargo.as_ref().unwrap().frame().markers.iter().all(|m|m.segment_id!=id));
        assert!(!layer.dots.is_empty());
        assert_eq!(layer.dots.len(),layer.station_bounds().len());
        for ((_,p,r), &[x,y,w,h]) in layer.dots.iter().zip(layer.station_bounds()) {
            assert!(x<=p.x-r && y<=p.y-r && x+w>=p.x+r && y+h>=p.y+r);
        }
        layer.highlight(Some(&target));
        let (first, mesh) = layer.overlay().vehicles.unwrap();
        let vertices = mesh.vertices.as_ptr();
        assert!(!layer.update(&world,true,None,0));
        layer.prepare_cargo(&world,&scene,&camera,size).unwrap();
        layer.prepare(&scene,&camera,size,"1900-01-01",leg);
        layer.highlight(Some(&target));
        let (warm, mesh) = layer.overlay().vehicles.unwrap();
        assert_eq!((warm, mesh.vertices.as_ptr()), (first, vertices));
        world.advance_migrated_domains(15,&BTreeMap::new()).unwrap();
        layer.update(&world,true,None,0);
        layer.prepare_cargo(&world,&scene,&camera,size).unwrap();
        layer.prepare(&scene,&camera,size,"1900-01-01",leg);
        layer.highlight(Some(&target));
        let next = layer.overlay().vehicles.unwrap().0;
        assert_ne!(next,warm);
        layer.highlight(None);
        assert_ne!(next,layer.dynamic_revision);
        assert!(layer.update(&world,false,None,0));
        camera.mpp=crate::camera::MIN_MPP;
        layer.prepare_cargo(&world,&scene,&camera,size).unwrap();
        layer.prepare(&scene,&camera,size,"1900-01-01",&[]);
        layer.highlight(Some(&target));
        assert!(layer.overlay().vehicles.is_none() && layer.station_bounds().is_empty());
    }

    #[test]
    fn logistics_frontend_chantilly_preview_uses_registered_legs_without_remote_picking() {
        let world = crate::load_binary_test_bootstrap().unwrap().create("german_empire").unwrap();
        let scene = TransportScene::new(world.transport()).unwrap();
        let mut layer = Logistics::default();
        let size = [1920,1080];
        let mut camera = Camera::new(size);
        camera.focus([2.417,49.065],114.,size);
        // The return journey uses two reverse legs and a forward leg, not
        // a single line connecting Chantilly directly to Versailles.
        let legs = ["rail:fr:local:saint_denis:chantilly", "rail:fr:local:paris:saint_denis",
            "rail:fr:local:paris:versailles"].map(str::to_owned);
        assert!(layer.update(&world,false,None,0));
        layer.prepare_cargo(&world,&scene,&camera,size).unwrap();
        for id in &legs {
            let edge = world.transport().segment(id).unwrap();
            let path = &layer.registered[id];
            assert_eq!(path.spans.len(),1);
            assert_eq!(path.spans[0].start,radial(world.transport().node_coordinates(&edge.from).unwrap()));
            assert_eq!(path.spans[0].end,radial(world.transport().node_coordinates(&edge.to).unwrap()));
            layer.prepare(&scene,&camera,size,"1900-01-01",std::slice::from_ref(id));
            assert!(layer.lines.vertices.iter().any(|v|v.color == SELECTED));
            assert!(!layer.edge_visible(id));
        }
        layer.prepare(&scene,&camera,size,"1900-01-01",&legs);
        let revision = layer.revision;
        layer.prepare(&scene,&camera,size,"1900-01-01",&legs);
        assert_eq!(revision,layer.revision);
        assert!(layer.update(&world,true,None,0));
        layer.prepare_cargo(&world,&scene,&camera,size).unwrap();
        layer.prepare(&scene,&camera,size,"1900-01-01",&[]);
        for id in &legs {
            let path = layer.paths.iter().find(|p| &p.id==id).unwrap();
            assert!(path.dash_strokes.is_some() && path.strokes().len()>1);
            let (a,b) = path.strokes()[path.strokes().len()/2];
            assert_eq!(layer.pick(((a+b)*0.5).as_dvec2().to_array()),Some(ObjectId::Segment(id.clone())));
        }
    }

    #[test]
    fn logistics_frontend_berlin_player_projects_idle_rails_and_station() {
        let world = crate::load_binary_test_bootstrap().unwrap().create("german_empire").unwrap();
        let scene = TransportScene::new(world.transport()).unwrap();
        let mut layer = Logistics::default();
        let size = [1920,1080];
        let mut camera = Camera::new(size);
        camera.focus([13.405,52.52],620.,size);
        assert!(layer.update(&world,false,None,0));
        layer.prepare(&scene,&camera,size,"1900-01-01",&[]);
        let station = world.transport().routing_node("place:berlin").unwrap();
        assert!(matches!(layer.pick([960.,540.]),Some(ObjectId::Node(id)) if id==station));
        assert!(layer.edge_visible("rail:de:berlin_hamburg"));
        assert!(!layer.lines.indices.is_empty() && !layer.symbols.indices.is_empty());
        let revision = layer.revision;
        let original_lines = layer.lines.vertices.iter().map(|v| v.position).collect::<Vec<_>>();
        let original_symbols = layer.symbols.vertices.iter().map(|v| v.position).collect::<Vec<_>>();
        assert!(!layer.update(&world,false,None,0));
        layer.prepare(&scene,&camera,size,"1900-01-01",&[]);
        assert_eq!(layer.revision,revision);
        layer.invalidate();
        assert!(layer.update(&world,false,None,0));
        assert!(!layer.update(&world,false,None,0));
        layer.prepare(&scene,&camera,size,"1900-01-01",&[]);
        // Explicit invalidation refreshes directional details and drops the
        // projection; the same world still projects exactly the same geometry.
        assert_ne!(layer.revision,revision);
        assert!(layer.lines.vertices.iter().map(|v| v.position).eq(original_lines));
        assert!(layer.symbols.vertices.iter().map(|v| v.position).eq(original_symbols));
        let refreshed = layer.revision;
        layer.prepare(&scene,&camera,size,"1900-01-01",&[]);
        assert_eq!(layer.revision,refreshed);
    }

    #[test]
    fn logistics_frontend_cold_warm_scope_and_commodity_projection() {
        let world = crate::load_binary_test_bootstrap().unwrap().create("german_empire").unwrap();
        let scene = TransportScene::new(world.transport()).unwrap();
        let mut layer = Logistics::default();
        let size = [1280, 720];
        let mut camera = Camera::new(size);
        camera.focus([13.405, 52.52], 620., size);
        let good = Some("kerosene");
        assert!(layer.update(&world, false, None, 0));
        let local = layer.snapshot().unwrap().edges.len();
        let mut previous = layer.snapshot().unwrap().revision;
        for (debug, commodity) in [(false, good), (true, good), (true, None), (false, None)] {
            assert!(layer.update(&world, debug, commodity, 0));
            let snapshot = layer.snapshot().unwrap();
            assert_ne!(snapshot.revision, previous);
            previous = snapshot.revision;
            if debug {
                assert!(snapshot.edges.len() > local);
            } else {
                assert_eq!(snapshot.edges.len(), local);
            }
            if commodity.is_none() {
                assert!(snapshot.nodes.iter().all(|n| n.balance.is_none()));
            } else if debug {
                assert!(snapshot.nodes.iter().any(|n| n.balance.is_some()));
            }
            layer.prepare(&scene, &camera, size, "1900-01-01", &[]);
            let projected = layer.revision;
            let nodes = layer.snapshot().unwrap().nodes.as_ptr();
            assert!(!layer.update(&world, debug, commodity, 0));
            layer.prepare(&scene, &camera, size, "1900-01-01", &[]);
            assert_eq!(layer.snapshot().unwrap().nodes.as_ptr(), nodes);
            assert_eq!(layer.revision, projected);
        }
    }

    #[test]
    fn logistics_frontend_station_and_player_marker_share_only_the_tip() {
        let mut layer=Logistics::default();
        let marker=[948.,511.,24.,31.];
        layer.dots.push(("berlin".into(),Vec2::new(960.,540.),8.));
        for cursor in [[960.,540.],[965.,536.]] {
            assert!(crate::lobby::contains(marker,cursor));
            assert_eq!(layer.node_at(cursor),Some("berlin"));
            assert!(matches!(layer.pick(cursor),Some(ObjectId::Node(id)) if id=="berlin"));
        }
        for cursor in [[960.,523.],[949.,540.]] {
            assert!(crate::lobby::contains(marker,cursor));
            assert_eq!(layer.node_at(cursor),None);
        }
        layer.dots.clear();
        assert_eq!(layer.node_at([960.,540.]),None);
    }

    #[test]
    fn logistics_frontend_selected_strokes_and_corners_fade_with_network() {
        let mut layer = Logistics::default();
        layer.paths.push(VisiblePath {
            id: "rail".into(), fragments: vec![(Vec2::ZERO, Vec2::X * 40.)], dash_strokes: None,
        });
        layer.dots.push(("port".into(), Vec2::ZERO, 4.));
        let size = [1280, 720];
        for scale in [5000., 3500., 2300., 2000.] {
            let mut camera = Camera::new(size);
            camera.mpp = scale / crate::camera::SCALE_TARGET_PIXELS;
            let alpha = logistics_opacity(camera.mpp);
            layer.projection = Some((camera, size, "1900-01-01".into(), Vec::new()));
            for target in [ObjectId::Segment("rail".into()), ObjectId::Node("port".into())] {
                layer.highlight(Some(&target));
                let mesh = &layer.dynamic;
                assert_eq!(mesh.vertices.is_empty(), alpha <= 0.01);
                let expected = (f64::from(SELECTED[3]) * alpha).round() as u8;
                assert!(mesh.vertices.iter().all(|v| v.color[3] == expected));
            }
        }
    }

    #[test]
    fn logistics_frontend_visible_strokes_and_scale_handoff() {
        let mut layer = Logistics::default();
        layer.paths.push(VisiblePath {
            id: "lane".into(),
            fragments: vec![(Vec2::ZERO, Vec2::X*40.)],
            dash_strokes: Some(vec![(Vec2::ZERO,Vec2::X*10.),(Vec2::X*30.,Vec2::X*40.)]),
        });
        assert!(matches!(layer.pick([5.,1.]), Some(ObjectId::Segment(id)) if id == "lane"));
        assert!(layer.pick([20.,0.]).is_none());
        assert!(layer.pick([f64::NAN,0.]).is_none());
        layer.dots.push(("port".into(),Vec2::X*5.,4.));
        assert!(matches!(layer.pick([5.,1.]), Some(ObjectId::Node(id)) if id == "port"));
        let scale = crate::camera::SCALE_TARGET_PIXELS;
        assert_eq!(logistics_opacity(crate::camera::MIN_MPP),0.);
        assert!((0.0..1.0).contains(&logistics_opacity(3500./scale)));
        assert_eq!(logistics_opacity(5000./scale),1.);
    }

    #[test]
    fn logistics_frontend_bookings_do_not_move_vehicles() {
        let mut load = DirectionalLoad::default();
        load.add(true,0,120);
        assert_eq!(load.total(),0);
        load.add(true,3,0);
        load.add(false,2,30);
        assert_eq!(load.moving,[2,3]);
        assert_eq!(load.total(),5);
    }
}
