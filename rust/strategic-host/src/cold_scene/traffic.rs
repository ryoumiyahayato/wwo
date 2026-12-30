//! Routes are the historical map's generalized corridor references, not
//! surveys or simulation orders. No A-to-B shortcut for an unmapped service.
use super::*;
use serde::Deserialize;
use std::time::Instant;
use wwo_map_lab::transport::TransportMode;

pub(crate) const MAX_MPP: f64 = placement::MAX_MPP;
const SEA_SCALE: f64 = 3.5;
// Live hull tint in instances.wgsl. Consignment models bypass visit_span.
const SERVICE_HULL: u32 = 2;
const SERVICE_LINER: u32 = 4;
const LINER_WAKE: u32 = 5;
const TRAIN_SCALE: f64 = 8.;

// Only adjust a visible scheduled liner. Keep its world-space keel, bow and
// stern fixed. Unloaded coastal cells cannot authorise a larger silhouette.
pub(super) fn liner_matrix(
    pose: Pose,
    matrix: &mut Matrix,
    mpp: f64,
    water: &impl Fn(Geo) -> Option<bool>,
) -> bool {
    let [across, upright, along, _] = &mut matrix.0;
    if pose.pigment == SERVICE_LINER {
        let half = pose.asset.extent().x * pose.scale;
        let width = (53. + 0.78 * mpp).min(122.);
        if width > half && consignments::afloat_width(pose, width, water) {
            let factor = width / half;
            for v in &mut across[..3] { *v *= factor as f32; }
            for v in &mut upright[..3] { *v *= factor.sqrt() as f32; }
        }
    } else if pose.pigment == LINER_WAKE {
        // The extra wash stays inside the turnaround margin
        // (367.5 m to stern + 200 m). Check the entire enlarged strip.
        let extent = pose.asset.extent() * pose.scale;
        // The flat wash carries relative stern speed in its vertical scale.
        let width = (42. + 0.65 * mpp).min(107.) * pose.roof.sqrt();
        let wash = Pose { scale: pose.scale * (200. * pose.roof / extent.z), ..pose };
        if !consignments::afloat_width(wash, width, water) { return false; }
        for v in &mut across[..3] { *v *= (width / extent.x) as f32; }
        for v in &mut along[..3] { *v *= (wash.scale / pose.scale) as f32; }
    }
    true
}

// Presentation of already published world steps. No extrapolation, no tick
// source of its own. Host commits a sample only after presenting the frame.
#[derive(Clone, Copy, Default)]
pub(crate) struct Motion {
    target: Option<f64>,
    from: f64,
    started: Option<Instant>,
    step_deadline: Option<Instant>,
    held_since: Option<Instant>,
    pub(crate) minute: f64,
    pub(crate) visible: bool,
}

impl Motion {
    pub(crate) fn pending(&self) -> bool {
        self.visible && self.started.is_some()
    }

    pub(crate) fn advance_published(&mut self, now: Instant, paused: bool) {
        if let Some(target) = self.target {
            self.sample_traffic(now, target, paused, false, true, || false);
        }
    }

    fn interval() -> f64 {
        #[cfg(windows)]
        { crate::desktop_start::TICK_INTERVAL.as_secs_f64() }
        #[cfg(not(windows))]
        { 0.25 }
    }

    // Cadence only. A speed change must not strand the tail of a larger
    // published step. No part of this estimate advances the sampled time.
    pub(crate) fn glyph_interval(&self, pixels_per_minute: f64, speed: u32, reduced: bool) -> Option<std::time::Duration> {
        let active = if self.started.is_some() { self.target? - self.from } else { 0. };
        let pixels = pixels_per_minute * active.max(15. * f64::from(speed));
        if !pixels.is_finite() || pixels < 1. { return None; }
        let budget = (pixels / 1.5).ceil().min(8.);
        let draws = (budget - if reduced { 1. } else { 0. }).max(2.);
        Some(std::time::Duration::from_secs_f64(Self::interval() / draws))
    }

