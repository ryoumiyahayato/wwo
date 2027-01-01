// One copy of an enacted local resolution, for the chapter's own current
// delegation. The common hearing roll, attendance and statutory rates stay intact.
use super::*;
use crate::formal_bootstrap::{
    council::{Measure,PolicyAxis,Stage},market_party::OrgId,organization_registration::OrganizationKind,
};

pub(super) const BRANCH:&str="party_branches";

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Resolution {
    origin:String, government:String, number:u64, axis:PolicyAxis, value:u16,
    mandate:i64, history:usize, office:usize,
    #[serde(default)] withdrawn:bool,
}

impl Resolution {
    pub(super) fn origin(&self)->&str {&self.origin}
    pub(super) fn key(&self)->String {
        format!("{}:{}:{}:{:?}:{}:{}:{}:{}",self.origin,self.government,self.number,
            self.axis,self.value,self.mandate,self.history,self.office)
    }
    pub(super) fn valid(&self,signed:i64)->bool {
        self.number>0 && self.value<=10_000 && self.axis!=PolicyAxis::Spending && !self.government.is_empty()
            && !self.origin.is_empty() && (0..=signed).contains(&self.mandate)
    }
    pub(super) fn original_office(&self,w:&InitialWorld,l:&Letter)->bool {
        w.held_office_at(&self.government,&l.reader,l.signed,Some(self.office))
    }
    fn label(&self)->String {format!("支部决议 #{} · {} {}基点",self.number,self.axis.label(),self.value)}
}

impl InitialWorld {
    fn chapter_text(&self,id:&str,axis:PolicyAxis)->Option<(u64,u16)> {
        let org=OrgId::new(id).ok()?;
        let value=self.civic_chapter(id)?.platform.program[axis as usize];
        let latest=self.organization_motions(&org).iter()
            .filter(|m|m.stage==Stage::Completed && matches!(m.measure,Measure::Position(a,_) if a==axis))
            .max_by_key(|m|(m.closed,m.number))?;
        matches!(latest.measure,Measure::Position(_,v) if v==value).then_some((latest.number,value))
    }

    fn chapter_quote(&self,id:&str,study:bool)->Option<(Letter,Plan)> {
        let reg=self.chapter_registration(id)?;
        if reg.kind!=OrganizationKind::PoliticalParty || reg.legality!=CivicLegality::Legal
            || self.active_coordinator(id)?!=self.player || self.character_actions.letters.contains_key(id)
            || !self.organization_operating(id) {return None;}
        let now=self.clock.snapshot().total_minutes;
        let gov=&self.government_scaffold(reg.anchor)?.organization;
        if !study && (!self.technology_known_by(id,BRANCH,now/MINUTES_PER_DAY-1)
            || self.commute_base().is_some() || self.work.booking(&self.player).is_some()
            || self.check_leisure().is_err() || now%MINUTES_PER_DAY+WRITE>MINUTES_PER_DAY) {return None;}
        self.require_coordinator(id,&self.player).ok()?;
        let (common,_)=self.hearing_delegation(id,gov)?;
        let (mandate,history)=self.branch_credentials(id)?;
        let (axis,(number,value))=PolicyAxis::ALL.into_iter().filter(|a|*a!=PolicyAxis::Spending)
            .filter_map(|a|Some((a,self.chapter_text(id,a)?)))
            .filter(|(a,(_,v))|common[*a as usize]!=*v).max_by_key(|(_,v)|v.0)?;
        let origin=&reg.place;
        let reader=self.government_mandate(gov)?.signatory?;
        // Address the actual serving signatory. The government directory
        // is partially hidden until visited and cannot prove their presence.
        let address=self.current_place(reader)?;
        let language=self.character.system.language(&self.player)?;
        let literacy=self.character.system.literacy(&self.player).ok()?;
        if origin.as_str()==address || reader==self.player || self.player_current_place()!=Some(origin.as_str())
            || self.transport.network().routing_node(address)!=Some(address)
            || !self.character.system.can_read(reader,language)
            || !literacy.can_read(language) || !literacy.can_write(language)
            || self.person_age_years(&self.player).ok()?<18 || !self.eligible_for_civil_work(&self.player)
            || self.character_location_at(origin).polity_id?!=self.character_location_at(address).polity_id? {return None;}
        let plan=self.transport.quote_road_delivery(origin,address,now+WRITE,now+ISSUE_INTERVAL)?;
        let unit=self.market_unit_at(origin)?;
        let market=self.macro_economy.markets().get(unit)?.id.clone();
        let center=self.stock_center(unit,origin);
        let paper=self.retail_quote_at(unit,&center,"paper",PAPER).ok()?.amount_centimes;
        if paper<=0 || self.ledger.default_account(&self.player)?.available<paper.checked_add(plan.fare_centimes())? {return None;}
        let resolution=Resolution{origin:origin.clone(),government:gov.clone(),axis,number,value,mandate,history,
            office:self.office_history_count(gov)?,withdrawn:false};
        Some((Letter{sender:self.player.clone(),reader:reader.into(),job:String::new(),signed:now,address:address.into(),
            market,center,paper,language,booking:0,resolution:Some(resolution)},plan))
    }

