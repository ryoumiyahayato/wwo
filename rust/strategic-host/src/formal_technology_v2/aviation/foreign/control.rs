//! The morning domestic plane keeps its original slot. Tower service
//! dispatches the second airframe with a separate crew in the afternoon.
//! An alternate is a paid standby. No diverted arrival is fabricated.
use super::*;
use super::super::civil::{records::Posting,Destination};
pub(in super::super) const ATC:&str="international_air_traffic_control";
const SLOT:[i64;4]=[1,1,0,4];

impl Exchange{
    pub(super) fn append_tower_postings(&self,w:&InitialWorld,out:&mut Vec<Posting>)->io::Result<()>{
        let m=&self.terms;
        if let (Some(c),Some(d))=(&m.control,&self.duty){
            let s=&m.sites[1];
            let g=&c.alternate.ground;
            let b=self.batch();
            let payer=format!("account:treasury:{}",s.owner);
            let market=Ledger::market_account_id(&s.market);
            out.push(Posting{id:format!("{b}:standby"),from:payer.clone(),to:w.ledger.opening_class_account(&g.center,0)?,
                amount:d.ground_pay(),kind:"wage",reference:format!("{}:{}:{}:{}",m.key(),g.reference(m.task()),
                    c.alternate.place,c.reserve)});
            for (i,((good,_),n)) in Manifest::tower_lots(w).into_iter().zip(&d.tower).enumerate(){
                out.push(Posting{id:format!("{b}:tower:{i}"),from:payer.clone(),to:market.clone(),
                    amount:*n,kind:"goods",reference:good.into()});
            }
        }
        Ok(())
    }
    pub(super) fn valid_tower(&self,w:&InitialWorld)->bool{
        self.terms.control.is_some()==self.duty.is_some() && self.duty.as_ref().is_none_or(|d|
            (1..=1_000_000).contains(&d.rate) && d.tower.len()==Manifest::tower_lots(w).len()
                && d.tower.iter().all(|n|(1..=MAX_AMOUNT/16).contains(n)))
    }
}

#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Clearance{
    pub(super) alternate:Destination,
    // The allowance is checked at departure and stays available to the
    // fuel supplier when the planned landing succeeds.
    pub(super) reserve:i64,
}
#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Duty{
    pub(super) rate:i64,
    pub(super) tower:Vec<i64>,
}
impl Duty{
    pub(super) fn ground_pay(&self)->i64{8*self.rate}
    pub(super) fn charge(&self)->i64{self.tower.iter().fold(self.ground_pay(),|t,n|t.saturating_add(*n))}
}
fn reserve_kg(km:u16,alternate:&Destination,home:&Location)->Option<i64>{
    let back=distance_km(site::point(alternate.ground.strip[0]),site::point(home.strip[0])).ceil() as i64;
    let route=i64::from(km)+i64::from(alternate.km)+back;
    if !(1..=180).contains(&back) || route>360{return None;}
    Some(((route+4)/5-((2*i64::from(km)+4)/5)).max(0)+4)
}

