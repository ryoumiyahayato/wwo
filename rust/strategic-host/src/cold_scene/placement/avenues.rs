//! Local tangent-plane roads. Endpoints are shared by construction, including
//! T junctions cut into ring edges. Only finished edges reach the road index.
use super::*;

type Edge = [DVec2; 2];

fn foot([a, b]: Edge, p: DVec2) -> DVec2 {
    let v = b - a;
    a + v * ((p - a).dot(v) / v.length_squared()).clamp(0., 1.)
}

// Distance, tangent, and displacement from the closest point on the
// finished segment. Keep the foot so plots on opposite sides face in.
pub(super) fn nearest(roads: &[Edge], p: DVec2) -> (f64, DVec2, DVec2) {
    let mut best = (f64::INFINITY, DVec2::Y, DVec2::ZERO);
    for &edge in roads {
        let [a, b] = edge;
        let offset = p - foot(edge, p);
        let d = offset.length_squared();
        if d < best.0 {
            best = (d, b - a, offset);
        }
    }
    (best.0.sqrt(), best.1.normalize(), best.2)
}

// Sample both sides of the finished streets before trying a second rank.
// Clip the walk to the town even if a station approach is much longer.
pub(super) fn frontage_plots(roads: &[Edge], radius: f64, setback: f64, limit: usize) -> Vec<DVec2> {
    let mut plots = Vec::new();
    let first = 0.48 * setback + 0.41 * INNER_WIDTH + 4.;
    for depth in [first, first + 190.] {
        for &[a, b] in roads {
            let length = a.distance(b);
            if length < 1. { continue; }
            let axis = (b - a) / length;
            let foot = -a.dot(axis);
            let start = (foot - radius).max(0.);
            let end = (foot + radius).min(length);
            if start >= end { continue; }
            let count = ((end - start) / (0.82 * INNER_WIDTH)).round().max(1.) as usize;
            for i in 0..count {
                let along = start + (i as f64 + 0.5) * (end - start) / count as f64;
                for side in [-depth, depth] {
                    let d = a + axis * along + axis.perp() * side;
                    if d.length_squared() <= radius * radius {
                        plots.push(d);
                        if plots.len() >= limit { return plots; }
                    }
                }
            }
        }
    }
    plots
}

struct Site<'a> {
    origin: Geo,
    plots: Vec<DVec2>,
    max_span: f64,
    water: &'a dyn Surface,
    protected: Vec<(DVec2, f64)>,
    outskirts: Vec<(DVec2, f64)>,
}

