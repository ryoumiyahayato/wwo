// One engine can go into one frame only. Reserve after civil contracts;
// use the same original shift receipt, spare stock and seller as the school.
use super::*;
use crate::formal_bootstrap::technology_v2::tariff_shift_present;

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Offer{maker:String,signer:String,day:i64,works:String,owner:String}
impl Offer{
    fn key(&self)->String{format!("watch:engine:{self:?}")}
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Engine{
    pub(super) source:String,
    pub(super) permit:Option<Offer>,
}
const PARTS:i64=38;

pub(super) fn frame(n:u8)->Vec<(&'static str,i64)>{
    if n==1{vec![("cotton_cloth",22),("lumber",130),("machinery",PARTS)]}else{Vec::new()}
}
pub(super) fn hours(n:u8)->[i64;4]{[2,3,1,if n==13{4}else{8}]}

impl Job{
    pub(super) fn engine(&self)->bool{matches!(self.mission,Mission::Fighter(fighter::Task::Frame(1))|Mission::Bomber(bomber::Task::Frame(1)))
        || matches!(&self.mission,Mission::Float(p) if p.engine()) || self.deck().is_some_and(deck::Deck::engine)}
}
impl InitialWorld{
    pub(super) fn expire_engine_offers(&mut self,day:i64){self.armies.air.offers.retain(|_,p|day-p.day<=28);}
    pub(super) fn frame_viable(&self,b:&AirBase)->bool{self.engine_supplier(b).is_some()}
    fn engine_supplier(&self,b:&AirBase)->Option<String>{
        let p=&self.enterprises.lines.get(&b.works)?.plant;
        let maker=p.organization();
        if p.firm()!=b.works || p.recipe!="machine_works" || p.district_id!=b.d || self.credit_center(p).ok()?!=b.center
            || self.org_registry.allocation.stopped(&maker,"production") || self.org_registry.allocation.stopped(&maker,"machinery")
            || self.maintenance_principal(p)!=Some((maker.clone(),b.works.clone()))
            || self.civilian_engine_committed(&b.works){return None;}
        Some(maker)
    }
    pub(super) fn engine_available(&self,j:&Job)->bool{
        let Some(maker)=self.engine_supplier(&j.base) else{return false;};
        if !self.player_directs(&maker){return !self.armies.air.offers.contains_key(&j.base.works);}
        self.armies.air.offers.get(&j.base.works).is_some_and(|p|p.maker==maker && p.owner==j.owner
            && p.signer==self.player && (1..=28).contains(&(j.day-p.day)) && self.org_can_borrow_or_transfer_asset(&maker,&p.signer))
    }
    pub(super) fn engine_issue(&self,j:&Job)->Option<Engine>{
        if !self.engine_available(j){return None;}
        let b=&j.base;
        let p=&self.enterprises.lines.get(&b.works)?.plant;
        let id=self.truck_shift(p,j.day as u32)?;
        if self.ledger.disputed(&id) || self.macro_economy.spare_output(&b.center)<PARTS
            || p.outputs.get("machinery")?.checked_mul(*self.enterprises.industry_daily_batches.get(&b.works)?)?<PARTS{return None;}
        Some(Engine{source:id,permit:self.armies.air.offers.get(&b.works).cloned()})
    }
    pub(super) fn deliver_engine(&mut self,r:&Entry){
        let b=&r.job.base;
        let i=r.job.lots().iter().position(|p|p.0=="machinery").unwrap();
        self.macro_economy.seal_spares(&b.center,&b.works,PARTS);
        self.macro_economy.deliver_spares(&b.center,PARTS,r.prices[i]);
        self.armies.air.offers.remove(&b.works);
    }
    pub(in crate::formal_bootstrap) fn validate_fighter_issues<'a>(&'a self,trucks:&BTreeSet<(Option<&str>,u32)>,
        slots:&mut BTreeMap<(&'a str,i64),String>)->io::Result<()>{
        let bad=||invalid("军用机架原厂、班次或供货令不符");
        for r in self.armies.air.logs.values().flatten(){
            let j=&r.job;
            let b=&j.base;
            if j.engine()!=r.engine.is_some(){return Err(bad());}
            let Some(e)=&r.engine else{continue;};
            let p=self.funded_site_base(&b.works).filter(|p|p.recipe=="machine_works" && p.district_id==b.d).ok_or_else(bad)?;
            if trucks.contains(&(Some(b.works.as_str()),j.day as u32)) || slots.insert((&b.works,j.day),j.batch()).is_some()
                || !tariff_shift_present(&self.ledger,p,j.day as u32,&e.source)
                || e.permit.as_ref().is_some_and(|a|a.works!=b.works || a.owner!=j.owner || a.maker.is_empty()
                    || a.signer.is_empty() || a.day<0 || !(1..=28).contains(&(j.day-a.day))){return Err(bad());}
        }
        let now=self.clock.current_day();
        if self.armies.air.offers.iter().any(|(works,p)|works!=&p.works || p.owner.is_empty() || p.maker.is_empty()
            || p.signer.is_empty() || p.day<0 || p.day>now || now-p.day>28 || self.funded_site_base(works).is_none()){return Err(bad());}
        Ok(())
    }
    fn fighter_offer(&self,o:&str)->Option<Offer>{
        let works=self.organization(o)?.firm.as_deref()?;
        let p=&self.enterprises.lines.get(works)?.plant;
        let gov=self.jurisdiction_controller(p.district_id)?;
        let day=self.clock.current_day();
        if !self.player_directs(o) || !self.org_can_borrow_or_transfer_asset(o,&self.player)
            || self.armies.air.offers.contains_key(works){return None;}
        let b=self.military_airfields(gov,day+1).into_iter().find(|b|b.works==works)?;
        let log=self.armies.air.logs.get(&b.trainer).map(Vec::as_slice).unwrap_or_default();
        let fighter=self.technology_known_by(gov,fighter::TOPIC,day)
            && !log.iter().any(|e|matches!(e.job.mission,Mission::Fighter(fighter::Task::Frame(1))));
        let bomber=self.technology_known_by(gov,bomber::TOPIC,day)
            && !log.iter().any(|e|matches!(e.job.mission,Mission::Bomber(bomber::Task::Frame(1))));
        let sea=self.technology_known_by(gov,float::TOPIC,day)
            && !log.iter().any(|e|matches!(&e.job.mission,Mission::Float(p) if p.engine()))
            && self.military_seaplane_lane(&b).is_some();
        let deck=self.technology_known_by(gov,"aircraft_carriers",day)
            && self.naval_fleets().iter().any(|(id,f)|f.ships.carriers>0 && self.carrier_at_home(id,gov))
            && self.military_seaplane_lane(&b).is_some();
        if self.engine_supplier(&b)?.as_str()!=o || !(fighter || bomber || sea || deck){return None;}
        Some(Offer{maker:o.into(),owner:gov.into(),signer:self.player.clone(),day,works:works.into()})
    }
    pub(in crate::formal_bootstrap) fn air_engine_choices(&self,o:&str)->Vec<(String,String)>{
        if !self.player_directs(o){return vec![];}
        if let Some(v)=self.armies.air.offers.values().find(|v|v.maker==o){
            return vec![(format!("watch:withdraw:{}",v.works),format!("撤回{}军机件供货令",v.works))];
        }
        self.fighter_offer(o).map(|v|(v.key(),format!("{} · 同意向{}供一班军机件38千分组，28日内由政府另签采购",v.works,v.owner)))
            .into_iter().collect()
    }
    pub(super) fn sign_engine(&mut self,o:&str,key:&str)->io::Result<()>{
        if !self.air_engine_choices(o).iter().any(|(k,_)|k==key){return Err(invalid("军机供货令已变"));}
        if let Some(f)=key.strip_prefix("watch:withdraw:"){self.armies.air.offers.remove(f);}
        else{
            let p=self.fighter_offer(o).ok_or_else(||invalid("军机件工厂不可供货"))?;
            self.armies.air.offers.insert(p.works.clone(),p);
        }
        Ok(())
    }
}
