// One staffed rear cot, one litter and a front post per paid catchment shift.
// The quarter share, 3 km/h carrying speed and bed-day are game units.
use super::*;
use crate::{formal_clock::MINUTES_PER_DAY as DAY, formal_ledger::{Ledger,PaymentLeg,MAX_AMOUNT},
    formal_macro::LocalInputs, formal_service::DutyCondition, org_core::parliament::{Bill,is_veto}};
const STUDY:&str="echeloned_casualty_care";
#[path="care/station.rs"]
mod station;

#[derive(Default,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Book{
    #[serde(default,skip_serializing_if="station::Posts::empty")]
    posts:station::Posts,
    signed:BTreeMap<String,Order>,
    shifts:BTreeMap<String,Shift>,
    #[serde(skip)] held:BTreeMap<String,Order>,
}
impl Book{
    pub(super) fn empty(&self)->bool{self.signed.is_empty() && self.shifts.is_empty() && self.posts.empty()}
}
#[derive(Clone,Debug,PartialEq,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Order{
    owner:String,army:String,station:String,center:String,pool:String,
    point:[f64;2],metres:i64,day:i64,signer:Option<String>,limit:i64,first:bool,
}
#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Shift{
    order:Order,rate:i64,paid:Vec<i64>,before:u64,priority:u64,front:bool,
}
impl Order{
    fn batch(&self)->String{format!("army-cot:{}:{}",self.center,self.day)}
    fn key(&self)->String{format!("motor:care:{self:?}")}
    fn hours(&self)->i64{2+(4*self.metres+2999)/3000}
    fn goods(&self,front:bool)->Vec<(&'static str,i64)>{
        let n=1+i64::from(front);
        let mut goods=vec![("soap",n),("cotton_cloth",n+if self.first{1000}else{0}),("paper",1)];
        if self.first{goods.push(("lumber",20));}
        goods
    }
}
impl Shift{
    fn total(&self)->Option<i64>{
        let q=&self.order;
        if !(1..=4500).contains(&q.metres) || self.rate<=0 || self.paid.len()!=q.goods(self.front).len()
            || self.paid.iter().any(|p|*p<=0){return None;}
        let wages=self.rate.checked_mul(3*q.hours())?;
        self.paid.iter().try_fold(wages,|s,p|s.checked_add(*p)).filter(|n|*n<=MAX_AMOUNT)
    }
    fn reference(&self)->String{format!("{}:{}:{}:{}:{}",self.order.key(),self.rate,self.before,self.priority,self.front)}
    fn ids(&self)->impl Iterator<Item=String>{
        let batch=self.order.batch();
        self.order.goods(self.front).into_iter().map(|(g,_)|g).chain(["staff","carry"])
            .map(move|suffix|format!("{batch}:{suffix}"))
    }
    fn clear(&self,w:&InitialWorld)->bool{
        !w.ledger.disputed(&self.order.batch()) && self.ids().all(|k|!w.ledger.disputed(&k))
    }
}
impl InitialWorld{
    fn rear_team(&self,pool:&str,day:i64)->bool{
        let Some(pop)=self.population.structure(Some(pool),self.clock) else{return false};
        let Some(social)=self.population.social_distribution(Some(pool)) else{return false};
        let supply=self.population.labor_supply(Some(pool),&pop,Some(&social));
        let classes=self.population.market_classes(pool,self.population.resident_pool(pool).unwrap_or(0));
        let held=self.population.industrial_school_claims(pool,day)
            .saturating_add(self.research_post(pool,day)).saturating_add(self.migration_reserved_at(pool));
        classes[2]>held && classes[0]>=2 && supply.sectors.iter().any(|s|s.id=="healthcare"
            && s.workers>0 && s.annual_hours>=8*365)
    }
    fn rear_route(&self,id:&str)->Option<(AdminId,String,String,i64)>{
        let a=self.armies.units.get(id)?;
        let o=&a.government;
        if a.condition.rear==0 || a.strength==0 || a.destination.is_some() || !self.home_commands_army(a)
            || !self.army_supplied_by_home(a) || !self.military_counter_public(a)
            || !matches!(a.supply,ArmySupply::Connected) || self.army_unavailable_for_land(id)
            || self.military_refuses_orders(id) || self.armies.engaged(id) || self.army_enemy(id).is_some()
            || self.armies.pending.iter().any(|key|key==id) || self.army_detained(id){return None;}
        let d=self.deployed_district(a)?;
        let row=self.administration().get(d)?;
        if row.contested || row.occupation!=crate::administrative::Occupation::Unoccupied
            || self.fiscal_district_owner(d)!=Some(o.as_str()){return None;}
        let station=self.controlled_logistics_station(o,d,a.point)?;
        let start=self.place_coordinates(station)?;
        let metres=ground_distance_metres(start,a.point).ceil() as i64;
        if !(1..=4500).contains(&metres) || !self.administrative_opening.land_segment(start,a.point).ok()?{return None;}
        let mut p=start;
        for _ in 0..=10{
            if self.administrative_opening.district_at(p)!=Some(d){return None;}
            self.validate_concession_entry(o,p).ok()?;
            let cell=self.world_military_cell_at(p,5)?;
            if self.armies.units.values().any(|b|b.strength>0 && same_space(b.cell,cell)
                && self.at_war(o,&b.government)){return None;}
            if p==a.point{return Some((d,station.into(),self.market_center_at(station)?,metres));}
            p=march_leg(p,a.point,500.).0;
        }
        None
    }
    fn rear_quote(&self,id:&str,day:i64,signer:Option<String>)->Option<Shift>{
        let (d,station,center,metres)=self.rear_route(id)?;
        let a=&self.armies.units[id];
        let owner=&a.government;
        let before=a.condition.wounded.saturating_sub(u64::from(self.service.serving_in(id)
            .and_then(|p|self.service.field_duty(p)).is_some_and(|f|f.condition==DutyCondition::Wounded)));
        let priority=a.condition.rear.min(before);
        if priority==0 || self.military_pay_overdue(owner){return None;}
        let book=self.administrative_market_book()?;
        let pool=book.pool_markets.iter().find(|(k,c)|**c==center && book.fixed_residence_district(k)==Some(d)
            && self.rear_team(k,day))?.0.clone();
        let old=self.armies.care.shifts.values().find(|r|r.order.center==center && r.order.owner==*owner && r.order.first);
        if old.is_some_and(|r|r.order.station!=station || !r.clear(self)){return None;}
        let order=Order{owner:owner.clone(),army:id.into(),station,center,pool,day,point:a.point,
            metres,signer,limit:0,first:old.is_none()};
        let node=self.macro_economy.local.get(&order.center)?;
        let rate=node.paid_sector_work(day*DAY).into_iter().filter_map(|(r,_)|r).max()?;
        let front=before>priority;
        let paid=order.goods(front).into_iter().map(|(g,n)|self.macro_economy
            .construction_input_quote(&node.unit,&order.center,g,n).ok()).collect::<Option<Vec<_>>>()?;
        let mut r=Shift{order,rate,paid,before,priority,front};
        let total=r.total()?;
        r.order.limit=total;
        let t=self.ledger.default_account(owner)?;
        let free=i128::from(self.discretionary_cash(owner))-i128::from(self.wages.unpaid_for(t.account_id));
        if total>t.available || i128::from(total)>free/if r.order.signer.is_some(){1}else{10}
            || self.ledger.has_payment_batch(&r.order.batch()) || self.ledger.retired_order(&r.order.batch()){return None;}
        Some(r)
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn rear_site(&self,owner:&str)->bool{
        crate::calendar::date_at_day(self.clock.current_day()).0>=1916 &&
        !self.technology_known_by(owner,STUDY,self.clock.current_day()) &&
        (self.post_training_site(owner) || self.armies.units.iter().any(|(id,a)|a.government==owner && a.condition.rear>0
            && self.rear_quote(id,self.clock.current_day()+1,self.player_directs(owner).then(||self.player.clone())).is_some())
        )
    }
    fn rear_permit(&self,q:&Order)->bool{
        let o=q.owner.as_str();
        let directed=match &q.signer{
            Some(p)=>p==&self.player && self.player_commands_government(o) && self.player_commands_army(&q.army),
            None=>!self.player_directs(o) && !self.player_commands_army(&q.army)
                && !self.armies.directives.contains_key(&q.army)
                && !self.government_cabinet(o).is_some_and(|g|g.leader.as_ref()==Some(&self.player))
                && self.fiscal_standing(o).is_none_or(|s|!s.under_pressure),
        };
        directed && !self.org_registry.allocation.stopped(o,"consumables")
            && self.public_works_authorized(o,q.signer.as_deref())
            && self.technology_known_by(o,STUDY,q.day-1)
    }
    pub(super) fn rear_choices(&self,o:&str)->Vec<(String,String)>{
        let mut rows=self.ward_options(o);
        let day=self.clock.current_day()+1;
        for q in self.armies.care.signed.values().filter(|q|q.owner==o){
            rows.push((format!("motor:care:cancel:{}",q.batch()),format!("撤销 {} 后送至 {} 的班次",q.army,q.station)));
        }
        for (id,a) in self.armies.units.iter().filter(|(_,a)|a.government==o && a.condition.rear>0){
            let Some(r)=self.rear_quote(id,day,Some(self.player.clone())) else{continue;};
            let q=&r.order;
            if !self.rear_permit(q) || self.armies.care.signed.contains_key(&q.center)
                || self.armies.care.posts.reserved(&q.center){continue;}
            rows.push((q.key(),format!("{} 伤员{} · 待后送{} · {} 单程{}米 · {} · 医护1人、担架2人各{}小时 · 次日后送1名、前线余员至多1名 · 总上限{}",
                id,a.condition.wounded,r.priority,q.station,q.metres,if q.first{"新置一床及担架"}else{"沿用专床及担架"},
                q.hours(),self.organization_currency(o).amount(q.limit))));
        }
        for r in self.armies.care.shifts.values().filter(|r|r.order.owner==o && r.order.day+8>=day){
            let q=&r.order;
            rows.push((String::new(),format!("第{}日 {} 后站{}床位1 · 后送归队1，前线归队{} · 结清{}",
                q.day,q.army,q.station,u8::from(r.front),self.organization_currency(o).amount(r.total().unwrap()))));
        }
        rows
    }
    pub(super) fn sign_rear(&mut self,o:&str,key:&str)->io::Result<()>{
        if key.starts_with("motor:ward:"){return self.sign_ward_duty(o,key);}
        if key.starts_with("motor:care:cancel:"){
            self.armies.care.signed.retain(|_,q|q.owner!=o || key!=format!("motor:care:cancel:{}",q.batch()));
            return Ok(());
        }
        for (id,_) in self.armies.units.iter().filter(|(_,a)|a.government==o && a.condition.rear>0){
            let Some(r)=self.rear_quote(id,self.clock.current_day()+1,Some(self.player.clone())) else{continue;};
            if r.order.key()==key && self.rear_permit(&r.order){
                self.armies.care.signed.insert(r.order.center.clone(),r.order);
                return Ok(());
            }
        }
        Err(invalid("后送班次已变更"))
    }
    pub(in crate::formal_bootstrap) fn prepare_rear(&mut self,local:&mut BTreeMap<String,LocalInputs>)->Vec<(String,AdminId,String,f64)>{
        let mut reserved=Vec::new();
        let day=self.clock.current_day();
        let mut work=std::mem::take(&mut self.armies.care.signed);
        self.armies.care.held.clear();
        if work.is_empty() && !self.armies.care.posts.ready()
            && !self.armies.units.values().any(|a|a.condition.rear>0){return reserved;}
        if self.administrative_market_book().is_none(){self.refresh_administrative_markets();}
        for (id,a) in self.armies.units.iter().filter(|(_,a)|a.condition.rear>0){
            if self.player_directs(&a.government) || !self.technology_known_by(&a.government,STUDY,day-1){continue;}
            let Some(r)=self.rear_quote(id,day,None) else{continue;};
            if self.rear_permit(&r.order) && !self.armies.care.posts.occupied(&r.order.center){
                work.entry(r.order.center.clone()).or_insert(r.order);
            }
        }
        for (center,q) in work{
            if q.day!=day || !self.rear_permit(&q) || self.character_actions.care.clinical_claim(&center,day){continue;}
            let Some((d,station,market,metres))=self.rear_route(&q.army) else{continue;};
            if station!=q.station || market!=center || metres!=q.metres || !self.rear_team(&q.pool,day){continue;}
            let Some(input)=local.get_mut(&center) else{continue;};
            let Some(node)=self.macro_economy.local.get(&center) else{continue;};
            let hours=q.hours();
            let free=input.hours-node.worked_hours;
            if !(free.is_finite() && free*input.classes[2]>=hours as f64 && free*input.classes[0]>=(2*hours) as f64
                && input.people*input.classes[0]>=2. && input.people*input.classes[2]>=1.
                && input.resources.civil_budget(d).is_some_and(|n|n.is_finite())
                && self.macro_economy.reserve_station_hours(&center,day,input,d,3*hours)){continue;}
            reserved.push((center,d,q.batch(),(3*hours) as f64));
            self.armies.care.held.insert(q.army.clone(),q);
        }
        self.hold_post_hours(local,&mut reserved);
        reserved
    }
    pub(in crate::formal_bootstrap) fn close_rear(&mut self,local:&mut BTreeMap<String,LocalInputs>,reserved:Vec<(String,AdminId,String,f64)>){
        self.close_post_hours();
        self.armies.care.held.clear();
        for (center,d,batch,h) in reserved{
            let input=local.get_mut(&center).unwrap();
            // Paid teams now appear in node.worked_hours. Retain only
            // their district debit; a failed reservation returns both.
            input.hours+=h;
            if self.armies.care.shifts.contains_key(&batch) || self.armies.care.posts.ran(&center,&batch){continue;}
            *input.resources.civil_budget(d).unwrap()+=h;
        }
    }
    pub(super) fn settle_rear(&mut self,id:&str)->io::Result<()>{
        let Some(q)=self.armies.care.held.remove(id) else{return self.settle_post_duty(id)};
        let Some(mut r)=self.rear_quote(id,q.day,q.signer.clone()) else{return Ok(())};
        if r.order.limit>q.limit || !self.rear_permit(&q){return Ok(());}
        r.order.limit=q.limit;
        if r.order!=q{return Ok(());}
        let node=&self.macro_economy.local[&q.center];
        let unit=node.unit.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let seller=Ledger::market_account_id(&market);
        let Ok(staff)=self.ledger.opening_class_account(&q.center,2) else{return Ok(())};
        let Ok(carry)=self.ledger.opening_class_account(&q.center,0) else{return Ok(())};
        let wage=r.rate*q.hours();
        let materials=r.total().unwrap()-3*wage;
        let Some(accounts)=node.class_accounts else{return Ok(())};
        if accounts[2].closing_income.unwrap_or(0)>MAX_AMOUNT-wage
            || accounts[0].closing_income.unwrap_or(0)>MAX_AMOUNT-2*wage{return Ok(());}
        let ids=r.ids().collect::<Vec<_>>();
        if ids.iter().any(|k|self.ledger.payment(k).is_some() || self.ledger.retired_order(k))
            || self.ledger.room_for_receipt(&staff).unwrap_or(0)<wage
            || self.ledger.room_for_receipt(&carry).unwrap_or(0)<2*wage
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<materials
            || node.receipts_due>MAX_AMOUNT-materials{return Ok(());}
        if let Err(e)=self.review_budget_bill(&q.owner,Bill::Army(3)){return if is_veto(&e){Ok(())}else{Err(e)};}
        let payer=self.ledger.treasury_account(&q.owner)?;
        let reference=r.reference();
        let lots=q.goods(r.front);
        let mut legs=lots.iter().enumerate().map(|(i,(g,_))|PaymentLeg{
            id:&ids[i],from:&payer,to:&seller,amount:r.paid[i],kind:"goods",reference:g}).collect::<Vec<_>>();
        for (i,(account,n)) in [(&staff,wage),(&carry,2*wage)].into_iter().enumerate(){
            legs.push(PaymentLeg{id:&ids[lots.len()+i],from:&payer,to:account,amount:n,kind:"wage",reference:&reference});
        }
        let ledger=&mut self.ledger;
        let batch=q.batch();
        self.macro_economy.purchase_construction_inputs(&unit,&q.center,&lots,|prices|{
            if prices!=r.paid{return Err(invalid("后送物料变价"));}
            ledger.with_market_seller(&market,|b|b.batch_payment(&batch,&legs,q.day*DAY,&BTreeMap::new()))
        })?;
        let n=self.macro_economy.local.get_mut(&q.center).unwrap();
        n.post_public_instruction(wage)?;
        let worker=&mut n.class_accounts.as_mut().unwrap()[0];
        worker.cash+=(2*wage) as f64;
        worker.closing_income=Some(worker.closing_income.unwrap_or(0)+2*wage);
        n.household_cash+=(2*wage) as f64;
        n.worked_hours+=(3*q.hours()) as f64;
        let a=self.armies.units.get_mut(id).unwrap();
        let recovered=1+u64::from(r.front);
        a.condition.return_from_rear(recovered);
        a.strength+=recovered;
        a.resize_composition();
        self.armies.care.shifts.insert(batch,r);
        Ok(())
    }
}
impl InitialWorld{
    pub(super) fn rear_receipts(&self)->impl Iterator<Item=String>+'_{
        self.armies.care.shifts.keys().cloned().chain(self.armies.care.posts.receipts())
    }
    fn settled_rear(&self,r:&Shift)->bool{
        let q=&r.order;
        let batch=q.batch();
        if r.total().is_none_or(|n|n>q.limit) || !self.ledger.has_payment_batch(&batch)
            || r.priority==0 || r.priority>r.before || r.front!=(r.before>r.priority){return false;}
        let Some(node)=self.macro_economy.local.get(&q.center) else{return false;};
        let Some(market)=self.macro_economy.markets().get(&node.unit) else{return false;};
        let seller=Ledger::market_account_id(&market.id);
        let payer=format!("account:treasury:{}",q.owner);
        let paid=|key:&str,to:&str,n:i64,kind:&str,reference:&str|{
            let id=format!("{batch}:{key}");
            self.ledger.payment_minute(&id)==Some(q.day*DAY) && self.ledger.has_payment(&id,&payer,to,n,kind,reference)
        };
        let wage=q.hours()*r.rate;
        [(2,"staff",wage),(0,"carry",2*wage)].into_iter().all(|(class,key,n)|
            self.ledger.opening_class_account(&q.center,class).is_ok_and(|a|paid(key,&a,n,"wage",&r.reference())))
            && q.goods(r.front).into_iter().zip(&r.paid).all(|((g,_),&n)|paid(g,&seller,n,"goods",g))
    }
    pub(super) fn validate_rear(&self)->io::Result<()>{
        self.validate_posts()?;
        let day=self.clock.current_day();
        let err=||invalid("分级救护班、后站床位或付款凭据不符");
        if self.armies.units.values().any(|a|a.condition.rear>a.condition.wounded){return Err(err());}
        let mut beds=BTreeMap::new();
        let mut served=BTreeSet::new();
        for (key,r) in &self.armies.care.shifts{
            let q=&r.order;
            if q.day<=0 || q.day>day || key!=&q.batch() || !self.settled_rear(r)
                || !served.insert((&q.army,q.day)){return Err(err());}
            if q.first && beds.insert((&q.owner,&q.center),(q.day,&q.station)).is_some(){return Err(err());}
        }
        for (center,q) in &self.armies.care.signed{
            if center!=&q.center || q.day!=day+1 || q.signer.is_none(){return Err(err());}
        }
        for q in self.armies.care.shifts.values().map(|r|&r.order).chain(self.armies.care.signed.values()){
            if !(1..=4500).contains(&q.metres) || !(1..=MAX_AMOUNT).contains(&q.limit)
                || q.signer.as_ref().is_some_and(String::is_empty) || q.pool.is_empty() || q.army.is_empty()
                || !self.technology_known_by(&q.owner,STUDY,q.day-1)
                || self.place_coordinates(&q.station).is_none_or(|p|ground_distance_metres(p,q.point).ceil() as i64!=q.metres)
                || !q.first && beds.get(&(&q.owner,&q.center)).is_none_or(|&(d,s)|d>=q.day || s!=&q.station){return Err(err());}
        }
        Ok(())
    }
    pub(super) fn rear_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        self.field_hospital_adoption(o,out);
        if !out.has(STUDY){return;}
        for q in self.armies.care.signed.values().filter(|q|q.owner==o){
            out.signed(STUDY,q.day-1,&q.station,"后站转运与前线护理班");
        }
        for r in self.armies.care.shifts.values().filter(|r|r.order.owner==o && r.clear(self)){
            let q=&r.order;
            if q.first{out.installed(STUDY,q.day,&q.station,"专床及担架");}
            out.used(STUDY,q.day,&q.station,1,"人后送归队");
            if r.front{out.used(STUDY,q.day,&q.army,1,"人前线归队");}
        }
    }
}
