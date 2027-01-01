// Road crews serve registered damage and actual surface wear. Surveying the near bank
// never opens the link and cannot replace either drill shift or the kit.
use super::*;
use crate::transport::TransportMode;
const TECH:&str="mechanized_engineers";

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Corps {
    orders:BTreeMap<String,Job>,
    runs:BTreeMap<String,Job>,
    closed:BTreeMap<String,u32>,
}

impl Corps {
    pub(super) fn empty(&self)->bool {self.orders.is_empty() && self.runs.is_empty() && self.closed.is_empty()}
    pub(super) fn ordered(&self,slot:&str)->bool {self.orders.contains_key(slot)}
    pub(super) fn busy(&self,slot:&str,day:i64)->bool {self.runs.contains_key(&format!("engineers:{slot}:{day}"))}
    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_ {self.runs.keys().cloned()}
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    slot:String,crew:String,edge:String,day:i64,survey:bool,manual:bool,
    metres:i64,rate:i64,oil:i64,steel:i64,lumber:i64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    surface:Option<([i64;3],[i64;3])>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    damage:Option<i64>,
}

impl Job {
    fn id(&self)->String {format!("engineers:{}:{}",self.slot,self.day)}
    fn hours(&self)->i64 {(2*self.metres+7500+14999)/15000}
    fn fuel(&self)->i64 {(6*self.metres+9999)/10000}
    fn work(&self)->i64 {self.hours()+if self.survey {0} else {8}}
    fn total(&self)->Option<i64> {
        if !(1..=56_250).contains(&self.metres) || self.rate<=0 || self.oil<=0
            || self.survey && (self.steel!=0 || self.lumber!=0)
            || self.edge.starts_with("paid-road:")!=(self.surface.is_some() || self.damage.is_some())
            || self.damage.is_some_and(|d|!self.survey || d<0 || d>=self.day)
            || self.surface.is_some_and(|(q,p)|self.survey || self.steel!=0 || self.lumber!=0
                || q.into_iter().chain(p).any(|n|n<=0))
            || self.surface.is_none() && !self.survey && (self.steel<=0 || self.lumber<=0) {return None;}
        self.goods().into_iter().try_fold(self.rate.checked_mul(self.work())?,|n,(_,_,p)|n.checked_add(p))
            .filter(|n|*n<=MAX_AMOUNT)
    }
    fn key(&self)->String {
        let mut key=format!("motor:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",self.id(),self.crew,self.edge,self.survey,self.manual,
            self.metres,self.rate,self.oil,self.steel,self.lumber);
        if let Some(s)=self.surface{key.push_str(&format!(":{s:?}"));}
        if let Some(d)=self.damage{key.push_str(&format!(":bridge-hit:{d}"));}
        key
    }
    fn goods(&self)->Vec<(&'static str,i64,i64)> {
        let mut rows=vec![("kerosene",self.fuel(),self.oil)];
        if let Some((q,p))=self.surface {
            rows.extend([("lumber",q[0],p[0]),("machinery",q[1],p[1]),("cement",q[2],p[2])]);
        }else if !self.survey {rows.extend([("steel",500,self.steel),("lumber",650,self.lumber)]);}
        rows
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn engineer_surface_repairs(&self,edge:&str)->usize {
        self.armies.motors.engineers.runs.values().filter(|j|!j.survey && j.edge==edge).count()
    }
    pub(in crate::formal_bootstrap::army) fn motor_road_site(&self,owner:&str,station:&str)->Option<&str> {
        let b=&self.armies.motors;
        if !b.fleet.contains_key(&b.slot(owner,station)) {return None;}
        self.transport.outstanding_land_repairs().keys().find_map(|edge|{
            let e=self.transport.network().segment(edge)?;
            (e.mode==TransportMode::Road && !e.prototype_only && (e.from==station || e.to==station)
                && (!edge.starts_with("paid-road:") || self.road_crew_authorized(edge,owner)))
                .then_some(e.id.as_str())
        })
    }

    pub(in crate::formal_bootstrap) fn engineer_study_site(&self,owner:&str)->bool {
        let b=&self.armies.motors;
        if b.fleet.is_empty() || !self.technology_known_by(owner,"bridging_engineers",self.clock.current_day()) {return false;}
        let mut missing=None;
        if self.armies.units.iter().any(|(id,a)|{
            if a.government!=owner{return false;}
            let Some(from)=self.engineer_site(id,a) else{return false;};
            let Some(l)=self.drill_truck(owner,&b.slot(owner,from)) else{return false;};
            let net=self.transport.network();
            net.segments().any(|e|{
                if e.mode!=TransportMode::Road || e.prototype_only || !(e.from==from || e.to==from)
                    || !self.road_drill_authorized(&e.id,owner) || !net.availability(&e.id).is_some_and(|r|r.open){return false;}
                let Some((_,kit))=self.road_shift_materials(&e.id,self.clock.current_day()) else{return false;};
                let Some(road)=self.transport.road_metres(&e.id) else{return false;};
                let fuel=(6*((road+1)/2).min(5000)+9999)/10000;
                let mass=kit.into_iter().try_fold(fuel*1000,|m,(g,n)|m.checked_add(self.macro_economy.truck_payload_grams(g,n)?));
                mass.is_some_and(|n|n<=2_000_000)
                    && self.drill_budget(owner,&l.center,&[kit[0],kit[1],kit[2],("kerosene",fuel)],10)
            })
        }) {return true;}
        self.armies.units.iter().any(|(id,a)|a.government==owner && a.condition.engineers.is_some()
            && self.engineer_quote(id,self.clock.current_day()+1,
                missing.get_or_insert_with(||self.transport.outstanding_land_repairs())).is_some())
    }

    fn job_site(&self,j:&Job)->Option<&Load> {
        Some(&self.armies.motors.fleet.get(&j.slot)?.purchase.load)
    }

    // There is no geolocated span inside a segment. Price the approach
    // from its registered end up to half its length or one 5 km cell.
    fn approach(&self,station:&str,edge:&str)->Option<([f64;2],[f64;2])> {
        let e=self.transport.network().segment(edge)?;
        let other=if e.from==station {&e.to} else if e.to==station {&e.from} else {return None};
        let p=self.place_coordinates(station)?;
        let q=self.place_coordinates(other)?;
        Some((p,march_leg(p,q,(ground_distance_metres(p,q)/2.).min(MARCH_LEG_METRES as f64)).0))
    }

    fn engineer_job(&self,id:&str,day:i64,missing:&BTreeMap<String,u32>)->Option<Job> {
        if !self.technology_known_by(&self.armies.units.get(id)?.government,TECH,day-1) {return None;}
        self.engineer_quote(id,day,missing)
    }

    fn engineer_quote(&self,id:&str,day:i64,missing:&BTreeMap<String,u32>)->Option<Job> {
        let a=self.armies.units.get(id)?;
        let owner=&a.government;
        let (edge,survey)=self.engineer_shift(id,day)?;
        let station=self.engineer_site(id,a)?;
        let damage=if edge.starts_with("paid-road:") && survey {
            let d=self.bridge_damage_day(edge)?;
            if d>=day || !self.transport.paid_bridge_out(edge) || self.org_registry.allocation.stopped(owner,"kerosene")
                || self.org_registry.allocation.stopped(edge,"kerosene") {return None;}
            Some(d)
        }else{
            if edge.starts_with("paid-road:") && !self.road_crew_authorized(edge,owner){return None;}
            None
        };
        let b=&self.armies.motors;
        let slot=b.slot(owner,station);
        let v=b.fleet.get(&slot)?;
        let l=&v.purchase.load;
        let manual=self.player_directs(owner);
        if l.owner!=*owner || l.station!=station || self.supply_controller(l.site)!=Some(owner)
            || self.fiscal_district_owner(l.site)!=Some(owner) || self.military_pay_overdue(owner)
            || !self.public_works_authorized(owner,manual.then_some(self.player.as_str()))
            || self.org_registry.allocation.stopped(owner,"consumables") || self.military_refuses_orders(id)
            || b.held.contains_key(&slot) || b.permit(owner,station).is_some() || b.towing.ordered(&slot)
            || b.towing.ran(&slot,day) || b.engineers.busy(&slot,day)
            || b.rescue.occupied(&slot,day)
            || missing.get(edge).copied().unwrap_or(0)==0
            || !manual && self.fiscal_standing(owner).is_some_and(|s|s.under_pressure) {return None;}
        let net=self.transport.network();
        let e=net.segment(edge)?;
        if !survey && e.mode!=TransportMode::Road || e.prototype_only
            || [&e.from,&e.to].into_iter().any(|s|net.node(s).is_none() ||
                self.administrative_opening.station_district(net,s).is_none_or(|d|self.supply_controller(d)!=Some(owner)))
            {return None;}
        let (p,q)=if damage.is_some(){(self.place_coordinates(station)?,self.bridge_survey_target(edge,owner,station)?)}
            else{self.approach(station,edge)?};
        let metres=self.tow_path(owner,p,q)?;
        let node=self.macro_economy.local.get(&l.center)?;
        let rate=node.paid_sector_work(day*MINUTES_PER_DAY)[1].0?;
        let mut j=Job{day,slot,crew:id.into(),edge:edge.into(),survey,metres,rate,manual,oil:0,steel:0,lumber:0,surface:None,damage};
        let cost=|g,n|self.macro_economy.construction_input_quote(&node.unit,&l.center,g,n).ok();
        j.oil=cost("kerosene",j.fuel())?;
        if !survey && edge.starts_with("paid-road:") {
            let (_,kit)=self.road_shift_materials(edge,day-1)?;
            let [wood,tools,cement]=kit.map(|(g,n)|cost(g,n));
            let mass=kit.into_iter().try_fold(j.fuel()*1000,|m,(g,n)|m.checked_add(self.macro_economy.truck_payload_grams(g,n)?))?;
            if mass>2_000_000 {return None;}
            j.surface=Some((kit.map(|x|x.1),[wood?,tools?,cement?]));
        }else if !survey {j.steel=cost("steel",500)?;j.lumber=cost("lumber",650)?;}
        let total=j.total()?;
        let t=self.ledger.default_account(owner)?;
        let free=i128::from(self.discretionary_cash(owner))-i128::from(self.wages.unpaid_for(t.account_id));
        if total>t.available || i128::from(total)>free/if manual {1} else {10}
            || self.ledger.has_payment_batch(&j.id()) || self.ledger.retired_order(&j.id()) {return None;}
        Some(j)
    }

    pub(in crate::formal_bootstrap) fn settle_motor_engineers(&mut self,day:i64,minute:i64,
        local:&mut BTreeMap<String,LocalInputs>)->io::Result<bool> {
        if self.armies.motors.fleet.is_empty() {return Ok(false);}
        self.close_engineer_runs();
        let mut missing=self.transport.outstanding_land_repairs();
        let mut changed=false;
        let crews=self.armies.units.iter().filter(|(_,a)|a.condition.engineers.is_some())
            .map(|(id,_)|id.clone()).collect::<Vec<_>>();
        for crew in crews {
            let Some(j)=self.engineer_job(&crew,day,&missing) else {continue};
            if j.manual && self.armies.motors.engineers.orders.get(&j.slot).is_none_or(|s|s.key()!=j.key()) {continue;}
            let l=self.job_site(&j).unwrap();
            let owner=l.owner.clone();
            let center=l.center.clone();
            let site=l.site;
            let node=&self.macro_economy.local[&center];
            let unit=node.unit.clone();
            let market=self.macro_economy.markets()[&unit].id.clone();
            let seller=Ledger::market_account_id(&market);
            let Ok(worker)=self.ledger.opening_class_account(&center,0) else {continue};
            let wage=j.rate*j.work();
            let goods=j.total().unwrap()-wage;
            let Some(input)=local.get_mut(&center) else {continue};
            if (input.classes[0]*input.people).floor()<if j.survey {1.} else {2.}
                || self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
                || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<goods
                || MAX_AMOUNT-node.receipts_due<goods {continue;}
            let batch=j.id();
            let lots=j.goods();
            let ids=lots.iter().map(|(g,_,_)|format!("{batch}:{g}")).collect::<Vec<_>>();
            let wage_id=format!("{batch}:wage");
            if ids.iter().chain([&wage_id]).any(|k|self.ledger.payment(k).is_some()) {continue;}
            if !self.macro_economy.reserve_motor_hours(&center,day,input,site,j.work()) {continue;}
            if let Err(e)=self.review_budget_bill(&owner,Bill::Army(6)) {
                input.hours+=j.work() as f64;
                *input.resources.district_budget(site).unwrap()+=j.work() as f64;
                if is_veto(&e) {continue;}
                return Err(e);
            }
            let payer=self.ledger.treasury_account(&owner)?;
            let key=j.key();
            let mut legs=lots.iter().enumerate().map(|(i,(g,_,n))|PaymentLeg{
                id:&ids[i],from:&payer,to:&seller,amount:*n,kind:"goods",reference:g}).collect::<Vec<_>>();
            legs.push(PaymentLeg{id:&wage_id,from:&payer,to:&worker,amount:wage,kind:"wage",reference:&key});
            let inputs=lots.iter().map(|&(g,n,_)|(g,n)).collect::<Vec<_>>();
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&unit,&center,&inputs,|prices|{
                if !prices.iter().copied().eq(lots.iter().map(|x|x.2)) {return Err(invalid("工兵车辆报价已变化"));}
                ledger.with_market_seller(&market,|book|book.batch_payment(&batch,&legs,minute,&BTreeMap::new()))
            })?;
            if !j.survey {
                self.transport.complete_land_repair(&j.edge,1);
                *missing.get_mut(&j.edge).unwrap()-=1;
                changed=true;
            }
            self.armies.motors.engineers.runs.insert(batch,j);
        }
        self.armies.motors.engineers.orders.retain(|_,s|s.day>day);
        Ok(changed)
    }
}

