//! One consumer store per approved mandate. Capital stays segregated in the
//! subscribers' wallets. Only a signed delivery can spend it. No dues or relief.
use super::*;
use crate::formal_ledger::{Ledger,PaymentLeg};
use crate::formal_macro::{RetailQuote,PRICE_SCALE};
const TOPIC:&str="cooperative_economics";
const MAX:usize=6;
const GRAINS:[&str;6]=["rice","pulses","rye","maize","wheat","flour"];
// Equal shares for a 1, 2 or 4-week purchase. Never count today's ration
// twice. Exclude pending public recipients until their issue is settled.
fn valid_qty(w:&InitialWorld,qty:i64)->bool{[7,14,28].contains(&(qty/w.staple_weight_target())) && qty%w.staple_weight_target()==0}
fn hold(n:u64,p:&str)->String{format!("consumer-capital:{n}:{p}")}
fn invoice(n:u64)->String{format!("consumer-delivery:{n}")}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Share{
    wallet:String, signed:i64, retail:i64, held:i64, left:bool,
    purchase:Option<String>, paid:i64, saving:i64, vote:Option<bool>,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Store{
    agent:String, place:String, unit:String, market:String, center:String,
    good:String, qty:i64, members:BTreeMap<String,Share>,
    sale:Option<(i64,i64,i64)>, // minute, same-shop retail ticks, bulk ticks
}
struct Offer{quote:RetailQuote,reserve:f64,posted:i64,ticks:i64,total:i64}
fn benefit(retail:i64,paid:i64,qty:i64,posted:i64,ticks:i64)->i64{
    let diff=i128::from(posted-ticks)*i128::from(qty)/(1000*i128::from(PRICE_SCALE));
    (retail-paid).max(0).min(diff.min(i128::from(i64::MAX)) as i64)
}
impl Store{
    fn current(&self)->usize{self.members.values().filter(|s|!s.left).count()}
    fn voted(&self)->bool{self.members.values().filter(|s|s.vote==Some(true)).count()*2>
        self.members.values().filter(|s|s.purchase.is_some()).count()}
    fn summary(&self)->String{
        let loss:i64=self.members.values().map(|s|(s.paid-s.retail).max(0)).sum();
        let paid:i64=self.members.values().map(|s|s.paid).sum();
        let saving:i64=self.members.values().map(|s|s.saving).sum();
        format!("{} · 每人 {} 公斤 · 入股 {} · 实购 {} 分 · 涨价分担 {} 分 · 批购结余 {} 分 · 赞成提前返还 {} 票",
            self.good,self.qty,self.members.len(),paid,loss,saving,self.members.values().filter(|s|s.vote==Some(true)).count())
    }
    fn release(&mut self,l:&mut Ledger,n:u64,p:&str)->io::Result<()>{
        let Some(s)=self.members.get_mut(p).filter(|s|!s.left) else{return Ok(())};
        if s.held>0 {l.release(&hold(n,p),s.held)?;s.held=0;}
        s.left=true;
        Ok(())
    }
    pub(super) fn retain(&self,live:&mut crate::formal_ledger::Retention){
        for r in self.members.values().filter_map(|s|s.purchase.as_ref()){live.ids.insert(format!("purchase:{r}"));}
    }
}
impl InitialWorld{
    fn buyer_present(&self,id:&OrgId,b:&Store,p:&str)->bool{
        self.organization_has_member(id.as_str(),p) && self.current_place(p)==Some(b.place.as_str())
            && self.pending_public_meal(p).is_none() && self.person_livelihood(p).is_some_and(|life|
                self.staple_weight_target()*28-life.food_received_today_milli-life.food_held_milli>=b.qty)
    }
    fn consumer_bid(&self,b:&Store,count:usize)->Option<Offer>{
        let q=self.local_market_quote(&b.unit,&b.center,&b.good).ok()?;
        let days=self.macro_economy.target_stock_days(&b.good)?;
        let reserve=crate::formal_bootstrap::bulk_trade::available_reserve(&b.good,q.demand_units_per_day,q.production_units_per_day,days);
        let qty=b.qty*count as i64;
        if qty as f64/1000.>q.allocated_stock_units-reserve{return None;}
        let quote=self.macro_economy.retail_quote(&b.unit,&b.center,&b.good,qty,q.unit_centimes).ok()?;
        let (posted,ticks,total)=self.macro_economy.pooled_price(&quote,reserve).ok()?;
        let upper=(total+count as i64-1)/count as i64;
        let single=self.macro_economy.retail_quote(&b.unit,&b.center,&b.good,b.qty,q.unit_centimes).ok()?;
        if total<count as i64 || benefit(single.amount_centimes,upper,b.qty,posted,ticks)<1{return None;}
        Some(Offer{quote,reserve,posted,ticks,total})
    }
    fn consumer_share(&self,id:&OrgId,b:&Store,p:&str)->Option<Share>{
        if !self.buyer_present(id,b,p) || !self.pension_worker(id,p) || b.members.contains_key(p)
            || b.members.len()>=MAX || b.sale.is_some() || self.character_action_busy(p)
            || self.work.booking(p).is_some() || self.org_registry.councils.sessions.values()
                .flat_map(|c|&c.motions).filter(|m|m.stage==Stage::Executing)
                .any(|m|m.store.as_ref().is_some_and(|other|other.members.get(p).is_some_and(|s|!s.left))){return None;}
        let wallet=self.ledger.default_account(p)?;
        let retail=self.retail_quote_at(&b.unit,&b.center,&b.good,b.qty).ok()?.amount_centimes;
        // One minor unit is the entire contractual risk beyond the signed price.
        let held=retail.checked_add(1)?;
        if wallet.available<held || wallet.denomination!=self.organization_fund(id.as_str())?.denomination
            || p!=self.player && wallet.available-held<self.official_food_allowance(p)?.max(1)*7{return None;}
        Some(Share{wallet:wallet.account_id.into(),signed:self.clock.current_day(),retail,held,left:false,
            purchase:None,paid:0,saving:0,vote:None})
    }
    fn consumer_start(&self,id:&OrgId,asked:Option<(&str,i64)>)->Option<Store>{
        let agent=self.bargaining_agent(id)?;
        let place=&self.organization(id.as_str())?.place;
        if self.current_place(agent)!=Some(place.as_str()) || !self.personal_signature_available(agent){return None;}
        let unit=self.population_unit_at(place)?;
        let mut b=Store{agent:agent.into(),place:place.clone(),unit:unit.into(),market:self.macro_economy.markets().get(unit)?.id.clone(),
            center:self.stock_center(unit,place),good:String::new(),qty:7*self.staple_weight_target(),members:BTreeMap::new(),sale:None};
        let members=&self.civic_chapter(id.as_str())?.members;
        if members.iter().filter(|p|self.buyer_present(id,&b,p)).take(2).count()<2{return None;}
        for term in [7,14,28]{
          b.qty=self.staple_weight_target()*term;
          for g in GRAINS{
            if asked.is_some_and(|(name,qty)|name!=g || qty!=b.qty){continue;}
            b.good=g.into();
            let count=members.iter().filter(|p|self.consumer_share(id,&b,p).is_some()).take(MAX).count();
            if count>=2 && self.consumer_bid(&b,count).is_some(){return Some(b);}
          }
        }
        None
    }
    pub(in crate::formal_bootstrap) fn consumer_study_site(&self,raw:&str)->bool{
        OrgId::new(raw).ok().is_some_and(|id|self.consumer_start(&id,None).is_some())
    }
    pub(super) fn consumer_agenda(&self,id:&OrgId)->Option<Measure>{
        if !self.technology_known_by(id.as_str(),TOPIC,self.clock.current_day()){return None;}
        let b=self.consumer_start(id,None)?;
        Some(Measure::ConsumerStore(b.good,b.qty))
    }
    fn consumer_authority(&self,id:&OrgId,m:&Motion,b:&Store)->bool{
        m.stage==Stage::Executing && self.clock.current_day()<m.deadline && self.same_mandate(id,m)
            && self.bargaining_agent(id)==Some(b.agent.as_str()) && self.personal_signature_available(&b.agent)
            && self.current_place(&b.agent)==Some(b.place.as_str()) && self.population_unit_at(&b.place)==Some(b.unit.as_str())
            && self.stock_center(&b.unit,&b.place)==b.center
    }
    fn ready_sale(&self,id:&OrgId,b:&Store)->Option<Offer>{
        if b.sale.is_some() || b.current()<2{return None;}
        let offer=self.consumer_bid(b,b.current())?;
        if self.ledger.room_for_receipt(&Ledger::market_account_id(&b.market)).is_some_and(|room|room<offer.total){return None;}
        let upper=(offer.total+b.current() as i64-1)/b.current() as i64;
        for (p,s) in b.members.iter().filter(|(_,s)|!s.left){
            if !self.buyer_present(id,b,p) || self.ledger.default_account(p)?.account_id!=s.wallet.as_str() || upper>s.held{return None;}
            if let Some(stock)=self.holdings.get(p).and_then(|h|h.get(&b.good)){stock.check_purchase(b.qty).ok()?;}
        }
        Some(offer)
    }
    fn deliver_store(&mut self,id:&OrgId,n:u64,b:&mut Store)->io::Result<()>{
        let o=self.ready_sale(id,b).ok_or_else(||invalid("集购参与人、限价或货源已变"))?;
        let count=b.current() as i64;
        let next=self.next_living_record.checked_add(count as u64).ok_or_else(||invalid("购货流水号用尽"))?;
        let minute=self.clock.snapshot().total_minutes;
        let retail=self.retail_quote_at(&b.unit,&b.center,&b.good,b.qty)?.amount_centimes;
        let seller=Ledger::market_account_id(&b.market);
        let mut rows=Vec::new();
        for (i,(p,s)) in b.members.iter().filter(|(_,s)|!s.left).enumerate(){
            let paid=o.total/count+i64::from((i as i64)<o.total%count);
            let saving=benefit(retail.min(s.retail),paid,b.qty,o.posted,o.ticks);
            let rec=format!("personal_life:{}",self.next_living_record+i as u64);
            rows.push((p.clone(),s.wallet.clone(),format!("purchase:{rec}"),rec,paid,hold(n,p),s.held-saving,saving));
        }
        let legs=rows.iter().map(|(_,wallet,key,rec,amount,_,_,_)|PaymentLeg{id:key,from:wallet,to:&seller,
            amount:*amount,kind:"purchase",reference:rec}).collect::<Vec<_>>();
        let releases=rows.iter().map(|r|(r.5.as_str(),r.6)).collect();
        let l=&mut self.ledger;
        let price=o.quote.unit_centimes;
        self.macro_economy.sell_quoted_stock(&b.unit,&b.market,o.quote,price,Some(o.reserve),|amount|{
            if amount!=o.total{return Err(invalid("批售总价已变"));}
            l.with_market_seller(&b.market,|l|l.batch_payment(&invoice(n),&legs,minute,&releases))
        })?;
        for (p,_,_,rec,paid,_,_,saving) in rows{
            let s=b.members.get_mut(&p).unwrap();
            s.paid=paid;s.saving=saving;s.held=saving;s.purchase=Some(rec.clone());
            self.holdings.entry(p).or_default().entry(b.good.clone()).or_default().record_purchase(rec,b.qty);
        }
        b.sale=Some((minute,o.posted,o.ticks));
        self.next_living_record=next;
        Ok(())
    }
    fn save_store(&mut self,id:&OrgId,n:u64,b:Store){
        let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
        m.stage=Stage::Executing;m.note=b.summary();m.store=Some(b);
    }
    pub(super) fn clear_store(&mut self,id:&OrgId,n:u64)->io::Result<()>{
        let m=self.org_registry.councils.sessions.get_mut(id).unwrap().motions.iter_mut().find(|m|m.number==n).unwrap();
        if let Some(b)=&mut m.store{
            for p in b.members.keys().cloned().collect::<Vec<_>>(){b.release(&mut self.ledger,n,&p)?;}
        }
        Ok(())
    }
    fn add_buyer(&mut self,id:&OrgId,n:u64,b:&mut Store,p:&str)->io::Result<()>{
        let s=self.consumer_share(id,b,p).ok_or_else(||invalid("不具备本次入股条件"))?;
        self.ledger.reserve(&hold(n,p),&s.wallet,s.held)?;
        b.members.insert(p.to_owned(),s);
        Ok(())
    }
    pub(super) fn follow_store(&mut self,id:&OrgId,n:u64,day:i64,good:&str,qty:i64)->io::Result<()>{
        let m=self.motion(id,n)?;
        if day>=m.deadline{
            let sold=m.store.as_ref().is_some_and(|b|b.sale.is_some());
            let note=m.store.as_ref().map(Store::summary).unwrap_or_default();
            return self.close_motion(id,n,if sold{Stage::Completed}else{Stage::Failed},&format!("到期清算，退余款 · {note}"));
        }
        if day<m.implementation_day(){return Ok(());}
        let Some(mut b)=m.store.clone() else{
            if let Some(b)=self.consumer_start(id,Some((good,qty))){self.save_store(id,n,b);}
            return Ok(());
        };
        if self.bargaining_agent(id)!=Some(b.agent.as_str()){
            return self.close_motion(id,n,Stage::Revoked,"受托人已变，退未用股款，原交付不撤销");
        }
        if b.sale.is_some(){
            for (p,s) in &mut b.members{
                if p!=&self.player && !s.left && s.vote.is_none() && self.pension_worker(id,p) && self.personal_signature_available(p)
                    && self.organization_has_member(id.as_str(),p) && self.current_place(p)==Some(b.place.as_str())
                    && !self.character_action_busy(p) && self.work.booking(p).is_none(){
                    s.vote=Some(s.saving>0);
                }
            }
            let voted=b.voted();
            let note=b.summary();
            self.save_store(id,n,b);
            if voted{return self.close_motion(id,n,Stage::Completed,&format!("出资人过半同意提前返还 · {note}"));}
            return Ok(());
        }
        let authority=self.consumer_authority(id,m,&b);
        for p in b.members.keys().filter(|p|!self.buyer_present(id,&b,p)).cloned().collect::<Vec<_>>(){
            b.release(&mut self.ledger,n,&p)?;
        }
        if let Some(chapter)=self.civic_chapter(id.as_str()).filter(|_|authority){
            let people=chapter.members.iter().filter(|p|*p!=&self.player && self.consumer_share(id,&b,p).is_some())
                .take(MAX-b.members.len()).cloned().collect::<Vec<_>>();
            let count=b.current()+people.len();
            if count>=2 && self.consumer_bid(&b,count).is_some(){
                for p in people{
                    self.add_buyer(id,n,&mut b,&p)?;
                    self.save_store(id,n,b.clone());
                }
            }
        }
        self.save_store(id,n,b.clone());
        if authority && b.agent!=self.player && !self.player_directs(id.as_str()) && !self.character_action_busy(&b.agent)
            && self.work.booking(&b.agent).is_none() && b.members.values().all(|s|s.left || s.signed<day)
            && self.ready_sale(id,&b).is_some(){
            self.deliver_store(id,n,&mut b)?;
            self.save_store(id,n,b);
        }
        Ok(())
    }
    pub fn consumer_choices(&self,id:&OrgId)->Vec<(u64,u8,String)>{
        let mut out=Vec::new();
        for m in self.organization_motions(id).iter().filter(|m|m.stage==Stage::Executing){
            let Some(b)=&m.store else{continue};
            let n=m.number;
            let p=&self.player;
            if let Some(s)=b.members.get(p).filter(|s|!s.left){
                if b.sale.is_none(){out.push((n,1,format!("退股 · 解冻 {} 分",s.held)));}
                else if s.vote.is_none() && self.personal_signature_available(p) && self.organization_has_member(id.as_str(),p)
                    && self.current_place(p)==Some(b.place.as_str()) && self.clock.current_day()<m.deadline{
                    for (a,t) in [(3,"立即返还"),(4,"保留至清算")]{
                        out.push((n,a,format!("本份实付 {} 分 · 结余 {} 分 · 表决{t}",s.paid,s.saving)));
                    }
                }
            }else if self.consumer_authority(id,m,b){
                if let Some(s)=self.consumer_share(id,b,p){
                    out.push((n,0,format!("签购 {} × {} 公斤 · 本人冻结 {} 分（含涨价上限一分） · 第 {} 日清算",b.good,b.qty,s.held,m.deadline)));
                }
                if p==&b.agent{
                    if let Some(o)=self.ready_sale(id,b){out.push((n,2,format!("受托签购 · {} · {} 份共 {} 分 · {}",b.good,b.current(),o.total,b.center)));}
                }
            }
        }
        out
    }
    pub fn sign_consumer(&mut self,id:&OrgId,n:u64,a:u8,label:&str)->io::Result<String>{
        self.ensure_no_incomplete_day()?;
        if !self.personal_signature_available(&self.player) || !self.consumer_choices(id).iter().any(|(k,b,t)|*k==n && *b==a && t==label){return Err(invalid("本期份额、现价或授权已变"));}
        let mut b=self.motion(id,n)?.store.clone().unwrap();
        let p=self.player.clone();
        match a{
            0=>self.add_buyer(id,n,&mut b,&p)?,
            1=>b.release(&mut self.ledger,n,&p)?,
            2=>self.deliver_store(id,n,&mut b)?,
            _=>b.members.get_mut(&p).unwrap().vote=Some(a==3),
        }
        let text=b.summary();
        self.save_store(id,n,b);
        Ok(text)
    }
    pub(super) fn consumer_estate(&self,p:&str)->i64{
        self.org_registry.councils.sessions.values().flat_map(|c|&c.motions)
            .filter_map(|m|Some(m.store.as_ref()?.members.get(p)?.held)).sum()
    }
    pub(super) fn exit_consumer(&mut self,p:&str)->io::Result<()>{
        for c in self.org_registry.councils.sessions.values_mut(){
            for m in &mut c.motions{
                if let Some(b)=&mut m.store{b.release(&mut self.ledger,m.number,p)?;}
            }
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn consumer_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        let Ok(id)=OrgId::new(owner) else{return};
        for m in self.organization_motions(&id){
            let Some(b)=&m.store else{continue};
            if let Some((minute,_,_))=b.sale{
                let count=b.members.values().filter(|s|s.purchase.is_some()).count() as i64;
                out.used(TOPIC,minute/crate::formal_clock::MINUTES_PER_DAY,format!("{} · {}",b.center,b.good),count*b.qty,"公斤");
            }else if m.stage==Stage::Executing{
                out.signed(TOPIC,m.decide,&b.place,format!("会员议决开办，已募 {} 份",b.current()));
            }
        }
    }
    pub(super) fn valid_stores(&self)->bool{
        let mut live=BTreeSet::new();
        let mut receipts=BTreeSet::new();
        for (id,c) in &self.org_registry.councils.sessions{
            for m in &c.motions{
                let Measure::ConsumerStore(good,qty)=&m.measure else{if m.store.is_some(){return false;} continue};
                if m.basis!=Power::Members || !GRAINS.contains(&good.as_str()) || !valid_qty(self,*qty)
                    || !self.held_before_retirement(id.as_str(),TOPIC,m.opened){return false;}
                let Some(b)=&m.store else{if matches!(m.stage,Stage::Executing|Stage::Completed){return false;}continue};
                if b.good!=*good || b.qty!=*qty || b.qty<=0 || b.members.len()>MAX
                    || !b.agent.starts_with("person:") || !self.macro_economy.markets().get(&b.unit).is_some_and(|market|market.id==b.market)
                    || m.stage.open() || m.stage==Stage::Completed && b.sale.is_none(){return false;}
                let count=b.members.values().filter(|s|s.purchase.is_some()).count() as i64;
                let mut total=0;
                if let Some((minute,posted,ticks))=b.sale{
                    let day=minute/crate::formal_clock::MINUTES_PER_DAY;
                    if count<2 || posted<=ticks || ticks<PRICE_SCALE || minute>self.clock.snapshot().total_minutes
                        || day<m.implementation_day() || day>=m.deadline || day>m.closed.unwrap_or(m.deadline)
                        || !self.ledger.has_payment_batch(&invoice(m.number)){return false;}
                    total=crate::formal_household::demand::precise_expense((b.qty*count) as u64,ticks as u64) as i64;
                }
                let mut i=0;
                let mut tickets=Vec::new();
                let mut releases=BTreeMap::new();
                for (p,s) in &b.members{
                    let key=hold(m.number,p);
                    if !(1..crate::formal_ledger::MAX_AMOUNT).contains(&s.retail) || s.held<0 || s.signed<m.implementation_day()
                        || s.signed>=m.deadline || s.signed>self.clock.current_day() || !p.starts_with("person:") || p==&b.agent
                        || !self.ledger.default_account(p).is_some_and(|a|a.account_id==s.wallet.as_str())
                        || !self.ledger.corridor_payroll_reserved(&key,&s.wallet,s.held) || !s.left && m.stage!=Stage::Executing
                        || s.left && s.held!=0{return false;}
                    if s.held>0{live.insert(key.clone());}
                    if let Some(rec)=&s.purchase{
                        let Some((minute,posted,ticks))=b.sale else{return false};
                        let ticket=format!("purchase:{rec}");
                        let retail=crate::formal_household::demand::precise_expense(b.qty as u64,posted as u64) as i64;
                        if s.signed>minute/crate::formal_clock::MINUTES_PER_DAY || !rec.starts_with("personal_life:")
                            || !receipts.insert(rec) || s.paid!=total/count+i64::from(i<total%count) || s.paid>s.retail+1
                            || s.saving!=benefit(retail.min(s.retail),s.paid,b.qty,posted,ticks) || !s.left && s.held!=s.saving
                            || self.ledger.payment_minute(&ticket)!=Some(minute) || !self.ledger.has_payment(&ticket,&s.wallet,
                                &Ledger::market_account_id(&b.market),s.paid,"purchase",rec){return false;}
                        tickets.push(ticket);
                        releases.insert(key,s.retail+1-s.saving);
                        i+=1;
                    }else if s.paid!=0 || s.saving!=0 || s.vote.is_some() || !s.left && (s.held!=s.retail+1 || b.sale.is_some()){return false;}
                }
                if let Some((minute,_,_))=b.sale{
                    if !self.ledger.consumer_batch(&invoice(m.number),minute,&tickets,&releases){return false;}
                }
            }
        }
        self.ledger.consumer_hold_keys().all(|key|live.contains(key))
    }
}
