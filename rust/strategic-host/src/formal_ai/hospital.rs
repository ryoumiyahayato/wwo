//! One dedicated public short-stay room per catchment. The premises are
//! constructed separately and never drawn from dwellings or relief assets.
use super::*;

// Quarter of the local 46 m² public dwelling bill and its 240 hours,
// rounding each line up, plus one catalogue unit of new bedding cloth.
const BUILD:[(&str,i64);6]=[("timber",163),("lumber",475),("cement",300),("glass",28),("steel",22),("cotton_cloth",1000)];
const HOURS:i64=60;
#[path="short_stay.rs"]
mod short_stay;
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Order {
    owner:String, place:String, pool:String, center:String, director:String, day:i64, cap:i64,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap::ai) struct Ward {
    order:Order, day:i64, market:String, prices:[i64;6], wages:i64, accepted:Option<(i64,String)>,
}
impl Ward {
    pub(in crate::formal_bootstrap::ai) fn total(&self)->i64 {
        self.prices.iter().fold(self.wages,|n,p|n.saturating_add(*p))
    }
    fn batch(&self)->String {
        let q=&self.order;
        format!("hospital-room:{}:{}:{}:{}:{}:{}:{}:{}",q.owner,q.place,q.pool,q.center,q.director,q.day,q.cap,self.day)
    }
    fn tickets(&self)->Vec<String> {
        let key=self.batch();
        BUILD.iter().map(|(g,_)|format!("{key}:{g}")).chain([format!("{key}:work")]).collect()
    }
}
#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Hospitals {
    pub(super) admissions:short_stay::Admissions,
    orders:BTreeMap<String,Order>,
    rooms:BTreeMap<String,Ward>,
    #[serde(skip)] labor:BTreeSet<(String,String)>,
}
impl Hospitals {
    pub(super) fn empty(&self)->bool {self.orders.is_empty()&&self.rooms.is_empty()}
    pub(super) fn retain(&self,live:&mut crate::formal_ledger::Retention){
        for w in self.rooms.values(){live.ids.extend(w.tickets());}
    }
    pub(super) fn spent(&self,owner:&str,since:i64)->i64{
        self.rooms.values().filter(|w|w.order.owner==owner && w.day*MINUTES_PER_DAY>since)
            .fold(0i64,|n,w|n.saturating_add(w.total()))
    }
}
impl InitialWorld {
    fn ward_manager(&self,owner:&str)->Option<&str>{
        let actor=self.government_cabinet(owner)?.leader.as_deref()?;
        (self.government_signatory(owner,actor) && self.personal_signature_available(actor)
            && !self.org_registry.allocation.stopped(owner,"housing")).then_some(actor)
    }
    fn ward_location(&self,q:&Order)->bool {
        let Some(&district)=self.administrative_opening.places.get(&q.place) else{return false};
        self.fiscal_district_owner(district)==Some(q.owner.as_str())
            && self.administration().get(district).is_some_and(|s|!s.contested)
            && self.market_center_at(&q.place).as_ref()==Some(&q.center)
            && self.administrative_market_book().is_some_and(|book|book.fixed_residence_district(&q.pool)==Some(district)
                && book.pool_markets.get(&q.pool)==Some(&q.center))
    }
    fn ward_proposal(&self,center:&str)->Option<Order>{
        let day=self.clock.current_day();
        let c=&self.character_actions.care;
        if c.hospitals.rooms.contains_key(center){return None;}
        let (who,v)=c.served.iter().find(|(p,v)|v.request.center==center && self.needs_care(p)
            && (1..=TERM).contains(&(day-v.day)) && self.care_present(p,&v.request)
            && !self.ledger.disputed(&v.batch(p)) && v.tickets(p).iter().all(|k|!self.ledger.disputed(k)))?;
        let r=&v.request;
        let director=self.ward_manager(&r.owner)?;
        if !self.care_staff(r) || self.fiscal_standing(&r.owner).is_some_and(|s|s.under_pressure){return None;}
        Some(Order{owner:r.owner.clone(),place:self.current_place(who)?.into(),pool:r.pool.clone(),
            center:center.into(),director:director.into(),day,cap:MAX_AMOUNT})
    }
    fn ward_price(&self,mut q:Order)->Option<Ward>{
        let day=self.clock.current_day();
        let node=self.macro_economy.local.get(&q.center)?;
        let market=self.macro_economy.markets().get(&node.unit)?.id.clone();
        let minute=day*MINUTES_PER_DAY;
        let wages=node.paid_sector_work(minute).into_iter().filter_map(|(r,_)|r).max()?.checked_mul(HOURS)?;
        let mut prices=[0;6];
        for (i,(g,n)) in BUILD.into_iter().enumerate(){
            prices[i]=self.macro_economy.construction_input_quote(&node.unit,&q.center,g,n).ok()?;
        }
        let goods=prices.iter().try_fold(0i64,|sum,&p|sum.checked_add(p))?;
        let total=goods.checked_add(wages)?;
        if prices.iter().any(|&p|p<=0)||wages<=0||total>q.cap||node.receipts_due>MAX_AMOUNT-goods
            || self.ledger.default_account(&market).is_some_and(|a|a.cash>MAX_AMOUNT-goods)
            || node.class_accounts?[0].closing_income.unwrap_or(0)>MAX_AMOUNT-wages
            || self.ledger.household_wallets(&q.center,minute).ok()?[0].cash>MAX_AMOUNT-wages {return None;}
        if q.cap==MAX_AMOUNT {q.cap=total;}
        Some(Ward{order:q,day,market,prices,wages,accepted:None})
    }