impl InitialWorld {
    fn close_engineer_runs(&mut self) {
        let mut latest=BTreeMap::new();
        let mut keep=BTreeSet::new();
        for (k,j) in &self.armies.motors.engineers.runs {
            let last=latest.entry(j.slot.clone()).or_insert(0);
            *last=(*last).max(j.day);
            if j.manual || j.edge.starts_with("paid-road:") || j.survey && self.live_motor_survey(&j.crew,&j.edge,j.day)
                || !self.ledger.before_window((j.day+1)*MINUTES_PER_DAY-1)
                || ["wage","steel","lumber","kerosene"].iter().any(|p|self.ledger.disputed(&format!("{k}:{p}"))) {
                keep.insert(k.clone());
            }
        }
        let corps=&mut self.armies.motors.engineers;
        corps.runs.retain(|k,j|{
            if keep.contains(k) || latest[&j.slot]==j.day {return true;}
            *corps.closed.entry(j.slot.clone()).or_default()+=1;
            false
        });
    }

    pub(in crate::formal_bootstrap::army) fn survey_completed(&self,owner:&str,station:&str,
        crew:&str,edge:&str,day:i64)->bool {
        let b=&self.armies.motors;
        let slot=b.slot(owner,station);
        b.engineers.runs.get(&format!("engineers:{slot}:{day}")).is_some_and(|j|j.survey
            && j.crew==crew && j.edge==edge && j.day==day && self.job_paid(j))
    }

