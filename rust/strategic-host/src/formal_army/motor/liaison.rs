// A local body supplies one day's dispatch slips. The command station and
// receiver still consume a full duty shift and generator charge.
use super::*;
use crate::formal_bootstrap::organization_registration::{OrganizationKind as Kind,OrganizationGoodsUse as Use,OrganizationPurchaseQuote};

const PAPER:i64=25;
const LIMIT:u64=120;

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Contact {
    body:String,
    people:u64,
}
impl Contact {
    pub(super) fn detail(&self)->String{
        format!(" · {} 另签动员纸25千分单位 · 至多{}人", self.body,self.people)
    }
    fn order(id:&str,day:i64)->Option<String>{
        let order=format!("local_dispatch_{day}_{}",id.strip_prefix("army:")?);
        (order.len()<=128 && local_id(&order)).then_some(order)
    }
    pub(super) fn valid(&self,j:&Job)->bool{
        !self.body.is_empty() && (1..=LIMIT).contains(&self.people)
            && j.vehicle.is_none() && Self::order(&j.army,j.day).is_some()
    }
}

impl InitialWorld {
    fn dispatch_paper(&self,j:&Job,live:bool)->bool{
        let Some(c)=&j.contact else{return false;};
        let Some(k)=Contact::order(&j.army,j.day) else{return false;};
        self.mobilization_receipt(&c.body,&k,&j.station,j.day-1,PAPER,live)
    }
    fn dispatch_office(&self,body:&str,station:&str)->bool{
        self.organization(body).is_some_and(|o|o.place==station
            && matches!(o.kind,Kind::MutualAid|Kind::PoliticalParty|Kind::Underground|Kind::SecretSociety|Kind::LaborUnion))
            && !self.org_registry.allocation.stopped(body,"mobilization")
            && !self.org_registry.allocation.stopped(body,"paper")
            && self.civic_state(body).is_none_or(|s|s==crate::formal_bootstrap::organization_registration::lifecycle::CivicState::Active)
    }
    fn dispatch_offer(&self,j:&Job)->Option<OrganizationPurchaseQuote>{
        let c=j.contact.as_ref()?;
        let k=Contact::order(&j.army,j.day)?;
        if !self.mobilization_open(&k) || !self.dispatch_office(&c.body,&j.station)
            || !self.mobilization_possible(&c.body){return None;}
        let q=self.quote_organization_goods(&c.body,"paper",PAPER).ok()?;
        (q.place==j.station && self.organization_fund(&c.body)?.available>=q.amount_centimes).then_some(q)
    }

