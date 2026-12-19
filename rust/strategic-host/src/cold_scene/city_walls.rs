//! Urban fortifications only. Geographic axes stay fixed at every zoom.
//! Keep the wall kit out of the census, transport graph and surface atlas.
use super::*;
use serde::Deserialize;
use wgpu::util::DeviceExt;
mod mesh;
use mesh::Part;

#[derive(Deserialize, Clone, Copy, PartialEq)]
enum Style {
    Ming,
    Outer,
    Thiers,
    Theodosian,
}

#[derive(Deserialize)]
pub(super) struct Line {
    name: String,
    street_city: Option<String>,
    style: Style,
    closed: bool,
    #[serde(default)]
    bastions: Vec<u8>,
    points: Vec<(f64, f64, String)>,
}

impl Line {
    // Only plans registered to a street layout supply road terminals.
    // The outward normal follows each gate's surveyed wall segment.
    pub(super) fn connect_gates(&self, layouts: &mut BTreeMap<String, corridors::Layout>) -> io::Result<()> {
        let Some(city) = &self.street_city else { return Ok(()) };
        let layout = layouts.get_mut(city).ok_or_else(|| invalid(city))?;
        for ((p, name), (q, _)) in self.nodes().zip(self.nodes().cycle().skip(1)) {
            if name.is_empty() {
                continue;
            }
            let [e, n, _] = camera::frame(p).map(DVec3::from_array);
            let v = radial(q);
            let outward = DVec2::new(v.dot(n), -v.dot(e)).normalize();
            layout.gates.push((p, outward, false));
        }
        Ok(())
    }

    fn nodes(&self) -> impl Iterator<Item = (Geo, &str)> + Clone {
        self.points.iter().map(|(x, y, n)| ([*x, *y], n.as_str()))
    }
}

// Reserve only in the plot index, after station alignment and before infill.
// The road builder still sees exactly its original envelope and protected sites.
pub(super) fn reserve(plan: &mut placement::Plan) -> io::Result<Vec<Line>> {
    let lines: Vec<Line> = serde_json::from_str(include_str!(
        "../../../../assets/models/1900/city-walls/routes.json"
    ))?;
    for line in &lines {
        let n = line.points.len();
        if line.style == Style::Thiers && line.bastions.len() != n {
            return Err(invalid("missing Thiers sector"));
        }
        for (sector, ((p, name), (q, _))) in line
            .nodes()
            .zip(line.nodes().cycle().skip(1))
            .take(if line.closed { n } else { n - 1 })
            .enumerate()
        {
            if line.bastions.get(sector) == Some(&0) {
                continue;
            }
            let a = radial(p);
            let b = radial(q);
            let count = (a.distance(b) * EARTH / 90.).ceil() as usize;
            for i in 0..=count {
                let here = a.lerp(b, i as f64 / count as f64).normalize();
                plan.reserve(camera::geographic(here.to_array()), 86., None);
            }
            if !name.is_empty() {
                plan.reserve(p, 142., None);
            }
        }
    }
    Ok(lines)
}

struct Piece {
    pose: Pose,
    size: DVec3,
}

struct Batch {
    mesh: Range<u32>,
    pieces: Vec<Piece>,
    rows: Range<u32>,
}

pub(super) struct Walls {
    vertices: wgpu::Buffer,
    batches: Vec<Batch>,
    pub(super) count: usize,
}

// Clip the centreline against the swept roadbed in along/across coordinates.
// This handles a crossing on a bend, a terminal and a near-parallel approach.
fn passage(a: DVec2, b: DVec2, width: f64) -> Option<(f64, f64)> {
    if a.y.min(b.y) > width || a.y.max(b.y) < -width {
        return None;
    }
    let span = |p: DVec2| {
        if p.y.abs() <= width {
            p.x
        } else {
            p.x + (b.x - a.x) * ((p.y.signum() * width - p.y) / (b.y - a.y))
        }
    };
    let (u, v) = (span(a), span(b));
    Some((u.min(v) - width, u.max(v) + width))
}

type Kit = BTreeMap<Part, Vec<Piece>>;

