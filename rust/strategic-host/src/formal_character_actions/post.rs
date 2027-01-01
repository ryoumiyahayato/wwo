//! A weekly copy travels as one indivisible freight booking. The booking
//! survives arrival until expiry; operations releases each travelled leg.
use super::*;
#[path="post_letter.rs"]
pub(in crate::formal_bootstrap) mod letter;
#[path="post/air.rs"]
mod air;
#[path="post/foreign.rs"]
mod foreign;
use crate::formal_ledger::{PaymentLeg,TRANSPORT_ACCOUNT};
use crate::transport::{operations::{Plan,Traffic},TransportMode};
use std::collections::BTreeSet;

const POST:&str="rural_post";
const BUDGET:&str="rural_reading";

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Parcel {
    publication:u64, issue:i64, offset:i64, price:i64,
    reader:String, address:String, signature:String, booking:u64,
}

impl Parcel {
    fn batch(&self)->String {
        format!("postal:{}:{}:{}:{}:{}:{}:{}",self.publication,self.issue,self.offset,
            self.booking,self.signature,self.address,self.reader)
    }
    fn tickets(&self)->[String;3] {
        [format!("{}:copy",self.batch()),format!("transport:fare:{}",self.booking),
            format!("purchase:character-press:{}:{}",self.publication,self.issue)]
    }
}

