// Isolated host-module prototype; call from a single bounded background worker only.
// Samples are absolute metres; never treat unavailable data as sea level.
use crate::{military_grid::MilitaryCell, terrain::SharedElevation};
pub(crate) struct HeightGrid {pub side:usize,pub rect:[f64;4],pub heights:Vec<Option<f32>>}
pub(crate) fn sample_grid(cell:MilitaryCell, source:&SharedElevation, exterior_m:f64, cancelled:impl Fn()->bool)->Option<HeightGrid>{
    if !exterior_m.is_finite() || !(0.0..=25000.0).contains(&exterior_m){return None}
    let [x0,z0,x1,z1]=if cell.size_km==50 {crate::battlefield_terrain::REGION_BOUNDS} else {let s=cell.step_m()/2.0;[-s,-s,s,s]};
    let rect=[x0-exterior_m,z0-exterior_m,x1+exterior_m,z1+exterior_m];
    const N:usize=65;
    let mut heights=Vec::with_capacity(N*N);
    let mut sampler=source.sampler();
    let mut missing=std::collections::HashSet::new();
    for j in 0..N{
        if cancelled(){return None}
        for i in 0..N{
            let p=[rect[0]+(rect[2]-rect[0])*i as f64/(N-1) as f64,rect[1]+(rect[3]-rect[1])*j as f64/(N-1) as f64];
            let [lon,lat]=cell.local_to_lon_lat(p);
            heights.push(if lon.is_finite() && (-90.0..=90.0).contains(&lat){
                let u=(lon+180.0).rem_euclid(360.0);
                let key=((u*256.0/360.0).floor() as i32,(((90.0-lat)*128.0/180.0).floor() as i32).min(127));
                if missing.contains(&key){None}else{match sampler.sample([u-180.0,lat]){
                    Ok(h) if h.is_finite()=>Some(h as f32),
                    Err(_)=>{missing.insert(key);None},_=>None}}
            }else{None});
        }
    }
    Some(HeightGrid{side:N,rect,heights})
}


// Standalone, read-only terrain inspector. Never bind this to playable terrain until
// rendering, placement and collision refer to the same elevation datum.
use std::sync::{Arc,Mutex,Condvar};
use std::sync::atomic::{AtomicU64,Ordering};
struct Request{ticket:u64,cell:MilitaryCell,outer:f64,source:SharedElevation}
#[derive(Default)]
struct State{queued:Option<Request>,done:Option<(u64,HeightGrid)>,stop:bool}
pub(crate) struct PreviewLoader{state:Arc<(Mutex<State>,Condvar)>,latest:Arc<AtomicU64>}
impl PreviewLoader{
    pub(crate) fn start()->std::io::Result<Self>{
        let state=Arc::new((Mutex::new(State::default()),Condvar::new()));let latest=Arc::new(AtomicU64::new(0));
        let s=state.clone();let t=latest.clone();
        std::thread::Builder::new().name("cartographic-dem".into()).spawn(move||{
            loop{let (m,cv)=&*s;let Ok(g)=m.lock() else{return};
                let Ok(mut g)=cv.wait_while(g,|q|q.queued.is_none()&&!q.stop) else{return};
                if g.stop{return} let Some(r)=g.queued.take() else{continue};drop(g);
                let grid=sample_grid(r.cell,&r.source,r.outer,||t.load(Ordering::Acquire)!=r.ticket);
                if let Some(grid)=grid{if let Ok(mut g)=m.lock(){if !g.stop&&t.load(Ordering::Acquire)==r.ticket{
                    g.done=Some((r.ticket,grid));}}}
            }
        })?;Ok(Self{state,latest})
    }
    // Call only on selection change, not on every frame. A None source invalidates the previous view.
    pub(crate) fn select(&self,cell:MilitaryCell,source:Option<SharedElevation>,outer:f64)->u64{
        let(mut guard,cv)=(self.state.0.lock().unwrap(),&self.state.1);
        let ticket=self.latest.fetch_add(1,Ordering::AcqRel)+1;guard.done=None;
        guard.queued=source.map(|source|Request{ticket,cell,source,outer});cv.notify_one();ticket
    }
    pub(crate) fn take(&self,ticket:u64)->Option<HeightGrid>{
        let mut s=self.state.0.try_lock().ok()?;if s.done.as_ref()?.0!=ticket{return None} s.done.take().map(|(_,g)|g)
    }
}
impl Drop for PreviewLoader{fn drop(&mut self){self.latest.fetch_add(1,Ordering::AcqRel);if let Ok(mut s)=self.state.0.lock(){s.stop=true;s.queued=None;self.state.1.notify_one()}}}
pub(crate) enum Surface{Land,Water{surface_m:f32},Unclassified}
impl HeightGrid{
    // Unknown or bad classification = no preview geometry. Do not infer water from height sign.
    pub(crate) fn surface_m(&self,i:usize,kind:Surface)->Option<f32>{
        if i>=self.heights.len(){return None}
        match kind{Surface::Water{surface_m} if surface_m.is_finite()=>Some(surface_m),
            Surface::Land=>self.heights[i],_=>None}
    }
}