    pub(crate) fn sample_traffic(&mut self, now: Instant, minute: f64, paused: bool,
        normal: bool, borrowed: bool, same_load: impl FnOnce() -> bool) {
        let mut prior = *self;
        let previous = self.target;
        self.sample(now, minute, paused);
        if !normal || paused || !self.visible {
            self.step_deadline = None;
            self.held_since = None;
        } else if previous != Some(minute) {
            let held = self.held_since.take();
            let deadline = self.step_deadline.take();
            let Some(last) = previous.filter(|last| minute - *last == 15.) else { return; };
            self.step_deadline = Some(now + std::time::Duration::from_secs_f64(Self::interval()));
            if deadline.is_some_and(|at| now < at) && prior.started.is_some() {
                // The next publication arrived before the old curve ended.
                // Sample it at this draw, then absorb at most one 30 Hz
                // frame of unfinished motion over the new step.
                if same_load() {
                    let prior_minute = prior.minute;
                    prior.sample(now, last, false);
                    let limit = 15. * (1. / 30.) / Self::interval();
                    self.from = prior.minute.max(prior_minute).max(last - limit).min(last);
                    self.minute = self.from;
                }
                return;
            }
            // The last paint can miss the endpoint by a fraction of a frame.
            // Count only actual overrun of a presented step, and only after
            // the next publication confirms the same visible load. Otherwise
            // retain the original non-borrowed, painted-endpoint rule.
            let end = deadline.filter(|&at| now > at && same_load())
                .or(if borrowed { None } else { held });
            if let Some(end) = end {
                let elapsed = now.saturating_duration_since(end).as_secs_f64().min(1. / 30.);
                self.from += (minute - self.from) * (elapsed / Self::interval()).min(1.);
                self.minute = self.from;
            }
        } else if self.step_deadline.is_some() && self.started.is_none() {
            // Only the first frame actually sampled at the endpoint counts.
            // Like the pose itself this time survives only a successful draw.
            self.held_since.get_or_insert(now);
        }
    }

    pub(crate) fn sample(&mut self, now: Instant, minute: f64, paused: bool) {
        let previous = self.target.replace(minute);
        // A pause can reach the UI before the in-flight tick returns.
        // Resolve both publications exactly, including a second paused tick.
        if paused || previous.is_none_or(|last| minute < last || minute - last > 60.)
            || (!self.visible && previous != Some(minute))
        {
            self.minute = minute;
            self.started = None;
            return;
        }
        if previous != Some(minute) {
            // Never accumulate lag across short or delayed worker handoffs.
            self.minute = previous.unwrap();
            self.from = self.minute;
            self.started = Some(now);
            return;
        }
        if let Some(start) = self.started {
            let t = (now.saturating_duration_since(start).as_secs_f64() / Self::interval()).min(1.);
            self.minute = self.from + (minute - self.from) * t;
            if t >= 1. { self.started = None; }
        }
    }
}

#[derive(Deserialize)]
struct NetworkGeometry {
    rail_via: BTreeMap<String, Vec<Geo>>,
    river_via: BTreeMap<String, Vec<Geo>>,
}
#[derive(Deserialize)]
struct Rail {
    id: String,
    origin_point: Geo,
    destination_point: Geo,
}
#[derive(Deserialize)]
struct Tables {
    maritime_field_order: Vec<String>,
    maritime_rows: Vec<Vec<Value>>,
}
#[derive(Deserialize)]
struct Sea {
    via: Vec<Geo>,
    origin_approach: Option<Vec<Geo>>,
    destination_approach: Option<Vec<Geo>>,
}
#[derive(Deserialize)]
struct Shipping {
    routes: BTreeMap<String, Sea>,
    port_approaches: BTreeMap<String, Vec<Geo>>,
}

#[derive(Default)]
pub(super) struct Axes {
    // Chord segments in ECEF avoid longitude seam errors in axis selection.
    rails: Vec<(DVec3, DVec3)>,
    roads: Vec<(DVec3, DVec3)>,
    rivers: Vec<(DVec3, DVec3)>,
}
impl Axes {
    pub(super) fn lines(&self) -> impl Iterator<Item = ((DVec3, DVec3), bool)> + '_ {
        self.rails
            .iter()
            .map(|&line| (line, true))
            .chain(self.roads.iter().map(|&line| (line, false)))
    }

    #[cfg(test)]
    pub(super) fn nearest(&self, p: Geo) -> (Option<DVec2>, Option<DVec2>) {
        let [east, north, up] = camera::frame(p).map(DVec3::from_array);
        let nearest = |lines: &[(DVec3, DVec3)], distance: f64| {
            let mut best = (distance / EARTH).powi(2);
            let mut result = None;
            for &(start, delta) in lines {
                let t = ((up - start).dot(delta) / delta.length_squared()).clamp(0., 1.);
                let d = (start + t * delta).distance_squared(up);
                if d < best {
                    best = d;
                    result = DVec2::new(east.dot(delta), north.dot(delta)).try_normalize();
                }
            }
            result
        };
        (nearest(&self.rails, 6000.), nearest(&self.rivers, 4000.))
    }
}
fn edges(points: &[Geo]) -> impl Iterator<Item = (DVec3, DVec3)> + '_ {
    points.windows(2).filter(|w| w[0] != w[1]).map(|w| {
        let start = radial(w[0]);
        (start, radial(w[1]) - start)
    })
}

#[derive(Default)]
pub(super) struct Routes {
    pub(super) axes: Axes,
    pub(super) rails: BTreeMap<String, Vec<Geo>>,
    pub(super) rivers: BTreeMap<String, Vec<Geo>>,
    pub(super) sea: BTreeMap<String, Vec<Geo>>,
}

