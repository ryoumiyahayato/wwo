use super::*;

impl InitialWorld {
    fn fast_job(&self,lead:&str,partner:&str,edge:&str,day:i64,auto:bool)->Option<Job>{
        let mut run=self.fast_plan(lead,partner,edge,day,auto)?;
        let gov=&run.owner;
        if self.military_pay_overdue(gov) || auto && (self.player_directs(gov)
            || self.license_research_stopped(gov) || self.fiscal_standing(gov).is_some_and(|s|s.under_pressure)){return None;}
        let p=catalogue().ok()?.ports.get(&run.port)?;
        let unit=self.market_unit_at(&p.transport_node_id).unwrap_or(&p.market_unit).to_owned();
        run.station=self.stock_center(&unit,&p.transport_node_id);
        run.market=self.macro_economy.markets().get(&unit)?.id.clone();
        let node=self.macro_economy.local.get(&run.station)?;
        run.rate=node.paid_sector_work(day*DAY)[1].0.filter(|r|*r>0)?;
        let wage=run.rate.checked_mul(run.hours)?;
        let mut total=wage;
        for (i,g) in GOODS.iter().enumerate(){
            let n=self.macro_economy.construction_input_quote(&unit,&run.station,g,run.goods[i]).ok()?;
            if n<=0{return None;}
            total=total.checked_add(n)?;
            run.paid[i]=n;
        }
        let payer=self.ledger.default_account(gov)?;
        let free=self.discretionary_cash(gov).saturating_sub(i64::try_from(self.wages.unpaid_for(payer.account_id)).unwrap_or(i64::MAX));
        let worker=self.ledger.opening_class_account(&run.station,0).ok()?;
        let seller=Ledger::market_account_id(&run.market);
        if total>free/if auto{10}else{1} || payer.available<total || node.receipts_due>MAX_AMOUNT-(total-wage)
            || self.ledger.room_for_receipt(&worker)?<wage || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<total-wage
            || self.ledger.has_payment_batch(&run.batch(lead)) || self.ledger.retired_order(&run.batch(lead)){return None;}
        Some(Job{run,unit,total})
    }
    fn fast_jobs(&self,lead:&str,day:i64,auto:bool)->Vec<Job>{
        let mut out=Vec::new();
        if !self.commissioned_dreadnought(lead){return out;}
        let Some(f)=self.navy.fleets.get(lead) else{return out};
        let NavalStation::Port(port)=&f.station else{return out};
        if !self.technology_known_by(&f.government,TECH,day) || !self.fast_available(f,&f.government,port){return out;}
        let Ok(c)=catalogue() else{return out};
        for partner in self.navy.fleets.values().filter(|b|self.fast_support(&b.id).is_some()
            && self.fast_available(b,&f.government,port)){
            for r in c.routes.values().filter(|r|&r.from_port_id==port || &r.to_port_id==port){
                if let Some(q)=self.fast_job(lead,&partner.id,&r.id,day,auto){out.push(q);}
            }
        }
        out.sort_by_key(|q|(q.run.days,q.total));
        out
    }
    pub fn fast_options(&self,lead:&str)->Vec<(String,String,i64,String)>{
        let Ok(gov)=self.player_fleet_owner(lead) else{return vec![]};
        if !self.player_directs(&gov){return vec![];}
        if let Some(p)=self.navy.fast.permits.get(lead){
            return vec![(String::new(),String::new(),0,format!("撤销与 {} 同航至 {} 的次日班单",p.partner,p.edge))];
        }
        self.fast_jobs(lead,self.clock.current_day(),false).into_iter().map(|q|{
            let r=q.run;
            let label=format!("{} → {} 中点 · 同行 {} · 较慢舰 {}% · {} 日降至 {} 日 · 两舰每日煤 {} / {} 公斤，另购原油 {} 公斤 · 钢 {} 公斤、机械 {} 毫套、{} 工时 · 次日上限 {}",
                r.port,r.edge,r.partner,r.speed,r.normal,r.days,r.coal[0],r.coal[1],r.goods[2],r.goods[0],r.goods[1],r.hours,
                self.organization_currency(&gov).amount(q.total));
            (r.partner,r.edge,q.total,label)
        }).collect()
    }
    pub fn order_fast_wing(&mut self,lead:&str,partner:&str,edge:&str,cap:i64)->io::Result<()>{
        let owner=self.player_fleet_owner(lead)?;
        if !self.fast_options(lead).iter().any(|(p,e,n,_)|p==partner && e==edge && *n==cap){
            return Err(invalid("编队、工料或航道条件已经改变"));
        }
        if cap==0 {self.navy.fast.permits.remove(lead);return Ok(());}
        if self.navy.fast.permits.values().any(|p|p.partner==partner){return Err(invalid("同行舰已有次日班单"));}
        let NavalStation::Port(port)=self.navy.fleets[lead].station.clone() else{return Err(invalid("须在港"))};
        self.navy.fast.permits.insert(lead.into(),Permit{owner,port,partner:partner.into(),edge:edge.into(),day:self.clock.current_day(),cap});
        Ok(())
    }