impl Manifest{
    pub(super) fn shift_hours(&self,i:usize)->[i64;4]{
        if self.control.is_some(){
            // Both towers add one specialist and one skilled dispatcher.
            // The receiving shift includes four hours for preflight checks.
            match i{0=>[1,3,2,8],1=>[1,2,1,8],_=>SLOT}
        }else if i==0{self.task().crew()}else{self.task().ground()}
    }
    pub(super) fn clearance_terms(&self)->String{
        self.control.as_ref().map_or(String::new(),|v|format!(":controlled:{}:{}:{}",v.alternate.place,v.alternate.km,v.reserve))
    }
    pub(super) fn control_label(&self)->String{
        self.control.as_ref().map_or(String::new(),|v|format!(" · 午后13:45另派第二架，{}备降值守，另核{}公斤余油，双塔各5千瓦时",v.alternate.place,v.reserve))
    }
    pub(super) fn alternate(&self)->Option<&Location>{Some(&self.control.as_ref()?.alternate.ground)}
    pub(super) fn tower_lots(w:&InitialWorld)->Vec<(&'static str,i64)>{
        let mut lots=Vec::<(&'static str,i64)>::new();
        for p in &w.technology_expansion(civil::CONTROL).unwrap().operate.inputs{
            if let Some(row)=lots.iter_mut().find(|v|v.0==p.good.as_str()){row.1+=i64::from(p.milli);}
            else{lots.push((p.good.as_str(),i64::from(p.milli)));}
        }
        lots
    }
    pub(super) fn departure_lots(&self,w:&InitialWorld)->Vec<(&'static str,i64)>{
        let mut lots=self.task().lots(w,self.sites[0].petrol);
        if self.control.is_some(){
            for (g,q) in Self::tower_lots(w){
                if let Some(x)=lots.iter_mut().find(|p|p.0==g){x.1+=q;}else{lots.push((g,q));}
            }
        }
        lots
    }
}

impl InitialWorld{
    pub(super) fn tower_invoice(&self,m:&Manifest,day:i64,live:bool)->Option<Duty>{
        let c=m.control.as_ref()?;
        let [s,r]=&m.sites;
        let a=&self.technology_v2.air;
        let (home,away)=(a.fields.get(&s.works)?,a.fields.get(&r.works)?);
        if self.alternate_field(home,away,m.opened,true)?.ne(c) || !c.alternate.ground.flyable(day)
            || ![s,r].into_iter().all(|v|self.technology_known_by(&v.owner,ATC,m.opened)){return None;}
        if live{
            // Only after a paid morning run can the second airframe
            // release a conflicting consignment in the afternoon.
            if !self.morning_service(home,day) || away.log.last().is_some_and(|w|w.day==day)
                || [s,r].into_iter().any(|v|self.macro_economy.public_kwh(&v.center)<5){return None;}
        }
        let oil=m.task().fuel()+c.reserve;
        let unit=&self.macro_economy.local.get(&s.center)?.unit;
        if s.petrol{
            if self.petrol_quote(&s.center,oil)?.0!=self.petrol_quote(&s.center,m.task().fuel())?.0{return None;}
        }
        else{self.macro_economy.construction_input_quote(unit,&s.center,"kerosene",oil).ok()?;}
        let rate=self.post_rate(&c.alternate.ground,day)?;
        let row=self.macro_economy.local.get(&r.center)?;
        if self.macro_economy.markets()[&row.unit].id!=r.market || &row.unit==unit{return None;}
        let mut tower=Vec::new();
        for (g,n) in Manifest::tower_lots(self){
            if self.org_registry.allocation.stopped(&r.owner,g){return None;}
            let cost=if g=="electricity_service" && !live{
                self.macro_economy.factory_service_budget_quote(&r.center,&[(g,n)])?
            }else{self.macro_economy.construction_input_quote(&row.unit,&r.center,g,n).ok()?};
            if !(1..=MAX_AMOUNT/16).contains(&cost){return None;}
            tower.push(cost);
        }
        if row.receipts_due>MAX_AMOUNT-tower.iter().sum::<i64>(){return None;}
        Some(Duty{rate,tower})
    }
    fn morning_service(&self,f:&Field,day:i64)->bool{
        f.log.binary_search_by_key(&day,|w|w.day).ok().is_some_and(|i|{
            let w=&f.log[i];
            matches!(w.task,Civil(Job::Run(1,_))) && w.civil.as_ref().is_some_and(|v|v.back<(day-1)*DAY+825)
        })
    }

    pub(super) fn international_staff(&self,m:&Manifest,day:i64,local:&mut BTreeMap<String,LocalInputs>,taken:&BTreeSet<String>)->bool{
        let a=&self.technology_v2.air;
        m.sites.iter().chain(m.alternate()).enumerate().all(|(i,s)|{
            let mut crew=m.hours(i);
            let hours=(crew[0]+crew[1]+crew[2])*crew[3];
            let mut overlap=false;
            for (v,task) in &a.reserved{
                if v.center!=s.center && v.pool!=s.pool{continue;}
                if m.control.is_none() || i!=0 || overlap || v!=s || !matches!(task,Civil(Job::Run(1,_))){return false;}
                overlap=true;
                let other=task.crew();
                for n in 0..3{crew[n]+=other[n];}
            }
            if i==0 && m.control.is_some() && !overlap{return false;}
            s.flyable(day) && !taken.contains(&s.center) && self.air_headcount(&s.pool,day,crew)
                && !a.ground.values().any(|v|v.dest.ground.center==s.center || v.dest.ground.pool==s.pool)
                && !self.yard_shifts().chain(self.phone_shifts()).any(|p|p==&s.pool)
                && local.get_mut(&s.center).is_some_and(|t|!t.resources.combine_drivers.contains(&s.pool)
                    && t.people*t.classes[0]>=(crew[0]+crew[1]+crew[2]) as f64
                    && t.hours.is_finite() && t.hours>=hours as f64
                    && t.resources.district_budget(s.d).is_some_and(|v|v.is_finite() && *v>=hours as f64))
        })
    }