    pub(super) fn prepare_ward_sites(&mut self,local:&mut BTreeMap<String,LocalInputs>,day:i64){
        let c=&mut self.character_actions.care.hospitals;
        c.orders.retain(|_,q|day-q.day<=TERM);
        c.labor.clear();
        let mut labor=BTreeSet::new();
        for v in self.character_actions.care.served.values(){
            let r=&v.request;
            if day<=v.day || self.character_actions.care.hospitals.rooms.contains_key(&r.center) {continue;}
            let Some(d)=self.administrative_market_book().and_then(|b|b.fixed_residence_district(&r.pool)) else{continue};
            let Some(inputs)=local.get_mut(&r.center) else{continue};
            let Some(node)=self.macro_economy.local.get(&r.center) else{continue};
            let left=inputs.hours-node.worked_hours;
            if left.is_finite() && inputs.classes[0].is_finite() && left*inputs.classes[0].clamp(0.,1.)>=HOURS as f64+1.
                && inputs.resources.civil_budget(d).is_some_and(|h|h.is_finite() && *h>=HOURS as f64+1.) {
                labor.insert((r.center.clone(),r.pool.clone()));
            }
        }
        self.character_actions.care.hospitals.labor=labor;
    }

    pub(in crate::formal_bootstrap::ai) fn ward_tender(&self,owner:&str,center:&str)->Option<Ward>{
        let h=&self.character_actions.care.hospitals;
        if !h.labor.iter().any(|(c,_)|c==center){return None;}
        let mut q=self.ward_proposal(center)?;
        if q.owner!=owner || !h.labor.contains(&(q.center.clone(),q.pool.clone())) {return None;}
        if q.director==self.player || self.player_directs(owner) {
            let order=h.orders.get(center)?;
            if order.owner!=owner || order.place!=q.place || order.pool!=q.pool || q.director!=order.director
                || self.approved_member_target(owner,"housing").is_none(){return None;}
            q=order.clone();
        } else if h.orders.contains_key(center){return None;}
        self.ward_price(q)
    }