    fn liaison_count(&self,id:&str,a:&StrategicArmy,day:i64,study:bool)->u64{
        if !a.supplied_infantry(day) || !self.army_supplied_by_home(a)
            || self.deployed_district(a)!=Some(a.district) || self.supply_controller(a.district)!=Some(a.government.as_str())
            || self.fiscal_district_owner(a.district)!=Some(a.government.as_str())
            || self.administration().get(a.district).is_none_or(|d|d.contested)
            || self.place_coordinates(&a.recruiting_place).is_none_or(|p|ground_distance_metres(p,a.point)>40_000.)
            || self.armies.directives.contains_key(id) && self.army_directive(id).posture!=ArmyPosture::Guerrilla
            || !study && !self.armies.directives.contains_key(id) && self.declared_opponent(&a.government).is_none(){return 0;}
        // Equipped personnel already excludes the specialist sections.
        self.skirmishers(id,a,day).saturating_sub(6*a.support_capacity())
            .saturating_sub(6*a.prepared_teams(day)).min(LIMIT)
    }
    pub(in crate::formal_bootstrap::army) fn liaison_coverage(&self,id:&str,a:&StrategicArmy,day:i64)->u64{
        let Some(s)=self.radios().log.get(id).and_then(|v|v.last()) else{return 0;};
        let j=&s.job;
        let Some(c)=&j.contact else{return 0;};
        if j.day!=day || j.owner!=a.government || j.station!=a.recruiting_place
            || self.army_specialist_limit(id).is_none_or(|n|{
                let c=a.effective_composition();
                n<=c.artillery.saturating_add(c.armor)
            })
            || !self.dispatch_office(&c.body,&j.station) || !self.dispatch_paper(j,true)
            || self.radios().kit(self,&j.owner,id).is_none(){return 0;}
        self.liaison_count(id,a,day,false).min(c.people)
    }
    pub(super) fn contact_job(&self,id:&str,body:&str,day:i64)->Option<Job>{
        self.contact_probe(id,body,day,false)
    }
    fn contact_probe(&self,id:&str,body:&str,day:i64,study:bool)->Option<Job>{
        let a=self.armies.units.get(id)?;
        let owner=&a.government;
        let station=&a.recruiting_place;
        let close=a.ordnance.last_day?;
        if !study && self.player_directs(owner) && self.army_directive(id).posture!=ArmyPosture::Guerrilla
            || !self.player_directs(owner) && (self.armies.directives.contains_key(id) || self.player_commands_army(id)){return None;}
        if !(day-1==close || day-2==close && self.clock.current_day()==day-1)
            || !self.receiver_crew(id,owner) || !self.dispatch_office(body,station)
            || !self.technology_known_by(owner,"field_radio",day-1)
            || !self.technology_known_by(owner,"open_order_tactics",day-1)
            || !self.technology_known_by(owner,"field_telegraph",day-1)
            || self.validate_concession_entry(owner,self.place_coordinates(station)?).is_err()
            || self.administrative_opening.station_district(self.transport.network(),station)!=Some(a.district)
            || self.radios().kit(self,owner,id)?.fuel==0{return None;}
        let people=self.liaison_count(id,a,close,study);
        if people==0{return None;}
        let direct=format!("market:center:{station}");
        let center=if self.macro_economy.local.contains_key(&direct){direct}
            else{self.stock_center(self.market_unit_at(station)?,station)};
        let j=Job{day,army:id.into(),owner:owner.clone(),station:station.clone(),center,task:Task::Liaison,
            contact:Some(Contact{body:body.into(),people}),message:None,vehicle:None,patrol:None,group:None};
        (self.dispatch_paper(&j,true) || day>self.clock.current_day() && self.dispatch_offer(&j).is_some()).then_some(j)
    }
    pub(super) fn contact_bids(&self,o:&str,day:i64)->Vec<Quote>{
        self.contact_options(o,day,false)
    }
    fn contact_options(&self,o:&str,day:i64,study:bool)->Vec<Quote>{
        let mut out=Vec::new();
        if crate::calendar::date_at_day(day-1).0<1944{return out;}
        for (id,v) in &self.radios().log{
            if !v.iter().any(|s|s.job.owner==o && s.job.task==Task::Pack){continue;}
            let Some(a)=self.armies.units.get(id).filter(|a|a.government==o) else{continue;};
            for body in self.organizations().filter(|b|b.place==a.recruiting_place && b.kind.accepts_members()){
                if let Some(q)=self.contact_probe(id,&body.id,day,study).and_then(|j|self.radio_quote(j,false)){out.push(q);}
            }
        }
        out
    }
    pub(in crate::formal_bootstrap) fn liaison_site(&self,o:&str)->bool{
        !self.contact_options(o,self.clock.current_day()+1,true).is_empty()
    }
    fn local_bids(&self,id:&str)->Vec<(String,String,OrganizationPurchaseQuote,String)>{
        let mut out=Vec::new();
        let day=self.clock.current_day()+1;
        let Some(body)=self.organization(id) else{return out;};
        if !self.dispatch_office(id,&body.place) || !self.authorized_mobilization(id,&self.player){return out;}
        for (army,v) in &self.radios().log{
            let Some(a)=self.armies.units.get(army).filter(|a|a.recruiting_place==body.place) else{continue;};
            if v.is_empty(){continue;}
            let Some(j)=self.contact_job(army,id,day).filter(|j|self.authorized_set(j)) else{continue;};
            let Some(quote)=self.dispatch_offer(&j) else{continue;};
            let Some(q)=self.radio_quote(j.clone(),false) else{continue;};
            let Some(account)=self.ledger.default_account(&a.government) else{continue;};
            let free=i128::from(self.discretionary_cash(&a.government))-i128::from(self.wages.unpaid_for(account.account_id));
            if account.available<q.total || i128::from(q.total)>free/if self.player_directs(&a.government){1}else{28}
                || self.radios().log.keys().any(|other|self.armies.units.get(other).is_some_and(|u|u.government==a.government)
                    && Contact::order(other,day).is_some_and(|key|!self.mobilization_open(&key))){continue;}
            if self.player_directs(&a.government) && self.radios().permits.get(&a.government)
                .is_none_or(|(signed,cap,p)|signed!=&j || q.total>*cap || p!=&self.player){continue;}
            let Some(k)=Contact::order(army,day) else{continue;};
            out.push((format!("{k}:{quote:?}"),k,quote,a.government.clone()));
        }
        out
    }
    pub fn liaison_choices(&self,id:&str)->Vec<(String,String)>{
        self.local_bids(id).into_iter().enumerate().map(|(i,(key,_,q,gov))|(key,format!("{} 联络单 {} · {} 动员纸25千分单位 · 会款{}",
            gov,i+1,q.place,self.organization_currency(id).amount(q.amount_centimes)))).collect()
    }
    pub fn sign_liaison(&mut self,id:&str,key:&str)->io::Result<()>{
        self.ensure_no_incomplete_day()?;
        let (_,order,q,_)=self.local_bids(id).into_iter().find(|(k,_,_,_)|k==key).ok_or_else(||invalid("联络单或纸价已变"))?;
        let actor=self.player.clone();
        self.procure_organization_goods(&order,&[&actor],q,Use::Mobilization)?;
        Ok(())
    }
    pub(super) fn valid_contact(&self,j:&Job,paid:bool)->bool{
        match &j.contact{
            Some(c)=>j.task==Task::Liaison && c.valid(j) && (!paid || self.dispatch_paper(j,false)),
            None=>j.task!=Task::Liaison
        }
    }
    pub(super) fn renew_contact(&self,j:&Job)->Option<Job>{
        let c=j.contact.as_ref()?;
        self.contact_job(&j.army,&c.body,j.day).filter(|_|self.dispatch_paper(j,true))
    }
}
