//! A powered unit for the existing 18 t diagram. Either engine may be
//! rostered, never both. The existing shed, connection and train slot stay.
use super::*;
const INSTALL:[(&str,i64);4]=[("machinery",1500),("steel",1500),("copper",100),("railway_equipment",500)];
const HOURS_FIT:i64=80;

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Equipment{
    approved:BTreeMap<String,Permit>,
    kits:BTreeMap<String,Kit>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Kit{day:i64,rate:i64,amounts:[i64;4],fuel:u64,authorization:Option<Permit>}
impl Kit{
    fn id(&self,e:&Engine)->String{
        let approval=self.authorization.as_ref().map_or("auto".into(),|a|format!("{}:{}",a.day,a.limit));
        format!("diesel:{}:{}:{}:{approval}",e.firm,self.day,self.fuel)
    }
    fn total(&self)->i64{self.rate*HOURS_FIT+self.amounts.iter().sum::<i64>()}
    fn ids(&self,e:&Engine)->[String;5]{
        let id=self.id(e);
        ["machinery","steel","copper","railway_equipment","wage"].map(|k|format!("{id}:{k}"))
    }
    fn clear(&self,e:&Engine,l:&Ledger)->bool{!self.ids(e).iter().any(|id|l.disputed(id))}
}
impl Equipment{
    pub(super) fn empty(&self)->bool{self.approved.is_empty() && self.kits.is_empty()}
    pub(super) fn retain(&self,engines:&BTreeMap<String,Engine>,live:&mut crate::formal_ledger::Retention){
        for (id,k) in &self.kits{live.ids.extend(k.ids(&engines[id]));}
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap::freight) fn diesel_unit_id(&self,owner:&str,day:i64,live:bool)->Option<String>{
        let b=&self.freight.trains;
        let e=b.engines.get(owner)?;
        let k=b.fuel.equipment.kits.get(owner)?;
        (k.day<day && (!live || k.clear(e,&self.ledger))).then(||k.id(e))
    }
    pub(in crate::formal_bootstrap) fn installed_diesel_before(&self,owner:&str,day:i64)->bool{
        self.freight.trains.fuel.equipment.kits.get(owner).is_some_and(|k|k.day<day)
    }
    pub(in crate::formal_bootstrap) fn kit_choices(&self,id:&str,rows:&mut Vec<(String,String)>){
        let b=&self.freight.trains;
        let Some(e)=b.engines.get(id) else{return};
        let eq=&b.fuel.equipment;
        if let Some(k)=eq.kits.get(id){
            rows.push((String::new(),format!("{} · 柴电车组及检修棚 {} 分 · 储油 {} / {} 公斤 · 游戏加油速度80公斤/分",
                e.home,k.total(),b.fuel.stored(id),STORE)));
        }else if let Some(a)=eq.approved.get(id){
            rows.push(("kit:0".into(),format!("撤回柴电车组安装令 · 上限 {} 分",a.limit)));
        }else if let Some(k)=self.kit_offer(id,self.clock.current_day()){
            rows.push((format!("kit:{}",k.total()),format!("{} · 柴电车组及检修棚 · 机械1500毫套、钢1500公斤、铜100公斤、铁路设备500毫套、80工时 · 28日限 {} 分 · 不改原签班次",e.home,k.total())));
        }
    }
    pub(in crate::formal_bootstrap) fn sign_kit(&mut self,id:&str,cap:&str)->io::Result<()>{
        let limit=cap.parse::<i64>().map_err(|_|invalid("柴电安装额度无效"))?;
        let eq=&mut self.freight.trains.fuel.equipment;
        if limit==0{eq.approved.remove(id);}else{
            eq.approved.insert(id.into(),Permit{owner:id.into(),limit,day:self.clock.current_day(),diesel:false});
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn valid_diesel_equipment(&self)->io::Result<()>{
        let b=&self.freight.trains;
        let f=&b.fuel;
        let now=self.clock.current_day();
        let l=&self.ledger;
        for (id,a) in &f.equipment.approved{
            if &a.owner!=id || a.diesel || !b.engines.contains_key(id) || !(1..=MAX_AMOUNT).contains(&a.limit)
                || !(0..=now).contains(&a.day) || now-a.day>TERM || f.equipment.kits.contains_key(id)
                || !self.technology_known_by(id,SUBJECT,a.day){return Err(invalid("柴电安装签令无效"))}
        }
        for (id,k) in &f.equipment.kits{
            let Some(e)=b.engines.get(id) else{return Err(invalid("柴电安装缺车棚"))};
            let worker=l.opening_class_account(&e.center,0)?;
            let market=Ledger::market_account_id(&e.market);
            let ids=k.ids(e);
            if k.day<=e.installed || k.day>now || !(1..=1_000_000).contains(&k.rate)
                || k.amounts.iter().any(|n|!(1..=MAX_AMOUNT/100).contains(n))
                || !self.technology_known_by(id,SUBJECT,k.day)
                || f.lots.get(&k.fuel).is_none_or(|lot|lot.bid.customer!=*id || lot.unloaded.is_none_or(|(d,_)|d>k.day))
                || k.authorization.as_ref().is_some_and(|a|a.diesel || &a.owner!=id || !(0..k.day).contains(&a.day)
                    || k.day-a.day>TERM || !(k.total()..=MAX_AMOUNT).contains(&a.limit))
                || !l.has_payment_batch(&k.id(e)) || ids.iter().any(|key|l.payment_minute(key)!=Some(k.day*DAY))
                || !l.has_payment(&ids[4],&e.account,&worker,k.rate*HOURS_FIT,"wage",&e.home)
                || ids.iter().zip(INSTALL).zip(k.amounts).any(|((key,(g,_)),n)|!l.has_payment(key,&e.account,&market,n,"goods",g)){
                return Err(invalid("柴电车组、到站油票或检修棚付款不符"))
            }
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn diesel_ready(&self,owner:&str,day:i64)->bool{
        let b=&self.freight.trains;
        b.engines.get(owner).is_some_and(|e|b.fuel.equipment.kits.get(owner)
            .is_some_and(|k|k.day<day && k.clear(e,&self.ledger))) && self.technology_known_by(owner,SUBJECT,day)
    }
    pub(in crate::formal_bootstrap) fn diesel_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(SUBJECT){return}
        let b=&self.freight.trains;
        let Some(e)=b.engines.get(owner) else{return};
        let Some(k)=b.fuel.equipment.kits.get(owner) else{
            if let Some(p)=b.fuel.equipment.approved.get(owner){
                out.signed(SUBJECT,p.day,e.home.clone(),format!("待付检修棚与机车，限 {} 分",p.limit));
            }
            return
        };
        if !k.clear(e,&self.ledger){return}
        out.installed(SUBJECT,k.day,e.home.clone(),format!("车组及检修棚实付 {} 分",k.total()));
        let Some(t)=e.last else{return};
        let r=&b.runs[&t];
        let Some(d)=&r.diesel else{return};
        let Some(at)=self.ledger.payment_minute(&format!("transport:carrier:{t}")) else{return};
        if self.ledger.disputed(&format!("transport:carrier:{t}")) || !b.fuel.clean_draw(d,&self.ledger){return}
        out.used(SUBJECT,at/DAY,format!("{} → {} · 票 {t} · 加油 {} 分钟，较原班早到 {} 分钟",e.home,r.to,d.minutes(),d.earlier),d.kg(),"公斤往返用油");
    }
    fn kit_offer(&self,owner:&str,day:i64)->Option<Kit>{
        let b=&self.freight.trains;
        let f=&b.fuel;
        let e=b.engines.get(owner)?;
        let r=b.runs.get(&e.last?)?;
        let route=self.freight.standing.get(&r.route)?;
        if f.equipment.kits.contains_key(owner) || r.done.is_none() || r.day>=day || r.back.is_none()
            || route.manually_paused || route.owner.as_str()!=owner || self.train_proof(r.route).is_none()
            || !self.counter_open(owner) || !self.technology_known_by(owner,SUBJECT,day) || self.market_unit_at(&e.home)?!=US
            || self.train_line(&r.edge,&e.home,&r.to).is_none() || self.ledger.disputed(&format!("{}:wage",e.id()))
            || BUILD.iter().any(|(g,_)|self.ledger.disputed(&format!("{}:{g}",e.id()))){return None}
        f.draw(owner,r.coal,day,&self.ledger)?;
        let (&fuel,lot)=f.lots.iter().find(|(&t,l)|l.bid.customer==owner && l.unloaded.is_some_and(|(d,_)|d<=day)
            && l.bid.clear(t,&self.ledger) && !self.ledger.disputed(&format!("oil-unload:{t}:wage")))?;
        let node=self.macro_economy.local.get(&e.center)?;
        let rate=node.paid_sector_work(day*DAY)[1].0.filter(|v|(1..=1_000_000).contains(v))?;
        let mut amounts=[0;4];
        for ((g,n),a) in INSTALL.into_iter().zip(&mut amounts){
            *a=self.macro_economy.construction_input_quote(US,&e.center,g,n).ok()?;
            if !(1..=MAX_AMOUNT/100).contains(a){return None}
        }
        let k=Kit{day,rate,amounts,fuel,authorization:None};
        let parts=k.total()-rate*HOURS_FIT;
        if !self.fuel_funds(owner,&e.firm,&lot.bid.key,k.total())
            || node.receipts_due>MAX_AMOUNT-parts
            || self.ledger.room_for_receipt(&Ledger::market_account_id(&e.market)).unwrap_or(MAX_AMOUNT)<parts
            || self.ledger.room_for_receipt(&self.ledger.opening_class_account(&e.center,0).ok()?)?<rate*HOURS_FIT{return None}
        Some(k)
    }
    pub(super) fn fit_diesel(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()>{
        let b=&mut self.freight.trains;
        b.fuel.equipment.approved.retain(|_,a|day-a.day<=TERM);
        let buyers=b.fuel.lots.values().filter(|l|l.unloaded.is_some() && l.spent<OUTPUT)
            .map(|l|l.bid.customer.clone()).collect::<BTreeSet<_>>();
        for owner in buyers{
            let Some(mut k)=self.kit_offer(&owner,day) else{continue};
            let b=&self.freight.trains;
            let f=&b.fuel;
            let e=&b.engines[&owner];
            let q=&f.lots[&k.fuel].bid;
            if let Some(p)=f.equipment.approved.get(&owner){
                if p.day>=day || p.limit<k.total() || !self.org_can_manage_standing_route(&owner,&self.player){continue}
                k.authorization=Some(p.clone());
            }else if self.player_directs(&owner) || self.org_can_manage_standing_route(&owner,&self.player)
                || !self.diesel_saves_money(&owner,q.invoice()) || self.freight.standing[&b.runs[&e.last.unwrap()].route].merchant_misses.is_none()
                || self.ledger.default_account(&e.firm).is_none_or(|a|k.total()>a.available/4){continue}
            let Some(d)=self.administrative_opening.station_district(self.transport.network(),&e.home) else{continue};
            let Some(input)=local.get_mut(&e.center) else{continue};
            let Some(budget)=input.resources.district_budget(d) else{continue};
            let node=&self.macro_economy.local[&e.center];
            let free=(input.hours-node.worked_hours)*input.classes[0].clamp(0.,1.);
            if !(free.min(*budget)>=HOURS_FIT as f64 && input.classes[0]*input.people>=HOURS_FIT as f64/8.){continue}
            let worker=self.ledger.opening_class_account(&e.center,0)?;
            let seller=Ledger::market_account_id(&e.market);
            let ids=k.ids(e);
            let id=k.id(e);
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(US,&e.center,&INSTALL,|prices|{
                if prices!=k.amounts.as_slice(){return Err(invalid("柴电检修棚与车组报价变更"))}
                let mut legs=vec![PaymentLeg{id:&ids[4],from:&e.account,to:&worker,amount:k.rate*HOURS_FIT,kind:"wage",reference:&e.home}];
                for ((key,(g,_)),&amount) in ids.iter().zip(INSTALL).zip(prices){
                    legs.push(PaymentLeg{id:key,from:&e.account,to:&seller,amount,kind:"goods",reference:g});
                }
                ledger.with_market_seller(&e.market,|l|l.batch_payment(&id,&legs,day*DAY,&BTreeMap::new()))
            })?;
            *budget-=HOURS_FIT as f64;
            input.hours-=HOURS_FIT as f64;
            let shifts=((free-HOURS_FIT as f64)/8.).floor().min(8.) as u8;
            self.macro_economy.local.get_mut(&e.center).unwrap().unplaced_shift=(shifts>0).then_some((day,8*shifts));
            self.org_registry.allocation.paid_route(&owner,&q.key,day,k.total());
            let equipment=&mut self.freight.trains.fuel.equipment;
            equipment.approved.remove(&owner);
            equipment.kits.insert(owner,k);
        }
        Ok(())
    }
}
