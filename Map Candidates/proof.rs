#![allow(dead_code)]
mod battlefield_terrain{pub const REGION_BOUNDS:[f64;4]=[-22500.,-22500.,27500.,27500.];}
mod military_grid;
mod terrain{#[derive(Clone)]pub(crate) struct SharedElevation(pub bool);pub struct S(bool);impl SharedElevation{pub fn sampler(&self)->S{S(self.0)}}impl S{pub fn sample(&mut self,p:[f64;2])->std::io::Result<f64>{if !self.0{return Err(std::io::Error::other("missing tile"))}Ok(p[1])}}}
mod visual_elevation;
use military_grid::MilitaryCell;use visual_elevation::{PreviewLoader,Surface};
fn main(){let c=MilitaryCell::at([109.48,30.28],50).unwrap();let w=PreviewLoader::start().unwrap();let prev=w.select(c,Some(terrain::SharedElevation(true)),10000.);let t=w.select(c,Some(terrain::SharedElevation(false)),0.);
let until=std::time::Instant::now()+std::time::Duration::from_secs(5);loop{assert!(std::time::Instant::now()<until);if let Some(g)=w.take(t){assert!(w.take(prev).is_none());assert_eq!(g.rect,[-22500.,-22500.,27500.,27500.]);assert_eq!(g.heights.len(),4225);assert!(g.heights.iter().all(Option::is_none));assert_eq!(g.surface_m(0,Surface::Water{surface_m:0.}),Some(0.));assert_eq!(g.surface_m(0,Surface::Unclassified),None);break}std::thread::yield_now()}
for j in 0..=64{for i in 0..=64{let local=[-22500.+50000.*(i as f64)/64.,-22500.+50000.*(j as f64)/64.];let g=c.local_to_lon_lat(local);println!("{i},{j},{},{}",g[0],g[1]);}}
}

