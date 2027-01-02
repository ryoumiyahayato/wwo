use super::*;

fn watch_budget(mission:&Mission,directed:bool,ordered:bool,cash:i128)->Option<i128>{
    if ordered{return directed.then_some(cash);}
    // Only the existing survey sequence and its trainer work can be paid
    // without a command in a directed government.
    if directed && !matches!(mission,Mission::Survey(..)|Mission::Convert|Mission::Overhaul|Mission::RepairTrainer){
        return None;
    }
    Some(cash/28)
}

#[test]
fn flight_autonomy_watch_limits_and_cancelled_day()->io::Result<()>{
    let patrol=Mission::Watch{army:"unit".into(),station:"station".into(),point:[0.;2],km:5};
    assert_eq!(watch_budget(&patrol,true,false,2800),None);
    assert_eq!(watch_budget(&patrol,false,false,2800),Some(100));
    assert_eq!(watch_budget(&patrol,true,true,2800),Some(2800));
    assert_eq!(watch_budget(&patrol,false,true,2800),None);
    assert_eq!(watch_budget(&Mission::Overhaul,true,false,2800),Some(100));
    let mut section:AirSection=serde_json::from_str("{}")?;
    assert!(section.empty());
    section.cancelled.insert("owner".into(),42);
    assert!(!section.empty());
    let restored:AirSection=serde_json::from_value(serde_json::to_value(&section)?)?;
    assert_eq!(restored.cancelled.get("owner"),Some(&42));
    Ok(())
}

impl Entry{
    fn reference(&self)->String{
        let mut text=format!("watch:{:?}:{:?}",self.job,self.order.as_ref().map(|p|(&p.signer,p.limit)));
        if let Some(e)=&self.engine{text+=&format!(":{}:{:?}",e.source,e.permit);}
        text
    }
}
impl InitialWorld{
    pub(super) fn air_watch_quote(&self,j:Job)->Option<Entry>{
        self.watch_materials(j,false)
    }
    fn watch_materials(&self,j:Job,live:bool)->Option<Entry>{
        let m=&self.macro_economy;
        let b=j.workplace();
        let row=m.local.get(&b.center)?;
        if m.markets().get(&row.unit)?.id!=b.market{return None;}
        let rate=row.paid_sector_work(j.day*DAY)[1].0.filter(|n|(1..=1_000_000).contains(n))?;
        let mut prices=Vec::new();
        for (g,n) in j.lots(){
            if self.org_registry.allocation.stopped(&j.owner,g){return None;}
            if live && g=="electricity_service" && (!self.local_utility_shift(&b.center,j.day) || m.public_kwh(&b.center)<n){return None;}
            prices.push(if j.engine() && g=="machinery" || !live && g=="electricity_service"{m.factory_service_budget_quote(&b.center,&[(g,n)])?}
                else{m.construction_input_quote(&row.unit,&b.center,g,n).ok()?});
        }
        let oil=if b.petrol && j.fuel()>0{
            if self.org_registry.allocation.stopped(&j.owner,"gasoline"){return None;}
            let (a,n)=self.petrol_quote(&b.center,j.fuel())?;
            let r=self.petrol_reference(&a,j.fuel())?;
            Some((a,r,n))
        }else{None};
        drop(b);
        let leg=(j.fuel()>0 && !j.network()).then_some(sortie::Leg::Booked);
        let cruise=j.group().map(|_|deck::Cruise::default());
        let q=Entry{job:j,cruise,rate,prices,oil,order:None,sight:None,plates:None,brief:None,leg,sent:false,request:None,
            fire:None,recalled:None,engine:None,challenge:None,intercepted:None,release:None,stand_down:None,screened:None,
            alert:None,signal:None,sea_report:None,loaded:false,patches:BTreeSet::new(),patched:false};
        q.cost()?;
        Some(q)
    }
    fn air_watch_authority(&self,r:&Entry)->bool{
        let Some(cost)=r.cost() else{return false;};
        let j=&r.job;
        let o=&j.owner;
        let directed=self.player_directs(o);
        let Some(a)=self.ledger.default_account(o) else{return false;};
        let cash=i128::from(self.discretionary_cash(o))-i128::from(self.wages.unpaid_for(a.account_id));
        if a.available<cost || watch_budget(&j.mission,directed,r.order.is_some(),cash).is_none_or(|cap|i128::from(cost)>cap)
            || self.military_pay_overdue(o) || !j.qualified(self)
            || !self.public_works_authorized(o,directed.then_some(self.player.as_str())){return false;}
        if let Some(p)=&r.order{
            return directed && p.signer==self.player && p.limit>=cost && p.job==*j;
        }
        if (!directed && self.government_cabinet(o).is_some_and(|g|g.leader.as_ref()==Some(&self.player)))
            || !self.fiscal_standing(o).is_some_and(|f|!f.under_pressure){return false;}
        // One patrol per week while mobilised. A quiet sector does not
        // generate a daily bill. Do not inspect hidden enemy movements.
        j.target().is_none() || !self.armies.air.logs.get(&j.base.trainer).is_some_and(|log|log.iter().rev()
            .find(|v|v.job.target().is_some()).is_some_and(|v|j.day-v.job.day<7))
    }

