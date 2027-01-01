use super::*;
const TOPIC:&str="supercharged_engines";

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Service {
    day:i64, costs:Vec<i64>, rate:i64, used:Option<(i64,i64)>,
}
fn kit(first:bool)->(&'static [(&'static str,i64)],i64) {
    // Machinery trades in thousandths of a 3,500 kg set. Round the 30 kg
    // service requirement up to the next saleable quantity, 31.5 kg.
    if first {(&[("steel",500),("machinery",100)],24)}else{(&[("machinery",9)],8)}
}
fn batch(k:&str,d:i64)->String {format!("ocean-engine:{k}:{d}")}
impl Yard {
    pub(super) fn engine_receipts(&self)->impl Iterator<Item=String>+'_{
        self.gear.iter().flat_map(|(k,v)|v.iter().map(move|s|batch(k,s.day)))
    }
}
impl InitialWorld {
    pub(super) fn engine_choices(&self,owner:&str,out:&mut Vec<(String,String)>){
        let y=&self.technology_v2.alloy.yard;
        let day=self.clock.current_day();
        for (key,l) in y.lots.iter().filter(|(_,l)|l.melt.buyer==owner && l.trial.is_some()){
            let current=y.gear.get(key).and_then(|v|v.last());
            if let Some(p)=y.service.get(key) {
                out.push((format!("yard:halt:{key}"),format!("撤回 {} 增压机班单 · 限至第{}日",key,p.signed+TERM)));
                continue;
            }
            if current.is_some_and(|c|c.used.is_none()){
                out.push((String::new(),format!("{} · {key} 增压可用 · 航程每日按1.25倍折算，耗原油2吨，航后须检修",l.port)));
                continue;
            }
            if !self.technology_known_by(owner,TOPIC,day) || !self.public_works_authorized(owner,Some(&self.player)){continue;}
            let detail=if current.is_none() {"装入试配件，另购钢500公斤、机械0.100套（350公斤）、24工时"}
                else {"航后检修，机械0.009套（31.5公斤）、8工时"};
            for cap in [self.fitting_cash(owner)/100,self.fitting_cash(owner)/10].into_iter().filter(|n|*n>0){
                out.push((format!("yard:work:{cap}:{key}"),format!("{} · {key} · {detail} · 28日一次 · 上限 {} · 增压每航日耗原油2吨",
                    l.port,self.organization_currency(owner).amount(cap))));
            }
        }
    }

    pub(in super::super) fn engine_shifts(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>,
        busy:&mut BTreeSet<String>)->io::Result<()>{
        let y=&mut self.technology_v2.alloy.yard;
        y.service.retain(|_,p|p.signed+TERM>=day);
        let keys:Vec<_>=y.lots.iter().filter_map(|(k,l)|l.trial.as_ref().filter(|w|w.day<day).map(|_|k.clone())).collect();
        for key in keys {
            let Some((gov,port,unit,c,d))=self.ocean_motor_yard(&key,true) else{continue};
            let y=&self.technology_v2.alloy.yard;
            let l=&y.lots[&key];
            let prev=y.gear.get(&key).and_then(|v|v.last());
            let manual=self.player_directs(&gov);
            if busy.contains(&port) || gov!=l.melt.buyer || c!=l.center || port!=l.port
                || prev.is_some_and(|p|p.used.is_none_or(|u|u.1>=day))
                || ![TOPIC,"compression_ignition","alloy_steel"].iter().all(|t|self.technology_known_by(&gov,t,day-1))
                || self.ledger.disputed(&format!("engine-fit:{key}:trial:pay"))
                || self.ledger.disputed(&l.melt.output) || self.ledger.disputed(&format!("{}:fee",l.melt.batch()))
                || !self.public_works_authorized(&gov,manual.then_some(self.player.as_str()))
                || self.org_registry.allocation.stopped(&gov,"navy") {continue;}
            let free=self.fitting_cash(&gov);
            let room=match y.service.get(&key){
                Some(p) if p.owner==gov && p.signed<day=>p.limit.min(free),
                None if !manual && self.declared_opponent(&gov).is_some()=>free/TERM,
                _=>continue,
            };
            let (materials,hours)=kit(prev.is_none());
            let Some(input)=local.get_mut(&c) else{continue};
            let Some(node)=self.macro_economy.local.get(&c) else{continue};
            let Some(rate)=node.paid_sector_work(day*MINUTES_PER_DAY)[1].0.filter(|r|*r>0) else{continue};
            let Some(wage)=rate.checked_mul(hours) else{continue};
            if room<wage || !self.macro_economy.yard_trial_hours(&c,input,d,hours){continue;}
            let Some(costs)=materials.iter().map(|&(g,n)|self.macro_economy.construction_input_quote(&unit,&c,g,n)
                .ok().filter(|p|*p>0)).collect::<Option<Vec<_>>>() else{continue};
            let Some(cost)=costs.iter().try_fold(0i64,|s,&p|s.checked_add(p)) else{continue};
            let market=self.macro_economy.markets()[&unit].id.clone();
            let seller=Ledger::market_account_id(&market);
            let payer=self.ledger.treasury_account(&gov)?;
            let Ok(worker)=self.ledger.opening_class_account(&c,0) else{continue};
            let id=batch(&key,day);
            if room-wage<cost || MAX_AMOUNT-node.receipts_due<cost || self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
                || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<cost
                || self.ledger.has_payment_batch(&id) || self.ledger.retired_order(&id) || !self.fitting_vote(&gov)?{continue;}
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&unit,&c,materials,|prices|{
                if prices!=costs.as_slice(){return Err(invalid("增压机工料已变"));}
                let pay=format!("{id}:pay");
                let mut legs=vec![PaymentLeg{id:&pay,from:&payer,to:&worker,amount:wage,kind:"wage",reference:&key}];
                let ids:Vec<_>=materials.iter().map(|(g,_)|format!("{id}:{g}")).collect();
                for ((&(g,_),id),&amount) in materials.iter().zip(&ids).zip(prices){
                    legs.push(PaymentLeg{id,from:&payer,to:&seller,amount,kind:"goods",reference:g});
                }
                ledger.with_market_seller(&market,|b|b.batch_payment(&id,&legs,day*MINUTES_PER_DAY,&BTreeMap::new()))
            })?;
            *input.resources.district_budget(d).unwrap()-=hours as f64;
            input.hours-=hours as f64;
            busy.insert(port);
            let y=&mut self.technology_v2.alloy.yard;
            y.service.remove(&key);
            y.gear.entry(key).or_default().push(Service{day,costs,rate,used:None});
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn boost_ready(&self,key:&str,day:i64)->bool{
        self.technology_v2.alloy.yard.gear.get(key).and_then(|v|v.last())
            .is_some_and(|s|s.day<=day && s.used.is_none() && !self.ledger.disputed(&format!("{}:pay",batch(key,s.day))))
    }
    pub(in crate::formal_bootstrap) fn boost_departed(&mut self,key:&str,departed:i64,day:i64)->io::Result<()>{
        let s=self.technology_v2.alloy.yard.gear.get_mut(key).and_then(|v|v.last_mut())
            .filter(|s|s.day<=departed && s.used.is_none()).ok_or_else(||invalid("增压机缺有效安装或检修班"))?;
        s.used=Some((departed,day));
        Ok(())
    }
    pub(super) fn engine_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        let y=&self.technology_v2.alloy.yard;
        for (k,l) in y.lots.iter().filter(|(_,l)|l.melt.buyer==owner){
            if let Some(p)=y.service.get(k){out.signed(TOPIC,p.signed,&l.port,"付费改装或航后检修");}
            if let Some(rows)=y.gear.get(k){
                if let Some(s)=rows.first(){out.installed(TOPIC,s.day,&l.port,"增压机已装艇");}
                if let Some((_,d))=rows.iter().rev().find_map(|s|s.used){out.used(TOPIC,d,&l.port,1,"艘增压实航");}
            }
        }
    }

