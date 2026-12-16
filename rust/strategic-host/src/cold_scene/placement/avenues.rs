//! Local tangent-plane roads. Endpoints are shared by construction, including
//! T junctions cut into ring edges. Only finished edges reach the road index.
use super::*;

type Edge = [DVec2; 2];

fn foot([a, b]: Edge, p: DVec2) -> DVec2 {
    let v = b - a;
    a + v * ((p - a).dot(v) / v.length_squared()).clamp(0., 1.)
}

pub(super) fn nearest(roads: &[Edge], p: DVec2) -> (f64, DVec2) {
    let mut best = (f64::INFINITY, DVec2::Y);
    for &edge in roads {
        let [a, b] = edge;
        let d = p.distance_squared(foot(edge, p));
        if d < best.0 {
            best = (d, b - a);
        }
    }
    (best.0.sqrt(), best.1.normalize())
}

struct Site<'a> {
    origin: Geo,
    water: &'a dyn Surface,
    protected: Vec<(DVec2, f64)>,
}

impl Site<'_> {
    fn clear(&self, edge @ [a, b]: Edge) -> io::Result<bool> {
        if self
            .protected
            .iter()
            .any(|&(p, r)| foot(edge, p).distance_squared(p) < r * r)
        {
            return Ok(false);
        }
        self.water
            .clear(shifted(self.origin, a), shifted(self.origin, b), false)
    }

    fn grid(&self, radius: f64, blocks: usize) -> io::Result<Vec<Edge>> {
        // Move an entire street, never just one intersection, to clear a monument.
        let step = 2. * radius / blocks as f64;
        let streets = |axis: DVec2| {
            (0..=blocks)
                .map(|i| {
                    let x = step * i as f64 - radius;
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
        let xs = streets(DVec2::X);
        let ys = streets(DVec2::Y);
        let mut roads = Vec::new();
        for (i, &x) in xs.iter().enumerate() {
            for (j, &y) in ys.iter().enumerate() {
                let a = DVec2::new(x, y);
                for b in [
                    xs.get(i + 1).map(|&u| DVec2::new(u, y)),
                    ys.get(j + 1).map(|&v| DVec2::new(x, v)),
                ]
                .into_iter()
                .flatten()
                {
                    if self.clear([a, b])? {
                        roads.push([a, b]);
                    }
                }
            }
        }
        Ok(roads)
    }

    fn radial(&self, radius: f64, heading: f64, large: bool) -> io::Result<(DVec2, Vec<Edge>)> {
        // Five bearings give a 72 degree junction. A census centroid can
        // lie in a river, so search both banks for a complete inner ring.
        let n = if large { 20 } else { 10 };
        let directions: Vec<_> = (0..n)
            .map(|i| DVec2::from_angle(heading + std::f64::consts::TAU * i as f64 / n as f64))
            .collect();
        let mut centers = vec![DVec2::ZERO];
        if large {
            for offset in [0.24, 0.42, 0.60, 0.78] {
                centers.extend(directions.iter().map(|v| *v * (offset * radius)));
            }
        }
        let ring = |center: DVec2, scale: f64| -> io::Result<_> {
            let rim: Vec<_> = directions
                .iter()
                .map(|d| center + *d * (radius * scale))
                .collect();
            let mut edges = Vec::new();
            for i in 0..n {
                let e = [rim[i], rim[(i + 1) % n]];
                if self.clear(e)? {
                    edges.push(e);
                }
            }
            Ok((rim, edges))
        };
        let mut roads = Vec::new();
        let mut best = (0, 0);
        let mut hub = DVec2::ZERO;
        let mut inner = Vec::new();
        let scales: &[f64] = if large {
            &[0.60, 0.51, 0.43, 0.35, 0.28]
        } else {
            &[1., 0.86, 1.13, 0.72]
        };
        'search: for &scale in scales {
            for &center in &centers {
                let (rim, mut edges) = ring(center, scale)?;
                if edges.len() < best.0 {
                    continue;
                }
                let clear_edges = edges.len();
                for i in (0..n).step_by(n / 5) {
                    let spoke = [center, rim[i]];
                    if self.clear(spoke)? {
                        edges.push(spoke);
                    }
                }
                // Prefer closure, then usable spokes. Ties favour the larger
                // ring and the smaller displacement from the census centre.
                let rank = (clear_edges, edges.len());
                if inner.is_empty() || rank > best {
                    best = rank;
                    hub = center;
                    inner = rim;
                    roads = edges;
                }
                if best == (n, n + 5) {
                    break 'search;
                }
            }
        }
        if large {
            let (rim, edges) = ring(hub, 1.)?;
            roads.extend(edges);
            for i in (0..n).step_by(n / 5) {
                let spoke = [inner[i], rim[i]];
                if self.clear(spoke)? {
                    roads.push(spoke);
                }
            }
        }
        Ok((hub, roads))
    }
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

fn connect(
    site: &Site,
    roads: &mut Vec<Edge>,
    terminals: &[DVec2],
    gate: DVec2,
    tangent: DVec2,
) -> io::Result<bool> {
    let mut choices = Vec::new();
    for (i, &edge) in roads.iter().enumerate() {
        let [a, b] = edge;
        let p = foot(edge, gate);
        let interior = p.distance(a).min(p.distance(b)) >= 65.;
        for start in [a, b].into_iter().chain(interior.then_some(p)) {
            if start == gate {
                return Ok(true);
            }
            if !terminals.contains(&start) {
                choices.push((start.distance_squared(gate), i, start));
            }
        }
    }
    choices.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (dist, i, start) in choices {
        let [a, b] = roads[i];
        let split = start != a && start != b;
        // Ease into the surveyed approach tangent. A straight extension is
        // also legal when it meets the same angle and clearance constraints.
        for bend in [0.35, 0.] {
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
                if prev.distance(next) < 2.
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
            if prev != gate || !compatible(path.last().unwrap()[0] - gate, tangent) {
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
        &self,
        origin: Geo,
        radius: f64,
        tier: u8,
        layout: &corridors::Layout,
    ) -> io::Result<Vec<Edge>> {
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
        let site = Site {
            origin,
            water: self.water,
            protected,
        };
        let mut gates: Vec<_> = layout
            .gates
            .iter()
            .map(|&(p, axis)| (project(radial(p)), axis))
            .collect();
        gates.sort_by(|a, b| a.0.length_squared().total_cmp(&b.0.length_squared()));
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
                let heading = gates.first().map_or(0., |(v, _)| v.y.atan2(v.x));
                site.radial(radius * 0.63, heading, tier <= 2)?
            }
        };
        let mut terminals = Vec::new();
        for (gate, axis) in gates {
            if connect(&site, &mut roads, &terminals, gate, axis)? {
                terminals.push(gate);
            }
        }
        Ok(prune(roads, hub, &terminals))
    }
}