    fn job_paid(&self,j:&Job)->bool {
        let Some(l)=self.job_site(j) else {return false};
        if j.total().is_none() || !self.ledger.has_payment_batch(&j.id()) {return false;}
        let Some(node)=self.macro_economy.local.get(&l.center) else {return false};
        let seller=Ledger::market_account_id(&self.macro_economy.markets()[&node.unit].id);
        let payer=format!("account:treasury:{}",l.owner);
        let Ok(worker)=self.ledger.opening_class_account(&l.center,0) else {return false};
        let paid=|part:&str,to:&str,n:i64,kind:&str,reference:&str|{
            let k=format!("{}:{part}",j.id());
            self.ledger.payment_minute(&k).is_some_and(|m|m/MINUTES_PER_DAY==j.day)
                && self.ledger.has_payment(&k,&payer,to,n,kind,reference)
        };
        paid("wage",&worker,j.work()*j.rate,"wage",&j.key())
            && j.goods().iter().all(|&(g,_,n)|paid(g,&seller,n,"goods",g))
    }

    pub(super) fn validate_motor_engineers(&self)->io::Result<()> {
        let b=&self.armies.motors;
        let corps=&b.engineers;
        let day=self.clock.current_day();
        if corps.closed.iter().any(|(slot,&n)|!b.fleet.contains_key(slot) || i64::from(n)>day) {
            return Err(invalid("工兵车辆归总趟数无效"));
        }
        let mut crews=BTreeSet::new();
        for (paid,entries) in [(false,&corps.orders),(true,&corps.runs)] {
            for (key,j) in entries {
                let Some(l)=self.job_site(j) else {return Err(invalid("工兵车辆无购入记录"))};
                let v=&b.fleet[&j.slot];
                let Some((p,q))=self.approach(&l.station,&j.edge) else {return Err(invalid("工兵车辆区段无效"))};
                if j.total().is_none() || j.crew.is_empty() || j.day<=i64::from(v.purchase.day) || j.day>day+1
                    || j.surface.is_some_and(|(q,_)|self.road_shift_materials(&j.edge,j.day-1)
                        .is_none_or(|(_,kit)|kit.map(|x|x.1)!=q))
                    || self.transport.network().segment(&j.edge).is_none_or(|e|e.prototype_only
                        || e.mode!=TransportMode::Road && (!j.survey || e.mode!=TransportMode::Rail))
                    || j.damage.is_none() && j.metres!=ground_distance_metres(p,q).ceil() as i64
                    || !self.technology_known_by(&l.owner,TECH,j.day-1)
                    || !crews.insert((&j.crew,j.day)) || b.towing.ran(&j.slot,j.day)
                    || v.trips().any(|r|i64::from(r.day)==j.day)
                    || paid && (j.day>day || *key!=j.id() || !self.job_paid(j))
                    || !paid && (j.day!=day+1 || !j.manual || *key!=j.slot || b.held.contains_key(key)
                        || b.towing.ordered(key) || self.ledger.has_payment_batch(&j.id()))
                {return Err(invalid("工兵派车与工班、器材或付款不符"));}
            }
        }
        Ok(())
    }