    pub(in crate::formal_bootstrap) fn branch_site(&self,id:&str)->bool {self.chapter_quote(id,true).is_some()}

    pub(in crate::formal_bootstrap) fn branch_choice(&self,id:&str)->Option<(String,String)> {
        let (l,plan)=self.chapter_quote(id,false)?;
        Some((format!("branch:{}:{}:{}",l.batch(id),plan.fare_centimes(),plan.arrival_minute()),
            format!("个人签寄{} 至{} · 60分钟 · 纸款{} 运费{} · 第{}日到 · 七日有效，退件不退款",
                l.resolution.as_ref()?.label(),self.place_name(&l.address),self.local_currency().amount(l.paper),
                self.local_currency().amount(plan.fare_centimes()),plan.arrival_minute()/MINUTES_PER_DAY)))
    }

    pub(super) fn sign_branch(&self,id:&str,key:&str)->Option<(Letter,Plan)> {
        let (l,plan)=self.chapter_quote(id,false)?;
        (key==format!("branch:{}:{}:{}",l.batch(id),plan.fare_centimes(),plan.arrival_minute())).then_some((l,plan))
    }

    pub(in crate::formal_bootstrap) fn withdraw_branch_mail(&mut self,id:&str) {
        if let Some(r)=self.character_actions.letters.get_mut(id).and_then(|l|l.resolution.as_mut()) {r.withdrawn=true;}
    }

    pub(super) fn live_resolution(&self,id:&str,l:&Letter,r:&Resolution)->bool {
        let gov=&r.government;
        !r.withdrawn && self.branch_credentials(id)==Some((r.mandate,r.history))
            && self.office_history_count(gov)==Some(r.office)
            && self.government_mandate(gov).and_then(|m|m.signatory)==Some(l.reader.as_str())
            && self.active_coordinator(id)==Some(l.sender.as_str()) && self.require_coordinator(id,&l.sender).is_ok()
            && self.chapter_text(id,r.axis)==Some((r.number,r.value))
            && self.chapter_registration(id).is_some_and(|c|c.kind==OrganizationKind::PoliticalParty && c.place==r.origin)
            && self.chapter_registration(id).and_then(|c|self.government_scaffold(c.anchor)).is_some_and(|g|g.organization==*gov)
            && self.current_place(&l.reader)==Some(l.address.as_str())
            && self.character.system.can_read(&l.reader,l.language)
            && self.transport.held(l.booking).is_none() && !l.tickets(id).iter().any(|k|self.ledger.disputed(k))
            && (0..ISSUE_INTERVAL).contains(&(self.clock.snapshot().total_minutes-l.signed))
    }

    // Caller has already revalidated the live hearing and original voter count.
    pub(in crate::formal_bootstrap) fn branch_program(&self,id:&str,government:&str,program:&mut [u16;4]) {
        let Some(l)=self.character_actions.letters.get(id) else {return};
        let Some(r)=&l.resolution else {return};
        if r.government==government && self.transport.completed(l.booking)==Some(l.address.as_str())
            && self.live_resolution(id,l,r) {program[r.axis as usize]=r.value;}
    }

    pub(super) fn valid_branch_mail(&self,id:&str,l:&Letter,r:&Resolution)->bool {
        self.live_resolution(id,l,r) && self.hearing_delegation(id,&r.government).is_some()
    }

    pub(super) fn branch_status(&self,id:&str,l:&Letter,r:&Resolution)->String {
        let status=if !self.valid_branch_mail(id,l,r) {"失效"}
            else if self.transport.completed(l.booking)==Some(l.address.as_str()) {"到站 · 本届代表按原文表达，不加票"}
            else {"在途"};
        format!("{} · {status}",r.label())
    }
}
