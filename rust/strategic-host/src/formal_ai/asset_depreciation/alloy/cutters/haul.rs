use super::*;
impl InitialWorld {
    fn cutter_stop(&self,g:&str,s:&str)->bool{
        self.administrative_opening.station_district(self.transport.network(),s).is_some_and(|d|
            self.jurisdiction_controller(d)==Some(g) && self.supply_controller(d)==Some(g)
                && self.administration().get(d).is_some_and(|a|!a.contested))
    }
    fn cutter_route(&mut self,l:&Pack,a:&str,day:i64)->Option<Plan>{
        let modes=self.trade_policy().modes_for_good(a,&l.dest,None,"machinery")?
            .intersection(ModeSet::only(TransportMode::Rail).with(TransportMode::Road));
        let p=self.transport.quote_weighed(a,&l.dest,None,modes,1,day*MINUTES_PER_DAY,
            Traffic::PlayerFreight,Some(3500)).ok()?;
        (p.fare_centimes()>0 && p.route().from==a && p.route().to==l.dest
            && p.route().legs.iter().all(|x|self.cutter_stop(&l.gov,&x.from) && self.cutter_stop(&l.gov,&x.to)))
            .then_some(p)
    }
    fn pack_quote(&self,day:i64,m:&IndustrialPlant,b:&IndustrialPlant,local:&mut BTreeMap<String,LocalInputs>)->Option<(Pack,i64)>{
        if !self.cut_pair(m,b,day){return None;}
        let maker=m.firm();
        let buyer=b.firm();
        let origin=self.credit_center(m).ok()?;
        let center=self.credit_center(b).ok()?;
        let gov=self.jurisdiction_controller(b.district_id)?.to_owned();
        let c=&self.technology_v2.alloy.cutters;
        let sale=c.signed.get(&maker);
        if sale.is_none() && self.player_directs(&m.organization()) || sale.is_some_and(|o|
            o.owner!=m.organization() || o.peer!=buyer || !(1..=TERM).contains(&(day-o.day))){return None;}
        if self.enterprises.industry_daily_batches.get(&maker).copied().unwrap_or(0)<1
            || m.outputs.get("machinery").copied().unwrap_or(0)<1
            || self.macro_economy.spare_output(&origin)<1{return None;}
        let minute=day*MINUTES_PER_DAY;
        let output=[m.production_payment_reference(minute),format!("private-wage:{}:{minute}",m.site())]
            .into_iter().find(|k|!self.ledger.disputed(k) && shift_present(&self.ledger,m,day as u32,k))?;
        let economy=&self.macro_economy;
        let node=economy.local.get(&origin)?;
        let rate=node.paid_sector_work(minute)[1].0.filter(|v|(1..=MAX_AMOUNT/32).contains(v))?;
        let dr=economy.local.get(&center)?.paid_sector_work(minute)[1].0.filter(|v|(1..=MAX_AMOUNT/32).contains(v))?;
        let hard_power=economy.construction_input_quote(&m.polity,&origin,"electricity_service",12).ok();
        let basic=economy.construction_input_quote(&m.polity,&origin,"electricity_service",6).ok();
        let known=self.technology_known_by(&m.organization(),TECH,day-1);
        let hard=sale.or_else(||c.signed.get(&buyer)).map_or_else(||known && hard_power.is_some_and(|v|
            basic.is_none_or(|x|v.saturating_add(rate)<x.saturating_add(3*dr))),|o|o.hard);
        if hard && !known{return None;}
        let power=if hard{hard_power?}else{basic?};
        let tool=economy.factory_service_budget_quote(&origin,&[("machinery",1)])?;
        let input=local.get_mut(&origin)?;
        let prep=if hard{3}else{2};
        if !economy.yard_trial_hours(&origin,input,m.district_id,prep){return None;}
        let (source,_,a,h)=economy.cutter_cart(&origin,day,input,m.district_id,prep)?;
        let (dest,_,z,j)=economy.cutter_cart(&center,day,local.get_mut(&center)?,b.district_id,0)?;
        if !self.cutter_stop(&gov,&source) || !self.cutter_stop(&gov,&dest){return None;}
        let p=Pack{maker,buyer,origin,center,gov,day,hard,output,rate,power,tool,source,dest,
            load:None,runs:Vec::new(),unload:None,job:None};
        let total=p.cost()?;
        let worker=self.ledger.opening_class_account(&p.origin,0).ok()?;
        let seller=Ledger::market_account_id(&economy.markets()[&m.polity].id);
        if power<=0 || tool<=0 || node.receipts_due>MAX_AMOUNT-power-tool
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<power+tool
            || self.ledger.room_for_receipt(&worker).unwrap_or(0)<rate*p.prep()
            || self.ledger.room_for_receipt(&m.account()).unwrap_or(0)<rate
            || self.ledger.has_payment_batch(&p.id()) || self.ledger.retired_order(&p.id()){return None;}
        let estimate=i128::from(total)+i128::from(a)+i128::from(z)+i128::from(h)*i128::from(rate)
            +(i128::from(j)+i128::from(p.hours()))*i128::from(dr)
            +i128::from(economy.construction_input_quote(&b.polity,&p.center,"electricity_service",10).ok()?);
        Some((p,i64::try_from(estimate).ok()?))
    }

