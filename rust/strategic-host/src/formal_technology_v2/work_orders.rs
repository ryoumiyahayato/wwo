//! Five separate paid operations span the original study time. Never replay
//! opening ledgers. Old appropriations continue under their original terms.
use super::*;

const COUNT:usize=5;
const STEAM:&str="steam_railway";
const PANELS:&str="prefabricated_housing";
const RECOVERY:&str="postwar_reconstruction";
const TOPICS:[(&str,&str);3]=[
    (STEAM,"跨区实修后同段蒸汽专班交运返库"),
    (PANELS,"跨区旧房维修与传统住宅交付不足"),
    (RECOVERY,"不同战区的原工单与竞争用途"),
];

#[derive(Default,Serialize,Deserialize)]
#[serde(transparent)]
pub(super) struct Orders(BTreeMap<String,BTreeMap<String,Vec<Proof>>>);

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) enum Proof {
    Rail(reconstruction::Job,u64,i64),
    Housing(prefab::Report),
    Recovery(reconstruction::Job),
}

impl Proof {
    fn subject(&self)->&'static str {
        match self {Self::Rail(..)=>STEAM,Self::Housing(_)=>PANELS,Self::Recovery(_)=>RECOVERY}
    }
    fn place(&self)->(&str,i64,AdminId){
        match self {
            Self::Rail(j,_,day)=>{let (s,_,d)=j.observation_site();(s,*day,d)},
            Self::Recovery(j)=>j.observation_site(),
            Self::Housing(r)=>r.observation_site(),
        }
    }
    fn key(&self)->String{
        match self {
            Self::Rail(j,..)|Self::Recovery(j)=>j.key(),
            Self::Housing(r)=>r.standard(),
        }
    }
    fn comparable(&self,other:&Self)->bool{
        if self.place().2==other.place().2{return false;}
        match (self,other) {
            (Self::Recovery(a),Self::Recovery(b))=>a.different_event(b),
            (Self::Rail(a,..),Self::Rail(b,..))=>a.different_section(b),
            (Self::Housing(a),Self::Housing(b))=>a.different_site(b),
            _=>false,
        }
    }
    fn clear(&self,w:&InitialWorld)->bool{
        let l=&w.ledger;
        match self {
            Self::Rail(j,t,d)=>j.repair_clear(l) && w.works_steam_delivery(*t,j.section(),j.observation_site().1,*d,true),
            Self::Recovery(j)=>j.repair_clear(l),
            Self::Housing(r)=>r.clean(l) && !l.disputed(&format!("{}:repair",r.standard())),
        }
    }
    fn paid(&self,w:&InitialWorld)->bool{
        match self {
            Self::Rail(j,t,d)=>j.restored_slot() && w.valid_rebuilding_bill(j).is_some()
                && w.service_observation_allowed(j.observation_site().0,STEAM,j.observation_site().1)
                && w.works_steam_delivery(*t,j.section(),j.observation_site().1,*d,false),
            Self::Recovery(j)=>j.competing_uses() && w.valid_rebuilding_bill(j).is_some(),
            Self::Housing(r)=>w.paid_housing_comparison(r),
        }
    }
}
impl Orders {
    pub(super) fn empty(&self)->bool {self.0.is_empty()}
    fn rows(&self,owner:&str,id:&str)->&[Proof]{
        self.0.get(owner).and_then(|map|map.get(id)).map_or(&[],Vec::as_slice)
    }
    pub(super) fn learned(&self,owner:&str,id:&str,day:i64)->bool{
        self.rows(owner,id).get(COUNT-1).is_some_and(|p|p.subject()==id && p.place().1<=day)
    }
    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_ {
        self.0.values().flat_map(|m|m.values()).flatten().flat_map(|p|{
            let key=p.key();
            let wage=matches!(p,Proof::Housing(_)).then(||format!("{key}:repair"));
            std::iter::once(key).chain(wage)
        })
    }
    pub(super) fn evidence(&self,owner:&str)->Vec<(&'static str,usize,u32,(&'static str,&'static str))>{
        TOPICS.into_iter().filter_map(|(id,n)|{
            let v=self.rows(owner,id);
            Some((id,v.len(),v.last()?.place().1.try_into().ok()?,(n,"单")))
        }).collect()
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn paid_works_receipts(&self)->impl Iterator<Item=String>+'_{
        self.technology_v2.paid_works.receipts()
    }
    fn works_interval(&self,id:&str)->i64{
        i64::from(self.technologies()[id].research_days.div_ceil((COUNT-1) as u16)).max(1)
    }
    fn works_fit(&self,prior:&[Proof],p:&Proof)->bool{
        let (org,day,_)=p.place();
        let id=p.subject();
        day>0
            && prior.last().is_none_or(|a|day-a.place().1>=self.works_interval(id))
            && (prior.len()!=1 || p.comparable(&prior[0]))
            && self.service_observation_allowed(org,id,day)
    }
    pub(super) fn pending_paid_works(&self,org:&str,id:&str,day:i64)->bool{
        let rows=self.technology_v2.paid_works.rows(org,id);
        rows.len()==COUNT-1 && (0..=self.works_interval(id)+28).contains(&(day-rows[COUNT-2].place().1))
            && rows.iter().all(|p|p.clear(self))
    }
    pub(super) fn observe_paid_work(&mut self,p:Proof)->bool{
        let (org,day,_)=p.place();
        let id=p.subject();
        let b=&self.technology_v2.paid_works;
        let v=b.rows(org,id);
        if v.len()>=COUNT || self.research_committed_from(org,id).is_some()
            || self.technology_known_by(org,id,day) || !self.works_fit(v,&p)
            || !p.clear(self) || !v.iter().all(|r|r.clear(self))
            || b.0.get(org).is_some_and(|topics|topics.values().flatten().any(|a|a.key()==p.key()))
        {return false;}
        self.technology_v2.paid_works.0.entry(org.into()).or_default().entry(id.into()).or_default().push(p);
        true
    }
    pub(in crate::formal_bootstrap) fn validate_paid_works(&self)->io::Result<()>{
        let mut used=BTreeSet::new();
        let mut trains=BTreeSet::new();
        let bad=||invalid("工单学习的实付、主体、地区、工期或立项日期不符");
        for (org,topics) in &self.technology_v2.paid_works.0{
            if topics.is_empty() || self.political_organization(org).is_none(){return Err(bad());}
            for (id,v) in topics {
                if !TOPICS.iter().any(|(k,_)|*k==id.as_str()){return Err(bad());}
                let paid=self.research_committed_from(org,id);
                if v.is_empty() || v.len()>COUNT || paid.is_some() && v.len()==COUNT{return Err(bad());}
                for (i,p) in v.iter().enumerate(){
                    let (owner,day,_)=p.place();
                    if owner!=org || p.subject()!=id || day<1 || !used.insert(p.key()) || paid.is_some_and(|d|d<day)
                        || day>self.clock.current_day() || !self.works_fit(&v[..i],p) || !p.paid(self)
                        || matches!(p,Proof::Rail(_,t,_) if !trains.insert(*t)){return Err(bad());}
                }
            }
        }
        Ok(())
    }
}
