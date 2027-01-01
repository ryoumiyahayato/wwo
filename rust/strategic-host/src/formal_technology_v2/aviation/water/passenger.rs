use super::*;
use Stage::*;

impl Work{
    pub(super) fn event(&self,r:&Route)->Option<i64>{
        Some(self.day*DAY+match self.stage?{Ready=>540,Boarding=>r.depart(),Out=>r.land(),
            Landing=>r.arrive(),Return|Divert=>1020,_=>return None})
    }
}
impl Line{
    pub(super) fn requested(&self,w:&InitialWorld,day:i64)->bool{
        self.request.as_ref().is_some_and(|(id,d)|day>=*d && day-*d<=120
            && w.current_place(id)==Some(&self.route.from.station))
    }
    pub(super) fn demand(&self,w:&InitialWorld,day:i64)->bool{
        if self.next()==Passenger{self.tickets.last().is_some_and(|s|s.active() && s.day==day
            && w.travel.flying.contains(&s.person) && !w.ledger.disputed(&format!("{}:fare",self.route.batch(day))))}
        else{self.requested(w,day)}
    }
    fn journey(&self,t:&Ticket)->Option<Stage>{
        self.log.last().filter(|w|w.day==t.day && w.task==Passenger)?.stage
    }
    pub(super) fn vacancy(&self,day:i64)->bool{
        self.open(day) && self.next()==Passenger && self.tickets.last().is_none_or(|t|!t.active() && day>t.day)
            && self.log.iter().rev().take_while(|w|day-w.day<7).all(|w|w.task!=Passenger || w.stage==Some(Aborted))
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn water_moving(&self,id:&str)->bool{
        self.technology_v2.air.water.lines.values().any(|l|l.tickets.last().is_some_and(|s|
            s.active() && s.person==id && matches!(l.journey(s),Some(Boarding|Out|Landing|Divert))))
    }
    pub(in crate::formal_bootstrap) fn next_boat_minute(&self)->Option<i64>{
        self.technology_v2.air.water.lines.values().filter_map(|l|l.log.last()?.event(&l.route)).min()
    }
    fn boat_fare(&self,l:&Line,day:i64)->Option<i64>{
        if !l.vacancy(day) || !self.boat_weather(&l.route,day){return None;}
        let q=self.water_quote(l,Passenger,day,false)?;
        self.water_right(l,&q).then(||q.total()+q.total()/10+1)
    }
    pub(crate) fn boat_menu(&self)->Vec<(String,String)>{
        let mut rows=Vec::new();
        let b=&self.technology_v2.air.water;
        let d=self.clock.current_day();
        if self.travel.flying.contains(&self.player){
            for (k,l) in &b.lines{
                if let Some(t)=l.tickets.last().filter(|t|t.active() && t.person==self.player){
                    let can=matches!(l.journey(t),None|Some(Ready));
                    let msg=if can{"起飞前可退票"}else if l.journey(t)==Some(Divert){"返航后退票"}else{"飞行中"};
                    rows.push((format!("{} → {} · 第{}日 9时出发 {:02}:{:02}到站 · 已付{}分 · {msg}",
                        l.route.from.station,l.route.to.station,t.day,l.route.arrive()/60,l.route.arrive()%60,t.fare),if can{format!("native:float:cancel:{k}")}else{String::new()}));
                }
            }
            return rows;
        }
        if self.clock.current_date().year<1914 || self.commute_base().is_some() || self.technology_v2.air.fields.is_empty(){return rows;}
        let Ok(from)=self.passenger_origin(&self.player) else{return rows};
        for (k,l) in b.lines.iter().filter(|(_,l)|l.route.from.station==from){
            let dest=&l.route.to.station;
            if let Some(fee)=self.boat_fare(l,d+1){
                rows.push((format!("{from} → {dest} · {}公里 · 两端步行{}分钟 · 明日9时至{:02}:{:02} · 单座{}分 · 每7日至多一班，模拟海况停航退票",l.route.km,
                    l.route.from.walk+l.route.to.walk,l.route.arrive()/60,l.route.arrive()%60,fee),
                    format!("native:float:buy:{fee}:{k}")));
            }else if l.next()==Passenger{
                rows.push((format!("{from} → {dest} · 待班期、模拟海况、经费与机务许可"),String::new()));
            }else if l.requested(self,d){
                if l.request.as_ref().is_some_and(|(p,_)|p==&self.player){
                    let status=if self.technology_known_by(&l.route.owner,BOAT,d){"工场受理"}else{"待研究"};
                    rows.push((format!("撤回前往{dest}的意向 · {status} · 已结{}班 · 现有设备保留",l.log.len()),format!("native:float:drop:{k}")));
                }
            }else{rows.push((format!("续办至{dest}的客运意向 · 不扣票款"),format!("native:float:renew:{k}")));}
        }
        for r in self.propose_piers(from){
            rows.push((format!("申请至{}的飞行艇客运 · {}公里 · 120日内留站有效 · 建成另购票",r.to.station,r.km),
                format!("native:float:request:{}",r.to.station)));
        }
        rows
    }
    pub(crate) fn book_boat(&mut self,key:&str)->io::Result<String>{
        if !self.boat_menu().iter().any(|(_,k)|!k.is_empty() && k==key){return Err(invalid("飞行艇班次或报价已变"));}
        let (cmd,k)=key.strip_prefix("native:float:").and_then(|s|s.split_once(':')).ok_or_else(||invalid("无客运申请"))?;
        let day=self.clock.current_day();
        let sold=self.clock.snapshot().total_minutes;
        let person=self.player.clone();
        let request=Some((person.clone(),day));
        match cmd{
            "request"=>{
                let r=self.propose_piers(self.passenger_origin(&person)?).into_iter().find(|r|r.to.station==k)
                    .ok_or_else(||invalid("水面已不可用"))?;
                let feeder=self.engine_origin(&r.owner,&r.works,&r.from,day+1).ok_or_else(||invalid("机件供货路线已变"))?;
                self.technology_v2.air.water.lines.insert(r.works.clone(),Line{route:r,feeder,request,permit:None,release:None,log:vec![],tickets:vec![]});
            }
            "drop"|"renew"=>{
                let b=&mut self.technology_v2.air.water.lines;
                let l=b.get_mut(k).unwrap();
                if cmd=="drop"{l.request=None;if l.log.is_empty(){b.remove(k);}}else{l.request=request;}
            }
            "buy"=>{
                let (_,id)=k.split_once(':').ok_or_else(||invalid("报价缺失"))?;
                let l=&self.technology_v2.air.water.lines[id];
                let fare=self.boat_fare(l,day+1).ok_or_else(||invalid("此班已售"))?;
                let payer=self.ledger.default_account(&person).ok_or_else(||invalid("无旅客账户"))?.account_id.to_owned();
                let b=l.route.batch(day+1);
                self.ledger.transfer(&format!("{b}:fare"),&payer,TRANSPORT_ACCOUNT,fare,sold,"transport_fare",&b)?;
                self.ledger.reserve(&format!("{b}:hold"),TRANSPORT_ACCOUNT,fare)?;
                self.technology_v2.air.water.lines.get_mut(id).unwrap().tickets.push(Ticket{person:person.clone(),payer,day:day+1,sold,fare,
                    refund:None,paid_out:None});
                self.travel.flying.insert(person);
                return Ok("单座票款已托管，起飞前可退票。".into());
            }
            "cancel"=>{self.clear_seat(k,sold,false)?;return Ok("已退票。".into());}
            _=>return Err(invalid("未知客运申请")),
        }
        Ok("飞行艇客运意向已更新。".into())
    }
    fn clear_seat(&mut self,key:&str,at:i64,arrive:bool)->io::Result<()>{
        let l=self.technology_v2.air.water.lines.get_mut(key).unwrap();
        let Some(s)=l.tickets.last_mut().filter(|s|s.active()) else{return Ok(())};
        let b=l.route.batch(s.day);
        let hold=format!("{b}:hold");
        let (id,to,kind)=if arrive{(format!("{b}:earned"),format!("account:treasury:{}",l.route.owner),"transport_fare")}
            else{(format!("{b}:refund"),s.payer.clone(),"transport_refund")};
        let leg=PaymentLeg{id:&id,from:TRANSPORT_ACCOUNT,to:&to,amount:s.fare,kind,reference:&b};
        self.finance.trade_ledger(&mut self.ledger)?.batch_payment(&format!("{b}:close"),&[leg],at,&BTreeMap::from([(hold.as_str(),s.fare)]))?;
        if arrive{s.paid_out=Some(at);}else{s.refund=Some(at);}
        let person=s.person.clone();
        let place=arrive.then(||l.route.to.station.clone());
        self.water_arrival(&person,place.as_deref())
    }
    pub(in crate::formal_bootstrap) fn cancel_final_boat(&mut self,person:&str,at:i64)->io::Result<()>{
        if self.travel.flying.contains(person){
            let k=self.technology_v2.air.water.lines.iter().find(|(_,l)|l.tickets.last().is_some_and(|t|t.person==person && t.active()))
                .ok_or_else(||invalid("遗产清算缺水上客票"))?.0.clone();
            self.clear_seat(&k,at,false)?;
        }
        Ok(())
    }
    pub(super) fn expire_boats(&mut self,day:i64)->io::Result<()>{
        let mut refunds=Vec::new();
        self.technology_v2.air.water.lines.retain(|k,l|{
            if l.request.as_ref().is_some_and(|(_,d)|day-*d>120){l.request=None;}
            if l.permit.as_ref().is_some_and(|p|day-p.day>=TERM){l.permit=None;}
            if l.release.as_ref().is_some_and(|p|day-p.day>=TERM){l.release=None;}
            if l.tickets.last().is_some_and(|s|s.active() && s.day==day && l.journey(s).is_none()){refunds.push(k.clone());}
            !l.log.is_empty() || l.request.is_some()
        });
        for key in refunds{self.clear_seat(&key,day*DAY,false)?;}
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn advance_boats(&mut self,minute:i64)->io::Result<()>{
        let tasks=self.technology_v2.air.water.lines.iter().filter_map(|(k,l)|{
            let w=l.log.last()?;
            if w.event(&l.route)!=Some(minute){return None;}
            let valid=self.pier_live(&l.route) && self.boat_weather(&l.route,w.day) && l.clear(&self.ledger)
                && (w.task==Test || l.tickets.last().is_some_and(|s|s.active() && s.day==w.day
                    && !self.ledger.disputed(&format!("{}:fare",l.route.batch(s.day)))));
            let next=match w.stage?{
                Ready=>if valid{Boarding}else{Aborted},Boarding=>if valid{Out}else{Divert},
                Out=>if valid{Landing}else{Divert},Landing=>if valid{Return}else{Divert},
                Return=>Closed,Divert=>Returned,_=>return None,
            };
            Some((k.clone(),next,w.task==Passenger))
        }).collect::<Vec<_>>();
        for (k,next,seat) in tasks{
            if seat && matches!(next,Aborted|Return|Returned){self.clear_seat(&k,minute,next==Return)?;}
            self.technology_v2.air.water.lines.get_mut(&k).unwrap().log.last_mut().unwrap().stage=Some(next);
        }
        Ok(())
    }
}
