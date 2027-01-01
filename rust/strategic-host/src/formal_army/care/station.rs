// A field hospital is separate from the one-litter transfer service.
// Commissioning draws the PM lot on day one and completes only after all
// eight-hour shifts. A second paid team can attend the remaining beds.
use super::*;
const FIELD:&str="field_hospital";
const CORPS:&str="military_nursing";
const REHAB:&str="military_rehabilitation";
const SPLINT:&str="fracture_splints";
#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Posts{
    signed:BTreeMap<String,Ticket>,
    log:BTreeMap<String,Vec<Duty>>,
    #[serde(skip)] open:BTreeMap<String,Ticket>,
    #[serde(skip)] held:BTreeMap<String,Ticket>,
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Site{
    owner:String,center:String,station:String,pool:String,d:AdminId,
}
#[derive(Copy,Clone,Debug,PartialEq,Serialize,Deserialize)]
enum Work{
    Equip,Fit(u8),Build(u8),Clinician(u8),School,Nurse(u8),Corps(u8),Beds(bool),
    Jig,Splint,Transfer(u16),TherapyTools,RehabFit(u8),TherapyClass(u8),Session,
}
use Work::*;
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket{
    site:Site,day:i64,army:String,point:[f64;2],agent:Option<String>,limit:i64,job:Work,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Duty{
    ticket:Ticket,rate:i64,prices:Vec<i64>,admitted:u64,back:u64,
}
impl Work{
    fn subject(self)->&'static str{
        match self{
            School|Nurse(_)|Corps(_)|Beds(true)=>CORPS,
            Jig|Splint|Transfer(_)=>SPLINT,
            TherapyTools|RehabFit(_)|TherapyClass(_)|Session=>REHAB,
            _=>FIELD,
        }
    }
    fn label(self)->String{
        match self{
            Equip=>"建站并备器具".into(),Fit(n)=>format!("器具装配实训 {n}/2"),
            Build(n)=>format!("组建六床野战医院 {n}/3"),Clinician(n)=>format!("收治岗实训 {n}/2"),
            School=>"开护理学堂并备教具".into(),Nurse(n)=>format!("护理岗实训 {n}/2"),
            Corps(n)=>format!("组建常设护理队 {n}/2"),Beds(false)=>"开六床班，最多3人归队".into(),
            Beds(true)=>"开六床班和护理班，最多6人归队".into(),
            Jig=>"军医院工坊安装夹板样架".into(),
            Splint=>"按样架制作转运夹板一套".into(),
            Transfer(m)=>format!("夹板转运一人 · 单程{m}米 · 占原站一床"),
            TherapyTools=>"配备康复室器具".into(),
            RehabFit(n)=>format!("装配康复室 {n}/4"),
            TherapyClass(n)=>format!("康复专岗实训 {n}/2"),
            Session=>"康复班 · 原站占床，最多3名后送伤员归队".into(),
        }
    }
    fn crew(self)->[i64;3]{
        match self{
            Equip|School=>[2,1,1],Fit(_)|Clinician(_)|Nurse(_)=>[1,1,1],
            Build(_)=>[3,2,1],Corps(_)=>[1,2,1],Beds(false)=>[2,1,1],Beds(true)=>[3,3,2],
            Jig|Splint=>[0,1,1],Transfer(_)=>[2,1,1],
            TherapyTools|RehabFit(_)=>[2,2,1],TherapyClass(_)|Session=>[1,1,1],
        }
    }
    fn shift(self)->i64{
        match self{
            Splint=>3,Session=>6,
            // The two-hour fitting and the round trip occupy the same crew.
            Transfer(m)=>2+(2*i64::from(m)+2999)/3000,
            _=>8,
        }
    }
    fn hours(self)->i64{self.crew().into_iter().sum::<i64>()*self.shift()}
    fn cases(self,n:u64)->Option<(u64,u64)>{
        match self{
            Beds(true) if n>=4=>Some((n.min(6),n.min(6))),
            Beds(false) if n>0=>Some((n.min(6),n.min(3))),
            Transfer(501..=4500) if n>0=>Some((1,1)),
            Session if n>0=>Some((n.min(3),n.min(3))),
            Beds(_)|Transfer(_)|Session=>None,_=>Some((0,0)),
        }
    }
    fn lots(self,w:&InitialWorld)->Option<Vec<(&'static str,i64)>>{
        // Equipment and training are separate from the two catalogue bills.
        let mut sums=BTreeMap::<&'static str,i64>::new();
        let mut add=|id:&str,build:bool|->Option<()>{
            let e=w.technology_expansion(id)?;
            let lines=if build{&e.commission.inputs}else{&e.operate.inputs};
            for p in lines{*sums.entry(p.good.as_str()).or_default()+=i64::from(p.milli);}
            Some(())
        };
        match self{
            Equip=>return Some(vec![("lumber",100),("glass",4),("steel",2),("cotton_cloth",8)]),
            School=>return Some(vec![("lumber",60),("cotton_cloth",10),("paper",5)]),
            Fit(_)=>return Some(vec![("lumber",8),("cotton_cloth",6)]),
            Clinician(_)|Nurse(_)=>return Some(vec![("paper",2),("cotton_cloth",2),("soap",1)]),
            Build(1)=>add(FIELD,true)?,Corps(1)=>add(CORPS,true)?,
            Beds(team)=>{add(FIELD,false)?;if team{add(CORPS,false)?;}}
            Jig=>return Some(vec![("lumber",8),("steel",2)]),
            Splint=>add(SPLINT,true)?,
            Transfer(_)=>{add(SPLINT,false)?;add(FIELD,false)?;}
            TherapyTools=>return Some(vec![("lumber",20),("machinery",1),("cotton_cloth",4)]),
            RehabFit(1)=>add(REHAB,true)?,
            TherapyClass(_)=>return Some(vec![("paper",2),("cotton_cloth",2),("soap",1)]),
            Session=>add(REHAB,false)?,
            _=>(),
        }
        Some(sums.into_iter().collect())
    }
}
impl Ticket{
    fn batch(&self)->String{format!("army-post:{}:{}",self.site.center,self.day)}
    fn key(&self)->String{format!("motor:ward:{self:?}")}
}
impl Duty{
    fn reference(&self)->String{format!("{}:{}:{}:{}",self.ticket.key(),self.rate,self.admitted,self.back)}
    fn wages(&self)->[i64;2]{
        let [a,b,c]=self.ticket.job.crew();
        let h=self.ticket.job.shift();
        [h*(a+b)*self.rate,h*c*self.rate]
    }
    fn total(&self)->Option<i64>{
        if self.rate<=0 || self.prices.iter().any(|p|*p<=0){return None;}
        self.prices.iter().try_fold(self.ticket.job.hours().checked_mul(self.rate)?,|s,p|s.checked_add(*p))
            .filter(|n|*n<=MAX_AMOUNT)
    }
    fn clear(&self,w:&InitialWorld)->bool{
        let q=&self.ticket;
        let id=q.batch();
        !w.ledger.disputed(&id) && q.job.lots(w).is_some_and(|lots|lots.into_iter().map(|(g,_)|g)
            .chain(["crew","staff"]).all(|s|!w.ledger.disputed(&format!("{id}:{s}"))))
    }
}
#[derive(Default)]
struct History{base:u8,team:u8,splint:u8,rehab:u8,hold_splint:bool,hold_rehab:bool}
impl History{
    fn allowed(&self,k:Work)->bool{
        if k.subject()==SPLINT && self.hold_splint || k.subject()==REHAB && self.hold_rehab{return false;}
        match self.base{
            0=>k==Equip,1|2=>k==Fit(self.base),3..=5=>k==Build(self.base-2),6|7=>k==Clinician(self.base-5),
            _=>match k{
                Beds(team)=>!team || self.team==5,
                Jig=>self.splint==0,Splint=>self.splint==1,Transfer(501..=4500)=>self.splint==2,
                TherapyTools=>self.team==5 && self.rehab==0,
                RehabFit(n)=>self.rehab==n && (1..=4).contains(&n),
                TherapyClass(n)=>(1..=2).contains(&n) && self.rehab==n+4,
                Session=>self.rehab==7,
                School=>self.team==0,Nurse(n)=>self.team==n && (1..=2).contains(&n),
                Corps(n)=>(1..=2).contains(&n) && self.team==n+2,_=>false,
            },
        }
    }
    fn record(&mut self,k:Work){
        match k{
            Beds(_)|Transfer(_)|Session=>(),
            Jig|Splint=>self.splint+=1,
            TherapyTools|RehabFit(_)|TherapyClass(_)=>self.rehab+=1,
            School|Nurse(_)|Corps(_)=>self.team+=1,
            _=>self.base+=1,
        }
    }
    fn next(&self,n:u64,nursing:bool)->Vec<Work>{
        if self.base<8{
            return vec![match self.base{0=>Equip,1|2=>Fit(self.base),3..=5=>Build(self.base-2),_=>Clinician(self.base-5)}];
        }
        let mut out=vec![];
        if nursing && self.team<5{
            out.push(match self.team{0=>School,1|2=>Nurse(self.team),_=>Corps(self.team-2)});
        }
        if n>=4 && self.team==5{out.push(Beds(true));}
        if n>0{out.push(Beds(false));}
        if self.splint<2{out.push(if self.splint==0{Jig}else{Splint});}
        if self.team==5 && self.rehab<7{
            out.push(match self.rehab{0=>TherapyTools,1..=4=>RehabFit(self.rehab),_=>TherapyClass(self.rehab-4)});
        }
        out
    }
}
impl Posts{
    pub(super) fn empty(&self)->bool{self.signed.is_empty() && self.log.is_empty()}
    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_{
        self.log.values().flatten().map(|r|r.ticket.batch())
    }
    pub(super) fn occupied(&self,c:&str)->bool{self.signed.contains_key(c) || self.open.contains_key(c)}
}
impl InitialWorld{
    fn post_location(&self,id:&str,day:i64)->Option<(Site,u64)>{
        let a=self.armies.units.get(id)?;
        let o=&a.government;
        if a.strength==0 || !self.home_commands_army(a) || a.destination.is_some() || !self.army_supplied_by_home(a)
            || !matches!(a.supply,ArmySupply::Connected) || self.army_unavailable_for_land(id)
            || self.military_refuses_orders(id) || self.armies.engaged(id) || self.army_enemy(id).is_some()
            || self.armies.pending.iter().any(|key|key==id) || self.army_detained(id) || !self.military_counter_public(a){return None;}
        let d=self.deployed_district(a)?;
        let area=self.administration().get(d)?;
        if area.contested || area.occupation!=crate::administrative::Occupation::Unoccupied
            || self.fiscal_district_owner(d)!=Some(o.as_str()){return None;}
        let station=self.controlled_logistics_station(o,d,a.point)?;
        let loc=self.place_coordinates(station)?;
        // On-site intake only. A patient outside the station perimeter
        // needs a separate carriage contract.
        if ground_distance_metres(loc,a.point)>500. || self.administrative_opening.district_at(loc)!=Some(d)
            || !self.administrative_opening.land_segment(loc,a.point).ok()?{return None;}
        self.validate_concession_entry(o,loc).ok()?;
        let center=self.market_center_at(station)?;
        let book=self.administrative_market_book()?;
        let prev=self.armies.care.posts.log.get(&center).and_then(|v|v.first()).map(|r|&r.ticket.site);
        let pool=book.pool_markets.iter().find(|(p,c)|**c==center && book.fixed_residence_district(p)==Some(d)
            && prev.is_none_or(|s|s.pool.as_str()==p.as_str()) && self.rear_team(p,day)
            && self.air_headcount(p,day,[3,2,1,8]))?.0.clone();
        let site=Site{center,station:station.into(),d,owner:o.clone(),pool};
        if prev.is_some_and(|s|*s!=site){return None;}
        let n=a.condition.wounded.saturating_sub(u64::from(self.service.serving_in(id)
            .and_then(|p|self.service.field_duty(p)).is_some_and(|f|f.condition==DutyCondition::Wounded)));
        Some((site,n))
    }
    fn post_history(&self,center:&str)->Option<History>{
        let mut h=History::default();
        if let Some(rows)=self.armies.care.posts.log.get(center){
            for r in rows.iter().filter(|r|!matches!(r.ticket.job,Beds(_)|Transfer(_)|Session)){
                if !r.clear(self){
                    match r.ticket.job.subject(){
                        SPLINT=>h.hold_splint=true,REHAB=>h.hold_rehab=true,_=>return None,
                    }
                }
                h.record(r.ticket.job);
            }
        }
        Some(h)
    }
    fn litter_post(&self,id:&str,day:i64)->Option<(Site,u64,u16)>{
        let (d,station,center,metres)=self.rear_route(id)?;
        if !(501..=4500).contains(&metres){return None;}
        let a=self.armies.units.get(id)?;
        let site=&self.armies.care.posts.log.get(&center)?.first()?.ticket.site;
        if site.owner!=a.government || site.station!=station || site.d!=d || !self.rear_team(&site.pool,day)
            || !self.technology_known_by(&site.owner,SPLINT,day-1){return None;}
        let absent=u64::from(self.service.serving_in(id).and_then(|p|self.service.field_duty(p))
            .is_some_and(|f|f.condition==DutyCondition::Wounded));
        let n=a.condition.rear.min(a.condition.wounded.saturating_sub(absent));
        (n>0).then(|| (site.clone(),n,metres as u16))
    }
    fn post_permitted(&self,q:&Ticket)->bool{
        let o=&q.site.owner;
        let signed=match &q.agent{
            Some(p)=>p==&self.player && self.player_commands_government(o) && self.player_commands_army(&q.army),
            None=>!self.player_directs(o) && !self.player_commands_army(&q.army) && !self.armies.directives.contains_key(&q.army)
                && !self.government_cabinet(o).is_some_and(|g|g.leader.as_ref()==Some(&self.player))
                && self.fiscal_standing(o).is_none_or(|s|!s.under_pressure),
        };
        signed && self.public_works_authorized(o,q.agent.as_deref())
            && !self.org_registry.allocation.stopped(o,"consumables")
            && self.technology_known_by(o,q.job.subject(),q.day-1)
    }
    fn post_quote(&self,q:Ticket,n:u64)->Option<Duty>{
        let (admitted,back)=q.job.cases(n)?;
        let s=&q.site;
        let o=&s.owner;
        let [a,b,c]=q.job.crew();
        if !self.air_headcount(&s.pool,q.day,[a,b,c,q.job.shift()]) || self.military_pay_overdue(o){return None;}
        if c>1{
            let pop=self.population.structure(Some(&s.pool),self.clock)?;
            let social=self.population.social_distribution(Some(&s.pool))?;
            if !self.population.labor_supply(Some(&s.pool),&pop,Some(&social)).sectors.iter()
                .any(|v|v.id=="healthcare" && v.workers>=c as u64 && v.annual_hours>=365*8*c as u64){return None;}
        }
        let node=self.macro_economy.local.get(&s.center)?;
        let rate=node.paid_sector_work(q.day*DAY).into_iter().filter_map(|(r,_)|r).max()?;
        let prices=q.job.lots(self)?.into_iter().map(|(g,n)|self.macro_economy.construction_input_quote(
            &node.unit,&s.center,g,n).ok()).collect::<Option<Vec<_>>>()?;
        let t=self.ledger.default_account(o)?;
        let free=i128::from(self.discretionary_cash(o))-i128::from(self.wages.unpaid_for(t.account_id));
        if self.ledger.has_payment_batch(&q.batch()) || self.ledger.retired_order(&q.batch()){return None;}
        let mut r=Duty{ticket:q,rate,prices,admitted,back};
        let amount=r.total()?;
        if amount>t.available || i128::from(amount)>free/if r.ticket.agent.is_some(){1}else{10}{return None;}
        if r.ticket.limit==0{r.ticket.limit=amount;}
        (amount<=r.ticket.limit).then_some(r)
    }
    fn post_candidates(&self,id:&str,day:i64,agent:Option<String>,study:bool)->Vec<Ticket>{
        let mut out=Vec::new();
        let (site,n,remote)=if let Some((s,n))=self.post_location(id,day){(s,n,None)}
            else if study{return out;}
            else if let Some((s,n,m))=self.litter_post(id,day){(s,n,Some(m))}
            else{return out;};
        let Some(h)=self.post_history(&site.center) else{return out;};
        let point=self.armies.units[id].point;
        let rear=n.min(self.armies.units[id].condition.rear);
        let mut work=if let Some(m)=remote{vec![Transfer(m)]}
            else{h.next(n,study || self.technology_known_by(&site.owner,CORPS,day-1))};
        if remote.is_none() && rear>0 && h.allowed(Session){
            if rear==n && n<=3{work.insert(0,Session);}else{work.push(Session);}
        }
        for job in work{
            if !h.allowed(job){continue;}
            let q=Ticket{site:site.clone(),day,agent:agent.clone(),army:id.to_owned(),job,limit:0,point};
            if !study && !self.post_permitted(&q){continue;}
            if let Some(r)=self.post_quote(q,if job==Session{rear}else{n}){out.push(r.ticket);}
        }
        out
    }
    pub(in crate::formal_bootstrap) fn field_station_subject(&self,o:&str)->Option<&'static str>{
        let day=self.clock.current_day();
        if [CORPS,SPLINT,REHAB].into_iter().all(|t|self.technology_known_by(o,t,day)){return None;}
        self.armies.units.iter().filter(|(_,a)|a.government==o)
            .flat_map(|(id,_)|self.post_candidates(id,day+1,self.player_directs(o).then(||self.player.clone()),true))
            .map(|q|q.job.subject()).find(|id|!self.technology_known_by(o,id,day)
                && i64::from(self.technologies()[*id].available_from)<=self.clock.current_date().year)
    }
    // The same authorised post can rehearse handover with its paid staff
    // and litter stores. A quote supplies no beds or completed transfers.
    pub(super) fn post_training_site(&self,o:&str)->bool{
        let day=self.clock.current_day()+1;
        self.armies.units.iter().filter(|(_,a)|a.government==o).any(|(id,_)|{
            let Some((s,_))=self.post_location(id,day) else{return false;};
            let Some(h)=self.post_history(&s.center) else{return false;};
            if h.base<8 || self.military_pay_overdue(o){return false;}
            let Some(node)=self.macro_economy.local.get(&s.center) else{return false;};
            let Some(rate)=node.paid_sector_work(day*DAY).into_iter().filter_map(|(r,_)|r).max() else{return false;};
            let Some(wages)=24_i64.checked_mul(rate) else{return false;};
            let Some(t)=self.ledger.default_account(o) else{return false;};
            let price=[("lumber",20),("cotton_cloth",1001),("paper",1),("soap",1)].into_iter()
                .try_fold(wages,|sum,(g,n)|sum.checked_add(
                    self.macro_economy.construction_input_quote(&node.unit,&s.center,g,n).ok()?));
            price.is_some_and(|n|n>0 && n<=t.available
                && i64::try_from(self.wages.unpaid_for(t.account_id)).ok()
                    .and_then(|unpaid|self.discretionary_cash(o).checked_sub(unpaid)).is_some_and(|free|n<=free))
        })
    }
    pub(super) fn ward_options(&self,o:&str)->Vec<(String,String)>{
        let mut out=Vec::new();
        let day=self.clock.current_day()+1;
        let p=&self.armies.care.posts;
        for q in p.signed.values().filter(|q|q.site.owner==o){
            out.push((format!("motor:ward:cancel:{}",q.batch()),format!("撤销 {} {}",q.site.station,q.job.label())));
        }
        for (id,_) in self.armies.units.iter().filter(|(_,a)|a.government==o){
            for q in self.post_candidates(id,day,Some(self.player.clone()),false){
                if p.signed.contains_key(&q.site.center) || self.armies.care.signed.contains_key(&q.site.center){continue;}
                let [x,y,z]=q.job.crew();
                out.push((q.key(),format!("{} · {} · {} · 普工{} 技工{} 专员{}各{}时 · 本班上限{} · 同站与单床后送互斥",
                    q.site.station,q.army,q.job.label(),x,y,z,q.job.shift(),self.organization_currency(o).amount(q.limit))));
            }
        }
        for v in p.log.values(){
            let Some(r)=v.last().filter(|r|r.ticket.site.owner==o) else{continue;};
            let q=&r.ticket;
            out.push((String::new(),format!("{} 第{}日 {} · 本班收治{} 归队{} 留队{}",
                q.site.station,q.day,q.job.label(),r.admitted,r.back,r.admitted-r.back)));
        }
        out
    }
    pub(super) fn sign_ward_duty(&mut self,o:&str,key:&str)->io::Result<()>{
        if key.starts_with("motor:ward:cancel:"){
            self.armies.care.posts.signed.retain(|_,q|q.site.owner!=o || key!=format!("motor:ward:cancel:{}",q.batch()));
            return Ok(());
        }
        for (id,_) in self.armies.units.iter().filter(|(_,a)|a.government==o){
            if let Some(q)=self.post_candidates(id,self.clock.current_day()+1,Some(self.player.clone()),false)
                .into_iter().find(|q|q.key()==key){
                if self.armies.care.posts.signed.contains_key(&q.site.center)
                    || self.armies.care.signed.contains_key(&q.site.center){return Err(invalid("同站已有签单"));}
                self.armies.care.posts.signed.insert(q.site.center.clone(),q);
                return Ok(());
            }
        }
        Err(invalid("医院排班已变更"))
    }
}
impl InitialWorld{
    // Called only on the funded (second) industry pass. No earlier job is
    // displaced. A vacancy is not a paid shift and has no saved effect.
    pub(in crate::formal_bootstrap) fn field_vacancies(&mut self,day:i64,local:&BTreeMap<String,LocalInputs>,
        labor:&BTreeMap<String,(i64,i64,i64)>,certified:&BTreeMap<String,i64>,hours:&BTreeMap<String,f64>){
        let mut requests=std::mem::take(&mut self.armies.care.posts.signed);
        self.armies.care.posts.open.clear();
        self.armies.care.posts.held.clear();
        // Signed work and actual casualties take precedence. At most one
        // standing station per government is opened solely for training.
        let mut prepared:BTreeSet<_>=self.armies.care.posts.log.values().filter_map(|v|
            v.first().map(|r|r.ticket.site.owner.clone())).chain(requests.values().map(|q|q.site.owner.clone())).collect();
        for (id,a) in self.armies.units.iter().filter(|(_,a)|a.condition.wounded>0)
            .chain(self.armies.units.iter().filter(|(_,a)|a.condition.wounded==0)){
            if self.player_directs(&a.government) || !self.technology_known_by(&a.government,FIELD,day-1){continue;}
            if a.condition.wounded==0 && prepared.contains(&a.government)
                && !self.armies.care.posts.log.values().any(|v|v.first().is_some_and(|r|
                    r.ticket.site.owner==a.government && ground_distance_metres(a.point,r.ticket.point)<=1000.)){continue;}
            let choices=self.post_candidates(id,day,None,false);
            if let Some(q)=choices.into_iter().next(){
                if q.job==Equip && a.condition.wounded==0 && prepared.contains(&a.government){continue;}
                prepared.insert(a.government.clone());
                requests.entry(q.site.center.clone()).or_insert(q);
            }
        }
        let mut taken=BTreeMap::<String,i64>::new();
        let mut qualified=BTreeMap::<String,i64>::new();
        for (center,q) in requests{
            let s=&q.site;
            if self.armies.care.signed.contains_key(&center) || q.day!=day || !self.post_permitted(&q)
                || self.military_pool_booked(&s.pool)
                || self.yard_shifts().chain(self.radio_shifts()).chain(self.phone_shifts()).chain(self.flight_shifts())
                    .chain(self.flight_labor()).any(|p|p==&s.pool){continue;}
            let [a,b,c]=q.job.crew();
            let n=a+b+c;
            if certified.get(&s.pool).copied().unwrap_or(0)<b+c+qualified.get(&s.pool).copied().unwrap_or(0)
                || labor.get(&s.pool).is_none_or(|t|t.0<n)
                || hours.get(&center).is_none_or(|h|!h.is_finite() || *h<q.job.hours() as f64)
                || local.get(&center).is_none_or(|i|i.resources.combine_drivers.contains(&s.pool)){continue;}
            let scopes=labor.iter().filter(|(k,_)|self.population.pool_in_scope(&s.pool,k)).collect::<Vec<_>>();
            if scopes.iter().any(|(scope,t)|t.0<taken.get(*scope).copied().unwrap_or(0)+n){continue;}
            for (scope,_) in scopes{*taken.entry(scope.clone()).or_default()+=n;}
            *qualified.entry(s.pool.clone()).or_default()+=b+c;
            self.armies.care.posts.open.insert(center,q);
        }
    }
    pub(super) fn hold_post_hours(&mut self,local:&mut BTreeMap<String,LocalInputs>,reserved:&mut Vec<(String,AdminId,String,f64)>){
        let day=self.clock.current_day();
        for (center,q) in std::mem::take(&mut self.armies.care.posts.open){
            if q.day!=day || self.character_actions.care.clinical_claim(&center,day) || !self.post_permitted(&q)
                || self.armies.care.held.values().any(|r|r.center==center || r.pool==q.site.pool || r.army==q.army){continue;}
            let Some(i)=local.get_mut(&center) else{continue;};
            let Some(node)=self.macro_economy.local.get(&center) else{continue;};
            let [a,b,c]=q.job.crew();
            let free=i.hours-node.worked_hours;
            let d=q.site.d;
            let h=q.job.hours();
            if !(free.is_finite() && free>=h as f64 && free*i.classes[0]>=((a+b)*q.job.shift()) as f64 && free*i.classes[2]>=(c*q.job.shift()) as f64
                && i.people*i.classes[0]>=(a+b) as f64 && i.people*i.classes[2]>=c as f64
                && i.resources.civil_budget(d).is_some_and(|n|n.is_finite())
                && self.macro_economy.reserve_station_hours(&center,day,i,d,h)){continue;}
            reserved.push((center,d,q.batch(),h as f64));
            self.armies.care.posts.held.insert(q.army.clone(),q);
        }
    }
    pub(super) fn close_post_hours(&mut self){self.armies.care.posts.held.clear();}
    pub(super) fn settle_post_duty(&mut self,id:&str)->io::Result<()>{
        let Some(q)=self.armies.care.posts.held.remove(id) else{return Ok(());};
        let (s,n)=if let Transfer(m)=q.job{
            let Some((s,n,actual))=self.litter_post(id,q.day) else{return Ok(());};
            if actual!=m{return Ok(());}
            (s,n)
        }else{
            let Some((s,n))=self.post_location(id,q.day) else{return Ok(());};
            (s,if q.job==Session{n.min(self.armies.units[id].condition.rear)}else{n})
        };
        if s!=q.site || self.armies.units[id].point!=q.point || !self.post_permitted(&q)
            || self.post_history(&s.center).is_none_or(|h|!h.allowed(q.job)){return Ok(());}
        let Some(r)=self.post_quote(q.clone(),n) else{return Ok(());};
        let node=&self.macro_economy.local[&s.center];
        let unit=node.unit.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let seller=Ledger::market_account_id(&market);
        let Ok(crew)=self.ledger.opening_class_account(&s.center,0) else{return Ok(());};
        let Ok(staff)=self.ledger.opening_class_account(&s.center,2) else{return Ok(());};
        let [cw,sw]=r.wages();
        let goods=r.total().unwrap()-cw-sw;
        let Some(accounts)=node.class_accounts else{return Ok(())};
        if accounts[0].closing_income.unwrap_or(0)>MAX_AMOUNT-cw || accounts[2].closing_income.unwrap_or(0)>MAX_AMOUNT-sw
            || node.receipts_due>MAX_AMOUNT-goods || self.ledger.room_for_receipt(&crew).unwrap_or(0)<cw
            || self.ledger.room_for_receipt(&staff).unwrap_or(0)<sw
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<goods{return Ok(());}
        let batch=q.batch();
        let lots=q.job.lots(self).unwrap();
        let ids=lots.iter().map(|(g,_)|*g).chain(["crew","staff"]).map(|g|format!("{batch}:{g}")).collect::<Vec<_>>();
        if ids.iter().any(|k|self.ledger.payment(k).is_some() || self.ledger.retired_order(k)){return Ok(());}
        if let Err(e)=self.review_budget_bill(&s.owner,Bill::Army(((q.job.hours()+7)/8) as u64)){
            return if is_veto(&e){Ok(())}else{Err(e)};
        }
        let payer=self.ledger.treasury_account(&s.owner)?;
        let reference=r.reference();
        let mut legs=lots.iter().enumerate().map(|(i,(g,_))|PaymentLeg{
            id:&ids[i],from:&payer,to:&seller,amount:r.prices[i],kind:"goods",reference:g}).collect::<Vec<_>>();
        for (i,(to,amount)) in [(&crew,cw),(&staff,sw)].into_iter().enumerate(){
            legs.push(PaymentLeg{id:&ids[lots.len()+i],from:&payer,to,amount,kind:"wage",reference:&reference});
        }
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&s.center,&lots,|prices|{
            if prices!=r.prices.as_slice(){return Err(invalid("野战医院班料变价"));}
            ledger.with_market_seller(&market,|b|b.batch_payment(&batch,&legs,q.day*DAY,&BTreeMap::new()))
        })?;
        let node=self.macro_economy.local.get_mut(&s.center).unwrap();
        node.post_public_instruction(sw)?;
        let workers=&mut node.class_accounts.as_mut().unwrap()[0];
        workers.closing_income=Some(workers.closing_income.unwrap_or(0)+cw);
        workers.cash+=cw as f64;
        node.household_cash+=cw as f64;
        node.worked_hours+=q.job.hours() as f64;
        if r.back>0{
            let a=self.armies.units.get_mut(id).unwrap();
            if matches!(q.job,Transfer(_)|Session){
                for _ in 0..r.back{a.condition.return_from_rear(1);}
            }else{a.condition.return_from_ward(r.back);}
            a.strength+=r.back;
            a.resize_composition();
        }
        self.armies.care.posts.log.entry(s.center).or_default().push(r);
        Ok(())
    }
}
impl Posts{
    pub(super) fn ran(&self,center:&str,batch:&str)->bool{
        self.log.get(center).and_then(|v|v.last()).is_some_and(|r|r.ticket.batch()==batch)
    }
    pub(super) fn reserved(&self,center:&str)->bool{self.signed.contains_key(center)}
    pub(super) fn ready(&self)->bool{!self.open.is_empty()}
}
impl InitialWorld{
    fn valid_post_ticket(&self,q:&Ticket)->bool{
        let s=&q.site;
        q.day>0 && q.day<=self.clock.current_day()+1 && (1..=MAX_AMOUNT).contains(&q.limit)
            && !q.army.is_empty() && !s.pool.is_empty() && !s.center.is_empty()
            && q.agent.as_ref().is_none_or(|p|!p.is_empty())
            && self.technology_known_by(&s.owner,q.job.subject(),q.day-1)
            && self.place_coordinates(&s.station).is_some_and(|p|{
                let d=ground_distance_metres(p,q.point);
                match q.job{Transfer(m)=>d.ceil()==f64::from(m) && self.administrative_opening.land_segment(p,q.point).ok()==Some(true),
                    _=>d<=500.}
            })
            && self.administrative_opening.station_district(self.transport.network(),&s.station)==Some(s.d)
    }
    fn valid_post_shift(&self,r:&Duty)->bool{
        let q=&r.ticket;
        let s=&q.site;
        if !self.valid_post_ticket(q) || r.total().is_none_or(|n|n>q.limit)
            || q.job.cases(r.admitted)!=Some((r.admitted,r.back)){return false;}
        let Some(lots)=q.job.lots(self) else{return false;};
        let batch=q.batch();
        if lots.len()!=r.prices.len() || !self.ledger.has_payment_batch(&batch){return false;}
        let payer=format!("account:treasury:{}",s.owner);
        let Some(node)=self.macro_economy.local.get(&s.center) else{return false;};
        let Some(market)=self.macro_economy.markets().get(&node.unit) else{return false;};
        let seller=Ledger::market_account_id(&market.id);
        let paid=|key:&str,to:&str,n:i64,kind:&str,reference:&str|{
            let id=format!("{batch}:{key}");
            self.ledger.payment_minute(&id)==Some(q.day*DAY) && self.ledger.has_payment(&id,&payer,to,n,kind,reference)
        };
        let [crew,staff]=r.wages();
        [(0,"crew",crew),(2,"staff",staff)].into_iter().all(|(class,key,n)|
            self.ledger.opening_class_account(&s.center,class).is_ok_and(|to|paid(key,&to,n,"wage",&r.reference())))
            && lots.into_iter().zip(&r.prices).all(|((g,_),&n)|paid(g,&seller,n,"goods",g))
    }
    pub(super) fn validate_posts(&self)->io::Result<()>{
        let p=&self.armies.care.posts;
        let today=self.clock.current_day();
        let err=||invalid("军医院站、专岗、护理队或班次凭据不符");
        let mut days=BTreeSet::new();
        for r in self.armies.care.shifts.values(){days.insert((&r.order.army,r.order.day));}
        for (center,v) in &p.log{
            let mut history=History::default();
            let mut last=0;
            let Some(first)=v.first() else{return Err(err());};
            for r in v{
                let q=&r.ticket;
                if center!=&q.site.center || q.day<=last || q.day>today || !days.insert((&q.army,q.day))
                    || q.site!=first.ticket.site || !history.allowed(q.job) || !self.valid_post_shift(r)
                    || self.armies.care.shifts.contains_key(&format!("army-cot:{center}:{}",q.day)){return Err(err());}
                history.record(q.job);
                last=q.day;
            }
        }
        for (center,q) in &p.signed{
            if center!=&q.site.center || q.day!=today+1 || q.agent.is_none() || !self.valid_post_ticket(q)
                || self.armies.care.signed.contains_key(center){return Err(err());}
            let mut h=History::default();
            if let Some(v)=p.log.get(center){
                if v[0].ticket.site!=q.site{return Err(err());}
                for r in v{h.record(r.ticket.job);}
            }
            if !h.allowed(q.job){return Err(err());}
        }
        Ok(())
    }
    pub(super) fn field_hospital_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if ![FIELD,CORPS,SPLINT,REHAB].into_iter().any(|t|out.has(t)){return;}
        let p=&self.armies.care.posts;
        for q in p.signed.values().filter(|q|q.site.owner==o){
            if out.has(q.job.subject()){out.signed(q.job.subject(),q.day-1,&q.site.station,q.job.label());}
        }
        for v in p.log.values(){
            for r in v.iter().filter(|r|r.ticket.site.owner==o && r.clear(self)){
                let q=&r.ticket;
                let at=&q.site.station;
                match q.job{
                    Build(3) if out.has(FIELD)=>out.installed(FIELD,q.day,at,"六床军医院"),
                    Corps(2) if out.has(CORPS)=>out.installed(CORPS,q.day,at,"常设护理队"),
                    Splint if out.has(SPLINT)=>out.installed(SPLINT,q.day,at,"转运夹板"),
                    TherapyClass(2) if out.has(REHAB)=>out.installed(REHAB,q.day,at,"康复室及专岗"),
                    Transfer(_)|Session=>{
                        if out.has(FIELD){out.used(FIELD,q.day,at,r.admitted as i64,"床次");}
                        if out.has(q.job.subject()){out.used(q.job.subject(),q.day,at,r.back as i64,"人归队");}
                    }
                    Beds(team)=>{
                        if out.has(FIELD){out.used(FIELD,q.day,at,r.admitted as i64,"人收治");}
                        if team && out.has(CORPS){out.used(CORPS,q.day,at,(r.back-3) as i64,"人护理归队");}
                    }
                    _=>(),
                }
            }
        }
    }
}