    fn make_pack(&mut self,p:&Pack,input:&mut LocalInputs)->io::Result<()>{
        let m=self.funded_site_base(&p.maker).unwrap();
        if m.firm()!=p.maker || self.credit_center(m)?!=p.origin{return Err(invalid("刀具制备厂或供货中心变更"));}
        let d=m.district_id;
        let unit=m.polity.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let payer=self.funded_site_base(&p.buyer).unwrap().account();
        let worker=self.ledger.opening_class_account(&p.origin,0)?;
        let rows=p.bills(&worker,&m.account(),&Ledger::market_account_id(&market));
        let legs:Vec<_>=rows.iter().map(|(id,to,n,kind,r)|PaymentLeg{id,from:&payer,to,amount:*n,kind,reference:r}).collect();
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&p.origin,&[("electricity_service",p.kwh())],|prices|{
            if prices[0]!=p.power{return Err(invalid("刀具制备电价变化"));}
            ledger.with_market_seller(&market,|q|q.batch_payment(&p.id(),&legs,p.day*MINUTES_PER_DAY,&BTreeMap::new()))
        })?;
        self.macro_economy.seal_spares(&p.origin,&p.maker,1);
        self.macro_economy.deliver_spares(&p.origin,1,p.tool);
        *input.resources.district_budget(d).unwrap()-=p.prep() as f64;
        input.hours-=p.prep() as f64;
        self.technology_v2.alloy.cutters.signed.remove(&p.maker);
        Ok(())
    }
    fn move_pack(&mut self,l:&mut Pack,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()>{
        let payer=self.funded_site_base(&l.buyer).ok_or_else(||invalid("刀具收货厂不存在"))?.account();
        let minute=day*MINUTES_PER_DAY;
        if let Some(r)=l.runs.last_mut().filter(|r|r.landed.is_none()){
            let t=r.ticket;
            let Some(stop)=self.transport.completed(t).or_else(||self.transport.held(t)).map(str::to_owned) else{return Ok(())};
            let n=self.transport.unused_fare(t).unwrap_or(0);
            if !(0..=r.fare).contains(&n){return Err(invalid("刀片运费超退"));}
            let ledger=self.finance.trade_ledger(&mut self.ledger)?;
            let reference=format!("transport:{t}");
            if n>0{ledger.transfer(&format!("transport:refund:{t}"),TRANSPORT_ACCOUNT,&payer,n,minute,"transport_refund",&reference)?;}
            if let Some(c)=r.carrier.as_deref().filter(|_|n<r.fare){
                ledger.transfer(&format!("cut-carrier:{t}"),TRANSPORT_ACCOUNT,c,r.fare-n,minute,"freight",&reference)?;
            }
            self.transport.finish(t);
            r.landed=Some((stop,day,n));
            return Ok(());
        }
        let room=self.cut_room(l,day);
        if room<=0 || l.receipts().iter().any(|k|self.ledger.disputed(k)){return Ok(());}
        if l.unload.is_some(){
            if let Some(input)=local.get_mut(&l.center){self.finish_cut(l,day,input)?;}
            return Ok(());
        }
        let (tag,center,firm,stop)=if let Some(w)=&l.load{
            if day<w.day+w.days{return Ok(());}
            let a=l.runs.last().and_then(|r|r.landed.as_ref()).map_or(&l.source,|v|&v.0);
            if a!=&l.dest{
                let Some(plan)=self.cutter_route(l,a,day) else{return Ok(())};
                let fare=plan.fare_centimes();
                let carrier=plan.route().carrier_account_id.clone();
                self.ledger.ensure_transport_account()?;
                if fare>room || self.ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0)<fare{return Ok(());}
                let t=self.transport.reserve_freight(plan)?;
                if let Err(e)=self.ledger.transfer(&format!("transport:fare:{t}"),&payer,TRANSPORT_ACCOUNT,
                    fare,minute,"transport_fare",&format!("transport:{t}")){
                    self.transport.finish(t);return Err(e);
                }
                l.runs.push(Run{ticket:t,day,from:a.clone(),fare,carrier,landed:None});
                return Ok(());
            }
            ("unload",&l.center,&l.buyer,&l.dest)
        }else{("load",&l.origin,&l.maker,&l.source)};
        let Some(m)=self.funded_site_base(firm) else{return Ok(())};
        let d=m.district_id;
        if self.credit_center(m).ok().as_ref()!=Some(center) || !self.cutter_stop(&l.gov,stop)
            || self.jurisdiction_controller(d)!=Some(l.gov.as_str()) || self.supply_controller(d)!=Some(l.gov.as_str())
            || self.administration().get(d).is_none_or(|x|x.contested){return Ok(());}
        let Some(input)=local.get_mut(center) else{return Ok(())};
        let Some((station,days,fee,hours))=self.macro_economy.cutter_cart(center,day,input,d,0) else{return Ok(())};
        if station!=*stop || !self.macro_economy.yard_trial_hours(center,input,d,hours){return Ok(());}
        let Some(rate)=self.macro_economy.local[center].paid_sector_work(minute)[1].0.filter(|v|(1..=MAX_AMOUNT/32).contains(v)) else{return Ok(())};
        let Some(wage)=hours.checked_mul(rate) else{return Ok(())};
        let worker=self.ledger.opening_class_account(center,0)?;
        let batch=format!("{}:{tag}",l.id());
        self.ledger.ensure_transport_account()?;
        if fee>room-wage || self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
            || self.ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0)<fee
            || self.ledger.has_payment_batch(&batch) || self.ledger.retired_order(&batch){return Ok(());}
        let pay=format!("{batch}:pay");
        let cart=format!("{batch}:cart");
        let legs=[PaymentLeg{id:&pay,from:&payer,to:&worker,amount:wage,kind:"wage",reference:&batch},
            PaymentLeg{id:&cart,from:&payer,to:TRANSPORT_ACCOUNT,amount:fee,kind:"freight",reference:&batch}];
        self.ledger.batch_payment(&batch,&legs,minute,&BTreeMap::new())?;
        self.macro_economy.use_cutter_cart(center,input,d,hours);
        let w=Cart{day,days,fee,hours,rate};
        if tag=="load"{l.load=Some(w);}else{l.unload=Some(w);}
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn settle_cutters(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>,
        busy:&mut BTreeSet<String>)->io::Result<()>{
        if crate::calendar::date_at_day(day-1).0<1927{return Ok(());}
        self.technology_v2.alloy.cutters.signed.retain(|_,o|day-o.day<=TERM);
        let buyers:Vec<_>=self.technology_v2.alloy.delivered.keys().cloned().collect();
        for f in buyers{
            if let Some(mut l)=self.technology_v2.alloy.cutters.stock.get(&f).cloned(){
                if l.day>=day{continue;}
                self.move_pack(&mut l,day,local)?;
                let book=&mut self.technology_v2.alloy.cutters;
                if l.job.is_some(){
                    book.stock.remove(&f);
                    let key=l.id();
                    book.closed.insert(key.clone(),l);
                    self.cutter_contact(&key,day);
                }else{book.stock.insert(f,l);}
                continue;
            }
            if self.enterprises.industry_wear.get(&f).is_none_or(|w|w.loss_bp==0 && w.overdue_lines==0){continue;}
            let makers:Vec<_>=self.enterprises.industry_daily_batches.keys().filter(|k|!busy.contains(*k)
                && self.enterprises.lines.get(*k).is_some_and(|line|line.plant.recipe=="machine_works")).cloned().collect();
            for k in makers{
                let Some(b)=self.funded_site_base(&f) else{continue};
                let m=&self.enterprises.lines[&k].plant;
                let Some((p,n))=self.pack_quote(day,m,b,local) else{continue};
                let fare=if p.source==p.dest{0}else{
                    let Some(plan)=self.cutter_route(&p,&p.source,day) else{continue};
                    plan.fare_centimes()
                };
                if n>self.cut_room(&p,day)-fare{continue;}
                self.make_pack(&p,local.get_mut(&p.origin).unwrap())?;
                busy.insert(k);
                self.technology_v2.alloy.cutters.stock.insert(f,p);
                break;
            }
        }
        Ok(())
    }
}
