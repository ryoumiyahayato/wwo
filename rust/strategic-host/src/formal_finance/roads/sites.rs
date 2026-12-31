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
struct Bridge {edge_id:String,#[serde(default)]shared_edges:Vec<Binding>}

fn lines(bytes:&[u8])->impl Iterator<Item=io::Result<String>>+'_ {
    BufReader::new(flate2::read::GzDecoder::new(bytes)).lines()
}
struct Alignment {
    terminals:[(String,Point);2],points:Vec<Point>,km:f64,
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
    for row in lines(include_bytes!("../../../../../data/world_map/corridors_1900/bridges_1900.jsonl.gz")) {
        let b:Bridge=serde_json::from_str(&row?)?;
        excluded.insert(b.edge_id);
        excluded.extend(b.shared_edges.into_iter().map(|b|b.edge_id));
    }
    let mut result=BTreeMap::new();
    for row in lines(include_bytes!("../../../../../data/world_map/corridors_1900/corridors.jsonl.gz")) {
        let row=row?;
        let leg:Leg=serde_json::from_str(&row)?;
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
            result.insert(leg.edge_id.to_owned(),Alignment{terminals:[a.clone(),b.clone()],points:shape.lon_lat,km:leg.km});
        }
    }
    Ok(result)
}

#[derive(Clone)]
pub(super) struct Site {
    pub(super) source:String,pub(super) ends:[String;2],pub(super) districts:[AdminId;2],
    pub(super) metres:u32,pub(super) crosses:BTreeSet<AdminId>,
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
        for w in points.windows(2) {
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
        (1..=1_000_000).contains(&metres).then(||Site{source:source.into(),ends,districts,crosses,metres})
    }
    fn road_survey(&self)->&Survey {
        static RAW:std::sync::OnceLock<io::Result<BTreeMap<String,Alignment>>>=std::sync::OnceLock::new();
        self.finance.roads.sites.get_or_init(||{
            let mut out=Survey::default();
            if !self.administrative_opening.has_road_geography() {
                out.issue=Some("道路勘测缺行政栅格或正式水域资料".into());
            } else {
                match RAW.get_or_init(read) {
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