impl InitialWorld {
    fn rural_address<'a>(&'a self,id:&str)->Option<&'a str> {
        let org=self.organization(id)?;
        let place=org.place.as_str();
        if !org.kind.accepts_members() || self.civic_legality(id)!=Some(CivicLegality::Legal)
            || !self.organization_operating(id) || !self.transport.contains_node(place) {return None;}
        // No attribution of a whole state's rural balance to its capital.
        let pool=self.population.partition_at(place)?;
        let n=self.population.resident_pool(pool)?;
        (n>0 && !self.population.urban_household_pool(pool)
            && self.population.atlas_census_urban(pool,n).is_none_or(|urban|urban<n)).then_some(place)
    }

    fn rural_reader(&self,id:&str,who:&str,p:&Publication)->bool {
        let Some(place)=self.rural_address(id) else {return false};
        who!=p.editor && self.current_place(who)==Some(place) && self.person_home(who)==Some(place)
            && self.population.unit_for_person(who)==self.population.partition_at(place)
            && matches!(self.effective_organization_role(id,who),Some(OrganizationRole::Member|OrganizationRole::Coordinator))
            && self.character.system.language(&p.editor).is_some_and(|lang|self.character.system.can_read(who,lang))
    }

    fn institutional_dispatch(&self,id:&str,origin:&str,now:i64,deadline:i64)->Option<(String,String,Plan)> {
        let address=self.rural_address(id)?;
        let actor=self.active_coordinator(id)?;
        if self.transport.network().routing_node(address)!=Some(address) || address==origin || !self.personal_signature_available(actor)
            || self.character_location_at(origin).polity_id?!=self.character_location_at(address).polity_id? {return None;}
        self.require_coordinator(id,actor).ok()?;
        let plan=self.transport.quote_road_delivery(origin,address,now,deadline)?;
        Some((actor.into(),address.into(),plan))
    }

    fn postal_offer(&self,id:&str,p:&Publication,now:i64,price:i64,expires:i64)->Option<(Parcel,Plan)> {
        if id==p.organization || p.underground || p.closed || !self.organization_operating(&p.organization)
            || self.civic_legality(&p.organization)!=Some(CivicLegality::Legal)
            || self.organization(&p.organization)?.place!=p.place || self.organization_fund(&p.organization).is_none()
            || self.active_coordinator(id)?==p.editor || !self.personal_signature_available(&p.editor)
            || self.current_place(&p.editor)!=Some(p.place.as_str()) {return None;}
        let reader=self.organization_members(id).into_iter().find(|m|self.rural_reader(id,m.person,p))?.person;
        let (signature,address,plan)=self.institutional_dispatch(id,&p.place,now,expires)?;
        Some((Parcel{publication:p.action_id,issue:now,offset:0,price,reader:reader.into(),address,signature,booking:0},plan))
    }

    pub(in crate::formal_bootstrap) fn rural_quote(&self,id:&str)->Option<i64> {
        if self.character_actions.readings.is_empty() {return None;}
        self.rural_address(id)?;
        let now=self.clock.snapshot().total_minutes;
        self.publications().filter_map(|p|{
            let i=p.issues.last()?;
            if i.minute>now || now-i.minute>=ISSUE_INTERVAL || !self.printed_public_issue(p,i.minute) {return None;}
            let (run,price)=edition(i,self.technology_known_by(&p.organization,"cheap_press",i.minute/MINUTES_PER_DAY-1))?;
            let sold=self.character_actions.readings.values().filter(|r|r.publication==p.action_id && r.minute==i.minute)
                .map(|r|r.offset+r.copies).max()?;
            if sold+self.postal_sold(p.action_id,i.minute)>=run {return None;}
            let (_,plan)=self.postal_offer(id,p,now,price,i.minute+ISSUE_INTERVAL)?;
            price.checked_add(plan.fare_centimes())
        }).min()
    }

    pub(in crate::formal_bootstrap) fn rural_study_site(&self,id:&str)->bool {
        self.approved_member_target(id,BUDGET).zip(self.civic_research_surplus(id))
            .is_some_and(|(limit,(_,_,net))|self.rural_quote(id).is_some_and(|v|v<=limit.limit(net)))
    }

    pub(super) fn postal_sold(&self,publication:u64,issue:i64)->i64 {
        self.character_actions.post.values().filter(|a|a.publication==publication && a.issue==issue).count() as i64
            +self.active_air_copies().filter(|(a,_,_)|a.publication==publication && a.issue==issue).count() as i64
    }

    pub(super) fn send_public_copies(&mut self,p:&Publication,now:i64,run:i64,price:i64,mut sold:i64) {
        if sold==0 || sold>=run || self.clock.snapshot().total_minutes!=now {return;}
        let Some(seller)=self.organization_fund(&p.organization).map(|f|f.account_id.to_owned()) else {return};
        let buyers=self.postal_subscribers();
        for id in buyers {
            if sold>=run {break;}
            if self.character_actions.post.contains_key(&id) || self.current_air_copy(&id).is_some()
                || !self.technology_known_by(&id,POST,now/MINUTES_PER_DAY-1) {continue;}
            let Some(limit)=self.approved_member_target(&id,BUDGET) else {continue};
            let Some((payer,_,net))=self.civic_research_surplus(&id) else {continue};
            if limit.limit(net)<=price {continue;}
            let Some((mut parcel,plan))=self.postal_offer(&id,p,now,price,now+ISSUE_INTERVAL) else {continue};
            let fare=plan.fare_centimes();
            if price.checked_add(fare).is_none_or(|v|v>limit.limit(net)) {continue;}
            let Ok(booking)=self.transport.reserve_freight(plan) else {continue};
            parcel.booking=booking;
            parcel.offset=sold;
            let batch=parcel.batch();
            let [copy,transport,_]=parcel.tickets();
            let reference=format!("organization_transfer:{id}");
            let route=format!("transport:{booking}");
            let legs=[
                PaymentLeg{id:&copy,from:&payer,to:&seller,amount:price,kind:"asset_trade",reference:&reference},
                PaymentLeg{id:&transport,from:&payer,to:TRANSPORT_ACCOUNT,amount:fare,kind:"transport_fare",reference:&route},
            ];
            if self.ledger.has_payment_batch(&batch) || self.ledger.batch_payment(&batch,&legs,now,&BTreeMap::new()).is_err() {
                self.transport.finish(booking);
                continue;
            }
            sold+=1;
            self.character_actions.post.insert(id,parcel);
        }
    }

    pub(super) fn expire_post(&mut self,now:i64) {
        self.expire_letters(now);
        let transport=&mut self.transport;
        self.character_actions.post.retain(|_,parcel|{
            if now-parcel.issue<ISSUE_INTERVAL {return true;}
            transport.finish(parcel.booking);
            false
        });
    }

    pub(super) fn postal_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.character_actions.post.values().flat_map(Parcel::tickets).chain(self.letter_receipts())
    }

    pub(super) fn post_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        self.letter_adoption(owner,out);
        if let Some((a,_,_))=self.current_air_copy(owner).filter(|(_,b,_)|!b.starts_with("air-post:") && self.receive_air_copy(owner).is_some()){
            out.used(POST,a.issue/MINUTES_PER_DAY,self.place_name(&a.address),1,"份周刊空运到站");
        }
        let Some(a)=self.character_actions.post.get(owner) else {return};
        if a.tickets().iter().any(|k|self.ledger.disputed(k)) {return;}
        let day=a.issue/MINUTES_PER_DAY;
        let site=self.place_name(&a.address);
        if self.transport.completed(a.booking)==Some(a.address.as_str()) {
            out.used(POST,day,site,1,"份周刊发运，已到站");
        } else if self.transport.held(a.booking).is_none() && self.transport.plan(a.booking).is_some() {
            out.signed(POST,day,site,"周刊已付款 · 在途");
        }
    }

    pub(super) fn additional_postal_reader(&self,id:&str)->bool {
        if self.received_copy(id).is_none() {return false;}
        let Some((r,p))=self.current_reading(id) else {return true};
        let Some(who)=self.character_actions.post.get(id).map(|p|&p.reader)
            .or_else(||self.current_air_copy(id).map(|v|&v.0.reader)) else{return false};
        self.seated_readers(id,r,p).is_some_and(|readers|!readers.contains(&who.as_str()))
    }

    pub(super) fn received_copy(&self,id:&str)->Option<&Publication> {
        if !self.character_actions.post.contains_key(id){return self.receive_air_copy(id);}
        let parcel=self.character_actions.post.get(id)?;
        let now=self.clock.snapshot().total_minutes;
        let p=self.character_actions.publications.get(&parcel.publication)?;
        ((0..ISSUE_INTERVAL).contains(&(now-parcel.issue))
            && self.transport.completed(parcel.booking)==Some(parcel.address.as_str())
            && self.rural_address(id)==Some(parcel.address.as_str()) && self.rural_reader(id,&parcel.reader,p)
            && parcel.tickets().iter().all(|k|!self.ledger.disputed(k))
            && self.printed_public_issue(p,parcel.issue)).then_some(p)
    }

    pub(super) fn postal_lines(&self,id:&str)->Vec<String> {
        if let Some((a,_,_))=self.current_air_copy(id){
            let status=if self.receive_air_copy(id).is_some(){"已交读者"}else{"已到场，待核收件资格或票据"};
            return vec![format!("周刊 #{} · 航邮至{} · {status} · 订费{} 运费{}",a.publication,
                self.place_name(&a.address),self.organization_currency(id).amount(a.price),self.organization_currency(id).amount(a.fee))];
        }
        let Some(a)=self.character_actions.post.get(id) else {return vec![]};
        let Some(plan)=self.transport.plan(a.booking) else {return vec![]};
        let status=if self.transport.held(a.booking).is_some() {"途中停运"}
            else if self.transport.completed(a.booking).is_some() {"已到站"} else {"在途"};
        let mut lines=vec![format!("乡邮 #{} · {} → {} · {status} · 订费 {} · 运费 {} · 到站排期第 {} 日",
            a.booking,self.place_name(&plan.route().from),self.place_name(&a.address),
            self.organization_currency(id).amount(a.price),self.organization_currency(id).amount(plan.fare_centimes()),
            plan.arrival_minute()/MINUTES_PER_DAY)];
        if let Some(p)=self.received_copy(id).filter(|_|a.reader==self.player) {
            let item=&self.research_foundation().society.topics[topic(p.ideology)];
            lines.push(format!("异地周刊 #{} · 第 {} 日 · {} · {}",p.action_id,a.issue/MINUTES_PER_DAY,item.name,item.limit));
        }
        lines
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn validate_postal_tickets(&self,ids:&mut BTreeSet<u64>)->bool {
        self.disc_tickets(ids) && self.film_shipments(ids) && self.letter_bookings(ids) && self.character_actions.post.values().all(|a|ids.insert(a.booking)
            && self.transport.traffic(a.booking)==Some(Traffic::PlayerFreight))
    }

    pub(super) fn validate_post(&self,batches:&mut BTreeMap<(u64,i64),Vec<(i64,i64)>>)->io::Result<()> {
        self.validate_letters()?;
        self.validate_air_circulation(batches)?;
        let bad=||invalid("invalid postal dispatch or print allocation");
        let now=self.clock.snapshot().total_minutes;
        for (id,a) in &self.character_actions.post {
            let p=self.character_actions.publications.get(&a.publication).ok_or_else(bad)?;
            let issue=p.issues.iter().find(|i|i.minute==a.issue).ok_or_else(bad)?;
            let day=a.issue/MINUTES_PER_DAY;
            let (run,price)=edition(issue,self.held_before_retirement(&p.organization,"cheap_press",day-1)).ok_or_else(bad)?;
            let plan=self.transport.plan(a.booking).ok_or_else(bad)?;
            let route=plan.route();
            let [copy,fare,paper]=a.tickets();
            let from=self.organization_fund(id).ok_or_else(bad)?.account_id;
            let to=self.organization_fund(&p.organization).ok_or_else(bad)?.account_id;
            if !(0..=now).contains(&a.issue) || p.underground || id==&p.organization || a.offset<=0 || a.offset>=run
                || !self.identities.contains_key(&a.reader) || !self.identities.contains_key(&a.signature)
                || a.reader==p.editor || a.signature==p.editor || a.price!=price
                || !self.held_before_retirement(id,POST,day-1)
                || self.civic_retirement(id).is_some_and(|r|r.day<day)
                || self.civic_retirement(&p.organization).is_some_and(|r|r.day<day)
                || plan.load_units()!=1 || plan.departure_minute()!=a.issue || plan.fare_centimes()<=0
                || plan.arrival_minute()<=a.issue || plan.arrival_minute()-a.issue>=ISSUE_INTERVAL
                || self.transport.network().routing_node(&p.place)!=Some(route.from.as_str())
                || route.to!=a.address || route.legs.last().is_none_or(|l|l.mode!=TransportMode::Road)
                || route.legs.iter().any(|l|l.prototype_only || !matches!(l.mode,TransportMode::Rail|TransportMode::Road))
                || !self.ledger.has_payment_batch(&a.batch())
                || a.tickets().iter().any(|key|self.ledger.payment_minute(key)!=Some(a.issue))
                || self.ledger.payment(&paper).is_none_or(|v|v.amount!=issue.paid)
                || !self.ledger.has_payment(&copy,from,to,a.price,"asset_trade",&format!("organization_transfer:{id}"))
                || !self.ledger.has_payment(&fare,from,TRANSPORT_ACCOUNT,plan.fare_centimes(),"transport_fare",&format!("transport:{}",a.booking))
            {return Err(bad());}
            batches.get_mut(&(a.publication,a.issue)).ok_or_else(bad)?.push((a.offset,1));
        }
        Ok(())
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn received_rail_post(&self,owner:&str)->Option<i64> {
        let p=self.character_actions.post.get(owner)?;
        let route=self.transport.plan(p.booking)?;
        if !route.route().legs.iter().any(|l|l.mode==TransportMode::Rail) {return None;}
        self.received_copy(owner)?;
        Some(route.arrival_minute()/MINUTES_PER_DAY)
    }
}