impl Site<'_> {
    // Find the landfalls on the same shoreline used by plot placement. A
    // wet intersection is never a bridgehead. Limit the full span, including
    // islands, so that opposite lake shores do not become a city street.
    fn span(&self, [a, b]: Edge) -> io::Result<Option<Edge>> {
        let geo = |p| shifted(self.origin, p);
        if self.water.clear(geo(a), geo(b), false)? {
            return Ok(None);
        }
        let bank = |from: DVec2, to: DVec2| -> io::Result<_> {
            let mut dry = from;
            let mut wet = to;
            while dry.distance_squared(wet) > 1. {
                let mid = dry.lerp(wet, 0.5);
                if self.water.clear(geo(from), geo(mid), false)? {
                    dry = mid;
                } else {
                    wet = mid;
                }
            }
            Ok(dry)
        };
        Ok(Some([bank(a, b)?, bank(b, a)?]))
    }

    fn dry(&self, p: DVec2) -> io::Result<bool> {
        self.water.land(shifted(self.origin, p))
    }

    fn clear(&self, edge @ [a, b]: Edge) -> io::Result<bool> {
        if self
            .protected
            .iter()
            .chain(&self.outskirts)
            .any(|&(p, r)| foot(edge, p).distance_squared(p) < r * r)
            || !self.dry(a)?
            || !self.dry(b)?
        {
            return Ok(false);
        }
        Ok(self
            .span(edge)?
            .is_none_or(|[l, r]| l.distance(r) <= self.max_span))
    }

    fn populated(&self, p: DVec2, reach: f64) -> bool {
        self.plots.is_empty()
            || self
                .plots
                .iter()
                .any(|q| p.distance_squared(*q) < reach * reach)
    }

    // Walk successive dry junctions, spanning a missed intersection only
    // when the banks admit a bridge. Never jump an empty suburban block.
    fn street(
        &self,
        roads: &mut Vec<Edge>,
        points: impl Iterator<Item = DVec2>,
        reach: f64,
    ) -> io::Result<()> {
        let mut last = None;
        for p in points {
            if !self.dry(p)? {
                continue;
            }
            if let Some(q) = last {
                let edge = [q, p];
                if p != q
                    && self.populated(p.lerp(q, 0.5), reach)
                    && self.clear(edge)?
                    && !roads.iter().any(|&e| conflicts(e, edge))
                {
                    roads.push(edge);
                }
            }
            last = Some(p);
        }
        Ok(())
    }

    fn grid(&self, radius: f64, blocks: usize) -> io::Result<Vec<Edge>> {
        let streets = |axis: DVec2| {
            let (lo, hi) = bounds(self.plots.iter().map(|p| p.dot(axis)), radius);
            let count = blocks.max(((hi - lo) / 1375.).round() as usize);
            let step = (hi - lo) / count as f64;
            (0..=count)
                .map(|i| {
                    let x = lo + step * i as f64;
                    // Move the entire street to clear important buildings.
                    [0., 0.16, -0.16, 0.32, -0.32]
                        .map(|f| x + step * f)
                        .into_iter()
                        .min_by_key(|&v| {
                            self.protected
                                .iter()
                                .filter(|&&(p, r)| (p.dot(axis) - v).abs() < r)
                                .count()
                        })
                        .unwrap()
                })
                .collect::<Vec<_>>()
        };
        let mut xs = streets(DVec2::X);
        let ys = streets(DVec2::Y);
        // A sloping coast may cut most of a column off at the lake.
        // Insert shorter waterfront blocks where buildings extend past
        // the last continuous avenue.
        if blocks >= 3 {
            let mut waterfront = Vec::new();
            for pair in xs.windows(2) {
                let x = (pair[0] + pair[1]) * 0.5;
                if pair[1] - pair[0] < 1050. {
                    continue;
                }
                let mut rows = 0;
                for &y in &ys {
                    let p = DVec2::new(x, y);
                    if self.dry(p)?
                        && self.populated(p, 520.)
                        && self.dry(DVec2::new(pair[0], y))? != self.dry(DVec2::new(pair[1], y))?
                    {
                        rows += 1;
                    }
                }
                if rows >= 2 {
                    waterfront.push(x);
                }
            }
            xs.extend(waterfront);
            xs.sort_by(f64::total_cmp);
        }
        // Bend only the generated blocks. Both streets at a junction
        // share one node, and street() still checks each span against
        // the surveyed shore and protected footprints.
        let node = |x: f64, y: f64| {
            let p = DVec2::new(x, y);
            let r = radius.max(900.);
            let fringe = ((p.length() / r - 0.29) / 0.89).clamp(0., 1.);
            let district = if kit(self.origin) == "east_asia" { 1. } else { 0.51 };
            let trim = (x / r).abs().min((y / r).abs()).min(1.);
            let deflection = DVec2::new(
                (y / 1830. + x / 3600.).sin() + 0.49 * (x / 910.).cos(),
                (x / 2140. - y / 2750.).sin() - 0.41 * (y / 1360.).cos(),
            );
            // Walk the outer junctions along a shallow arc. All links at a
            // node still meet; leave the surveyed main lines untouched.
            let curve = DVec2::from_angle(0.145 * fringe * district);
            let inset = 1. - 0.27 * district * fringe * trim;
            curve.rotate(p * inset) + deflection * (51. + 268. * fringe) * district
        };
        let mut roads = Vec::new();
        for &x in &xs {
            self.street(&mut roads, ys.iter().map(|&y| node(x, y)), 1060.)?;
        }
        for &y in &ys {
            self.street(&mut roads, xs.iter().map(|&x| node(x, y)), 1060.)?;
        }
        Ok(roads)
    }

    fn radial(&self, radius: f64, heading: f64, tier: u8) -> io::Result<(DVec2, Vec<Edge>)> {
        let large = tier <= 2;
        let n: usize = [0, 20, 16, 10, 9, 9][tier as usize];
        let trunks = if tier <= 3 { 4 } else { 3 };
        let step = std::f64::consts::TAU / n as f64;
        let directions: Vec<_> = (0..n)
            .map(|i| {
                let turn = step * i as f64;
                let skew = 0.15 * (2. * turn + heading).sin() + 0.09 * (3. * turn).sin();
                DVec2::from_angle(heading + turn + skew * step)
            })
            .collect();
        let mut hub = DVec2::ZERO;
        let mut best = (false, 0);
        // Keep the inner plaza off water and landmarks, then prefer a
        // position with dry intersections around the first belt.
        let inner = if large {
            radius * 0.48
        } else {
            let (_, extent) = bounds(self.plots.iter().map(|p| p.length()), radius);
            extent * 0.82
        };
        'search: for offset in [0., 0.27, 0.54, 0.81] {
            for dir in &directions {
                let p = *dir * (offset * inner);
                if !self.dry(p)? || self.protected.iter().any(|&(v, r)| v.distance(p) < r) {
                    continue;
                }
                let mut count = 0;
                for d in &directions {
                    if self.dry(p + *d * inner)? {
                        count += 1;
                    }
                }
                if (true, count) > best {
                    hub = p;
                    best = (true, count);
                }
                if count == n {
                    break 'search;
                }
                if offset == 0. {
                    break;
                }
            }
        }
        let (_, outer) = bounds(self.plots.iter().map(|p| p.distance(hub)), radius);
        // The preview already clips house footprints to land. A plot
        // supports its own street most strongly and adjacent ones less.
        let support: Vec<_> = directions.iter().map(|&axis| {
            self.plots.iter().map(|&p| {
                let v = p - hub;
                v.dot(axis) - 0.77 * v.perp_dot(axis).abs()
            }).fold(0., f64::max).min(outer)
        }).collect();
        let belts = if large {
            1 + ((outer - inner) / 1320.).round().max(1.) as usize
        } else {
            1
        };
        let mut rims = Vec::new();
        let mut roads = Vec::new();
        for i in 0..belts {
            let t = i as f64 / (belts - 1).max(1) as f64;
            let r = inner + (outer - inner) * t;
            let rim: Vec<_> = directions.iter().enumerate().map(|(k, &axis)| {
                let reach = 0.5 * support[k]
                    + 0.25 * (support[(k+n-1)%n] + support[(k+1)%n]);
                let setback = ((outer - reach) / outer).min(0.58);
                let length = r * (1. - setback * (0.64 + t * 0.24));
                let drift = (heading + k as f64 * step * 2. + i as f64 * 1.32).sin();
                hub + axis * length + axis.perp() * drift * r.min(1550.) * 0.105
            }).collect();
            // Leave the least supported part of a suburban circuit open.
            // All remaining junctions share exactly the same corner points.
            let skip = if large { 2 + i.min(2) } else { 2 };
            let weakest = (0..n).min_by(|&a, &b| {
                let reach = |k: usize| support[k] + support[(k + skip) % n] + support[(k + skip/2) % n];
                reach(a).total_cmp(&reach(b))
            }).unwrap();
            let first = (weakest + skip) % n;
            if self.dry(rim[first])? && self.dry(rim[weakest])? {
                self.street(
                    &mut roads,
                    rim.iter().cycle().skip(first).take(n - skip + 1).copied(),
                    if i + 1 == belts && large { 720. } else { 950. },
                )?;
            } else {
                // The shore already interrupts this street. Let the usual
                // span and junction checks choose the usable portion.
                for (start, &p) in rim.iter().enumerate() {
                    if self.dry(p)? {
                        self.street(&mut roads, rim.iter().cycle().skip(start).take(n + 1).copied(), 950.)?;
                        break;
                    }
                }
            }
            rims.push(rim);
        }
        // Only primary streets reach the centre. Neighbourhood streets
        // begin on different cross streets rather than radiating from it.
        for i in 0..n {
            let primary = (0..trunks).any(|j| i == j * n / trunks);
            let first = if primary || i % 3 == 1 { 0 } else { 1 + i % 2 };
            let start = primary.then_some(hub).into_iter();
            self.street(
                &mut roads,
                start.chain(rims.iter().skip(first).map(|r| r[i])),
                1150.,
            )?;
        }
        Ok((hub, roads))
    }
}