    pub(in super::super) fn validate_gear(&self,busy:&mut BTreeSet<(String,i64)>)->bool {
        let y=&self.technology_v2.alloy.yard;
        let now=self.clock.current_day();
        if y.service.iter().any(|(k,p)|y.lots.get(k).is_none_or(|l|l.melt.buyer!=p.owner || p.peer!=l.port
            || l.trial.as_ref().is_none_or(|w|w.day>p.signed))
            || !(0..=now).contains(&p.signed) || !(1..=MAX_AMOUNT).contains(&p.limit)
            || !self.technology_known_by(&p.owner,TOPIC,p.signed)){return false;}
        for (k,rows) in &y.gear {
            let Some(l)=y.lots.get(k) else{return false};
            let Some(w)=l.trial.as_ref() else{return false};
            let Some((gov,port,_,sailed))=self.ocean_motor_note(k) else{return false};
            let Some(node)=self.macro_economy.local.get(&l.center) else{return false};
            let Some(market)=self.macro_economy.markets().get(&node.unit) else{return false};
            let seller=Ledger::market_account_id(&market.id);
            let payer=format!("account:treasury:{gov}");
            let Ok(worker)=self.ledger.opening_class_account(&l.center,0) else{return false};
            let mut after=w.day;
            if rows.is_empty(){return false;}
            for (i,s) in rows.iter().enumerate(){
                let (goods,hours)=kit(i==0);
                let id=batch(k,s.day);
                let pay=format!("{id}:pay");
                let Some(wage)=s.rate.checked_mul(hours) else{return false};
                if s.day<=after || s.day>now || wage<=0 || s.costs.len()!=goods.len()
                    || !busy.insert((port.into(),s.day)) || !self.ledger.has_payment_batch(&id)
                    || ![TOPIC,"compression_ignition","alloy_steel"].iter().all(|t|self.technology_known_by(gov,t,s.day-1))
                    || self.ledger.payment_minute(&pay)!=Some(s.day*MINUTES_PER_DAY)
                    || !self.ledger.has_payment(&pay,&payer,&worker,wage,"wage",k)
                    || goods.iter().zip(&s.costs).any(|(&(g,_),&n)|{
                        let row=format!("{id}:{g}");
                        n<=0 || self.ledger.payment_minute(&row)!=Some(s.day*MINUTES_PER_DAY)
                            || !self.ledger.has_payment(&row,&payer,&seller,n,"goods",g)
                    }){return false;}
                match s.used {
                    Some((ordered,first)) if ordered>=s.day && first>ordered && first<=sailed=>after=first,
                    None if i+1==rows.len()=>{},
                    _=>return false,
                }
            }
        }
        true
    }

    pub(in crate::formal_bootstrap) fn valid_boost(&self,k:&str,ordered:i64,days:i64,sailed:Option<i64>)->bool{
        self.technology_v2.alloy.yard.gear.get(k).and_then(|v|v.last()).is_some_and(|s|
            s.day<=ordered && if days==0{s.used.is_none()}else{s.used.is_some_and(|(o,f)|o==ordered && Some(f)==sailed)})
    }
}
