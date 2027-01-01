use super::*;

impl Bid{
    fn command(&self,buy:bool)->String{
        format!("fuel:{}:{}:{}:{}:{}",self.day,self.customer,self.firm,self.run,self.approval(buy).ceiling)
    }
}
impl InitialWorld{
    pub(super) fn diesel_saves_money(&self,owner:&str,invoice:i64)->bool{
        let b=&self.freight.trains;
        let Some(e)=b.engines.get(owner) else{return false};
        let Some(r)=e.last.and_then(|t|b.runs.get(&t)) else{return false};
        let Some(kg)=diesel_kg(r.coal) else{return false};
        let quote=|g:&str,n|self.macro_economy.construction_input_quote(US,&e.center,g,n).ok();
        let (Some(coal),Some(service),Some(wash))=(quote("coal",r.coal),quote("machinery",1),quote("industrial_chemicals",1)) else{return false};
        let expense=(i128::from(invoice)*i128::from(kg)+79)/80+i128::from(service)+i128::from(wash);
        saving(r.coal,kg)>0 && expense<i128::from(coal)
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
        if key=="fuel:cancel"{b.permits.remove(id);return Ok(())}
        let q=b.bids.values().find(|q|(q.customer==id || q.seller==id) && q.command(q.customer==id)==key)
            .ok_or_else(||invalid("运油报价已变"))?;
        let mut p=q.approval(q.customer==id);
        p.day=self.clock.current_day();
        b.permits.insert(id.into(),p);
        Ok(())
    }
}