// A few scattered farmsteads should not expand an urban block to kilometres.
fn bounds(values: impl Iterator<Item = f64>, min: f64) -> (f64, f64) {
    let mut v: Vec<_> = values.collect();
    if v.is_empty() {
        return (-min, min);
    }
    v.sort_by(f64::total_cmp);
    let tail = v.len() / 50;
    (v[tail].min(-min), v[v.len() - 1 - tail].max(min))
}

// Compare outgoing unit vectors. This covers both bends and all pairs at a junction.
fn compatible(a: DVec2, b: DVec2) -> bool {
    a.dot(b) <= 0.5 * a.length() * b.length()
}

fn conflicts([a, b]: Edge, [c, d]: Edge) -> bool {
    for (p, q) in [(a, b), (b, a)] {
        if p == c || p == d {
            return !compatible(q - p, if p == c { d - p } else { c - p });
        }
    }
    let ab = b - a;
    let cd = d - c;
    let side = |v: DVec2, w: DVec2| v.perp_dot(w);
    side(ab, c - a) * side(ab, d - a) <= 0.
        && side(cd, a - c) * side(cd, b - c) <= 0.
        && a.min(b).cmple(c.max(d)).all()
        && c.min(d).cmple(a.max(b)).all()
}

fn connect(site: &Site, roads: &mut Vec<Edge>, gate: DVec2, tangent: DVec2) -> io::Result<bool> {
    if roads.is_empty() || !site.dry(gate)? {
        return Ok(false);
    }
    if approach(site, roads, gate, tangent)? {
        return Ok(true);
    }
    // Shorelines and tight station yards can obstruct the perpendicular
    // entry. Try a short return, preserving the angle at both junctions.
    for length in [95., 240., 45., 510., 18., 900.] {
        for angle in [0., 0.8, -0.8, 1.55, -1.55, 2., -2.] {
            let pivot = gate - DVec2::from_angle(angle).rotate(tangent) * length;
            let tail = [pivot, gate];
            if !site.clear(tail)? || roads.iter().any(|&e| conflicts(e, tail)) {
                continue;
            }
            let mut trial = roads.clone();
            if approach(site, &mut trial, pivot, (gate - pivot).normalize())?
                && !trial.iter().any(|&e| conflicts(e, tail))
            {
                trial.push(tail);
                *roads = trial;
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn approach(site: &Site, roads: &mut Vec<Edge>, gate: DVec2, tangent: DVec2) -> io::Result<bool> {
    let mut choices = Vec::new();
    for (i, &edge) in roads.iter().enumerate() {
        let [a, b] = edge;
        let p = foot(edge, gate);
        let interior = p.distance(a).min(p.distance(b)) >= 0.01;
        // A projection in the middle of an edge is not yet a node.
        // Even an exact hit needs to split the host below.
        if a == gate || b == gate {
            return Ok(true);
        }
        for start in [a, b].into_iter().chain(interior.then_some(p)) {
            // A perpendicular foot can lie behind an incoming road. A
            // tangent curve to that foot folds back on itself, especially
            // near the corner of a block. Prefer the next street ahead.
            let delta = start - gate;
            let behind = delta.dot(tangent) > 0.01;
            choices.push((behind, delta.length_squared(), i, start));
        }
    }
    choices.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    for (behind, dist, i, start) in choices {
        let [a, b] = roads[i];
        let split = start != a && start != b;
        // Ease into the surveyed approach tangent. A straight extension is
        // also legal when it meets the same angle and clearance constraints.
        if split && dist < 0.0001 && site.clear([a, gate])? && site.clear([gate, b])? {
            roads[i] = [a, gate];
            roads.push([gate, b]);
            return Ok(true);
        }
        for bend in [0., 0.35, 0.65] {
            if behind && bend > 0. {
                break;
            }
            let control = gate - tangent * (dist.sqrt() * bend);
            let steps = if bend == 0. || dist < 180. * 180. {
                1
            } else {
                4
            };
            let mut path = Vec::new();
            let mut prev = start;
            for k in 1..=steps {
                let t = k as f64 / steps as f64;
                let next = if k == steps {
                    gate
                } else {
                    start.lerp(control, t).lerp(control.lerp(gate, t), t)
                };
                let edge = [prev, next];
                if prev.distance(next) < 0.01
                    || (split && (conflicts(edge, [a, start]) || conflicts(edge, [start, b])))
                    || roads
                        .iter()
                        .enumerate()
                        .any(|(j, &other)| (!split || j != i) && conflicts(edge, other))
                    || path.iter().any(|&other| conflicts(edge, other))
                    || !site.clear(edge)?
                {
                    break;
                }
                path.push(edge);
                prev = next;
            }
            if prev != gate
                || path.is_empty()
                || !compatible(path.last().unwrap()[0] - gate, tangent)
            {
                continue;
            }
            if split {
                roads[i] = [a, start];
                roads.push([start, b]);
            }
            roads.extend(path);
            return Ok(true);
        }
    }
    Ok(false)
}

// A missing junction at a river bend can sever an entire district.
// Join components before leaf removal, while their bank ends still exist.
fn join_banks(site: &Site, roads: &mut Vec<Edge>) -> io::Result<()> {
    let mut nodes = Vec::new();
    let mut group = Vec::new();
    for &[a, b] in roads.iter() {
        let [i, j] = [a, b].map(|p| {
            if let Some(i) = nodes.iter().position(|&q| p == q) {
                i
            } else {
                nodes.push(p);
                group.push(group.len());
                nodes.len() - 1
            }
        });
        let (from, to) = (group[i], group[j]);
        if from != to {
            for g in &mut group {
                if *g == from {
                    *g = to;
                }
            }
        }
    }
    if group.iter().all(|&g| g == group[0]) {
        return Ok(());
    }
    let mut choices = Vec::new();
    for (i, &a) in nodes.iter().enumerate() {
        for (j, &b) in nodes[..i].iter().enumerate() {
            if group[i] != group[j] && a.distance(b) < 2900. {
                choices.push((a.distance_squared(b), i, j));
            }
        }
    }
    choices.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, i, j) in choices {
        let (from, to) = (group[i], group[j]);
        if from == to {
            continue;
        }
        let edge = [nodes[i], nodes[j]];
        if roads.iter().any(|&e| conflicts(edge, e)) || !site.clear(edge)? {
            continue;
        }
        roads.push(edge);
        for g in &mut group {
            if *g == from {
                *g = to;
            }
        }
    }
    Ok(())
}

// On a narrow shore all four corners of the outer blocks may be wet.
// Seed a smaller plaza at an actual building cluster, then attach the
// approaches to that cycle instead of dropping the entire town.
fn plaza(site: &Site, hub: DVec2, radius: f64) -> io::Result<Vec<Edge>> {
    let mut centers = site.plots.clone();
    centers.push(hub);
    for i in 0..36 {
        centers.push(hub + DVec2::from_angle(i as f64 * 2.399963) * 270. * (i as f64).sqrt());
    }
    centers.sort_by(|a, b| a.distance_squared(hub).total_cmp(&b.distance_squared(hub)));
    for size in [radius * 0.42, radius * 0.24, 140., 80.] {
        for &p in &centers {
            let corners = [
                DVec2::ONE,
                DVec2::new(1., -1.),
                -DVec2::ONE,
                DVec2::new(-1., 1.),
            ]
            .map(|d| p + d * size);
            let mut cycle = Vec::new();
            for i in 0..4 {
                let edge = [corners[i], corners[(i + 1) % 4]];
                if !site.clear(edge)? {
                    break;
                }
                cycle.push(edge);
            }
            if cycle.len() == 4 {
                return Ok(cycle);
            }
        }
    }
    Ok(Vec::new())
}

fn prune(mut roads: Vec<Edge>, hub: DVec2, terminals: &[DVec2]) -> Vec<Edge> {
    // Delete leaves to a fixed point. Removing only the last edge leaves
    // another loose end one block further in.
    loop {
        let dangling = roads.iter().position(|e| {
            e.iter().any(|p| {
                !terminals.contains(p) && roads.iter().filter(|r| r.contains(p)).take(2).count() < 2
            })
        });
        let Some(i) = dangling else { break };
        roads.swap_remove(i);
    }
    // A shore or a protected site can isolate even a closed loop. Keep one
    // component, preferring the most complete central network.
    let mut best = Vec::new();
    let mut score = (false, false, 0);
    while let Some(e) = roads.pop() {
        let mut component = vec![e];
        let mut nodes = e.to_vec();
        let mut i = 0;
        while i < nodes.len() {
            let p = nodes[i];
            roads.retain(|&edge| {
                if !edge.contains(&p) {
                    return true;
                }
                component.push(edge);
                for q in edge {
                    if !nodes.contains(&q) {
                        nodes.push(q);
                    }
                }
                false
            });
            i += 1;
        }
        // A connected component contains a cycle iff E >= V. A surviving
        // path between two gates alone cannot stand in for a city centre.
        let central = nodes.contains(&hub);
        if !central && component.len() < nodes.len() {
            continue;
        }
        let linked = terminals.iter().any(|p| nodes.contains(p));
        let rank = (linked, central, component.len());
        if rank > score {
            score = rank;
            best = component;
        }
    }
    best
}

impl Plan<'_> {
    pub(super) fn roads(
        &mut self,
        origin: Geo,
        ground: &crate::terrain::District,
        tier: u8,
        layout: &corridors::Layout,
        lots: &[Pose],
        city: &str,
    ) -> io::Result<Vec<Edge>> {
        let radius = ground.radius;
        let [east, north, up] = camera::frame(origin).map(DVec3::from_array);
        let project = |v: DVec3| DVec2::new(east.dot(v - up), north.dot(v - up)) * EARTH;
        let mut protected = Vec::new();
        for &index in self.landmarks.values() {
            let pose = self.instances[index];
            let size = pose.asset.extent() * pose.scale;
            let r = size.x.hypot(size.z) + 65.;
            if up.distance(pose.up) * EARTH < 2. * radius + r {
                protected.push((project(pose.up), r));
            }
        }
        // Only towns built after the main districts can encounter these
        // sites. Protect long outer links and the fallback plaza too, without
        // letting a distant pier shift a whole column of inner streets.
        let mut outskirts = Vec::new();
        let reach = ground.interval * crate::terrain::ROAD_STEPS as f64;
        for pose in &self.instances[self.facility_slots.clone()] {
            let distance = up.distance(pose.up) * EARTH;
            let size = pose.asset.extent() * pose.scale;
            let r = size.x.hypot(size.z) + 65.;
            if distance < 2. * radius + r {
                protected.push((project(pose.up), r));
            } else if distance < reach + r {
                outskirts.push((project(pose.up), r));
            }
        }
        let mut site = Site {
            max_span: 760.,
            origin,
            plots: lots.iter().map(|pose| project(pose.up)).collect(),
            water: self.water,
            protected,
            outskirts,
        };
        let mut gates: Vec<_> = layout
            .gates
            .iter()
            .map(|&(p, axis, rail)| (project(radial(p)), axis, rail))
            .collect();
        gates.sort_by(|a, b| {
            b.2.cmp(&a.2)
                .then(a.0.length_squared().total_cmp(&b.0.length_squared()))
        });
        let (hub, mut roads) = match kit(origin) {
            "east_asia" | "americas_frontier" => {
                let grid = site.grid(radius * 0.59, [0, 4, 3, 2, 1, 1][tier as usize])?;
                // A grid's central intersection may have shifted off a monument.
                let hub = grid
                    .iter()
                    .flatten()
                    .copied()
                    .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
                    .unwrap_or(DVec2::ZERO);
                (hub, grid)
            }
            _ => {
                let heading = gates.first().map_or_else(
                    || f64::from(seed(city)) * (std::f64::consts::TAU / f64::from(u32::MAX)),
                    |(v, _, _)| v.y.atan2(v.x),
                );
                site.radial(radius * 0.63, heading, tier)?
            }
        };
        join_banks(&site, &mut roads)?;
        roads = prune(roads, hub, &[]);
        if roads.is_empty() {
            roads = plaza(&site, hub, radius)?;
        }
        let mut terminals = Vec::new();
        for &(gate, axis, _) in &gates {
            if connect(&site, &mut roads, gate, axis)? {
                terminals.push(gate);
            }
        }
        // Revisit difficult channel crossings after both neighbouring
        // streets and bank-side station approaches are available.
        for &(gate, axis, _) in &gates {
            if terminals.contains(&gate) {
                continue;
            }
            // Surveyed approaches on the far bank of a broad estuary can
            // require a viaduct. Bound the search by the distance to town,
            // without extending any of the ordinary grid over open water.
            site.max_span = nearest(&roads, gate).0 + radius;
            if connect(&site, &mut roads, gate, axis)? {
                terminals.push(gate);
            }
        }
        let roads = prune(roads, hub, &terminals);
        let before = self.crossings.avenues.len();
        for &edge in &roads {
            if let Some([a, b]) = site.span(edge)? {
                let asset = self.catalog.get("bridge_stone_arch")?;
                let bays = (a.distance(b) / 360.).ceil().max(1.) as usize;
                let scale = (a.distance(b) + 48.) / (12. * bays as f64);
                for i in 0..bays {
                    let mid = a.lerp(b, 0.5)
                        + (edge[1] - edge[0]).normalize()
                            * (i as f64 + 0.5 - bays as f64 * 0.5)
                            * 12.
                            * scale;
                    self.crossings.avenues.push(Pose {
                        scale,
                        roof: scale.min(19.) / scale,
                        pigment: BRIDGE,
                        ..Pose::ground(
                            asset,
                            shifted(origin, mid),
                            (edge[1] - edge[0]).normalize(),
                            145.,
                        )
                    });
                }
            }
        }
        let stations = gates.iter().filter(|g| g.2).count();
        let connected = gates
            .iter()
            .filter(|g| roads.iter().any(|r| r.contains(&g.0)))
            .count();
        if tier == 1 || connected != gates.len() {
            eprintln!(
                "avenues {city} t{tier} bridge bays={} stations={stations} joined={connected}/{}",
                self.crossings.avenues.len() - before,
                gates.len()
            );
        }
        // connect only commits complete approaches. Keep the pruned local
        // network even when a corridor or a wall gate could not be joined.
        Ok(roads)
    }
}
