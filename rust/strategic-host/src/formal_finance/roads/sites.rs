//! Road geometry is read only. No city centroid substitution, rail transfer,
//! ferry or unverified deck is admitted as a piece of the new public road.
use super::*;
use crate::transport::{NodeKind,map_data::distance_km};
use std::io::{BufRead,BufReader};

type Point=[f64;2];
#[derive(Deserialize)]
struct Node {node_id:String,members:Vec<Member>}
#[derive(Deserialize)]
struct Member {kind:String,transport_node_id:Option<String>,lon_lat:Point}
#[derive(Deserialize)]
struct Leg {
    edge_id:String,leg:u32,mode:String,from_id:String,to_id:String,
    corridor_from:String,corridor_to:String,km:f64,
}
#[derive(Deserialize)]
struct Shape {lon_lat:Vec<Point>}
#[derive(Deserialize)]
struct Binding {edge_id:String}
#[derive(Deserialize)]
struct Bridge {
    edge_id:String,leg:u32,water_source:String,banks_lon_lat:[Point;2],span_meters:f64,
    #[serde(default)]shared_edges:Vec<Binding>,
}
#[derive(Clone,Copy)]
struct River {approaches:[Point;2],banks:[Point;2],span_mm:u32}

fn lines(bytes:&[u8])->impl Iterator<Item=io::Result<String>>+'_ {
    BufReader::new(flate2::read::GzDecoder::new(bytes)).lines()
}
struct Alignment {
    terminals:[(String,Point);2],points:Vec<Point>,km:f64,
    river:Option<River>,
}
fn crossing(p:&Bridge,legs:&[(Leg,Shape)],nodes:&BTreeMap<String,(String,Point)>)->Option<Alignment> {
    let [(a,left),(b,over),(c,right)]=legs else{return None};
    let [start,end]=over.lon_lat.as_slice() else{return None};
    if (a.leg,b.leg,c.leg)!=(0,1,2) || a.mode!="land" || b.mode!="ferry" || c.mode!="land"
        || a.from_id!=a.corridor_from || c.to_id!=a.corridor_to || a.to_id!=b.from_id || b.to_id!=c.from_id
        || legs.iter().any(|(l,s)|l.corridor_from!=a.from_id || l.corridor_to!=c.to_id || l.km<=0. || s.lon_lat.len()<2)
        || left.lon_lat.last()!=Some(start) || right.lon_lat.first()!=Some(end) || a.from_id==c.to_id {return None;}
    let terminals=[nodes.get(&a.from_id)?.clone(),nodes.get(&c.to_id)?.clone()];
    let [x,y]=p.banks_lon_lat;
    // P77 pulls the dry ends back by up to half a metre on each bank.
    // Match the P78 survey in the same direction, allowing rounding.
    if terminals[0].0==terminals[1].0 || distance_km(*start,x)>0.001 || distance_km(*end,y)>0.001
        || p.span_meters<=0. || (distance_km(x,y)*1000.-p.span_meters).abs()>0.05*p.span_meters {return None;}
    let river=River{approaches:[*start,*end],banks:[x,y],span_mm:(1000.*p.span_meters).round() as u32};
    let points=left.lon_lat.iter().chain(&right.lon_lat).copied().collect();
    Some(Alignment{terminals,points,km:a.km+c.km+distance_km(*start,*end),river:Some(river)})
}
fn read()->io::Result<BTreeMap<String,Alignment>> {
    let mut nodes=BTreeMap::new();
    for row in lines(include_bytes!("../../../../../data/world_map/corridors_1900/nodes.jsonl.gz")) {
        let node:Node=serde_json::from_str(&row?)?;
        let mut stations=node.members.into_iter().filter(|m|m.kind=="station");
        let Some(s)=stations.next() else{continue};
        if let Some(id)=s.transport_node_id.filter(|_|stations.next().is_none()) {
            nodes.insert(node.node_id,(id,s.lon_lat));
        }
    }
    let mut excluded=BTreeSet::new();
    let mut bridges=BTreeMap::new();
    let mut legs=BTreeMap::<String,Vec<(Leg,Shape)>>::new();
    for row in lines(include_bytes!("../../../../../data/world_map/corridors_1900/bridges_1900.jsonl.gz")) {
        let b:Bridge=serde_json::from_str(&row?)?;
        let unique=excluded.insert(b.edge_id.clone());
        for share in &b.shared_edges {
            excluded.insert(share.edge_id.clone());
            bridges.remove(&share.edge_id);
        }
        if unique && b.leg==1 && b.water_source=="qwg_river" {
            bridges.insert(b.edge_id.clone(),b);
        } else {bridges.remove(&b.edge_id);}
    }
    let mut result=BTreeMap::new();
    for row in lines(include_bytes!("../../../../../data/world_map/corridors_1900/corridors.jsonl.gz")) {
        let row=row?;
        let leg:Leg=serde_json::from_str(&row)?;
        if bridges.contains_key(&leg.edge_id) && nodes.contains_key(&leg.corridor_from) && nodes.contains_key(&leg.corridor_to) {
            legs.entry(leg.edge_id.clone()).or_default().push((leg,serde_json::from_str(&row)?));
            continue;
        }
        if leg.leg!=0 || leg.mode!="land" || leg.from_id!=leg.corridor_from || leg.to_id!=leg.corridor_to
            || leg.km<=0. || result.contains_key(&leg.edge_id) {
            result.remove(&leg.edge_id);
            excluded.insert(leg.edge_id);
            continue;
        }
        if excluded.contains(&leg.edge_id) {continue;}
        let (Some(a),Some(b))=(nodes.get(&leg.from_id),nodes.get(&leg.to_id)) else{continue};
        let shape:Shape=serde_json::from_str(&row)?;
        if a.0!=b.0 && shape.lon_lat.len()>=2 {
            result.insert(leg.edge_id.to_owned(),Alignment{terminals:[a.clone(),b.clone()],points:shape.lon_lat,km:leg.km,river:None});
        }
    }
    for (key,parts) in legs {
        if let Some(s)=crossing(&bridges[&key],&parts,&nodes) {result.insert(key,s);}
    }
    Ok(result)
}

