use super::*;

impl InitialWorld {
    fn fitting_stop(&self,gov:&str,s:&str)->bool {
        self.administrative_opening.station_district(self.transport.network(),s)
            .is_some_and(|d|self.jurisdiction_controller(d)==Some(gov) && self.supply_controller(d)==Some(gov)
                && self.administration().get(d).is_some_and(|a|!a.contested))
    }

    fn fitting_train(&mut self,gov:&str,a:&str,b:&str,day:i64)->Option<Plan>{
        if !self.fitting_stop(gov,a) || !self.fitting_stop(gov,b){return None;}
        let modes=self.trade_policy().modes_for_good(a,b,None,"steel")?
            .intersection(ModeSet::only(TransportMode::Rail).with(TransportMode::Road));
        let p=self.transport.quote_weighed(a,b,None,modes,1,day*MINUTES_PER_DAY,
            Traffic::PlayerFreight,Some(100_000)).ok()?;
        (p.fare_centimes()>0 && p.route().from==a && p.route().to==b
            && p.route().legs.iter().all(|l|self.fitting_stop(gov,&l.from) && self.fitting_stop(gov,&l.to)))
            .then_some(p)
    }

    fn fitting_issue(&mut self,day:i64,key:&str,mill:&str,local:&mut BTreeMap<String,LocalInputs>)
        ->io::Result<Option<Fitting>>{
        let Some((gov,port,unit,center,d))=self.ocean_motor_yard(key,false) else{return Ok(None)};
        let room=self.fitting_room(key,mill,&gov,day);
        let Some((_,_,_,sailed))=self.ocean_motor_note(key) else{return Ok(None)};
        let m=&self.enterprises.lines[mill].plant;
        if sailed>=day || room<=0 || m.polity!=unit {return Ok(None);}
        let Ok(c)=self.credit_center(m) else{return Ok(None)};
        let Some(input)=local.get_mut(&c) else{return Ok(None)};
        let Some(melt)=self.fitting_bid(day,key,&gov,m,input) else{return Ok(None)};
        let Some((source,_,a,h))=self.macro_economy.yard_cart(&c,day,input,m.district_id,HOURS) else{return Ok(None)};
        let Some(dest_input)=local.get_mut(&center) else{return Ok(None)};
        let Some((dest,_,b,j))=self.macro_economy.yard_cart(&center,day,dest_input,d,0) else{return Ok(None)};
        let maker=m.organization();
        let account=m.account();
        if !self.fitting_stop(&gov,&source) || !self.fitting_stop(&gov,&dest){return Ok(None);}
        let fare=if source==dest {0} else {
            let Some(p)=self.fitting_train(&gov,&source,&dest,day) else{return Ok(None)};
            p.fare_centimes()
        };
        let projected=i128::from(melt.total().unwrap())+i128::from(a)+i128::from(b)+i128::from(fare)
            +(i128::from(h)+i128::from(j)+8)*i128::from(melt.rate);
        if projected>i128::from(room) || !self.fitting_vote(&gov)? {return Ok(None);}
        self.fill_mill_bid(&melt,local.get_mut(&c).unwrap())?;
        Ok(Some(Fitting{melt,maker,account,port,sailed,center,source,dest,origin:None,
            runs:Vec::new(),landing:None,trial:None}))
    }

    fn fitting_arrival(&mut self,l:&mut Fitting,day:i64)->io::Result<bool>{
        let Some(r)=l.runs.last_mut().filter(|x|x.landed.is_none()) else{return Ok(false)};
        let id=r.ticket;
        let Some(s)=self.transport.completed(id).or_else(||self.transport.held(id)).map(str::to_owned)
            else{return Ok(true)};
        let refund=self.transport.unused_fare(id).unwrap_or(0);
        if !(0..=r.fare).contains(&refund){return Err(invalid("船厂件未用运费越界"));}
        let reference=format!("transport:{id}");
        let payer=self.ledger.treasury_account(&l.melt.buyer)?;
        let ledger=self.finance.trade_ledger(&mut self.ledger)?;
        if refund>0 {
            ledger.transfer(&format!("transport:refund:{id}"),TRANSPORT_ACCOUNT,&payer,refund,
                day*MINUTES_PER_DAY,"transport_refund",&reference)?;
        }
        if let Some(c)=r.carrier.as_deref().filter(|_|r.fare>refund) {
            ledger.transfer(&format!("alloy-carrier:{id}"),TRANSPORT_ACCOUNT,c,r.fare-refund,
                day*MINUTES_PER_DAY,"freight",&reference)?;
        }
        self.transport.finish(id);
        r.landed=Some((s,day,refund));
        Ok(true)
    }