impl Routes {
    pub(super) fn opening(network: &TransportNetwork) -> io::Result<Self> {
        let geometry: NetworkGeometry = serde_json::from_slice(include_bytes!(
            "../../../../data/alpha/historical_transport_network_1900/network_geometry.json"
        ))?;
        let rail: Vec<Rail> = serde_json::from_slice(include_bytes!(
            "../../../../data/alpha/historical_transport_network_1900/named_rail.json"
        ))?;
        let tables: Tables = serde_json::from_slice(include_bytes!(
            "../../../../data/alpha/historical_transport_network_1900/transport_compact.json"
        ))?;
        let shipping: Shipping = serde_json::from_slice(include_bytes!(
            "../../../../tools/world_map/wave1_c_shipping_audit_data.json"
        ))?;
        let mut out = Routes::default();
        for road in network
            .segments()
            .filter(|e| e.mode == TransportMode::Road && !e.prototype_only)
        {
            if let (Some(a), Some(b)) = (
                network.node_coordinates(&road.from),
                network.node_coordinates(&road.to),
            ) {
                out.axes.roads.extend(edges(&[a, b]));
            }
        }
        for row in rail {
            let Some(edge) = network
                .segment(&row.id)
                .filter(|e| e.mode == TransportMode::Rail && !e.prototype_only)
            else {
                continue;
            };
            let Some(via) = geometry.rail_via.get(&row.id) else {
                continue;
            };
            let mut path = vec![row.origin_point];
            path.extend_from_slice(via);
            path.push(row.destination_point);
            out.axes.rails.extend(edges(&path));
            out.rails.insert(edge.id.clone(), path);
        }
        for (id, mut path) in geometry.river_via {
            let Some(edge) = network
                .segment(&id)
                .filter(|e| e.mode == TransportMode::InlandWaterway)
            else {
                continue;
            };
            if let Some(a) = network.node_coordinates(&edge.from) {
                path.insert(0, a)
            }
            if let Some(b) = network.node_coordinates(&edge.to) {
                path.push(b)
            }
            out.axes.rivers.extend(edges(&path));
            out.rivers.insert(edge.id.clone(), path);
        }

        // Same ordering as tools/world_map/audit_wave1_c_shipping.route_path.
        // A service may have a legacy alias; use the canonical edge for live access.
        for row in &tables.maritime_rows {
            let value = |key: &str| {
                tables
                    .maritime_field_order
                    .iter()
                    .position(|s| s == key)
                    .and_then(|i| row.get(i))
                    .and_then(Value::as_str)
                    .ok_or_else(|| invalid(key))
            };
            let id = value("corridor_id")?;
            let Some(edge) = network
                .segment(id)
                .filter(|e| e.mode == TransportMode::Shipping && !e.prototype_only)
            else {
                continue;
            };
            let Some(route) = shipping.routes.get(id) else {
                continue;
            };
            let from = value("origin_port")?;
            let to = value("destination_port")?;
            let mut path = Vec::new();
            let mut a = network.node_coordinates(&edge.from);
            let mut b = network.node_coordinates(&edge.to);
            let head = route
                .origin_approach
                .as_ref()
                .or_else(|| shipping.port_approaches.get(from));
            let tail = route
                .destination_approach
                .as_ref()
                .or_else(|| shipping.port_approaches.get(to));
            // An alias can be listed in reverse order.
            if let (Some(x), Some(y), Some(first)) =
                (a, b, head.and_then(|v| v.first()).or(route.via.first()))
            {
                if radial(y).distance(radial(*first)) < radial(x).distance(radial(*first)) {
                    std::mem::swap(&mut a, &mut b)
                }
            }
            path.extend(a);
            if let Some(v) = head {
                path.extend_from_slice(v)
            }
            path.extend_from_slice(&route.via);
            if let Some(v) = tail {
                path.extend(v.iter().rev().copied())
            }
            path.extend(b);
            path.dedup();
            if path.len() >= 2 {
                out.sea.entry(edge.id.clone()).or_insert(path);
            }
        }
        Ok(out)
    }
}

#[derive(Clone, Copy)]
struct Leg {
    start: Geo,
    delta: Geo,
    s: f64,
    length: f64,
    height: f64,
}
impl Leg {
    fn new(a: Geo, b: Geo, s: f64) -> Self {
        let dx = (b[0] - a[0] + 180.).rem_euclid(360.) - 180.;
        let dy = b[1] - a[1];
        let length = EARTH
            * (dx.to_radians() * ((b[1] + a[1]) * 0.5).to_radians().cos()).hypot(dy.to_radians());
        Self {
            start: a,
            delta: [dx, dy],
            s,
            length,
            height: 0.,
        }
    }
    fn at(self, d: f64) -> Geo {
        let t = ((d - self.s) / self.length).clamp(0., 1.);
        [
            (self.start[0] + self.delta[0] * t + 180.).rem_euclid(360.) - 180.,
            self.start[1] + self.delta[1] * t,
        ]
    }
    fn tangent(self, p: Geo) -> DVec2 {
        DVec2::new(self.delta[0] * p[1].to_radians().cos(), self.delta[1]).normalize()
    }
}