    pub(in crate::formal_bootstrap) fn military_pool_booked(&self,pool:&str)->bool{
        self.armies.air.held.iter().any(|e|e.job.crew_pool()==pool)
    }
    pub(in crate::formal_bootstrap) fn air_watch_workers(&self,certified:bool)->impl Iterator<Item=&String>{
        self.armies.air.held.iter().flat_map(move|e|{
            let [a,b,c,_]=e.job.crew();
            std::iter::repeat(e.job.crew_pool()).take((if certified{b+c}else{a}) as usize)
        })
    }
    pub(in crate::formal_bootstrap) fn reserve_air_watches(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>){
        self.armies.air.marches.clear();
        self.expire_engine_offers(day);
        let orders=std::mem::take(&mut self.armies.air.orders);
        let cancelled=std::mem::take(&mut self.armies.air.cancelled);
        if crate::calendar::date_at_day(day-1).0<1911{return;}
        let mut states=orders.keys().cloned().collect::<BTreeSet<_>>();
        for g in self.government_roster(){
            let o=&g.identity.id;
            if cancelled.get(o)!=Some(&day) && self.technology_known_by(o,"military_aviation",day-1){
                states.insert(o.clone());
            }
        }
        for o in states{
            for j in self.air_jobs(&o,day,orders.contains_key(&o)){
                let Some(mut r)=self.air_watch_quote(j) else{continue;};
                r.order=orders.get(&o).cloned();
                let b=r.job.workplace();
                if !self.air_watch_authority(&r) || self.radio_shifts().any(|p|p==&b.pool)
                    || self.armies.air.held.iter().any(|s|s.job.workplace().pool==b.pool || s.job.workplace().center==b.center){continue;}
                let Some(i)=local.get_mut(&b.center) else{continue;};
                let [a,g,c,_]=r.job.crew();
                let h=r.job.hours() as f64;
                if i.resources.combine_drivers.contains(&b.pool) || !(i.people*i.classes[0]>=(a+g+c) as f64)
                    || !i.hours.is_finite() || i.hours<h{continue;}
                let Some(left)=i.resources.district_budget(b.d).filter(|v|v.is_finite() && **v>=h) else{continue;};
                *left-=h;
                i.hours-=h;
                drop(b);
                self.armies.air.held.push(r);
                break;
            }
        }
    }

    pub(in crate::formal_bootstrap) fn settle_air_watches(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>,
        used:&mut BTreeSet<String>)->io::Result<()>{
        for hold in std::mem::take(&mut self.armies.air.held){
            let b=hold.job.workplace();
            let i=local.get_mut(&b.center).ok_or_else(||invalid("军航工班市场缺失"))?;
            if (!hold.job.engine() || !used.contains(&b.works)) && !i.resources.combine_drivers.contains(&b.pool)
                && self.air_jobs(&hold.job.owner,day,hold.order.is_some()).contains(&hold.job) && self.pay_air_watch(&hold)?{
                if hold.job.engine(){used.insert(b.works.clone());}
                continue;
            }
            let h=hold.job.hours() as f64;
            i.hours+=h;
            *i.resources.district_budget(b.d).ok_or_else(||invalid("军航工班辖区缺失"))?+=h;
        }
        Ok(())
    }