    pub(in crate::formal_bootstrap::ai) fn build_ward(&mut self,w:Ward,limit:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<i64>{
        let q=&w.order;
        let cost=w.total();
        if cost>limit || cost>self.discretionary_cash(&q.owner)
            || self.ward_tender(&q.owner,&q.center).is_none_or(|now|now.batch()!=w.batch() || now.prices!=w.prices
                || now.wages!=w.wages || now.market!=w.market){return Ok(0);}
        let Some(district)=self.care_labor(local,&q.center,&q.pool,0,HOURS) else{return Ok(0)};
        let worker=self.ledger.opening_class_account(&q.center,0)?;
        let payer=self.ledger.treasury_account(&q.owner)?;
        if self.ledger.opening_cash_available(&payer)?<cost{return Ok(0);}
        let key=w.batch();
        if self.ledger.has_payment_batch(&key){return Ok(0);}
        let seller=Ledger::market_account_id(&w.market);
        let unit=self.macro_economy.local[&q.center].unit.clone();
        let ids=w.tickets();
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&q.center,&BUILD,|fees|{
            if fees!=w.prices.as_slice(){return Err(invalid("public ward bill changed"));}
            let mut legs=vec![PaymentLeg{id:&ids[6],from:&payer,to:&worker,amount:w.wages,kind:"wage",reference:&q.pool}];
            for (i,&amount) in fees.iter().enumerate(){
                legs.push(PaymentLeg{id:&ids[i],from:&payer,to:&seller,amount,kind:"goods",reference:BUILD[i].0});
            }
            ledger.with_market_seller(&w.market,|l|l.batch_payment(&key,&legs,w.day*MINUTES_PER_DAY,&BTreeMap::new()))
        })?;
        let n=self.macro_economy.local.get_mut(&q.center).unwrap();
        let a=&mut n.class_accounts.as_mut().unwrap()[0];
        a.cash+=w.wages as f64;
        a.closing_income=Some(a.closing_income.unwrap_or(0)+w.wages);
        n.household_cash+=w.wages as f64;
        *district-=HOURS as f64;
        n.worked_hours+=HOURS as f64;
        let h=&mut self.character_actions.care.hospitals;
        h.orders.remove(&q.center);
        h.rooms.insert(q.center.clone(),w);
        Ok(cost)
    }
}

impl InitialWorld {
    fn valid_ward_bill(&self,w:&Ward)->bool {
        let q=&w.order;
        let Ok(worker)=self.ledger.opening_class_account(&q.center,0) else{return false};
        let payer=format!("account:treasury:{}",q.owner);
        let seller=Ledger::market_account_id(&w.market);
        self.ledger.has_payment_batch(&w.batch()) && w.tickets().iter().enumerate().all(|(i,id)|{
            let (dest,amount,kind,purpose)=if i==6 {(&worker,w.wages,"wage",q.pool.as_str())}
                else {(&seller,w.prices[i],"goods",BUILD[i].0)};
            self.ledger.payment_minute(id)==Some(w.day*MINUTES_PER_DAY)
                && self.ledger.has_payment(id,&payer,dest,amount,kind,purpose)
        })
    }

    fn ward_clear(&self,w:&Ward)->bool {
        self.ward_location(&w.order) && !self.ledger.disputed(&w.batch())
            && w.tickets().iter().all(|k|!self.ledger.disputed(k))
    }

    pub(super) fn accept_public_rooms(&mut self,day:i64) {
        let ready=self.character_actions.care.hospitals.rooms.iter().filter_map(|(center,w)|{
            if w.accepted.is_some() || day<=w.day || !self.ward_clear(w) || !self.valid_ward_bill(w){return None;}
            let q=&w.order;
            let signer=self.ward_manager(&q.owner)?;
            // Acceptance is a site and invoice check under the original order.
            // A replacement government cannot inherit a signature or bill.
            if signer==self.player {return None;}
            let r=Request{owner:q.owner.clone(),center:center.clone(),day,pool:q.pool.clone()};
            self.care_staff(&r).then(|| (center.clone(),signer.to_owned()))
        }).collect::<Vec<_>>();
        for (key,officer) in ready {
            self.character_actions.care.hospitals.rooms.get_mut(&key).unwrap().accepted=Some((day,officer));
        }
    }