    // Army receipts load before the finance book. Verify the exact lost
    // span after its paid acceptance and past damage events are available.
    pub(in crate::formal_bootstrap) fn validate_engineer_road_jobs(&self)->io::Result<()> {
        self.validate_bridge_departures()?;
        let corps=&self.armies.motors.engineers;
        let bad=||invalid("军桥勘测里程、桥损日期或站点不符");
        for (paid,entries) in [(true,&corps.runs),(false,&corps.orders)] {
            for j in entries.values(){
                let Some(d)=j.damage else{continue;};
                let l=self.job_site(j).ok_or_else(bad)?;
                let end=self.bridge_survey_record(&j.edge,&l.owner,&l.station,d,if paid {j.day}else{j.day-1}).ok_or_else(bad)?;
                let start=self.place_coordinates(&l.station).ok_or_else(bad)?;
                if j.metres!=ground_distance_metres(start,end).ceil() as i64{return Err(bad());}
            }
        }
        Ok(())
    }

    pub(super) fn engineer_choices(&self,owner:&str)->Vec<(String,String)> {
        let mut out=Vec::new();
        let corps=&self.armies.motors.engineers;
        let describe=|j:&Job|format!("{} · {} · {} · 单程{}米 · 煤油{}千克 · 司机{}小时 · 合计{}",
            j.crew,j.edge,if let Some(([wood,tools,cement],_))=j.surface {
                format!("抢修路面1位 · 木{wood}千克、机械{tools}千分组、水泥{cement}千克 · 技工8小时")
            } else if let Some(d)=j.damage {format!("第{d}日断桥近岸实勘，仅供步行增援")}
            else if j.survey {"临时桥接近段勘测".into()} else {"抢修道路1位 · 钢500千克 · 木材650千克 · 技工8小时".into()},
            j.metres,j.fuel(),j.hours(),self.organization_currency(owner).amount(j.total().unwrap()));
        for j in corps.orders.values().filter(|j|self.job_site(j).is_some_and(|l|l.owner==owner)) {
            out.push((format!("motor:engineer-cancel:{}",j.key()),format!("撤回工兵车单 · {}",describe(j))));
        }
        for j in corps.runs.values().filter(|j|self.job_site(j).is_some_and(|l|l.owner==owner)) {
            out.push((String::new(),format!("第{}日 · {}",j.day,describe(j))));
        }
        if !self.technology_known_by(owner,TECH,self.clock.current_day()) {return out;}
        let missing=self.transport.outstanding_land_repairs();
        for (id,a) in &self.armies.units {
            if a.government!=owner || a.condition.engineers.is_none() {continue;}
            let Some(j)=self.engineer_job(id,self.clock.current_day()+1,&missing) else {continue};
            if !corps.ordered(&j.slot) {
                out.push((j.key(),format!("次日派工兵车一趟 · 原报价有效 · {}",describe(&j))));
            }
        }
        out
    }

