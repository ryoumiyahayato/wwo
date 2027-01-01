use super::*;

impl Bid{
    fn command(&self,buy:bool)->String{
        format!("fuel:{}:{}:{}:{}:{}",self.day,self.customer,self.firm,self.run,self.approval(buy).ceiling)
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn diesel_study_site(&self,owner:&str)->bool{
        let b=&self.freight.trains;
        let Some(q)=b.fuel.bids.get(owner) else{return false};
        let Some(r)=b.runs.get(&q.run) else{return false};
        self.clock.current_day()-q.day<=TERM && self.counter_open(owner) && self.organization_operating(&q.seller)
            && !self.ledger.disputed(&q.shift) && b.engines.get(owner).is_some_and(|e|
                self.train_line(&r.edge,&e.home,&r.to).is_some()) && self.train_proof(r.route).is_some()
            && self.freight.standing.get(&r.route).is_some_and(|s|!s.manually_paused)
    }
    pub(in crate::formal_bootstrap) fn diesel_record(&self,owner:&str,day:i64)->bool{
        self.freight.trains.fuel.studies.get(owner).is_some_and(|q|q.customer==owner && q.day<=day)
    }
    pub(super) fn diesel_saves_money(&self,owner:&str,invoice:i64)->bool{
        let b=&self.freight.trains;
        let Some(e)=b.engines.get(owner) else{return false};
        let Some(r)=e.last.and_then(|t|b.runs.get(&t)) else{return false};
        let Some(kg)=diesel_kg(r.coal) else{return false};
        let quote=|g:&str,n|self.macro_economy.construction_input_quote(US,&e.center,g,n).ok();
        let (Some(coal),Some(service),Some(wash))=(quote("coal",r.coal),quote("machinery",1),quote("industrial_chemicals",1)) else{return false};
        let expense=(i128::from(invoice)*i128::from(kg)+79)/80+i128::from(service)+i128::from(wash);
        if saving(r.coal,kg)<=0{return false}
        if expense<i128::from(coal){return true}
        // If water would strand a real next order, test the last settled
        // margin under the proposed substitution. No hypothetical sale.
        if e.litres>=r.coal*6 || self.train_proof(r.route).is_none(){return false}
        let Some(lot)=self.freight.lots.get(&r.lot) else{return false};
        let FreightState::Sold{net_centimes,..}=lot.state else{return false};
        let saved=r.goods.iter().sum::<i64>()+r.oil_cost();
        let Some(net)=self.train_net(lot,net_centimes) else{return false};
        i128::from(net)+i128::from(saved)>expense+i128::from(service)
    }
    pub(in crate::formal_bootstrap) fn fuel_choices(&self,id:&str)->Vec<(String,String)>{
        let mut rows=Vec::new();
        let b=&self.freight.trains.fuel;
        let buyer=self.org_can_manage_standing_route(id,&self.player);
        let seller=self.player_directs(id);
        if !buyer && !seller{return rows}
        if let Some(p)=b.permits.get(id){
            rows.push(("fuel:cancel".into(),format!("撤回 {} 与 {} 单批油令 · 尚未付款 · 上限 {} 分",p.firm,p.customer,p.ceiling)));
        }
        for q in b.bids.values(){
            let buy=q.customer==id && buyer;
            if !buy && !(q.seller==id && seller){continue}
            let action=if buy{
                format!("收油 {} 分、运 {} 分、预留卸车 {} 分",q.price(),q.fare,q.handling)
            }else{
                format!("另领原油1吨、煤50公斤、维修件2毫套，加工、验油、装车26工时，交货收 {} 分",q.price())
            };
            let cap=q.approval(buy).ceiling;
            let ready=self.technologies().contains_key(SUBJECT) && self.technology_known_by(&q.customer,SUBJECT,self.clock.current_day());
            let key=if !b.permits.contains_key(id) && ready{q.command(buy)}else{String::new()};
            let state=if ready{"下期重报价，28日内限一批"}else{"待买方掌握柴电，尚未订购"};
            rows.push((key,format!("{} → {} · {} 供 {} · 专批验收80公斤（游戏上限）· {action} · 限 {cap} 分 · {state}",
                q.from,q.to,q.firm,q.customer)));
        }
        for (&t,l) in b.lots.iter().rev().filter(|(_,l)|l.bid.customer==id || l.bid.seller==id).take(6){
            let q=&l.bid;
            if let Some((_,at))=&l.loss{
                rows.push((String::new(),format!("油票 {t} · 第 {at} 分钟报损80公斤，未入罐")));
                continue
            }
            if buyer && q.customer==id && l.unloaded.is_none(){
                if let Some((z,_,n))=l.arrived.as_ref().filter(|(z,_,_)|z!=&q.to){
                    rows.push((format!("fuel:loss:{t}"),format!("报损油票 {t} · {z} 滞留80公斤 · 货款不退，未行程已退 {n} 分 · 不得再领用")));
                }
            }
            let state=match &l.arrived{
                None=>"在途".to_owned(),
                Some((z,_,refund)) if z!=&q.to=>format!("滞留 {z}，退运费 {refund} 分，未入罐"),
                Some(_) if l.unloaded.is_none()=>"待付卸车班".to_owned(),
                Some(_) if q.customer==id=>format!("入罐80公斤，余 {} 公斤",OUTPUT-l.spent),
                Some(_)=>"已卸交".to_owned()
            };
            rows.push((String::new(),format!("油票 {t} · {} → {} · 售油 {} 分 · {state}",q.from,q.to,q.price())));
        }
        rows
    }
    pub(in crate::formal_bootstrap) fn sign_fuel(&mut self,id:&str,key:&str)->io::Result<()>{
        let b=&mut self.freight.trains.fuel;
        if let Some(t)=key.strip_prefix("fuel:loss:").and_then(|n|n.parse::<u64>().ok()){
            let lot=b.lots.get_mut(&t).filter(|l|l.bid.customer==id && l.loss.is_none() && l.unloaded.is_none()
                && l.arrived.as_ref().is_some_and(|(z,_,_)|z!=&l.bid.to)).ok_or_else(||invalid("停运油票已变"))?;
            lot.loss=Some((self.player.clone(),self.clock.snapshot().total_minutes));
            return Ok(())
        }
        if key=="fuel:cancel"{b.permits.remove(id);return Ok(())}
        let q=b.bids.values().find(|q|(q.customer==id || q.seller==id) && q.command(q.customer==id)==key)
            .ok_or_else(||invalid("运油报价已变"))?;
        let mut p=q.approval(q.customer==id);
        p.day=self.clock.current_day();
        p.signer=Some(self.player.clone());
        b.permits.insert(id.into(),p);
        Ok(())
    }
}