    pub(super) fn valid_clearance(&self,m:&Manifest,day:i64,paid:bool)->bool{
        let Some(c)=&m.control else{return true};
        let a=&self.technology_v2.air;
        let (Some(f),Some(g))=(a.fields.get(&m.sites[0].works),a.fields.get(&m.sites[1].works)) else{return false};
        self.alternate_field(f,g,m.opened,false).as_ref()==Some(c)
            && m.sites.iter().all(|s|self.technology_known_by(&s.owner,ATC,m.opened))
            && (!paid || self.morning_service(f,day) && c.alternate.ground.flyable(day))
    }

    pub(in super::super) fn control_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        let book=&self.technology_v2.air.foreign;
        for m in book.offers.iter().filter(|m|m.control.is_some()){
            if let Some(i)=m.position(owner){
                if let Some(p)=&m.signed[i]{out.signed(ATC,p.day,&m.sites[i].center,"跨境午后备降时段");}
            }
        }
        if let Some(q)=book.paid.iter().rev().find(|q|q.duty.is_some() && q.terms.position(owner).is_some()
            && q.receipts().iter().all(|id|!self.ledger.disputed(id))){
            let m=&q.terms;
            out.used(ATC,q.day,&format!("{} ⇄ {} · 备降{}",m.sites[0].center,m.sites[1].center,
                m.alternate().unwrap().center),2,"架次错峰起降");
        }
    }
    pub(super) fn alternate_field(&self,f:&Field,g:&Field,day:i64,live:bool)->Option<Clearance>{
        let a=&f.site;
        let b=&g.site;
        let d=g.destination()?;
        let alt=&d.ground;
        if alt.center==a.center || alt.center==b.center || alt.pool==b.pool || alt.pool==a.pool || a.market==b.market{return None;}
        let has=|v:&Field,t|v.log.iter().any(|w|w.day<=day && w.task==Civil(t));
        if !has(f,Job::Build(2,18)) || !has(g,Job::Certify)
            || [f,g].into_iter().any(|v|!has(v,Job::Tower(10)) || !has(v,Job::File)){return None;}
        let km=distance_km(site::point(a.strip[0]),site::point(b.strip[0])).ceil() as u16;
        if !(1..=180).contains(&km){return None;}
        let reserve=reserve_kg(km,d,a)?;
        if live{
            self.international_route(f,g,day)?;
            let book=self.administrative_market_book()?;
            if book.pool_markets.get(&alt.pool)!=Some(&alt.center) || book.fixed_residence_district(&alt.pool)!=Some(alt.d)
                || self.market_center_at(&d.place)?.as_str()!=alt.center{return None;}
            for t in [a,b]{
                let ids=self.administrative_opening.districts_on_alignment(&[site::point(t.strip[0]),site::point(alt.strip[0])])?;
                if !ids.contains(&alt.d) || !ids.contains(&t.d) || ids.into_iter().any(|id|{
                    let gov=self.jurisdiction_controller(id);
                    (gov!=Some(&b.owner) && (t==b || gov!=Some(&a.owner))) || self.supply_controller(id)!=gov
                        || self.administration().get(id).is_none_or(|r|r.contested)
                }){return None;}
            }
        }
        Some(Clearance{alternate:d.clone(),reserve})
    }

    pub(in crate::formal_bootstrap) fn aviation_control_record(&self,gov:&str,day:i64,live:bool)->bool{
        let a=&self.technology_v2.air;
        a.foreign.paid.iter().rev().filter(|q|q.day<=day).take_while(|q|day-q.day<=365).any(|q|{
            let m=&q.terms;
            if m.position(gov).is_none() || live && q.receipts().iter().any(|id|self.ledger.disputed(id)){return false;}
            let (Some(f),Some(g))=(a.fields.get(&m.sites[0].works),a.fields.get(&m.sites[1].works))else{return false};
            self.alternate_field(f,g,day,live).is_some() && (!live || [f,g].into_iter().all(|v|
                self.local_utility_shift(&v.site.center,day) || self.local_utility_shift(&v.site.center,day-1)))
        })
    }
    pub(super) fn controlled_offer(&self,f:&Field,g:&Field,day:i64,flight:i64,first:&mut MailBag)->Option<Clearance>{
        if ![f,g].into_iter().all(|v|self.technology_known_by(&v.site.owner,ATC,day)
            && self.local_utility_shift(&v.site.center,day)){return None;}
        let (Job::Run(1,_),run)=self.civil_candidate(f,flight)? else{return None};
        let c=self.alternate_field(f,g,day,true)?;
        if !c.alternate.ground.flyable(flight){return None;}
        self.after_domestic_run(first,&run.bags)?;
        Some(c)
    }
}
