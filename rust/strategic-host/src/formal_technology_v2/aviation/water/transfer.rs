use super::*;
use crate::transport::operations::{Plan,Traffic};

// 100 milli-sets of machinery × 3500 kg per set. One direct train,
// no storage credit at the receiving end until the paid unload shift.
const ENGINE_KG:u32=350;
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Feeder{pub(super) center:String,pub(super) pool:String,pub(super) d:AdminId}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Haul{
    pub(super) fare:i64,pub(super) id:u64,edge:String,due:i64,landed:Option<i64>,
}
impl Haul{
    pub(super) fn new(p:Plan)->Self{
        Self{fare:p.fare_centimes(),id:0,edge:p.route().legs[0].segment_id.clone(),due:p.arrival_minute(),landed:None}
    }
}
impl Line{
    pub(super) fn workplaces(&self,t:JobDay)->[(&String,&String,AdminId,[i64;4]);2]{
        let a=&self.route.from;
        let z=&self.route.to;
        let first=if let Some(f)=self.feeder.as_ref().filter(|_|t==Send){
            (&f.center,&f.pool,f.d,t.crew())
        }else{(&a.center,&a.pool,a.d,t.crew())};
        [first,(&z.center,&z.pool,z.d,t.ground())]
    }
    pub(super) fn crews(&self,t:JobDay)->impl Iterator<Item=(&String,[i64;4])>{
        self.workplaces(t).into_iter().filter_map(|(_,pool,_,h)|(h[3]>0).then_some((pool,h)))
    }
    pub(super) fn delivered(&self,by:i64)->bool{
        self.log.iter().any(|w|w.rail.as_ref().and_then(|h|h.landed).is_some_and(|m|m<=by))
    }
}
impl InitialWorld{
    fn feeder_train(&self,o:&str,f:&Feeder,p:&Pier,day:i64)->Option<Plan>{
        let from=f.center.strip_prefix("market:center:")?;
        let to=p.center.strip_prefix("market:center:")?;
        let net=self.transport.network();
        if !self.pier_control(f.d,o) || self.fiscal_district_owner(f.d)!=Some(o)
            || self.fiscal_district_owner(p.d)!=Some(o) || !self.pier_control(p.d,o)
            || self.validate_concession_entry(o,self.place_coordinates(from)?).is_err()
            || self.validate_concession_entry(o,self.place_coordinates(to)?).is_err()
            || self.market_center_at(from).as_ref()!=Some(&f.center)
            || net.routing_node(&p.station)!=net.routing_node(to)
            || self.administrative_opening.station_district(net,from)!=Some(f.d){return None;}
        net.segments().filter(|e|e.mode==TransportMode::Rail &&
            ((e.from==from && e.to==to)||(e.from==to && e.to==from)))
            .filter_map(|e|self.transport.flatcar_route(&e.id,from,to,day*DAY,ENGINE_KG)).min_by_key(Plan::fare_centimes)
    }
    pub(super) fn engine_origin(&self,o:&str,k:&str,p:&Pier,day:i64)->Option<Option<Feeder>>{
        let t=&self.enterprises.lines.get(k)?.plant;
        let center=self.credit_center(t).ok()?;
        let d=t.district_id;
        if self.org_registry.allocation.stopped(&t.organization(),"machinery"){return None;}
        if center==p.center{return (d==p.d).then_some(None);}
        let b=self.administrative_market_book()?;
        let node=self.macro_economy.local.get(&center)?;
        if self.macro_economy.markets()[&node.unit].id!=p.market{return None;}
        let (pool,_)=b.pool_markets.iter().find(|(a,c)|**c==center && b.fixed_residence_district(a)==Some(d)
            && b.portions(a,&center,1).len()==1 && self.air_headcount(a,day,Send.crew()))?;
        let f=Feeder{center,pool:pool.clone(),d};
        self.feeder_train(o,&f,p,day)?;
        Some(Some(f))
    }
    pub(super) fn boat_train(&self,l:&Line,day:i64)->Option<Plan>{
        let f=l.feeder.as_ref()?;
        let b=self.administrative_market_book()?;
        if b.pool_markets.get(&f.pool)!=Some(&f.center) || b.fixed_residence_district(&f.pool)!=Some(f.d){return None;}
        self.feeder_train(&l.route.owner,f,&l.route.from,day)
    }
    pub(in crate::formal_bootstrap) fn boat_engine_ids(&self)->impl Iterator<Item=u64>+'_{
        self.technology_v2.air.water.lines.values().filter_map(|l|l.log.last()?.rail.as_ref().filter(|h|h.landed.is_none()).map(|h|h.id))
    }
    pub(in crate::formal_bootstrap) fn land_boat_engines(&mut self){
        for l in self.technology_v2.air.water.lines.values_mut(){
            let Some(h)=l.log.last_mut().and_then(|w|w.rail.as_mut()).filter(|h|h.landed.is_none()) else{continue};
            let Some(to)=l.route.from.center.strip_prefix("market:center:") else{continue};
            if self.transport.completed(h.id)!=Some(to){continue;}
            self.transport.earn_line_fare(h.id,&l.route.from.market);
            self.transport.finish(h.id);
            h.landed=Some(self.clock.snapshot().total_minutes);
        }
    }
    pub(super) fn valid_boat_train(&self,l:&Line,w:&Work)->bool{
        let Some(h)=&w.rail else{return w.task!=Send};
        let Some(f)=&l.feeder else{return false};
        let Some(from)=f.center.strip_prefix("market:center:") else{return false};
        let Some(to)=l.route.from.center.strip_prefix("market:center:") else{return false};
        let net=self.transport.network();
        let Some(e)=net.segment(&h.edge) else{return false};
        if w.task!=Send || h.id==0 || h.due<=w.day*DAY || !(1..=MAX_AMOUNT/16).contains(&h.fare)
            || e.id!=h.edge || e.mode!=TransportMode::Rail || e.prototype_only || !e.bidirectional
            || net.evidence(&h.edge).is_none_or(|s|s.opened_on.is_none()) || from==to
            || !((e.from==from && e.to==to)||(e.from==to && e.to==from)){return false;}
        if let Some(m)=h.landed{return m>=h.due && m<=self.clock.snapshot().total_minutes && self.transport.plan(h.id).is_none();}
        self.transport.plan(h.id).is_some_and(|p|self.transport.traffic(h.id)==Some(Traffic::Trade)
            && self.transport.held(h.id).is_none() && p.load_units()==1 && p.route().legs.len()==1
            && p.route().legs[0].segment_id==h.edge && p.route().from==from && p.route().to==to
            && p.first_departure_minute()==w.day*DAY && p.arrival_minute()==h.due && p.fare_centimes()==h.fare)
    }
}
