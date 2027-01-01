//! The public cut names the site. Treasury accounts, household classes
//! and individual employees are retained for reconciliation only.
use super::*;
#[path="film_assignment.rs"]mod assignment;
use crate::formal_bootstrap::organization_diplomacy::{DiplomaticAction,DiplomaticOrder};
const WORK:&str="documentary_film";
const RENT:&str="neorealist_cinema";

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Location{stock:Cost,subject:Subject}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
enum Subject{
    Construction{wage:String,caption:String},
    Housing{agreement:DiplomaticOrder,peace:i64,seq:u64,owner:String,review:i64,center:String,
        leased:u64,price:i64,shortage:u64,rents:Vec<(usize,String,i64)>},
}
fn peace(order:&DiplomaticOrder,gov:&str)->bool{
    (order.issuer==gov || order.counterparty==gov) && matches!(order.decision,
        DiplomaticAction::MakePeace{..}|DiplomaticAction::MakePeaceWithReparations{..}|DiplomaticAction::ConcludePeace{..})
}
impl Location{
    pub(super) fn topic(&self)->&'static str{match &self.subject{Subject::Construction{..}=>WORK,Subject::Housing{..}=>RENT}}
    pub(super) fn pieces(&self)->(String,String){
        match &self.subject{
            Subject::Construction{caption,..}=>("《一班之后》· 镜头从施工端点移到在建路段".into(),caption.clone()),
            Subject::Housing{review,leased,shortage,..}=>("《同一扇门》· 和约后，公屋外景与出租告示".into(),
                format!("第{review}日，本区实租{leased}套公屋；按面积与套数核定仍缺{shortage}套")),
        }
    }
    fn batch(&self,id:&str,who:&str)->String{
        let base=self.stock.batch(id,who,12);
        match &self.subject{
            Subject::Construction{wage,..}=>format!("{base}:works:{wage}"),
            Subject::Housing{agreement,review,leased,shortage,price,owner,..}=>format!("{base}:homes:{}:{review}:{leased}:{shortage}:{price}:{owner}",agreement.id)
        }
    }
    pub(super) fn tickets(&self,id:&str,who:&str)->Vec<String>{
        let mut keys=vec![format!("{}:goods",self.batch(id,who))];
        match &self.subject{
            Subject::Construction{wage,..}=>keys.push(wage.clone()),
            Subject::Housing{rents,..}=>keys.extend(rents.iter().map(|r|r.1.clone())),
        }
        keys
    }
    pub(super) fn source(&self)->&str{match &self.subject{
        Subject::Construction{wage,..}=>wage,
        Subject::Housing{rents,..}=>rents.first().map_or("",|r|r.1.as_str()),
    }}
    pub(super) fn minute(&self)->i64{self.stock.minute}
    pub(super) fn clean(&self,w:&InitialWorld)->bool{match &self.subject{
        Subject::Construction{wage,..}=>!w.ledger.disputed(wage),
        Subject::Housing{rents,..}=>rents.iter().all(|r|!w.ledger.disputed(&r.1)),
    }}
    fn rent_reconciles(&self,w:&InitialWorld,place:&str)->bool{
        let Subject::Housing{owner,review,center,leased,price,rents,..}=&self.subject else{return false};
        if *price<=0{return false;}
        let Some(d)=w.character_location_at(place).admin_id else{return false};
        let c=&self.stock;
                rents.iter().try_fold(0i64,|sum,(class,ticket,amount)|{
                    let payer=w.ledger.opening_class_account(center,*class).ok()?;
                    if ticket!=&format!("housing-rent:{center}:{}:{review}:{class}",d.index()) || *amount<=0 || amount%price!=0
                        || w.ledger.payment_minute(ticket)?>c.minute || !w.ledger.has_payment(ticket,&payer,&format!("account:treasury:{owner}"),*amount,"lease_rent",center){return None;}
                    sum.checked_add(*amount)
                }).is_some_and(|total|u64::try_from(total/price).ok()==Some(*leased))
    }
    pub(super) fn verified(&self,w:&InitialWorld,id:&str,x:&Reel,funded:bool)->bool{
        let key=format!("{}:goods",self.batch(id,&x.operator));
        let c=&self.stock;
        let day=(c.minute-if funded{HOUR}else{0})/MINUTES_PER_DAY;
        let wallet=if funded{w.organization_fund(id)}else{w.ledger.default_account(&x.operator)};
        if c.price<=0 || w.ledger.payment_minute(&key)!=Some(c.minute)
            || wallet.is_none_or(|a|!w.ledger.has_payment(&key,a.account_id,
                &Ledger::market_account_id(&c.market),c.price,"goods","paper")){return false;}
        match &self.subject{
            Subject::Construction{wage,caption}=>crate::calendar::date_at_day(day).0>=1935
                && w.held_before_retirement(id,NEWS,day) && w.road_shift_scenes(&x.home,day,Some(wage)).iter().any(|(_,s)|s==caption),
            Subject::Housing{agreement,peace:at,seq,owner,review,leased,price,shortage,rents,..}=>{

                if crate::calendar::date_at_day(day).0<1945 || *review<1 || !(0..28).contains(&(day-*review)) || *shortage==0
                    || *leased==0 || *price<=0 || *at<0 || *at/MINUTES_PER_DAY>*review || !peace(agreement,owner)
                    || !w.validates_diplomatic_commit(agreement,*at,*seq) || rents.len()>5 || rents.windows(2).any(|p|p[0].0>=p[1].0){return false;}
                self.rent_reconciles(w,&x.home)
            }
        }
    }
}
impl InitialWorld{
    fn housing_shot(&self,x:&Reel,day:i64)->Option<Subject>{
        let d=self.character_location_at(&x.home).admin_id?;
        if self.administration().get(d)?.contested{return None;}
        let owner=self.fiscal_district_owner(d)?;
        let center=&self.administrative_market_book()?.districts.get(&d)?.0;
        let h=self.macro_economy.local.get(center)?.housing.as_ref()?.districts.get(&d)?;
        let review=h.last_review?;
        if h.leased==0 || h.shortage()==0 || !(0..28).contains(&(day-review)) || self.declared_opponent(owner).is_some(){return None;}
        let event=self.diplomatic_events().iter().rev().find(|e|e.sequence.is_some() && e.minute/MINUTES_PER_DAY<=review && peace(&e.order,owner))?;
        let rents=(0..5).filter_map(|class|{
            let key=format!("housing-rent:{center}:{}:{review}:{class}",d.index());
            let amount=self.ledger.payment(&key)?.amount;
            Some((class,key,amount))
        }).collect();
        Some(Subject::Housing{agreement:event.order.clone(),peace:event.minute,seq:event.sequence?,owner:owner.into(),
            review,center:center.clone(),leased:h.leased,price:h.price,shortage:h.shortage(),rents})
    }
    fn location_bids(&self,id:&str,now:i64)->Vec<Location>{
        let day=now/MINUTES_PER_DAY;
        let year=crate::calendar::date_at_day(day).0;
        if year<1935 || now%MINUTES_PER_DAY>MINUTES_PER_DAY-HOUR{return vec![];}
        let Some(x)=self.camera_ready(id,now) else{return vec![]};
        let Some(stock)=self.film_cost(&x.home,now,"paper",1) else{return vec![]};
        if x.operator!=self.player || self.ledger.default_account(&x.operator).is_none_or(|a|a.available<stock.price){return vec![];}
        let mut choices=vec![];
        if self.technology_known_by(id,NEWS,day){
            choices.extend(self.road_shift_scenes(&x.home,day,None).into_iter().map(|(wage,caption)|
                Location{stock:stock.clone(),subject:Subject::Construction{wage,caption}}));
        }
        if year>=1945{
            if let Some(subject)=self.housing_shot(x,day){
                let shot=Location{stock,subject};
                if shot.clean(self) && shot.rent_reconciles(self,&x.home){choices.push(shot);}
            }
        }
        choices
    }
    pub(super) fn location_choices(&self,id:&str,now:i64,rows:&mut Vec<(String,String)>){
        for shot in self.location_bids(id,now){
            let (scene,note)=shot.pieces();
            rows.push((format!("location:{}",shot.batch(id,&self.player)),format!("{scene} · {note} · 本人另付现场记录纸{}分、一小时，实付不退，须本会研究后冲印",shot.stock.price)));
        }
    }
    pub(super) fn sign_location(&mut self,id:&str,key:&str,now:i64)->io::Result<()>{
        let bad=||invalid("实景现场或票据已变");
        let shot=self.location_bids(id,now).into_iter().find(|a|format!("location:{}",a.batch(id,&self.player))==key).ok_or_else(bad)?;
        let payer=self.ledger.default_account(&self.player).ok_or_else(bad)?.account_id.to_owned();
        let place=self.character_actions.reels[id].home.clone();
        self.pay_film_material(&place,&shot.stock,&payer,&shot.batch(id,&self.player),4)?;
        self.character_actions.reels.get_mut(id).unwrap().news.as_mut().unwrap().event=Some(Event::Location(shot));
        Ok(())
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn location_study(&self,id:&str,topic:&str)->bool{
        let now=self.clock.snapshot().total_minutes;
        let Some(x)=self.camera_ready(id,now) else{return false};
        if self.film_cost(&x.home,now,"industrial_chemicals",1).is_none()
            || self.film_cost(&x.home,now,"paper",1).is_none(){return false;}
        if let Some(Event::Location(shot))=x.news.as_ref().and_then(|n|n.event.as_ref()){
            if shot.topic()==topic && shot.clean(self) && shot.tickets(id,&x.operator).iter().all(|k|!self.ledger.disputed(k)){return true;}
        }
        // Rehearse on the company's paid location footage. No housing
        // narrative is released without the separate peace and rent checks.
        let footage=x.editions().filter_map(|e|e.news).any(|n|{
            n.event.as_ref().is_some_and(|e|e.valid(self)) && !n.lots.is_empty()
                && n.receipts(id,&x.operator).all(|k|!self.ledger.disputed(&k))
                && n.location_receipts(id,&x.operator).iter().all(|k|!self.ledger.disputed(k))
        });
        if !footage{return false;}
        if topic==WORK{return self.technology_known_by(id,NEWS,self.clock.current_day());}
        if topic!=RENT{return false;}
        let Some(d)=self.character_location_at(&x.home).admin_id else{return false};
        let Some(center)=self.administrative_market_book().and_then(|book|book.districts.get(&d)).map(|r|&r.0) else{return false};
        let Some(h)=self.macro_economy.local.get(center).and_then(|n|n.housing.as_ref()).and_then(|h|h.districts.get(&d)) else{return false};
        h.leased>0 && h.shortage()>0 && h.last_review.is_some_and(|day|(0..28).contains(&(self.clock.current_day()-day))
            && (0..5).any(|class|{
                let k=format!("housing-rent:{center}:{}:{day}:{class}",d.index());
                !self.ledger.disputed(&k) && self.ledger.payment(&k).is_some_and(|p|p.amount>0 && p.minute<=now)
            }))
    }
    pub(in crate::formal_bootstrap) fn film_policy_floor(&self,id:&str)->Option<bool>{
        if self.character_actions.reels.is_empty(){return None;}
        let (r,p)=self.current_reading(id)?;
        if !r.room || p.underground || p.closed || self.film_floor(id).is_some()
            || self.civic_legality(id)!=Some(CivicLegality::Legal) || !self.organization_operating(id)
            || !self.reading_budgets().any(|(a,_)|a==id){return None;}
        self.character_actions.reels.iter().find_map(|(owner,x)|{
            let s=x.shows.get(1)?;
            let o=&s.order;
            if o.host!=id || !(0..7).contains(&(self.clock.current_day()-o.close()/MINUTES_PER_DAY))
                || self.ledger.disputed(&format!("{}:room",o.key(owner,&x.operator))){return None;}
            let Event::Location(scene)=x.news.as_ref()?.event.as_ref()? else{return None};
            self.travelling_story(owner,x)?;
            let seated=self.seated_readers(id,r,p)?;
            if seated.iter().filter(|&&who|who!=self.player && s.audience.iter().any(|p|p==who)
                && self.personal_signature_available(who)).take(2).count()<2{return None;}
            let housing=scene.topic()==RENT;
            if housing {
                let d=self.character_location_at(&o.place).admin_id?;
                let center=&self.administrative_market_book()?.districts.get(&d)?.0;
                let h=self.macro_economy.local.get(center)?.housing.as_ref()?.districts.get(&d)?;
                if h.shortage()==0 || h.last_review.is_none_or(|d|!(0..28).contains(&(self.clock.current_day()-d))){return None;}
            }else if !seated.iter().any(|&who|s.audience.iter().any(|p|p==who) && who!=self.player
                && self.employed_reader(who,&o.place,r.minute)){return None;}
            Some(housing)
        })
    }
}