pub(super) struct Track {
    legs: Vec<Leg>,
    pub(super) length: f64,
}
impl Track {
    pub(super) fn new(points: &[Geo]) -> Self {
        let mut track = Self {
            legs: Vec::new(),
            length: 0.,
        };
        track.extend(points, 0.);
        track
    }
    pub(super) fn extend(&mut self, points: &[Geo], height: f64) {
        for w in points.windows(2) {
            let mut leg = Leg::new(w[0], w[1], self.length);
            if leg.length < 0.01 {
                continue;
            }
            leg.height = height;
            self.length += leg.length;
            self.legs.push(leg);
        }
    }
    pub(super) fn height(&self, s: f64) -> f64 {
        let i = self
            .legs
            .partition_point(|l| l.s + l.length < s)
            .min(self.legs.len() - 1);
        let l = self.legs[i];
        if l.height > 0. {
            return l.height;
        }
        // Ease onto and off the deck along the last 160 m of each approach.
        let ramp = |distance: f64| 1. - camera::smooth(0., 160., distance);
        let before = i
            .checked_sub(1)
            .map_or(0., |j| self.legs[j].height * ramp(s - l.s));
        before.max(
            self.legs
                .get(i + 1)
                .map_or(0., |next| next.height * ramp(next.s - s)),
        )
    }
    pub(super) fn sample(&self, s: f64) -> (DVec3, DVec3) {
        let i = self
            .legs
            .partition_point(|l| l.s + l.length < s)
            .min(self.legs.len() - 1);
        let leg = self.legs[i];
        let p = leg.at(s);
        let dir = leg.tangent(p);
        let [east, north, up] = camera::frame(p).map(DVec3::from_array);
        (up, dir.x * east + dir.y * north)
    }

    // The scheduled steam kit is one rigid mesh. Aim it along the rail
    // under its two ends, keeping the pivot on the original centre sample.
    fn rail_heading(&self, s: f64, extent: DVec3, up: DVec3, tangent: DVec3) -> DVec3 {
        let mut half = extent.z.min(s).min(self.length - s);
        if half < 0.01 { return tangent; }
        let first = self.legs.partition_point(|l| l.s + l.length <= s - half);
        let end = self.legs.partition_point(|l| l.s < s + half);
        if end <= first + 1 { return tangent; }

        // rail_paths already splits unbridged gaps. Shorten both arms
        // equally at a deck, discontinuity or bend too tight for window().
        let (mut left, mut right) = (first, end);
        for i in first + 1..end {
            let (a, b) = (self.legs[i - 1], self.legs[i]);
            if a.height != b.height
                || Leg::new(a.at(b.s), b.start, 0.).length >= 0.01
                || a.tangent(b.start).dot(b.tangent(b.start)) < 0.94
            {
                half = half.min((b.s - s).abs());
                if b.s >= s {
                    right = i;
                    break;
                }
                left = i;
            }
        }
        let arms = &self.legs[left..right];
        if arms.len() < 2 || half < 0.01 { return tangent; }
        let back = arms.partition_point(|l| l.s + l.length <= s - half);
        let past_front = arms.partition_point(|l| l.s < s + half);
        if past_front <= back + 1 { return tangent; }
        let chord = radial(arms[past_front - 1].at(s + half)) - radial(arms[back].at(s - half));
        let along = chord.dot(tangent);
        if along <= 0. { return tangent; }
        // Project into the centre tangent plane. Even on a compound bend
        // neither end may swing more than one unexpanded half-width.
        let side = up.cross(tangent);
        let limit = extent.x / extent.z;
        let slope = (chord.dot(side) / along).clamp(-limit, limit);
        (tangent + side * slope).normalize()
    }