    pub(super) fn validate_public_rooms(&self)->io::Result<()>{
        let h=&self.character_actions.care.hospitals;
        let day=self.clock.current_day();
        let valid=|key:&str,q:&Order| q.center==key && !key.is_empty() && !q.owner.is_empty() && !q.pool.is_empty()
            && self.administrative_opening.places.contains_key(&q.place)
            && self.identities.contains_key(&q.director) && (0..=day).contains(&q.day) && (1..=MAX_AMOUNT).contains(&q.cap);
        for (key,q) in &h.orders {
            if !valid(key,q) || day-q.day>TERM || h.rooms.contains_key(key){return Err(invalid("invalid ward order"));}
        }
        for (key,w) in &h.rooms {
            if !valid(key,&w.order) || !(w.order.day..=day).contains(&w.day) || w.day-w.order.day>TERM
                || w.total()>w.order.cap || w.wages<=0 || w.wages%HOURS!=0 || w.prices.iter().any(|&p|p<=0)
                || !self.valid_ward_bill(w) || !self.technology_known_by(&w.order.owner,STUDY,w.day-1)
                || w.accepted.as_ref().is_some_and(|(d,actor)|*d<=w.day || *d>day || !self.identities.contains_key(actor)){
                return Err(invalid("invalid public hospital work or acceptance"));
            }
        }
        Ok(())
    }

    pub fn public_hospital_actions(&self)->Vec<(String,String)>{
        let mut out=self.referral_actions();
        let c=&self.character_actions.care;
        let h=&c.hospitals;
        for center in c.served.values().map(|v|&v.request.center).collect::<BTreeSet<_>>() {
            if h.orders.contains_key(center){continue;}
            let Some(q)=self.ward_proposal(center).filter(|q|q.director==self.player) else {continue};
            if self.approved_member_target(&q.owner,"housing").is_none(){continue;}
            if let Some(w)=self.ward_price(q){
                out.push((format!("{} · 授权公立医院一床，六料及60工时共不超过{}分，四周有效，原单优先，另日核收",w.order.place,w.total()),
                    format!("build:{}",w.batch())));
            }
        }
        for (k,q) in &h.orders {
            if self.ward_manager(&q.owner)==Some(self.player.as_str()) {
                out.push((format!("撤回{}病房建设授权 · 上限{}分",q.place,q.cap),format!("cancel:{k}:{}",q.day)));
            }
        }
        for w in h.rooms.values(){
            if self.ward_manager(&w.order.owner)==Some(self.player.as_str()) && w.accepted.is_none()
                && w.day<self.clock.current_day() && self.ward_clear(w) && self.valid_ward_bill(w)
                && self.care_staff(&Request{owner:w.order.owner.clone(),center:w.order.center.clone(),
                    day:self.clock.current_day(),pool:w.order.pool.clone()}) {
                out.push((format!("核收{}公立医院一床 · 实付{}分",w.order.place,w.total()),format!("accept:{}",w.batch())));
            }
        }
        out
    }

    pub fn sign_hospital_order(&mut self,key:&str)->io::Result<String>{
        if !self.public_hospital_actions().iter().any(|(_,k)|k==key){return Err(invalid("建设权限或病房报价已变"));}
        if key.starts_with("apply:")||key.starts_with("drop:")||key.starts_with("approve:"){return self.sign_referral(key);}
        let day=self.clock.current_day();
        let c=&mut self.character_actions.care.hospitals;
        if let Some((center,_))=key.strip_prefix("cancel:").and_then(|s|s.rsplit_once(':')){
            c.orders.remove(center);
            return Ok("已撤回病房待办单".into());
        }
        if let Some(batch)=key.strip_prefix("accept:"){
            let w=c.rooms.values_mut().find(|w|w.batch()==batch).ok_or_else(||invalid("病房已变"))?;
            w.accepted=Some((day,self.player.clone()));
            return Ok("已核收公立医院病房，仍须另排带薪照护班".into());
        }
        let q=self.character_actions.care.served.values().filter_map(|v|self.ward_proposal(&v.request.center))
            .filter_map(|q|self.ward_price(q)).find(|w|format!("build:{}",w.batch())==key)
            .ok_or_else(||invalid("病房申报已变"))?.order;
        self.character_actions.care.hospitals.orders.insert(q.center.clone(),q);
        Ok("已登记单床建设上限，未预扣".into())
    }
}
