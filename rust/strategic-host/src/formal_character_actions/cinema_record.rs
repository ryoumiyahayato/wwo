use super::*;
use crate::formal_bootstrap::tech::Adoption;
use std::collections::BTreeSet;
impl InitialWorld{
    pub(in crate::formal_bootstrap::character_actions::reading) fn reel_receipts(&self)->impl Iterator<Item=String>+'_{
        self.character_actions.reels.iter().flat_map(|(id,x)|{
            let mut receipts=x.steps.iter().enumerate().map(|(i,c)|format!("{}:goods",c.batch(id,&x.operator,i))).collect::<Vec<_>>();
            if let Some(n)=&x.news{receipts.extend(n.receipts(id,&x.operator));receipts.extend(n.location_receipts(id,&x.operator));receipts.extend(n.edit_receipts(id,x));}
            if let Some(d)=&x.dispatch{receipts.push(d.receipt());}
            if let Some(t)=&x.trip{receipts.push(format!("transport:fare:{}",t.id));}
            for s in &x.shows{
                let batch=s.order.key(id,&x.operator);
                receipts.extend(["oil","room"].map(|k|format!("{batch}:{k}")));
                if s.audience.len()>s.order.seats.len(){receipts.push(format!("{batch}:gate"));}
                receipts.extend(s.order.seats.iter().map(|p|s.order.personal_gate(id,&x.operator,p)));
            }
            for o in x.shows.iter().map(|s|&s.order).chain(x.booked.iter()){receipts.extend(o.issue.tickets());}
            receipts
        })
    }
    pub(in crate::formal_bootstrap::character_actions::reading) fn validate_reels(&self)->io::Result<()>{
        let bad=||invalid("巡回放映工料、客票或入场账不符");
        let now=self.clock.snapshot().total_minutes;
        let mut fares=BTreeSet::new();
        let mut rooms=BTreeSet::new();
        let mut people=BTreeSet::new();
        let mut work=Vec::new();
        let mut signed=BTreeSet::new();
        for (id,x) in &self.character_actions.reels{
            let actor=&x.operator;
            let payer=self.film_wallet(id,x).ok_or_else(bad)?;
            if x.steps.is_empty() || x.steps.len()>SHOPS.len() || x.shows.len()+usize::from(x.booked.is_some())>2
                || self.organization_fund(id).is_none() || self.person(actor).is_none()
                || self.organization(id).is_some_and(|o|o.place!=x.home){return Err(bad());}
            let mut earliest=0;
            for (i,c) in x.steps.iter().enumerate(){
                let key=format!("{}:goods",c.batch(id,actor,i));
                if !(earliest..=now).contains(&c.minute) || c.price<=0 || c.minute%MINUTES_PER_DAY>MINUTES_PER_DAY-HOUR
                    || self.ledger.payment_minute(&key)!=Some(c.minute)
                    || !self.ledger.has_payment(&key,&payer,&Ledger::market_account_id(&c.market),c.price,"goods",SHOPS[i].0){return Err(bad());}
                if x.funded && (c.minute<MINUTES_PER_DAY || c.minute%MINUTES_PER_DAY!=0){return Err(bad());}
                earliest=c.minute+if x.funded{0}else{HOUR};
                work.push((actor,if x.funded{c.minute-HOUR}else{c.minute}));
            }
            self.check_news(id,x,now,&mut work)?;
            if x.dispatch.as_ref().is_some_and(|d|!fares.insert(d.ticket) || !self.check_dispatch(id,x,d,now)){return Err(bad());}
            if let Some(t)=&x.trip{
                let key=format!("transport:fare:{}",t.id);
                let paid=self.ledger.payment(&key).ok_or_else(bad)?;
                if !fares.insert(t.id) || x.shows.first().is_none_or(|s|s.order.close()>paid.minute)
                    || t.arrival<=paid.minute || t.arrival>now || paid.amount<=0 || t.place==x.home
                    || self.ledger.payment(&format!("transport:refund:{}",t.id)).is_some()
                    || !self.ledger.has_payment(&key,self.ledger.default_account(actor).ok_or_else(bad)?.account_id,TRANSPORT_ACCOUNT,paid.amount,"transport_fare",&format!("transport:{}",t.id)){return Err(bad());}
            }
            for (i,(o,show)) in x.shows.iter().map(|s|(&s.order,Some(s))).chain(x.booked.iter().map(|o|(o,None))).enumerate(){
                let day=o.signed/MINUTES_PER_DAY;
                let operator=if i==0{actor}else{x.projectionist()};
                if o.open && i>0 || !(earliest..=now).contains(&o.signed) || !x.ready(o.signed) || o.signed%MINUTES_PER_DAY>22*HOUR
                    || o.oil.minute!=o.close() || o.rent<=0 || o.oil.price<=0 || !o.issue.room || !o.issue.live(o.signed)
                    || !o.issue.live(o.close()-1) || !(1..=o.issue.copies).contains(&o.limit) || o.total(o.limit).is_none()
                    || !rooms.insert((&o.host,day)) || !people.insert((operator,day)) || self.person(&o.officer).is_none()
                    || !self.held_before_retirement(id,TOPIC,day)
                    || self.historical_sale(&o.host,&o.issue).is_none_or(|p|p.place!=o.place)
                    || if i==0 {o.place!=x.home || if x.funded{o.host==*id || o.officer==*actor}else{o.host!=*id || o.officer!=*actor}}
                        else if let Some(d)=&x.dispatch{!d.matches(o)}else{x.trip.as_ref().is_none_or(|t|t.arrival>o.signed || t.place!=o.place)}
                    {return Err(bad());}
                if o.seats.len() as i64>o.issue.copies || o.seats.iter().any(|p|p.person==*actor
                    || !(o.signed..=now.min(o.close()-HOUR)).contains(&p.signed) || self.person(&p.person).is_none()
                    || !signed.insert((&p.person,day))){return Err(bad());}
                earliest=o.close();
                let Some(s)=show else{if o.close()<=now{return Err(bad());}continue;};
                if s.questions.as_ref().is_some_and(|q|i!=1 || !q.valid(&s.audience)
                    || !self.held_before_retirement(id,newsreel::montage::MONTAGE,day)){return Err(bad());}
                if o.close()>now || s.audience.is_empty() || s.audience.len() as i64>o.issue.copies || s.audience.len() as i64>o.limit.saturating_add(o.seats.len() as i64)
                    || s.audience.iter().any(|p|self.person(p).is_none() || !people.insert((p,day))){return Err(bad());}
                let room=self.organization_fund(&o.host).ok_or_else(bad)?;
                let seller=Ledger::market_account_id(&o.oil.market);
                let batch=o.key(id,actor);
                for p in &o.seats{
                    let k=o.personal_gate(id,actor,p);
                    if !s.audience.contains(&p.person) || self.ledger.payment_minute(&k)!=Some(o.close())
                        || !self.ledger.has_payment(&k,self.ledger.default_account(&p.person).ok_or_else(bad)?.account_id,
                            room.account_id,o.issue.price,"service_fee",TOPIC){return Err(bad());}
                }
                for (suffix,to,value,kind,reference) in [
                    ("oil",seller.as_str(),o.oil.price,"goods",o.oil.center.as_str()),
                    ("room",room.account_id,o.rent,"lease_rent",o.host.as_str()),
                    ("gate",room.account_id,o.issue.price*(s.audience.len()-o.seats.len()) as i64,"service_fee",TOPIC)]{
                    if suffix=="gate" && value==0{continue;}
                    let key=format!("{batch}:{suffix}");
                    if self.ledger.payment_minute(&key)!=Some(o.close()) || !self.ledger.has_payment(&key,&payer,to,value,kind,reference){return Err(bad());}
                }
            }
        }
        work.sort();
        if work.windows(2).any(|p|p[0].0==p[1].0 && p[0].1+HOUR>p[1].1){return Err(bad());}
        Ok(())
    }
    pub(in crate::formal_bootstrap::character_actions::reading) fn cinema_report(&self,id:&str)->Vec<String>{
        let mut rows=vec![];
        if let Some(x)=self.character_actions.reels.get(id){
            if let Some(n)=&x.news{rows.push(n.progress());}
            if let Some(d)=&x.dispatch{rows.push(d.label());}
            let state=if x.shows.len()==2{"两地放映已结清"}else if x.booked.is_some(){"已申请包场，未付款"}
                else if x.dispatch.is_some(){"原卷已交运"}else if x.trip.is_some(){"同卷已抵达次城"}else if !x.shows.is_empty(){"待原操作员持普通客票直达另一城"}
                else if x.ready(self.clock.snapshot().total_minutes){"试映训练完成，须本会独立掌握电影放映"}else{"实训中"};
            rows.push(format!("{TITLE} · {} / 6 · {state} · {}",x.steps.len(),if x.funded{"本会放映专款"}else{"本人自付"}));
        }
        for (owner,x) in &self.character_actions.reels{
            for s in x.shows.iter().filter(|s|owner==id || s.order.host==id){
                if s.order.place!=x.home{
                    if let Some(story)=self.travelling_story(owner,x){
                        if let Some(q)=&s.questions{rows.push(q.report());}
                        rows.push(format!("异地加映 · 第{}晚 · {story}",s.order.signed/MINUTES_PER_DAY));
                    }
                }
                rows.push(format!("第{}晚 · {} · {TITLE} · 到场{}人，场租{}分，包场入场款{}分，自购实收{}分",
                    s.order.signed/MINUTES_PER_DAY,s.order.place,s.audience.len(),s.order.rent,s.order.issue.price*(s.audience.len()-s.order.seats.len()) as i64,s.order.issue.price*s.order.seats.len() as i64));
            }
        }
        rows
    }
    pub(in crate::formal_bootstrap::character_actions::reading) fn film_adoption(&self,id:&str,out:&mut Adoption<'_>){
        if !out.has("documentary_film") && !out.has("neorealist_cinema") && !out.has(TOPIC) && !out.has(newsreel::NEWS) && !out.has(newsreel::montage::MONTAGE){return;}
        let Some(x)=self.character_actions.reels.get(id) else{return};
        if let Some(o)=&x.booked{out.signed(TOPIC,o.signed/MINUTES_PER_DAY,o.place.as_str(),"未结算包场");}
        for s in &x.shows{
            let o=&s.order;
            let batch=o.key(id,&x.operator);
            if o.seats.iter().all(|p|!self.ledger.disputed(&o.personal_gate(id,&x.operator,p)))
                && ["oil","room","gate"].iter().all(|k|!self.ledger.disputed(&format!("{batch}:{k}"))){
                if o.place!=x.home && self.travelling_story(id,x).is_some(){
                    if s.questions.is_some(){out.used(newsreel::montage::MONTAGE,o.signed/MINUTES_PER_DAY,o.place.as_str(),s.audience.len() as i64,"剪辑版观影人次");}
                    out.used(x.news.as_ref().map_or(newsreel::NEWS,|n|n.topic()),o.signed/MINUTES_PER_DAY,o.place.as_str(),s.audience.len() as i64,"实录观影人次");
                }
                out.used(TOPIC,o.signed/MINUTES_PER_DAY,o.place.as_str(),s.audience.len() as i64,"观影人次");
            }
        }
    }
}