    fn fitting_move(&mut self,l:&mut Fitting,day:i64,local:&mut BTreeMap<String,LocalInputs>,
        busy:&mut BTreeSet<String>)->io::Result<()> {
        if l.trial.is_some() || self.fitting_arrival(l,day)? {return Ok(());}
        let key=&l.melt.shift;
        let Some((gov,port,_,center,d))=self.ocean_motor_yard(key,l.landing.is_some()) else{return Ok(())};
        let room=self.fitting_room(key,&l.melt.mill,&gov,day);
        if room<=0 || gov!=l.melt.buyer || port!=l.port || center!=l.center
            || self.ledger.disputed(&l.melt.output) || self.ledger.disputed(&format!("{}:fee",l.melt.batch())){return Ok(());}
        let (tag,center,d,station)=if let Some(w)=&l.landing {
            if day<w.day+w.days || busy.contains(&port) {return Ok(());}
            ("trial",&l.center,d,&l.dest)
        }else if let Some(w)=&l.origin{
            if day<w.day+w.days {return Ok(());}
            let a=l.runs.last().and_then(|r|r.landed.as_ref()).map_or(&l.source,|p|&p.0);
            if a!=&l.dest {
                let Some(plan)=self.fitting_train(&gov,a,&l.dest,day) else{return Ok(())};
                let fare=plan.fare_centimes();
                let carrier=plan.route().carrier_account_id.clone();
                self.ledger.ensure_transport_account()?;
                if fare>room || self.ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0)<fare
                    || !self.fitting_vote(&gov)?{return Ok(());}
                let payer=self.ledger.treasury_account(&gov)?;
                let id=self.transport.reserve_freight(plan)?;
                if let Err(e)=self.ledger.transfer(&format!("transport:fare:{id}"),&payer,TRANSPORT_ACCOUNT,
                    fare,day*MINUTES_PER_DAY,"transport_fare",&format!("transport:{id}")){
                    self.transport.finish(id);return Err(e);
                }
                l.runs.push(Run{ticket:id,from:a.clone(),day,fare,carrier,landed:None});
                return Ok(());
            }
            ("landing",&l.center,d,&l.dest)
        }else{
            let Some(line)=self.enterprises.lines.get(&l.melt.mill) else{return Ok(())};
            ("origin",&l.melt.center,line.plant.district_id,&l.source)
        };
        if self.jurisdiction_controller(d)!=Some(&gov) || !self.fitting_stop(&gov,station){return Ok(());}
        let Some(input)=local.get_mut(center) else{return Ok(())};
        let Some(node)=self.macro_economy.local.get(center) else{return Ok(())};
        let Some(rate)=node.paid_sector_work(day*MINUTES_PER_DAY)[1].0 else{return Ok(())};
        let (days,fee,hours)=if tag=="trial"{(0,0,8)}else{
            let Some((stop,days,fee,hours))=self.macro_economy.yard_cart(center,day,input,d,0) else{return Ok(())};
            if stop!=*station{return Ok(());}
            (days,fee,hours)
        };
        let w=Work{day,days,fee,hours,rate};
        let Some(cost)=w.total() else{return Ok(())};
        let payer=self.ledger.treasury_account(&gov)?;
        let Ok(worker)=self.ledger.opening_class_account(center,0) else{return Ok(())};
        let batch=format!("engine-fit:{key}:{tag}");
        if fee>0 {self.ledger.ensure_transport_account()?;}
        if !self.macro_economy.yard_trial_hours(center,input,d,hours) || cost>room
            || self.ledger.room_for_receipt(&worker).unwrap_or(0)<cost-fee
            || fee>0 && self.ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0)<fee
            || self.ledger.has_payment_batch(&batch) || self.ledger.retired_order(&batch)
            || !self.fitting_vote(&gov)?{return Ok(());}
        let wage=format!("{batch}:pay");
        let cart=format!("{batch}:cart");
        let mut legs=vec![PaymentLeg{id:&wage,from:&payer,to:&worker,amount:cost-fee,kind:"wage",reference:key}];
        if fee>0 {legs.push(PaymentLeg{id:&cart,from:&payer,to:TRANSPORT_ACCOUNT,amount:fee,kind:"freight",reference:key});}
        self.ledger.batch_payment(&batch,&legs,day*MINUTES_PER_DAY,&BTreeMap::new())?;
        if tag=="trial"{
            *input.resources.district_budget(d).unwrap()-=8.;
            input.hours-=8.;
            l.trial=Some(w);
            busy.insert(port);
        }else{
            self.macro_economy.use_yard_cart(center,input,d,hours);
            if tag=="origin"{l.origin=Some(w);}else{l.landing=Some(w);}
        }
        Ok(())
    }

    pub(in super::super) fn settle_yard_orders(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>,
        mills:&[String],used:&mut BTreeSet<String>)->io::Result<()> {
        let y=&mut self.technology_v2.alloy.yard;
        y.buys.retain(|_,p|p.signed+TERM>=day);
        y.sales.retain(|_,p|p.signed+TERM>=day);
        let mut busy=BTreeSet::new();
        // The carrier settles even if the addressed boat is no longer eligible.
        let keys:BTreeSet<_>=self.ocean_motors().map(str::to_owned)
            .chain(self.technology_v2.alloy.yard.lots.keys().cloned()).collect();
        for key in keys {
            if let Some(mut l)=self.technology_v2.alloy.yard.lots.get(&key).cloned(){
                if i64::from(l.melt.day)<day && l.trial.is_none(){
                    self.fitting_move(&mut l,day,local,&mut busy)?;
                    let accepted=l.trial.is_some();
                    self.technology_v2.alloy.yard.lots.insert(key.clone(),l);
                    if accepted {self.compare_alloy_trial(&key,day);}
                }
                continue;
            }
            for m in mills {
                if used.contains(m){continue;}
                let Some(l)=self.fitting_issue(day,&key,m,local)? else{continue};
                let y=&mut self.technology_v2.alloy.yard;
                y.sales.remove(m);
                y.lots.insert(key,l);
                used.insert(m.clone());
                break;
            }
        }
        self.engine_shifts(day,local,&mut busy)?;
        self.settle_fast_shifts(day,local,&mut busy)
    }
}