    pub(super) fn sign_engineer(&mut self,owner:&str,key:&str)->io::Result<()> {
        if key.starts_with("motor:engineer-cancel:") {
            self.armies.motors.engineers.orders.retain(|_,s|format!("motor:engineer-cancel:{}",s.key())!=key);
            return Ok(());
        }
        let missing=self.transport.outstanding_land_repairs();
        for (id,a) in &self.armies.units {
            if a.government!=owner || a.condition.engineers.is_none() {continue;}
            if let Some(j)=self.engineer_job(id,self.clock.current_day()+1,&missing).filter(|j|j.key()==key) {
                self.armies.motors.engineers.orders.insert(j.slot.clone(),j);
                return Ok(());
            }
        }
        Err(invalid("工兵车报价已变化"))
    }

    pub(super) fn engineer_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has(TECH) {return;}
        let corps=&self.armies.motors.engineers;
        for j in corps.orders.values().filter(|j|self.job_site(j).is_some_and(|l|l.owner==owner)) {
            out.signed(TECH,j.day-1,&j.edge,"工兵车辆调度");
        }
        for j in corps.runs.values().filter(|j|self.job_site(j).is_some_and(|l|l.owner==owner)) {
            if self.job_paid(j) && !self.ledger.disputed(&format!("{}:wage",j.id())) {
                out.used(TECH,j.day,&j.edge,1,if j.survey {"次桥头勘测"} else {"个道路通行位"});
            }
        }
    }
}