fn add(kit: &mut Kit, part: Part, p: Geo, axis: DVec2, size: [f64; 3]) {
    let size = DVec3::from_array(size);
    // Local mesh numbers never enter the GLB catalog. Unit bounds provide
    // a conservative frustum test before scaling each axis independently.
    let unit = Asset {
        id: GpuMeshId(part as u32),
        bounds: MeshBounds {
            min: [-0.6, -0.25, -0.5],
            max: [0.6, 1.2, 0.5],
        },
        architecture: false,
    };
    kit.entry(part).or_default().push(Piece {
        pose: Pose {
            scale: size.max_element(),
            ..Pose::ground(unit, p, axis, placement::MAX_MPP)
        },
        size,
    });
}

fn layout(line: &Line, plan: &placement::Plan, kit: &mut Kit) -> io::Result<()> {
    let (lon, lat, _) = line.points[0];
    let [east, north, up] = camera::frame([lon, lat]).map(DVec3::from_array);
    let project = |v: DVec3| DVec2::new(v.dot(east), v.dot(north)) * EARTH;
    let geo = |p| shifted([lon, lat], p);
    let mut nodes: Vec<_> = line
        .nodes()
        .map(|(p, name)| (project(radial(p)), name))
        .collect();
    if line.closed {
        nodes.push(nodes[0]);
    }
    let reach = nodes.iter().map(|(p, _)| p.length()).fold(0., f64::max) + 500.;
    let mut roads = Vec::new();
    for leg in &plan.ground.1 {
        let clearance = if leg.edge_id.starts_with("avenue:") {
            48.
        } else {
            84.
        };
        for pair in leg.lon_lat.windows(2) {
            let a = radial(pair[0]);
            let b = radial(pair[1]);
            if a.distance(up) * EARTH <= reach + a.distance(b) * EARTH {
                roads.push((project(a), project(b), clearance));
            }
        }
    }
    // Existing landmarks, stations and hamlets predate the reservation.
    let obstacles: Vec<_> = plan
        .instances
        .iter()
        .filter_map(|pose| {
            let e = pose.asset.extent();
            let r = e.x.hypot(e.z) * pose.scale;
            (pose.up.distance(up) * EARTH < reach + r).then(|| (project(pose.up), r))
        })
        .collect();
    // Cross-sections use the existing miniature city scale. The centreline,
    // route proportions and passage coordinates stay in geographic metres.
    let (part, width, height): (Part, f64, f64) = match line.style {
        Style::Ming => (Part::Brick, 76., 108.),
        Style::Outer => (Part::Brick, 68., 83.),
        Style::Thiers => (Part::Rampart, 96., 94.),
        Style::Theodosian => (Part::Stone, 69., 111.),
    };
    let clear = |p: DVec2, margin: f64| {
        obstacles
            .iter()
            .all(|&(q, r)| q.distance_squared(p) >= (margin + r).powi(2))
            && roads.iter().all(|&(a, b, r)| {
                let d = b - a;
                let t = ((p - a).dot(d) / d.length_squared().max(1.)).clamp(0., 1.);
                p.distance_squared(a + d * t) >= (r + margin - 40.).powi(2)
            })
    };
    let mut mileage = 0.;
    // Keep the numbered Paris bastions on their own gate-to-gate sector.
    // The land wall uses continuous tower spacing through changes of bearing.
    let mut next = 78.;
    for (sector, pair) in nodes.windows(2).enumerate() {
        let [(a, gate), (b, end)] = [pair[0], pair[1]];
        let axis = (b - a).normalize();
        let len = a.distance(b);
        if line.style == Style::Thiers && line.bastions[sector] == 0 {
            // The line ends on the bank. Do not connect across the Seine.
            mileage += len;
            continue;
        }
        let local = |p: DVec2| DVec2::new((p - a).dot(axis), (p - a).dot(axis.perp()));
        let mut cuts = Vec::new();
        for &(u, v, r) in &roads {
            if let Some((lo, hi)) = passage(local(u), local(v), r) {
                if hi > 0. && lo < len {
                    cuts.push((lo, hi));
                }
            }
        }
        for &(p, r) in &obstacles {
            let q = local(p);
            let half = (r + width * 0.55).powi(2) - q.y * q.y;
            if half > 0. {
                cuts.push((q.x - half.sqrt(), q.x + half.sqrt()));
            }
        }
        let opening = |name: &str| match name {
            "" => 0.,
            "Qianmen" => 190.,
            _ if matches!(line.style, Style::Ming | Style::Outer) => 88.,
            _ => 40.,
        };
        if !gate.is_empty()
            && gate != "Qianmen"
            && matches!(line.style, Style::Ming | Style::Outer)
            && clear(a - axis * 82., 64.)
            && clear(a + axis * 82., 64.)
            && plan.water.land(geo(a))?
        {
            add(kit, Part::Gate, geo(a), axis, [191., 235., 216.]);
        }
        let mut start = opening(gate);
        let stop = len - opening(end);
        cuts.push((stop, len));
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (lo, hi) in cuts {
            let length = lo.min(stop) - start;
            if length > 4. {
                let n = (length / 105.).ceil() as usize;
                let step = length / n as f64;
                for i in 0..n {
                    let d = start + (i as f64 + 0.5) * step;
                    let p = geo(a + axis * d);
                    if plan.water.land(p)? {
                        let join = if (i == 0 && start == 0.)
                            || (i + 1 == n && stop == len && lo == stop)
                        {
                            14.
                        } else {
                            0.35
                        };
                        add(kit, part, p, axis, [width, height, step + join]);
                    }
                }
            }
            start = start.max(hi);
            if start >= stop {
                break;
            }
        }
        let pitch = match line.style {
            Style::Thiers => {
                let n = line.bastions[sector];
                let spacing = len / f64::from(n);
                next = mileage + 0.5 * spacing;
                spacing
            }
            Style::Theodosian => 156.,
            Style::Ming | Style::Outer => f64::INFINITY,
        };
        while pitch.is_finite() && next < mileage + len {
            let mut p = a + axis * (next - mileage);
            next += pitch;
            let (part, heading, size) = if line.style == Style::Thiers {
                p -= axis.perp() * 45.;
                (Part::Bastion, axis, [158., 114., 175.])
            } else {
                (Part::Tower, axis, [103., 146., 98.])
            };
            if clear(p, 81.) && plan.water.land(geo(p))? {
                add(kit, part, geo(p), heading, size);
            }
        }
        mileage += len;
    }
    eprintln!("city walls {} axis {:.0} m", line.name, mileage);
    Ok(())
}