#[derive(Clone)]
pub(super) struct Site {
    pub(super) source:String,pub(super) ends:[String;2],pub(super) districts:[AdminId;2],
    pub(super) metres:u32,pub(super) crosses:BTreeSet<AdminId>,
    pub(super) span_mm:Option<u32>,
    pub(super) banks:Option<[Point;2]>,
    pub(super) approaches:Option<[Point;2]>,
}
#[derive(Default)]
pub(super) struct Survey {
    sites:BTreeMap<String,Site>,
    issue:Option<String>,
}
impl InitialWorld {
    fn survey_road(&self,source:&str,a:&Alignment,issue:&mut Option<String>)->Option<Site> {
        let net=self.transport.network();
        let opening=&self.administrative_opening;
        let mut points=a.points.clone();
        let mut km=a.km;
        let ends=a.terminals.clone().map(|t|t.0);
        for (i,(id,registered)) in a.terminals.iter().enumerate() {
            if net.node(id)?.kind!=NodeKind::City {return None;}
            let real=net.node_coordinates(id)?;
            let exit=if i==0 {points[0]} else {*points.last()?};
            km+=distance_km(real,*registered)+distance_km(*registered,exit);
            if i==0 {points.splice(0..0,[real,*registered]);}
            else {points.extend([*registered,real]);}
        }
        points.dedup();
        let mut span_mm=None;
        for w in points.windows(2) {
            if let Some(r)=a.river.filter(|r|w==r.approaches.as_slice()) {
                if span_mm.replace(r.span_mm).is_some() {return None;}
                let [left,right]=r.banks;
                let inset=(250./f64::from(r.span_mm)).min(0.1);
                let at=|t:f64|[left[0]+(right[0]-left[0])*t,left[1]+(right[1]-left[1])*t];
                match opening.crossing_water(at(inset),at(1.-inset)) {
                    Ok(true)=>continue,
                    Ok(false)=>return None,
                    Err(e)=>{issue.get_or_insert_with(||format!("桥位水文资料读取失败 · {source} · {e}"));return None;}
                }
            }
            match opening.land_segment(w[0],w[1]) {
                Ok(true)=>{},
                Ok(false)=>return None,
                Err(e)=>{issue.get_or_insert_with(||format!("道路水文资料读取失败 · {source} · {e}"));return None;}
            }
        }
        let districts=[opening.station_district(net,&ends[0])?,opening.station_district(net,&ends[1])?];
        let mut crosses=opening.districts_on_alignment(&points)?;
        crosses.extend(districts);
        let metres=(km*1000.).ceil() as u32;
        if span_mm.is_some()!=a.river.is_some() {return None;}
        (1..=1_000_000).contains(&metres).then(||Site{source:source.into(),ends,districts,crosses,metres,span_mm,
            banks:a.river.map(|r|r.banks),approaches:a.river.map(|r|r.approaches)})
    }
    fn road_alignments() -> &'static io::Result<BTreeMap<String, Alignment>> {
        static RAW: std::sync::OnceLock<io::Result<BTreeMap<String, Alignment>>> = std::sync::OnceLock::new();
        RAW.get_or_init(read)
    }

    /// Only decode immutable, embedded alignments. Actual site surveys depend
    /// on the selected world's geography and stay in their original order.
    pub fn preload_road_alignments() {
        let _ = Self::road_alignments();
    }

    fn road_survey(&self)->&Survey {
        self.finance.roads.sites.get_or_init(||{
            let mut out=Survey::default();
            if !self.administrative_opening.has_road_geography() {
                out.issue=Some("道路勘测缺行政栅格或正式水域资料".into());
            } else {
                match Self::road_alignments() {
                    Err(e)=>out.issue=Some(format!("廊道或桥位资料读取失败 · {e}")),
                    Ok(raw)=>for (key,a) in raw {
                        if let Some(site)=self.survey_road(key,a,&mut out.issue) {out.sites.insert(key.clone(),site);}
                    },
                }
            }
            out
        })
    }
    pub(super) fn road_sites(&self)->&BTreeMap<String,Site> {&self.road_survey().sites}
    pub(super) fn road_source_issue(&self)->Option<&str> {self.road_survey().issue.as_deref()}
    pub(super) fn road_owner<'a>(&'a self,site:&Site)->Option<&'a str> {
        let owner=self.fiscal_district_owner(site.districts[0])?;
        site.crosses.iter().all(|&d|self.fiscal_district_owner(d)==Some(owner)
            && self.jurisdiction_controller(d)==Some(owner) && self.administration().get(d).is_some_and(|r|
                !r.contested && r.occupation==crate::administrative::Occupation::Unoccupied))
            .then_some(owner)
    }
}
