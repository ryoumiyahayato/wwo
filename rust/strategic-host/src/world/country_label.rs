use super::{AdministrativeCoverage, World};
use crate::camera::{EARTH, V3, dot, frame, geographic};
use serde::Deserialize;
use std::{cmp::Ordering, collections::{BinaryHeap, HashMap}};
use wwo_map_lab::water_geometry::WaterGeometry;

type Point = [f64; 2];
type Edge = [Point; 2];
type Polygon<'a> = &'a [Vec<Point>];
const RADIUS: f64 = EARTH / 1000.;
pub(crate) const PROBE_KM: f64 = 2.;

pub(crate) struct LabelTerritory {
    pub anchor: V3,
    // Pairs of nearby globe points along the major and minor axes.
    pub probes: [[V3; 2]; 2],
    pub spans: Point,
    pub area_km2: f64,
    pub clearance: f64,
    pub parallel: [V3; 2],
    pub(crate) room: Option<LabelRoom>,
}

// A bounded inset of the anchor's own connected component. Concave shores and
// interior rings constrain the first and last letters, not just the major axis.
const SECTORS: usize = 96;
pub(crate) struct LabelRoom {
    plane: Plane,
    origin: Point,
    reach: [f32; SECTORS],
}

impl LabelRoom {
    fn sector(x: f64, y: f64) -> usize {
        let turn = y.atan2(x) / std::f64::consts::TAU;
        ((turn.rem_euclid(1.) * SECTORS as f64) as usize) % SECTORS
    }

    fn new(plane: Plane, origin: Point, boundary: &[Edge]) -> Self {
        let mut reach = [f32::INFINITY; SECTORS];
        for &[[ax, ay],[bx, by]] in boundary {
            let [x,y] = [ax-origin[0],ay-origin[1]];
            let [dx,dy] = [bx-ax,by-ay];
            let length = dx*dx+dy*dy;
            if length == 0. {continue;}
            let nearest = (-(x*dx+y*dy)/length).clamp(0.,1.);
            let limit = (x+nearest*dx).hypot(y+nearest*dy) as f32;
            let (mut a,mut b) = (Self::sector(x,y),Self::sector(x+dx,y+dy));
            if (b+SECTORS-a)%SECTORS > SECTORS/2 {std::mem::swap(&mut a,&mut b);}
            for i in 0..=(b+SECTORS-a)%SECTORS {
                let r = &mut reach[(a+i)%SECTORS];
                *r = (*r).min(limit);
            }
        }
        Self { plane, origin, reach }
    }

    pub(crate) fn contains(&self, point: V3) -> bool {
        let [u,v] = self.plane.project_vector(point);
        let [x,y] = [u-self.origin[0],v-self.origin[1]];
        let radius = self.reach[Self::sector(x,y)];
        radius.is_finite() && x.hypot(y) <= f64::from(radius)*0.98
    }
}

#[derive(Deserialize)]
struct Features {
    features: Vec<Feature>,
}

#[derive(Deserialize)]
struct Feature {
    id: String,
    geometry: Geometry,
}

#[derive(Deserialize)]
#[serde(tag = "type", content = "coordinates")]
enum Geometry {
    Polygon(Vec<Vec<Point>>),
    MultiPolygon(Vec<Vec<Vec<Point>>>),
}

