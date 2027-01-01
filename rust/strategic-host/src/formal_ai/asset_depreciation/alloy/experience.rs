//! The paying buyer may compare five independently invoiced fittings.
//! A downstream purchaser of armaments did not buy the mill's fitting.
use super::*;

const ID:&str="alloy_steel";
const COUNT:usize=5;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
enum Accepted {
    Trial { boat:String, day:u32 },
    Repair(Bid),
}

impl Accepted {
    fn day(&self)->u32 {match self {Self::Trial{day,..}=>*day,Self::Repair(b)=>b.day}}
}

#[derive(Default,Serialize,Deserialize)]
#[serde(transparent)]
pub(super) struct Experience(BTreeMap<String,Vec<Accepted>>);
impl Experience {
    pub(super) fn empty(&self)->bool{self.0.is_empty()}
    pub(super) fn retained(&self)->impl Iterator<Item=String>+'_{
        self.0.values().flatten().filter_map(|r|match r {
            Accepted::Repair(b)=>Some([b.output.clone(),b.shift.clone(),b.batch()]),
            _=>None,
        }).flatten()
    }
}
impl InitialWorld {
    fn fitting_interval(&self)->u32{
        u32::from(self.technologies()[ID].research_days.div_ceil((COUNT-1) as u16)).max(1)
    }
    fn fittings_compared(&self,owner:&str)->&[Accepted]{
        self.technology_v2.alloy.yard.experience.0.get(owner).map_or(&[],Vec::as_slice)
    }
    fn fitting_eligible(&self,owner:&str,a:&Accepted)->bool{
        let day=i64::from(a.day());
        if day<1 {return false;}
        match a {
            Accepted::Trial{boat,..}=>self.technology_v2.alloy.yard.lots.get(boat)
                .is_some_and(|l|l.melt.buyer==owner && l.melt.shift==*boat
                    && l.trial.as_ref().is_some_and(|w|w.day==day))
                && self.service_observation_allowed(owner,ID,day),
            Accepted::Repair(b)=>{
                let row=&self.technologies()[ID];
                self.funded_site_base(&b.buyer).is_some_and(|p|p.organization()==owner
                    && matches!(p.recipe.as_str(),"railway_works"|"arms_factory"))
                    && i64::from(row.available_from)<=crate::calendar::date_at_day(day-1).0
                    && self.retained_prerequisites(owner,row,day-1)
                    && !self.technology_known_by(owner,ID,day-1)
            }
        }
    }
    fn fitting_clear(&self,a:&Accepted)->bool{
        let clean=|id:&str|!self.ledger.disputed(id);
        let b=match a {
            Accepted::Repair(b)=>{
                if !clean(&b.shift){return false;}
                b
            }
            Accepted::Trial{boat,..}=>{
                let Some(l)=self.technology_v2.alloy.yard.lots.get(boat) else{return false};
                if l.origin.is_none() || l.landing.is_none() || l.trial.is_none()
                    || ["origin:pay","origin:cart","landing:pay","landing:cart","trial:pay"]
                        .iter().any(|tag|!clean(&format!("engine-fit:{boat}:{tag}")))
                    || l.runs.iter().any(|r|r.landed.is_none() || !clean(&format!("transport:fare:{}",r.ticket))
                        || !clean(&format!("transport:refund:{}",r.ticket))
                        || !clean(&format!("alloy-carrier:{}",r.ticket))){return false;}
                &l.melt
            }
        };
        clean(&b.output) && clean(&b.batch()) && ["coal","pig_iron","lumber","copper",
            "electricity_service","steel","melt","cart","fee"].iter().all(|s|clean(&format!("{}:{s}",b.batch())))
    }
    fn compare_fitting(&mut self,owner:String,a:Accepted){
        let rows=self.fittings_compared(&owner);
        if rows.len()>=COUNT || rows.last().is_some_and(|v|a.day().saturating_sub(v.day())<self.fitting_interval())
            || self.research_committed_from(&owner,ID).is_some()
            || self.technology_known_by(&owner,ID,i64::from(a.day())) || !self.fitting_eligible(&owner,&a)
            || !self.fitting_clear(&a) || !rows.iter().all(|r|self.fitting_clear(r)){return;}
        self.technology_v2.alloy.yard.experience.0.entry(owner).or_default().push(a);
    }
    pub(in super::super) fn compare_alloy_repair(&mut self,b:&Bid){
        let Some(p)=self.funded_site_base(&b.buyer) else{return};
        let owner=p.organization();
        // At factory close the world clock still shows yesterday. The
        // caller has just installed this fitting and cleared its invoices.
        if self.maintenance_principal(p)==Some((owner.clone(),b.buyer.clone()))
            && self.ledger.has_payment_batch(&b.batch())
            && self.ledger.payment_minute(&format!("{}:fee",b.batch()))==Some(i64::from(b.day)*MINUTES_PER_DAY){
            self.compare_fitting(owner,Accepted::Repair(b.clone()));
        }
    }
    pub(in super::super) fn compare_alloy_trial(&mut self,boat:&str,day:i64){
        let Some(l)=self.technology_v2.alloy.yard.lots.get(boat) else{return};
        let Ok(day)=u32::try_from(day) else{return};
        self.compare_fitting(l.melt.buyer.clone(),Accepted::Trial{boat:boat.into(),day});
    }
    pub(in crate::formal_bootstrap) fn fitting_mastered(&self,owner:&str,id:&str,day:i64)->bool{
        id==ID && self.fittings_compared(owner).get(COUNT-1).is_some_and(|r|i64::from(r.day())<=day)
    }
    pub(in crate::formal_bootstrap) fn pending_fitting(&self,owner:&str,id:&str,day:i64)->bool{
        if id!=ID {return false;}
        let rows=self.fittings_compared(owner);
        rows.len()==COUNT-1 && (0..=i64::from(self.fitting_interval())+TERM)
            .contains(&(day-i64::from(rows[COUNT-2].day())))
            && self.research_committed_from(owner,ID).is_none() && rows.iter().all(|r|self.fitting_clear(r))
            && (matches!(rows.last(),Some(Accepted::Repair(_))) || self.yard_alloy_site(owner))
    }
    pub(in crate::formal_bootstrap) fn fitting_evidence(&self,owner:&str)
        ->Option<(&'static str,usize,u32,(&'static str,&'static str))>{
        let rows=self.fittings_compared(owner);
        let r=rows.last()?;
        Some((ID,rows.len(),r.day(),match r{
            Accepted::Repair(_)=>("本厂实付含铜钢件检修比对","炉"),
            Accepted::Trial{..}=>("本政府实运含铜件到港试装","艇"),
        }))
    }
    pub(in super::super) fn validate_fitting_learning(&self)->bool{
        let y=&self.technology_v2.alloy.yard;
        let mut seen=BTreeSet::new();
        let mut furnaces=BTreeMap::new();
        for b in self.technology_v2.alloy.delivered.values().chain(y.lots.values().map(|l|&l.melt)){
            furnaces.insert((&b.mill,b.day),&b.buyer);
        }
        for (owner,rows) in &y.experience.0{
            let paid=self.research_committed_from(owner,ID);
            if rows.is_empty() || rows.len()>COUNT || rows.len()==COUNT && paid.is_some()
                || rows.windows(2).any(|w|w[1].day().saturating_sub(w[0].day())<self.fitting_interval()){return false;}
            for r in rows{
                if paid.is_some_and(|d|d<i64::from(r.day())) || !self.fitting_eligible(owner,r){return false;}
                let b=match r{
                    Accepted::Trial{boat,..}=>&y.lots[boat].melt,
                    Accepted::Repair(b)=>{
                        if !self.valid_alloy_bid(b,true){return false;}
                        b
                    }
                };
                if !seen.insert((&b.mill,b.day)) || furnaces.get(&(&b.mill,b.day)).is_some_and(|v|*v!=&b.buyer){
                    return false;
                }
            }
        }
        true
    }
}