    fn pay_air_watch(&mut self,hold:&Entry)->io::Result<bool>{
        let Some(mut r)=self.watch_materials(hold.job.clone(),true) else{return Ok(false);};
        r.order=hold.order.clone();
        if r.job.engine(){
            let Some(e)=self.engine_issue(&r.job) else{return Ok(false);};
            r.engine=Some(e);
        }
        if r.cost()>hold.cost() || !self.air_watch_authority(&r)
            || r.ids().any(|k|self.ledger.retired_order(&k) || self.ledger.has_payment_batch(&k)
                || self.ledger.payment(&k).is_some()){return Ok(false);}
        let j=&r.job;
        let b=j.workplace();
        let pair=if let Some((cv,s))=j.group(){
            let Some(orders)=j.sailing(self) else{return Ok(false);};
            Some((cv,s,orders))
        }else{None};
        let payer=self.ledger.treasury_account(&j.owner)?;
        let Ok(worker)=self.ledger.opening_class_account(&b.center,0) else{return Ok(false);};
        let seller=Ledger::market_account_id(&b.market);
        let wage=r.rate*j.paid_hours();
        let gross=r.prices.iter().sum::<i64>();
        let node=&self.macro_economy.local[&b.center];
        let unit=node.unit.clone();
        if node.receipts_due>MAX_AMOUNT-gross || self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<gross
            || r.oil.as_ref().is_some_and(|(a,_,v)|self.ledger.room_for_receipt(a).unwrap_or(0)<*v){return Ok(false);}
        let lots=j.lots();
        let batch=j.batch();
        let ids=(0..lots.len()).map(|i|format!("{batch}:{i}")).collect::<Vec<_>>();
        let pay=format!("{batch}:pay");
        let oil=format!("{batch}:oil");
        let reference=r.reference();
        let mut legs=vec![PaymentLeg{id:&pay,from:&payer,to:&worker,amount:wage,kind:"wage",reference:&reference}];
        for (i,(g,_)) in lots.iter().enumerate(){
            legs.push(PaymentLeg{id:&ids[i],from:&payer,to:&seller,amount:r.prices[i],kind:"goods",reference:g});
        }
        if let Some((a,s,n))=&r.oil{
            legs.push(PaymentLeg{id:&oil,from:&payer,to:a,amount:*n,kind:"goods",reference:s});
        }
        if let Err(e)=self.review_budget_bill(&j.owner,Bill::Army((j.paid_hours() as u64).div_ceil(8))){
            return if is_veto(&e){Ok(false)}else{Err(e)};
        }
        let l=&mut self.ledger;
        let spot=|g:&str|!j.engine() || g!="machinery";
        let stock=lots.iter().copied().filter(|(g,_)|spot(g)).collect::<Vec<_>>();
        self.macro_economy.purchase_construction_inputs(&unit,&b.center,&stock,|invoice|{
            if !invoice.iter().eq(lots.iter().zip(&r.prices).filter(|((g,_),_)|spot(g)).map(|(_,v)|v)){
                return Err(invalid("军机材料报价已变"));
            }
            l.with_market_seller(&b.market,|l|l.batch_payment(&batch,&legs,j.day*DAY,&BTreeMap::new()))
        })?;
        if let Some((a,_,_))=&r.oil{self.collect_petrol(&b.center,j.fuel(),a,&oil);}
        if r.engine.is_some(){self.deliver_engine(&r);}
        if let Some((cv,s,orders))=pair{self.launch_group(cv,s,orders);}
        let log=self.armies.air.logs.entry(b.trainer.clone()).or_default();
        drop(b);
        if matches!(j.mission,Mission::Survey(survey::Phase::Interpret,_)){
            r.brief=survey::Brief::issue(log);
        }
        log.push(r);
        Ok(true)
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn watch_receipts(&self)->impl Iterator<Item=String>+'_{
        self.armies.air.receipts()
    }
    pub(in crate::formal_bootstrap) fn watch_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        self.photo_adoption(o,out);
        self.support_adoption(o,out);
        self.battery_adoption(o,out);
        self.fighter_adoption(o,out);
        self.bomber_adoption(o,out);
        self.close_adoption(o,out);
        self.escort_adoption(o,out);
        self.radar_adoption(o,out);
        self.board_adoption(o,out);
        self.net_adoption(o,out);
        self.vector_adoption(o,out);
        self.maritime_adoption(o,out);
        self.float_adoption(o,out);
        self.deck_adoption(o,out);
        if !out.has(RECON){return;}
        if let Some(p)=self.armies.air.orders.get(o).filter(|p|!matches!(p.job.mission,Mission::Survey(..)|Mission::Receiver|Mission::Battery(_)|Mission::Fighter(_)|Mission::Bomber(_)|Mission::Radar(_)|Mission::Board(_)|Mission::Maritime(_)|Mission::Float(_)|Mission::Deck(_))
            && self.technology_known_by(o,RECON,p.job.day-1)){
            out.signed(RECON,p.job.day-1,&p.job.base.center,p.job.label());
        }
        for log in self.armies.air.logs.values(){
            for r in log{
                let j=&r.job;
                if j.owner!=o || !r.clear(self){break;}
                match j.mission{
                    Mission::Convert if self.technology_known_by(o,RECON,j.day-1)=>out.installed(RECON,j.day,&j.base.center,j.label()),
                    Mission::Watch{..}|Mission::Support(_)|Mission::Board(circuit::Work::Relay(_)) if !r.stopped() && r.returned() && self.clock.snapshot().total_minutes>=j.day*DAY+720=>
                        out.used(RECON,j.day,&j.base.center,1,"次返航巡察"),
                    _=>{}
                }
            }
        }
    }
    pub(in crate::formal_bootstrap) fn validate_air_watches(&self)->io::Result<()>{
        let now=self.clock.current_day();
        let bad=||invalid("军校试飞机改装、值勤、检修或交接票不符");
        if !self.valid_deck_slots(){return Err(bad());}
        let valid=|j:&Job|self.paid_air_base(&j.owner,&j.base.works,j.day).as_ref()==Some(&j.base)
            && j.qualified(self);
        let mut shifts=BTreeSet::new();
        let mut sites=BTreeSet::new();
        let mut active=false;
        for (trainer,log) in &self.armies.air.logs{
            if log.is_empty(){return Err(bad());}
            let mut previous=0;
            let mut used=0;
            for (index,r) in log.iter().enumerate(){
                let j=&r.job;
                let b=j.workplace();
                if j.day<=previous || j.day>now || &b.trainer!=trainer || !valid(j)
                    || !shifts.insert((&j.owner,j.day)) || !sites.insert((b.center.clone(),j.day))
                    || !r.valid_sight(self,self.clock.snapshot().total_minutes)
                    || !r.valid_stop(self.clock.snapshot().total_minutes) || !r.valid_leg(self.clock.snapshot().total_minutes)
                    || !r.valid_request(&log[..index],self.clock.snapshot().total_minutes)
                    || !r.valid_battery(self,&log[..index],self.clock.snapshot().total_minutes)
                    || !r.valid_fighter(self,&log[..index],self.clock.snapshot().total_minutes)
                    || !r.valid_bomber(self,&log[..index],self.clock.snapshot().total_minutes)
                    || !r.close_valid(&log[..index])
                    || !r.valid_screen(self,&log[..index])
                    || !r.valid_radar(self,&log[..index],self.clock.snapshot().total_minutes)
                    || !r.valid_board(&log[..index])
                    || !r.valid_signal(self,self.clock.snapshot().total_minutes)
                    || !r.valid_float(self,&log[..index],self.clock.snapshot().total_minutes)
                    || !r.valid_deck(self,&log[..index],self.clock.snapshot().total_minutes)
                    || !r.valid_cruise(self,now)
                    || !r.valid_net(self,&log[..index],self.clock.snapshot().total_minutes)
                    || !r.guide_valid(&log[..index])
                    || !r.valid_survey(self,&log[..index]){return Err(bad());}
                match j.mission{
                    Mission::Battery(_)|Mission::Fighter(_)|Mission::Bomber(_)|Mission::Float(_)|Mission::Deck(_)|Mission::RepairTrainer|Mission::Radar(_)=>{},
                    Mission::Board(circuit::Work::Fit(_)|circuit::Work::Proof(_))=>{},
                    Mission::Convert if !battery::converted(&log[..index])=>{},
                    Mission::Overhaul if used==3=>used=0,
                    Mission::Receiver if battery::converted(&log[..index]) && !support::equipped(&log[..index])=>{},
                    Mission::Maritime(_) if battery::converted(&log[..index]) && used<3=>{if r.flew(){used+=1;}},
                    Mission::Watch{..}|Mission::Support(_)|Mission::Board(circuit::Work::Relay(_)) if battery::converted(&log[..index]) && used<3=>{
                        if matches!(&j.mission,Mission::Support(q) if q.radio && !self.support_set_record(&q.army,&j.owner,j.day)){
                            return Err(bad());
                        }
                        if r.flew(){used+=1;}
                        active|=j.day==now;
                    },
                    Mission::Survey(survey::Phase::Expose,_) if used<3=>{if r.flew(){used+=1;}},
                    Mission::Survey(p,_) if p!=survey::Phase::Expose=>{},
                    _=>return Err(bad()),
                }
                previous=r.next_allowed_day(now);
                let cost=r.cost().ok_or_else(bad)?;
                if r.order.as_ref().is_some_and(|p|p.signer.is_empty() || p.job!=*j || !(cost..=MAX_AMOUNT).contains(&p.limit)){
                    return Err(bad());
                }
                let payer=format!("account:treasury:{}",j.owner);
                let worker=self.ledger.opening_class_account(&b.center,0)?;
                let seller=Ledger::market_account_id(&b.market);
                let batch=j.batch();
                let pay=format!("{batch}:pay");
                if !self.ledger.has_payment_batch(&batch) || self.ledger.payment_minute(&pay)!=Some(j.day*DAY)
                    || !self.ledger.has_payment(&pay,&payer,&worker,j.paid_hours()*r.rate,"wage",&r.reference())
                    || j.lots().iter().zip(&r.prices).enumerate().any(|(i,((g,_),&n))|{
                        let key=format!("{batch}:{i}");
                        self.ledger.payment_minute(&key)!=Some(j.day*DAY) || !self.ledger.has_payment(&key,&payer,&seller,n,"goods",g)
                    }){return Err(bad());}
                let oil=format!("{batch}:oil");
                if r.oil.as_ref().is_some_and(|(a,s,n)|self.ledger.payment_minute(&oil)!=Some(j.day*DAY)
                    || !self.ledger.has_payment(&oil,&payer,a,*n,"goods",s)
                    || !self.valid_petrol_delivery(&b.center,j.fuel(),a,&oil,s)){return Err(bad());}
            }
        }
        for (o,&day) in &self.armies.air.cancelled{
            if day!=now+1 || self.armies.air.orders.contains_key(o) || self.political_organization(o).is_none()
                || !self.technology_known_by(o,"military_aviation",now){return Err(bad());}
        }
        for (o,p) in &self.armies.air.orders{
            let j=&p.job;
            if j.day!=now+1 || &j.owner!=o || p.signer.is_empty() || !valid(j) || !(1..=MAX_AMOUNT).contains(&p.limit)
                || matches!(&j.mission,Mission::Watch{army,station,point,km} if !self.armies.units.contains_key(army)
                    || self.place_coordinates(station)!=Some(*point) || sortie::range(&j.base,*point)!=Some(*km)){return Err(bad());}
        }
        if self.armies.air.marches.iter().any(|(id,p)|!active || !self.armies.units.contains_key(id)
            || !(-180. ..=180.).contains(&p[0]) || !(-90. ..=90.).contains(&p[1])){return Err(bad());}
        Ok(())
    }
}