pub(super) fn load(world: &World, water: Option<&WaterGeometry>) -> Vec<Option<LabelTerritory>> {
    let released: HashMap<_, _> = world.admin.iter()
        .filter(|area| matches!(area.coverage, Some(AdministrativeCoverage::PoliticalUnitFallback)))
        .filter_map(|area| Some((area.registered_polity_id()?, &area.outlines)))
        .collect();
    // The release contains the clipped display regions. Source geometry also covers
    // polity identities whose footprint is represented by a separate display region.
    let sources: HashMap<_, _> = [
        include_str!("../../../../data/world_map/historical/cshapes_1900_snapshot.json"),
        include_str!("../../../../data/world_map/historical/arabia_gulf_geography_1900.json"),
    ].into_iter().flat_map(|source| {
        serde_json::from_str::<Features>(source).expect("opening political geometry").features
    }).map(|feature| (feature.id, feature.geometry)).collect();

    world.polities.iter().map(|polity| {
        let parts: Vec<Polygon<'_>> = if let Some(outlines) = released.get(polity.id.as_str()) {
            outlines.iter().map(std::slice::from_ref).collect()
        } else {
            match sources.get(&polity.geometry_feature_id)? {
                Geometry::Polygon(polygon) => vec![polygon],
                Geometry::MultiPolygon(polygons) => polygons.iter().map(Vec::as_slice).collect(),
            }
        };
        largest_component(&parts)?.layout(water)
    }).collect()
}

fn edges(ring: &[Point]) -> impl Iterator<Item = Edge> + '_ {
    ring.iter().copied().zip(ring.iter().copied().cycle().skip(1))
        .filter_map(|(a, b)| (a != b).then_some([a, b]))
}

fn seam([[x0, y0], [x1, y1]]: Edge) -> Option<(bool, f64, f64)> {
    if (x0 - x1).abs() < 1e-7 && x0.abs() >= 180. - 1e-7 {
        Some((x0 < 0., y0.min(y1), y0.max(y1)))
    } else {
        None
    }
}