    // Bound startup I/O even for transoceanic services. Clip to an actual
    // sub-arc, never connect separated clear segments over a peninsula.
    pub(super) fn window(
        &self,
        center: f64,
        half: f64,
        sea: bool,
        water: &dyn Surface,
        free: impl Fn(DVec3, f64) -> bool,
    ) -> io::Result<Option<Self>> {
        let lo = (center - half).max(0.);
        let hi = (center + half).min(self.length);
        let mut points = Vec::new();
        let mut last: Option<DVec2> = None;
        for leg in &self.legs {
            if leg.s + leg.length <= lo || leg.s >= hi {
                continue;
            }
            let a = leg.at(lo);
            let b = leg.at(hi);
            let dir = leg.tangent(a);
            if last.is_some_and(|prev| prev.dot(dir) < 0.94) {
                return Ok(None);
            }
            last = Some(dir);
            if points.is_empty() {
                points.push(a)
            }
            points.push(b);
            let clearance = if sea { 50. } else { 16. };
            for offset in [0., clearance, -clearance] {
                let side = dir.perp() * offset;
                if !water.clear(shifted(a, side), shifted(b, side), sea)? {
                    return Ok(None);
                }
            }
            let n = ((hi.min(leg.s + leg.length) - lo.max(leg.s)) / 300.).ceil() as u32;
            for k in 0..=n {
                let t = f64::from(k) / f64::from(n.max(1));
                let s = lo.max(leg.s) * (1. - t) + hi.min(leg.s + leg.length) * t;
                if !free(radial(leg.at(s)), clearance + 160.) {
                    return Ok(None);
                }
            }
        }
        let track = Self::new(&points);
        Ok((track.length >= 2200.).then_some(track))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Car {
    asset: Asset,
    front: f64,
    rear: f64,
}
#[derive(Clone, Copy)]
pub(super) enum Consist {
    Ship {
        hull: Asset,
        wake: Asset,
        stern: f64,
        wake_scale: f64,
        lift: f64,
    },
    Train([Car; 5]),
    Kit {
        asset: Asset,
        water: bool,
        scale: f64,
    },
}

impl Consist {
    pub(super) fn new(catalog: &Catalog, sea: bool, n: usize) -> io::Result<Self> {
        if sea {
            let name = [
                "cargo_steamer_1900",
                "ocean_liner_1900",
                "traditional_sail_junk_1900",
                "predreadnought_battleship_1900",
            ][n % 4];
            let hull = catalog.get(name)?;
            let meta = &catalog.0[name].1["wake_instance"];
            let wake = catalog.get(meta["asset"].as_str().ok_or_else(|| invalid(name))?)?;
            Ok(Self::Ship {
                hull,
                wake,
                stern: meta["local_translation_m"][2]
                    .as_f64()
                    .ok_or_else(|| invalid(name))?,
                wake_scale: meta["uniform_scale"]
                    .as_f64()
                    .ok_or_else(|| invalid(name))?,
                lift: meta["surface_offset_m"]
                    .as_f64()
                    .ok_or_else(|| invalid(name))?,
            })
        } else {
            let car = |name: &str| -> io::Result<Car> {
                let asset = catalog.get(name)?;
                let c = &catalog.0[name].1["couplers"];
                let front = c["front"][2].as_f64().ok_or_else(|| invalid(name))?;
                let rear = -c["rear"][2].as_f64().ok_or_else(|| invalid(name))?;
                if front <= 0. || rear <= 0. {
                    return Err(invalid(name));
                }
                Ok(Car { asset, front, rear })
            };
            let engine = car("steam_locomotive_1900")?;
            let coal = car("freight_coal_car_1900")?;
            let boxcar = car("freight_boxcar_1900")?;
            Ok(Self::Train([engine, coal, boxcar, boxcar, coal]))
        }
    }

    // Simulation-owned clock: a frozen phase yields identical transforms
    // even if the camera moves. Turn the entire consist at its end margins.
    fn on_water(&self) -> bool {
        matches!(self, Self::Ship { .. } | Self::Kit { water: true, .. })
    }

    #[cfg(test)]
    pub(super) fn visit(&self, track: &Track, clock: f64, phase: f64, emit: impl FnMut(Pose)) {
        self.visit_span(track, clock, phase, (0, 1), true, &[None; 2], emit);
    }

    fn visit_span(
        &self,
        track: &Track,
        clock: f64,
        phase: f64,
        (slot, count): (usize, usize),
        scheduled: bool,
        turns: &[Option<LinerTurn>; 2],
        mut emit: impl FnMut(Pose),
    ) {
        let span = track.length / count as f64;
        let distance = span - 1200.;
        let speed = if self.on_water() { 38. } else { 74. };
        let u = (phase * distance * 2. + clock * speed).rem_euclid(2. * distance);
        let sign = if u < distance { 1. } else { -1. };
        let mut s = span * slot as f64 + 600. + distance - (distance - u).abs();
        let (mut pivot, tangent) = track.sample(s);
        match *self {
            Self::Kit { asset, scale, water } => {
                let tangent = if scheduled && !water {
                    track.rail_heading(s, asset.extent() * scale, pivot, tangent)
                } else {
                    tangent
                };
                emit(Pose {
                    asset,
                    up: pivot,
                    forward: tangent * sign,
                    scale,
                    lift: track.height(s),
                    roof: 1.,
                    pigment: if water { 0 } else { LOCOMOTIVE },
                    limit_mpp: MAX_MPP,
                });
            }
            Self::Ship {
                hull,
                wake,
                stern,
                wake_scale,
                lift,
            } => {
                let mut forward = tangent * sign;
                let mut wash_forward = forward;
                let mut wash_speed = 1.;
                if scheduled {
                    // Signed distance in the original repeating clock, including
                    // the wrap at the near end. Never integrate a second clock.
                    let far = (u - distance).abs() < distance * 0.5;
                    let offset = if far { u - distance } else if u < distance { u } else { u - 2. * distance };
                    if let Some(turn) = turns[usize::from(far)].filter(|t| offset.abs() < t.run) {
                        (pivot, forward, wash_forward, wash_speed) = turn.sample(offset, stern * SEA_SCALE);
                    }
                }
                let ship = Pose {
                    asset: hull,
                    up: pivot,
                    forward,
                    scale: SEA_SCALE,
                    lift: 0.,
                    roof: 1.,
                    pigment: SERVICE_HULL,
                    limit_mpp: MAX_MPP,
                };
                emit(ship);
                emit(Pose {
                    asset: wake,
                    up: (pivot + forward * (stern * SEA_SCALE / EARTH)).normalize(),
                    forward: wash_forward,
                    roof: wash_speed,
                    scale: wake_scale * SEA_SCALE,
                    lift,
                    pigment: 0,
                    ..ship
                });
            }
            Self::Train(cars) => {
                for car in cars {
                    // Sample each rear socket on the arc. Use its chord as
                    // the rigid tangent and the previous rear as the actual
                    // front pivot so adjacent couplers coincide on bends.
                    s -= sign * (car.front + car.rear) * TRAIN_SCALE;
                    let (rear, _) = track.sample(s);
                    let direction = (pivot - rear).normalize();
                    let center =
                        (pivot - direction * (car.front * TRAIN_SCALE / EARTH)).normalize();
                    let forward = (direction - center * center.dot(direction)).normalize();
                    emit(Pose {
                        asset: car.asset,
                        up: center,
                        forward,
                        scale: TRAIN_SCALE,
                        lift: track.height(s + sign * car.rear * TRAIN_SCALE),
                        roof: 1.,
                        pigment: 0,
                        limit_mpp: MAX_MPP,
                    });
                    pivot = (center - forward * (car.rear * TRAIN_SCALE / EARTH)).normalize();
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct LinerTurn {
    entry: DVec3,
    along: DVec3,
    run: f64,
}

impl LinerTurn {
    fn sample(self, offset: f64, stern: f64) -> (DVec3, DVec3, DVec3, f64) {
        // A symmetric loop in the entry tangent plane. At t = +/-1 both
        // offsets and accelerations vanish, velocity is +/- cruise along
        // the route. At t = 0 the lateral velocity keeps the bow turning.
        let t = offset / self.run;
        let q = 1. - t * t;
        let side = self.entry.cross(self.along);
        let x = q * (0.5 + 0.125 * q);
        let y = 0.65 * t * q.powi(3);
        let up = (self.entry + (self.along * x + side * y) * (self.run / EARTH)).normalize();
        let vx = -t * (1. + 0.5 * q);
        let vy = 0.65 * q * q * (7. * q - 6.);
        let ax = -1.5 * q;
        let ay = -3.9 * t * q * (7. * q - 4.);
        let v = self.along * vx + side * vy;
        let bow = (v - up * up.dot(v)).normalize();
        // The stern swings opposite the bow. Use its velocity, not the
        // incoming course, to orient and size the two foam strips.
        let speed = vx.hypot(vy);
        let yaw = (vx * ay - vy * ax) / (self.run * speed * speed);
        let aft = bow * speed + up.cross(bow) * (stern * yaw);
        (up, bow, aft.normalize(), aft.length().min(1.))
    }
}

struct Actor {
    turns: [Option<LinerTurn>; 2],
    route: String,
    path: Track,
    body: Consist,
    phase: f64,
    elapsed: f64,
    active: usize,
    carrying_freight: bool,
}
pub(super) struct Traffic(Vec<Actor>, f64, Consist, GpuMeshId);

impl Traffic {
    // After final infill, certify each end independently. A short or bent
    // approach retains the original service rather than cutting the route.
    pub(super) fn prepare_liner_turns(&mut self, water: &WaterGeometry, plan: &placement::Plan) -> io::Result<()> {
        for actor in &mut self.0 {
            let Consist::Ship { hull, stern, .. } = actor.body else { continue };
            if hull.id != self.3 { continue; }
            let size = hull.extent() * SEA_SCALE;
            // Eight hull lengths per approach leave room for the tightest
            // part of the loop without shortening it on a confined route.
            let run = 16. * size.z;
            if actor.path.length - 1200. <= 2. * run { continue; }
            let hull_radius = size.z.hypot(size.x.max(122.));
            let wash_radius = stern.abs() * SEA_SCALE + 200_f64.hypot(107.);
            // x in [0,5/8], |y| <= 0.65 / sqrt(7) * (6/7)^3.
            // Bound the entire loop about x=5/16 plus the longest rotating
            // attachment, including the maximum presentation enlargement.
            let radius = 0.36 * run + hull_radius.max(wash_radius);
            for (i, sign) in [1., -1.].into_iter().enumerate() {
                let end = if i == 0 { 600. } else { actor.path.length - 600. };
                let (entry, tangent) = actor.path.sample(end + sign * run);
                let along = -sign * tangent;
                let ahead = |fraction: f64| (entry + along * (fraction * run / EARTH)).normalize();
                if ahead(1.).distance(actor.path.sample(end).0) * EARTH > size.x { continue; }
                let center = ahead(0.3125);
                if !plan.vacant(center, radius) || plan.crossings.models.iter().any(|span| {
                    let e = span.asset.extent() * span.scale;
                    center.distance(span.up) * EARTH <= radius + e.x.hypot(e.z)
                }) {
                    continue;
                }
                if water.open_sea_cap(camera::geographic(center.to_array()), radius / EARTH)? {
                    actor.turns[i] = Some(LinerTurn { entry, along, run });
                }
            }
        }
        Ok(())
    }

    pub(super) fn build(
        catalog: &Catalog,
        water: &dyn Surface,
        routes: Routes,
        plan: &placement::Plan,
    ) -> io::Result<Self> {
        let mut actors = Vec::new();
        // One in four scheduled trains starts at a terminal. The other
        // services use the longest continuous stretch of their corridor.
        let departures = routes.rails.keys().step_by(8).map(String::as_str).collect();
        let mut rails = plan.crossings.rail_paths(&plan.ground.1, &departures);
        for (mode, paths) in [
            (TransportMode::Shipping, routes.sea),
            (TransportMode::Rail, routes.rails),
            (TransportMode::InlandWaterway, routes.rivers),
        ] {
            let sea = mode != TransportMode::Rail;
            for (i, (id, coords)) in paths.into_iter().enumerate() {
                let phase = f64::from(seed(&id)) / f64::from(u32::MAX);
                if !sea && !plan.ground.1.is_empty() {
                    // Rail geometry is shared with the rendered, trimmed P77 roadbed.
                    if let Some(path) = rails.remove(id.as_str()) {
                        // Leave room for the engine on either side of the turnaround.
                        let phase = if i % 8 == 0 {
                            phase * (750. / (path.length - 1200.)).min(0.5)
                        } else {
                            phase
                        };
                        let body = if i % 2 == 0 {
                            Consist::Kit {
                                asset: catalog.get("unit_steam_train")?,
                                water: false,
                                scale: 60.,
                            }
                        } else {
                            Consist::new(catalog, false, i)?
                        };
                        actors.push(Actor {
                            turns: [None; 2],
                            route: id,
                            path,
                            body,
                            carrying_freight: false,
                            phase,
                            elapsed: 0.,
                            active: 0,
                        });
                    }
                    continue;
                }
                let path = Track::new(&coords);
                let half = if sea { 15_000. } else { 7_500. };
                // On narrow, curved approaches try shorter stretches before
                // omitting the service. Every candidate still needs clearance.
                let windows = [0.3 + phase * 0.4, 0.18, 0.82]
                    .into_iter()
                    .map(|t| (path.length * t, half))
                    .chain((0..12).map(|i| (path.length * (f64::from(i) + 0.5) / 12., 1800.)));
                for (center, half) in windows {
                    if let Some(track) =
                        path.window(center, half, sea, water, |p, r| plan.vacant(p, r))?
                    {
                        actors.push(Actor {
                            turns: [None; 2],
                            route: id,
                            path: track,
                            body: match mode {
                                TransportMode::InlandWaterway => Consist::Kit {
                                    asset: catalog.get("unit_river_barge")?,
                                    water: true,
                                    scale: 12.,
                                },
                                TransportMode::Rail if i % 2 == 0 => Consist::Kit {
                                    asset: catalog.get("unit_steam_train")?,
                                    water: false,
                                    scale: 15.,
                                },
                                TransportMode::Shipping if i % 2 == 0 => Consist::Kit {
                                    asset: catalog.get("unit_cargo_steamer")?,
                                    water: true,
                                    scale: 18.,
                                },
                                // Scheduled civilian liners share the sea
                                // lanes with steamers, never with warships.
                                TransportMode::Shipping => Consist::new(catalog, true, 1)?,
                                _ => Consist::new(catalog, false, i / 2)?,
                            },
                            carrying_freight: false,
                            phase,
                            elapsed: 0.,
                            active: 0,
                        });
                        break;
                    }
                }
            }
        }
        Ok(Self(actors, 0., Consist::new(catalog, true, 0)?, catalog.get("ocean_liner_1900")?.id))
    }
    #[cfg(test)]
    pub(super) fn catalogue(&self, mut count: impl FnMut(Pose)) {
        for a in &self.0 {
            a.body.visit(&a.path, 0., a.phase, &mut count);
        }
    }

    pub(super) fn clear(&mut self, clock: f64) {
        self.1 = clock;
        for actor in &mut self.0 {
            actor.active = 0;
        }
    }

    pub(super) fn seconds(&self) -> f64 { self.1 }

    pub(super) fn counts(&self) -> (usize, usize) {
        let mut counts = (0, 0);
        for actor in &self.0 {
            if actor.body.on_water() {
                counts.0 += actor.active;
            } else {
                counts.1 += actor.active;
            }
        }
        counts
    }

    fn instance_count(&self, count: impl Fn(&Actor) -> usize) -> usize {
        self.0
            .iter()
            .map(|a| {
                count(a)
                    * match a.body {
                        Consist::Kit { .. } => 1,
                        Consist::Ship { .. } => 2,
                        Consist::Train(_) => 5,
                    }
            })
            .sum()
    }
    pub(super) fn instances(&self) -> usize {
        self.instance_count(|a| a.active)
    }
    pub(super) fn max_instances(&self) -> usize {
        self.instance_count(Actor::capacity)
    }
    #[cfg(test)]
    pub(super) fn paths(&self) -> impl Iterator<Item = (&str, bool, &Track)> {
        self.0
            .iter()
            .map(|actor| (actor.route.as_str(), actor.body.on_water(), &actor.path))
    }
    #[cfg(test)]
    pub(super) fn visit(
        &mut self,
        clock: f64,
        network: &dyn corridors::CorridorState,
        emit: impl FnMut(Pose),
    ) {
        self.visit_services(clock, network, false, emit);
    }
    // A daily worker temporarily owns the live network. Reproject the last
    // published services at the current camera without inventing new flow.
    pub(super) fn visit_published(&mut self, clock: f64, mut emit: impl FnMut(Pose)) {
        self.1 = clock;
        for actor in &mut self.0 {
            if !actor.carrying_freight { actor.elapsed = clock; }
            actor.visit_active(&self.2, self.3, &mut emit);
        }
    }

    pub(super) fn visit_services(
        &mut self,
        clock: f64,
        network: &dyn corridors::CorridorState,
        opening: bool,
        mut emit: impl FnMut(Pose),
    ) {
        let dt = (clock - self.1).max(0.);
        self.1 = clock;
        for actor in &mut self.0 {
            let mut flow = network.flow(&actor.route);
            actor.carrying_freight = flow.count > 0;
            // The 123 scheduled kit trains and civilian shipping are map
            // services. Freight adds density, never synthetic reservations.
            if opening
                && !flow.interrupted
                && flow.count == 0
                && (actor.body.on_water()
                    || matches!(actor.body, Consist::Kit { water: false, .. }))
            {
                flow.count = 1;
                flow.speed = 1.;
            }
            actor.active = flow.count.min(actor.capacity());
            // Scheduled services have a stable route phase even when their
            // layer was hidden. Actual loads are projected separately.
            if opening && !actor.carrying_freight {
                actor.elapsed = clock;
            } else {
                actor.elapsed += dt * flow.speed;
            }
            actor.visit_active(&self.2, self.3, &mut emit);
        }
    }
}

impl Actor {
    fn visit_active(&self, freight: &Consist, liner: GpuMeshId, emit: &mut impl FnMut(Pose)) {
        if self.active == 0 { return; }
        let vehicle = self.vehicle(freight);
        // Resolve the selected hull before tagging its own attachment.
        // Several ships use the same wake mesh, including the freighter.
        let liner_wake = match vehicle {
            Consist::Ship { hull, wake, .. } if hull.id == liner => Some(wake.id),
            _ => None,
        };
        let scheduled = !self.carrying_freight && self.active == 1;
        for slot in 0..self.active {
            let span = (slot, self.active);
            vehicle.visit_span(&self.path, self.elapsed, self.phase, span, scheduled, &self.turns, |mut pose| {
                if let Some(wake) = liner_wake {
                    if pose.asset.id == liner {
                        pose.pigment = SERVICE_LINER;
                    } else if pose.asset.id == wake {
                        pose.pigment = LINER_WAKE;
                    }
                }
                emit(pose);
            });
        }
    }

    // Both full-size hulls have their own hull-specific wake and two
    // instance slots. Keep river barges and compact kit services intact.
    fn vehicle<'a>(&'a self, freight: &'a Consist) -> &'a Consist {
        if self.carrying_freight && matches!(self.body, Consist::Ship { .. }) {
            freight
        } else {
            &self.body
        }
    }

    fn capacity(&self) -> usize {
        // Keep the original 600 m turn margins at both ends of each span.
        (self.path.length / 2200.)
            .floor()
            .min(live_traffic::MAX_ACTORS as f64) as usize
    }
}