impl Walls {
    pub(super) fn upload(device: &wgpu::Device, plan: &placement::Plan) -> io::Result<Self> {
        let mut kit = Kit::new();
        for line in &plan.walls {
            layout(line, plan, &mut kit)?;
        }
        let mut vertices = Vec::new();
        let mut batches = Vec::new();
        let mut count = 0;
        for (part, pieces) in kit {
            let start = vertices.len() as u32;
            vertices.extend(part.vertices());
            count += pieces.len();
            batches.push(Batch {
                mesh: start..vertices.len() as u32,
                pieces,
                rows: 0..0,
            });
        }
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("1900 city walls"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        Ok(Self {
            vertices,
            batches,
            count,
        })
    }

    pub(super) fn stage(&mut self, view: &View, rows: &mut Vec<Matrix>) {
        // At five kilometres the smallest curtain still spans ~1.5 pixels.
        // Never stretch the run or shift a gate along the route.
        let boost = 1. + 0.62 * camera::smooth(25.5, 62.5, view.mpp);
        let fade = (1. - camera::smooth(75., placement::MAX_MPP, view.mpp)) as f32;
        for batch in &mut self.batches {
            let start = rows.len() as u32;
            for piece in &batch.pieces {
                if let Some(Matrix(mut m)) = view.matrix(piece.pose) {
                    let factors =
                        piece.size * DVec3::new(boost.min(1.42), boost, 1.) / piece.pose.scale;
                    for (col, factor) in m.iter_mut().zip(factors.to_array()) {
                        for v in &mut col[..3] {
                            *v *= factor as f32;
                        }
                    }
                    // Only the contact shadow reads these half extents. Let
                    // neighbours overlap slightly along the curtain.
                    m[0][3] = 1.08;
                    m[1][3] = fade;
                    m[2][3] = 0.68;
                    rows.push(Matrix(m));
                }
            }
            batch.rows = start..rows.len() as u32;
        }
    }

    pub(super) fn visible(&self) -> usize {
        self.batches.iter().map(|b| b.rows.len()).sum()
    }

    pub(super) fn shadows(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let (Some(first), Some(last)) = (self.batches.first(), self.batches.last()) {
            if first.rows.start < last.rows.end {
                pass.draw(0..6, first.rows.start..last.rows.end);
            }
        }
    }

    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        for b in &self.batches {
            if !b.rows.is_empty() {
                pass.draw(b.mesh.clone(), b.rows.clone());
            }
        }
    }
}