fn largest_component(parts: &[Polygon<'_>]) -> Option<Component> {
    let parts: Vec<_> = parts.iter().copied()
        .filter(|rings| rings.first().is_some_and(|ring| ring.len() >= 3)).collect();
    let seams: Vec<Vec<_>> = parts.iter().map(|part| edges(&part[0]).filter_map(seam).collect()).collect();
    let mut groups: Vec<_> = (0..parts.len()).collect();
    // A GeoJSON polygon can be split at ±180°. Join only when the two shores
    // share a nonzero interval on opposite sides of the cut.
    for (i, segment) in seams.iter().enumerate().filter(|(_, seam)| !seam.is_empty()) {
        for (j, other) in seams[..i].iter().enumerate().filter(|(_, seam)| !seam.is_empty()) {
            if segment.iter().any(|&(west, lo, hi)| other.iter().any(|&(w, a, b)|
                west != w && lo.max(a) < hi.min(b) - 1e-7))
            {
                let (from, to) = (groups[i], groups[j]);
                for group in groups.iter_mut().filter(|group| **group == from) { *group = to; }
            }
        }
    }
    let mut components = vec![Vec::new(); parts.len()];
    for (part, group) in parts.into_iter().zip(groups) {
        components[group].push(part);
    }
    components.iter().filter(|polygons| !polygons.is_empty()).filter_map(|polygons| Component::new(polygons))
        .max_by(|a, b| a.moments.area.total_cmp(&b.moments.area))
}

// A local equal-area projection keeps the area comparison and covariance in km.
struct Plane([V3; 3]);

impl Plane {
    fn new(ring: &[Point]) -> Self {
        let mut center = [0.; 3];
        for &point in ring {
            for (sum, value) in center.iter_mut().zip(frame(point)[2]) { *sum += value; }
        }
        let norm = dot(center, center).sqrt();
        let origin = if norm > 1e-6 { geographic(center.map(|value| value / norm)) } else { ring[0] };
        Self(frame(origin))
    }

    fn project(&self, point: Point) -> Point {
        self.project_vector(frame(point)[2])
    }

    fn project_vector(&self, v: V3) -> Point {
        let factor = RADIUS * (2. / (1. + dot(v, self.0[2])).max(1e-12)).sqrt();
        [dot(v, self.0[0]) * factor, dot(v, self.0[1]) * factor]
    }

    fn vector(&self, [x, y]: Point) -> V3 {
        let [x, y] = [x / RADIUS, y / RADIUS];
        let radius2 = x * x + y * y;
        let tangent = (1. - 0.25 * radius2).max(0.).sqrt();
        std::array::from_fn(|i| (x * self.0[0][i] + y * self.0[1][i]) * tangent
            + (1. - 0.5 * radius2) * self.0[2][i])
    }
}

#[derive(Default)]
struct Moments {
    area: f64,
    first: Point,
    second: [f64; 3],
}

impl Moments {
    fn add_ring(&mut self, ring: &[Point], weight: f64) {
        let mut integral = [0.; 6];
        for [[x, y], [u, v]] in edges(ring) {
            let cross = x * v - u * y;
            let terms = [1., x + u, y + v, x * x + x * u + u * u,
                2. * x * y + x * v + u * y + 2. * u * v, y * y + y * v + v * v];
            for (sum, term) in integral.iter_mut().zip(terms) { *sum += cross * term; }
        }
        let factor = weight * integral[0].signum();
        self.area += factor * integral[0] / 2.;
        self.first[0] += factor * integral[1] / 6.;
        self.first[1] += factor * integral[2] / 6.;
        self.second[0] += factor * integral[3] / 12.;
        self.second[1] += factor * integral[4] / 24.;
        self.second[2] += factor * integral[5] / 12.;
    }

    fn centroid(&self) -> Point {
        self.first.map(|value| value / self.area)
    }

    fn axis_angle(&self) -> f64 {
        let [x, y] = self.centroid();
        let [xx, xy, yy] = self.second.map(|value| value / self.area);
        0.5 * (2. * (xy - x * y)).atan2((xx - x * x) - (yy - y * y))
    }
}

struct Component {
    plane: Plane,
    boundary: Vec<Edge>,
    moments: Moments,
}

impl Component {
    fn new(polygons: &[Polygon<'_>]) -> Option<Self> {
        let plane = Plane::new(&polygons[0][0]);
        let mut boundary = Vec::new();
        let mut moments = Moments::default();
        let mut cuts = Vec::new();
        for polygon in polygons {
            for (i, ring) in polygon.iter().enumerate() {
                let points: Vec<_> = ring.iter().map(|&point| plane.project(point)).collect();
                moments.add_ring(&points, if i == 0 { 1. } else { -1. });
                for edge in edges(ring) {
                    if let Some(cut) = seam(edge).filter(|_| polygons.len() > 1) {
                        cuts.push(cut);
                    } else {
                        boundary.push(edge.map(|point| plane.project(point)));
                    }
                }
            }
        }
        let mut latitudes: Vec<_> = cuts.iter().flat_map(|&(_, lo, hi)| [lo, hi]).collect();
        latitudes.sort_by(f64::total_cmp);
        latitudes.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
        for pair in latitudes.windows(2) {
            let mid = (pair[0] + pair[1]) * 0.5;
            let covered = |west| cuts.iter().any(|&(w, lo, hi)| west == w && lo < mid && mid < hi);
            if covered(true) != covered(false) {
                boundary.push([plane.project([180., pair[0]]), plane.project([180., pair[1]])]);
            }
        }
        (moments.area > 1e-8 && !boundary.is_empty()).then_some(Self { plane, boundary, moments })
    }

    fn layout(self, water: Option<&WaterGeometry>) -> Option<LabelTerritory> {
        let angle = self.moments.axis_angle();
        let (sin, cos) = angle.sin_cos();
        let axes = [[cos, sin], [-sin, cos]];
        let spans = axes.map(|axis| {
            let [lo, hi] = self.extent(axis);
            hi - lo
        });
        let (interior, clearance) = self.interior(water)?;
        let origin = self.plane.vector(interior);
        let probes = axes.map(|[dx, dy]| [-1., 1.].map(|side| self.plane.vector([
            interior[0] + side * dx * PROBE_KM * 0.5,
            interior[1] + side * dy * PROBE_KM * 0.5,
        ])));
        // Use a short piece of the local parallel for curvature, independent
        // of which end of the covariance axis points east.
        let [lon, lat] = geographic(origin);
        let radius = RADIUS * lat.to_radians().cos().max(1e-6);
        let arc = (0.25 * spans[0] / radius).to_degrees().min(35.);
        let parallel = [-arc, arc].map(|offset| frame([lon + offset, lat])[2]);
        Some(LabelTerritory {
            anchor: origin, probes, spans, area_km2: self.moments.area, clearance, parallel,
            room: Some(LabelRoom::new(self.plane,interior,&self.boundary)),
        })
    }

    fn extent(&self, axis: Point) -> Point {
        self.boundary.iter().flatten().map(|&point| component(point, axis))
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], value| [lo.min(value), hi.max(value)])
    }

    fn distance(&self, [x, y]: Point) -> f64 {
        let mut inside = false;
        let mut nearest = f64::INFINITY;
        for &[[ax, ay], [bx, by]] in &self.boundary {
            let [dx, dy] = [bx - ax, by - ay];
            if (ay > y) != (by > y) && x < ax + dx * (y - ay) / dy { inside = !inside; }
            let length2 = dx * dx + dy * dy;
            if length2 == 0. { continue; }
            let t = (((x - ax) * dx + (y - ay) * dy) / length2).clamp(0., 1.);
            nearest = nearest.min((x - ax - t * dx).powi(2) + (y - ay - t * dy).powi(2));
        }
        nearest.sqrt() * if inside { 1. } else { -1. }
    }

    fn interior(&self, water: Option<&WaterGeometry>) -> Option<(Point, f64)> {
        let centroid = self.moments.centroid();
        let [west, east] = self.extent([1., 0.]);
        let [south, north] = self.extent([0., 1.]);
        let half = (east - west).max(north - south) * 0.5;
        let precision = ((east - west).min(north - south) / 128.).clamp(0.04, 3.);
        let cell = |point: Point, half: f64| {
            let distance = self.distance(point);
            let score = distance - 0.26 * (point[0] - centroid[0]).hypot(point[1] - centroid[1]);
            Cell { point, half, distance, score, bound: score + half * 1.26 * std::f64::consts::SQRT_2 }
        };
        let midpoint = [(west + east) * 0.5, (south + north) * 0.5];
        let mut queue = BinaryHeap::from([cell(midpoint, half), cell(centroid, 0.)]);
        let mut best: Option<Cell> = None;
        while let Some(candidate) = queue.pop() {
            if best.as_ref().is_some_and(|best| candidate.bound <= best.score + precision) { break; }
            if candidate.distance > 0. && best.as_ref().is_none_or(|best| candidate.score > best.score) {
                let ll = geographic(self.plane.vector(candidate.point));
                if water.is_none_or(|map| map.land_segment(ll, ll).unwrap_or(false)) { best = Some(candidate); }
            }
            let child = candidate.half * 0.5;
            if child < precision || candidate.distance + candidate.half * std::f64::consts::SQRT_2 <= 0. { continue; }
            for dx in [-child, child] {
                for dy in [-child, child] {
                    queue.push(cell([candidate.point[0] + dx, candidate.point[1] + dy], child));
                }
            }
        }
        best.map(|cell| (cell.point, cell.distance))
    }

}

fn component([a, b]: Point, [x, y]: Point) -> f64 { a * x + b * y }

#[derive(Clone, Copy)]
struct Cell {
    point: Point,
    half: f64,
    distance: f64,
    score: f64,
    bound: f64,
}

impl PartialEq for Cell {
    fn eq(&self, other: &Self) -> bool { self.cmp(other) == Ordering::Equal }
}
impl Eq for Cell {}
impl PartialOrd for Cell {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> { Some(self.cmp(other)) }
}
impl Ord for Cell {
    fn cmp(&self, other: &Self) -> Ordering {
        self.bound.total_cmp(&other.bound).then_with(|| self.score.total_cmp(&other.score))
            .then_with(|| self.point[0].total_cmp(&other.point[0])).then_with(|| self.point[1].total_cmp(&other.point[1]))
    }
}
