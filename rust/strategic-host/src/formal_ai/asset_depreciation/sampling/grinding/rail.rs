//! A government can examine an installation only through a paid car
//! from the same works, after a loaded train has actually been unloaded.
use super::*;

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct RailOrders{
    waiting:BTreeMap<String,Observation>,
    samples:BTreeMap<String,Vec<Observation>>,
    sold:BTreeMap<String,Piece>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation{slot:String,owner:String,built:i64,unloaded:i64,qualified:bool,part:Piece}

impl RailOrders{
    pub(super) fn empty(&self)->bool{self.sold.is_empty() && self.samples.is_empty() && self.waiting.is_empty()}
    pub(super) fn records(&self)->impl Iterator<Item=&Piece>{
        self.sold.values().chain(self.waiting.values().chain(self.samples.values().flatten()).map(|s|&s.part))
    }
    pub(super) fn known(&self,owner:&str,day:i64)->bool{
        self.samples.get(owner).is_some_and(|v|v.iter().filter(|s|s.qualified && s.unloaded<=day).count()==STUDIES)
    }
}
impl Piece{
    // Price one remaining unit, including its share of the original
    // packing, inspection, blank purchase, grinding and jig invoice.
    fn rail_price(&self)->Option<i64>{
        if self.left()!=1 || self.order.qty()<=0{return None;}
        let raw=self.order.price.checked_add(self.order.paid())?;
        let share=|n:i64,d:i64|n/d+i64::from(n%d!=0);
        share(raw,self.order.qty()).checked_add(share(self.cost()?,self.count())).filter(|n|(1..=MAX_AMOUNT).contains(n))
    }
    fn rail_clear(&self,ledger:&Ledger)->bool{
        clear_order(ledger,&self.order) && !ledger.disputed(&self.output) && !ledger.disputed(&self.id())
            && self.bills("","","").iter().all(|(id,_,n,_,_)|
                !ledger.disputed(id) && ledger.payment(id).is_some_and(|r|r.amount==*n))
            && self.fitted.is_none_or(|(d,_,_)|!ledger.disputed(&format!("upkeep:{}:{d}:steel",self.order.buyer)))
    }
}
impl InitialWorld {
    pub(in crate::formal_bootstrap) fn rail_bearing_quote(&self,owner:&str,firm:&str,center:&str,day:i64)->Option<(String,i64)>{
        let p=self.technology_v2.spares.grinding.stock.get(firm)?;
        let b=self.funded_site_base(firm)?;
        if p.day>=day || p.order.center!=center || !self.technology_known_by(owner,TECH,day-1)
            || !p.rail_clear(&self.ledger) || self.maintenance_principal(b)?!=(b.organization(),b.firm())
            || self.org_registry.allocation.stopped(&b.organization(),"production")
            || self.org_registry.allocation.stopped(&b.organization(),"consumables")
            || self.enterprises.industry_wear.get(firm).is_some_and(|w|w.overdue_lines>0)
            || p.trace.as_ref().is_some_and(|t|self.copy_model(&p.order,day).as_ref()!=Some(&t.model)){return None;}
        Some((p.id(),p.rail_price()?))
    }
    pub(in crate::formal_bootstrap) fn register_flatcar_part(&mut self,owner:&str,slot:&str,firm:&str,center:&str,day:i64,sold:bool){
        if sold{
            let g=&mut self.technology_v2.spares.grinding;
            let p=g.stock.remove(firm).unwrap();
            g.rail.sold.insert(slot.into(),p);
            return;
        }
        if self.technology_known_by(owner,TECH,day-1) || self.research_committed_from(owner,TECH).is_some(){return;}
        let g=&mut self.technology_v2.spares.grinding;
        let Some(p)=g.stock.get(firm).filter(|p|p.order.center==center && p.rail_clear(&self.ledger)
            && p.fitted.is_some_and(|(d,_,_)|(1..=TERM).contains(&(day-d)))) else{return};
        if g.rail.waiting.values().chain(g.rail.samples.values().flatten()).any(|s|s.part.id()==p.id()){return;}
        g.rail.waiting.insert(slot.into(),Observation{slot:slot.into(),owner:owner.into(),
            built:day,unloaded:0,qualified:false,part:p.clone()});
    }
    fn ready_rail_study(&self,owner:&str,day:i64)->bool{
        ["gauge_blocks","self_aligning_bearings"].iter().all(|s|self.technology_known_by(owner,s,day-1))
    }
    pub(in crate::formal_bootstrap) fn observe_loaded_flatcar(&mut self,slot:&str,day:i64){
        let Some(mut s)=self.technology_v2.spares.grinding.rail.waiting.remove(slot) else{return};
        if !self.flatcar_proof(slot,&s.owner,&s.part.order.buyer,&s.part.order.center,s.built,day,true)
            || !s.part.rail_clear(&self.ledger) || self.technology_known_by(&s.owner,TECH,day-1)
            || self.research_committed_from(&s.owner,TECH).is_some(){return;}
        s.qualified=self.ready_rail_study(&s.owner,day);
        s.unloaded=day;
        let v=self.technology_v2.spares.grinding.rail.samples.entry(s.owner.clone()).or_default();
        if v.last().is_some_and(|r|!s.qualified || day-r.unloaded<INTERVAL)
            || v.iter().filter(|r|r.qualified).count()>=STUDIES{return;}
        v.push(s);
    }
    pub(super) fn validate_rail_grinding(&self)->io::Result<()>{
        let g=&self.technology_v2.spares.grinding;
        let rail=&g.rail;
        let mut parts=BTreeSet::new();
        for (slot,p) in &rail.sold{
            if !parts.insert(p.id()) || g.stock.values().any(|s|s.id()==p.id())
                || g.copies.records().any(|s|s.id()==p.id() && s.left()==0)
                || !self.flatcar_part_matches(slot,&p.order.buyer,&p.order.center,&p.id(),p.rail_price(),p.day){
                return Err(invalid("平车轴承已装用或与加工、采购发票不符"));
            }
        }
        let mut slots=BTreeSet::new();
        let mut fitted=BTreeSet::new();
        for (k,s) in rail.waiting.iter().chain(rail.samples.iter().flat_map(|(owner,v)|v.iter().map(move |s|(owner,s)))){
            let p=&s.part;
            if !slots.insert(&s.slot) || !fitted.insert(p.id())
                || !(1..=self.clock.current_day()).contains(&s.built)
                || p.fitted.is_none_or(|(d,_,_)|!(1..=TERM).contains(&(s.built-d)))
                || s.unloaded==0 && (s.slot!=*k || s.qualified)
                || s.unloaded!=0 && (s.owner!=*k || s.qualified!=self.ready_rail_study(&s.owner,s.unloaded)
                    || self.research_committed_from(&s.owner,TECH).is_some_and(|d|d<s.unloaded))
                || !self.flatcar_proof(&s.slot,&s.owner,&p.order.buyer,&p.order.center,s.built,s.unloaded,false){
                return Err(invalid("军用平车同厂实装及卸车凭据不符"));
            }
        }
        if rail.waiting.values().any(|s|s.unloaded!=0) || rail.samples.values().any(|v|v.is_empty() || v.len()>STUDIES+1
            || v.iter().filter(|s|s.qualified).count()>STUDIES || v.iter().any(|s|s.unloaded==0)
            || v.windows(2).any(|p|!p[1].qualified || p[1].unloaded.saturating_sub(p[0].unloaded)<INTERVAL)){
            return Err(invalid("平车研习周期或数量不符"));
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn recorded_rail_bearing(&self,slot:&str,day:i64,id:&str)->bool{
        self.technology_v2.spares.grinding.rail.sold.get(slot).is_some_and(|p|p.id()==id
            && p.fitted.is_none_or(|(d,_,_)|d<=day)
            && p.trace.as_ref().is_none_or(|t|self.copy_model(&p.order,day).as_ref()==Some(&t.model)))
    }
    pub(in crate::formal_bootstrap) fn rail_grinder_site(&self,owner:&str)->bool{
        self.technology_v2.spares.grinding.rail.samples.get(owner).is_some_and(|v|v.iter().any(|s|
            s.part.rail_clear(&self.ledger)
                && self.flatcar_proof(&s.slot,owner,&s.part.order.buyer,&s.part.order.center,s.built,s.unloaded,true)))
    }
    pub(super) fn rail_grinder_record(&self,owner:&str,day:i64)->bool{
        self.technology_v2.spares.grinding.rail.samples.get(owner).and_then(|v|v.first()).is_some_and(|s|s.unloaded<=day)
    }
    pub(super) fn rail_grinder_evidence(&self,owner:&str)->Option<(&'static str,usize,u32,(&'static str,&'static str))>{
        let v=self.technology_v2.spares.grinding.rail.samples.get(owner)?;
        let label=if v.last()?.qualified{"实装轴承厂军用平车载运卸车"}else{"军用平车实卸，待补精磨前置"};
        Some((TECH,v.iter().filter(|s|s.qualified).count().max(1),v.last()?.unloaded as u32,(label,"批")))
    }
}