    // Ordinary departures have priority. A bunker purchase is not a reservation.
    pub(in crate::formal_bootstrap::navy) fn plan_fast_coal(&mut self,day:i64)->io::Result<()>{
        if day.rem_euclid(7)!=1 || self.navy.dreadnoughts.is_empty(){return Ok(());}
        let ids:Vec<_>=self.navy.dreadnoughts.keys().map(|k|format!("fleet:dreadnought:{k}")).collect();
        let mut ports=BTreeSet::new();
        for id in ids {
            let Some(f)=self.navy.fleets.get(&id) else{continue};
            if self.player_directs(&f.government) || self.declared_opponent(&f.government).is_none(){continue;}
            let Some(q)=self.fast_jobs(&id,day,true).into_iter().next() else{continue};
            let r=q.run;
            if self.weld_shift_reserved(&r.port) || !ports.insert(r.port.clone()){continue;}
            let p=&catalogue()?.ports[&r.port];
            for (ship,need) in [&id,&r.partner].into_iter().zip(r.supply()){
                if !self.funded_patrol_coaling(&r.owner,ship,p,need)?{break;}
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn settle_fast_shifts(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>,
        busy:&mut BTreeSet<String>)->io::Result<()>{
        let ids:Vec<_>=self.navy.dreadnoughts.keys().map(|k|format!("fleet:dreadnought:{k}")).collect();
        for id in ids {
            let Some(f)=self.navy.fleets.get(&id) else{continue};
            let manual=self.player_directs(&f.government);
            if !self.technology_known_by(&f.government,TECH,day-1){continue;}
            let job=if manual {
                let Some(p)=self.navy.fast.permits.get(&id) else{continue};
                if p.day!=day-1 || p.owner!=f.government {continue;}
                self.fast_job(&id,&p.partner,&p.edge,day,false).filter(|q|q.total<=p.cap && q.run.port==p.port)
            }else if day.rem_euclid(7)==2 && self.declared_opponent(&f.government).is_some(){
                self.fast_jobs(&id,day,true).into_iter().find(|q|
                    q.run.opening.iter().zip(q.run.supply()).all(|(v,n)|*v>=n))
            }else{None};
            let Some(Job{run:r,unit,total:_})=job else{continue};
            if r.opening.iter().zip(r.supply()).any(|(v,n)|*v<n){continue;}
            if busy.contains(&r.port) || self.weld_shift_reserved(&r.port){continue;}
            let Some(input)=local.get_mut(&r.station) else{continue};
            let Some(d)=self.naval_port_district(&catalogue()?.ports[&r.port]) else{continue};
            if !self.macro_economy.yard_trial_hours(&r.station,input,d,r.hours){continue;}
            let worker=self.ledger.opening_class_account(&r.station,0)?;
            let payer=self.ledger.treasury_account(&r.owner)?;
            let seller=Ledger::market_account_id(&r.market);
            if let Err(e)=self.review_budget_bill(&r.owner,Bill::Navy(f.ships.tonnage())){
                if is_veto(&e){continue;}return Err(e);
            }
            let batch=r.batch(&id);
            let lots=GOODS.into_iter().zip(r.goods).collect::<Vec<_>>();
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&unit,&r.station,&lots,|prices|{
                if prices!=r.paid{return Err(invalid("高速编队工料变动"));}
                let wage=format!("{batch}:pay");
                let ids=GOODS.map(|g|format!("{batch}:{g}"));
                let mut legs=vec![PaymentLeg{id:&wage,from:&payer,to:&worker,amount:r.rate*r.hours,kind:"wage",reference:&id}];
                for ((g,key),&amount) in GOODS.into_iter().zip(&ids).zip(prices){
                    legs.push(PaymentLeg{id:key,from:&payer,to:&seller,amount,kind:"goods",reference:g});
                }
                ledger.with_market_seller(&r.market,|b|b.batch_payment(&batch,&legs,day*DAY,&BTreeMap::new()))
            })?;
            *input.resources.district_budget(d).unwrap()-=r.hours as f64;
            input.hours-=r.hours as f64;
            busy.insert(r.port.clone());
            let v=FleetVoyage{departure_day:day,arrival_day:day+r.days,destination:r.target(),route_ids:vec![r.edge.clone()]};
            for key in [&id,&r.partner]{
                self.navy.fleets.get_mut(key).unwrap().voyage=Some(v.clone());
            }
            self.navy.fast.underway.insert(id.clone());
            self.navy.fast.runs.entry(id).or_default().push(r);
        }
        self.navy.fast.permits.retain(|_,p|p.day>=day);
        Ok(())
    }
}
