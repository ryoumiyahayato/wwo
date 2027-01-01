// Separate from construction. Each approved shift repairs one lost slot.
use super::*;

#[derive(Default,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Maintenance {
    signed:BTreeMap<String,Permit>,
    receipts:BTreeMap<String,Vec<Repair>>,
}
#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Permit {owner:String,issued:i64,at:usize,limit:i64,grade:u8}
#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Repair {
    owner:String,center:String,market:String,at:usize,day:i64,
    grade:u8,wages:i64,goods:[i64;3],permit:Option<Permit>,
}
impl Repair {
    fn amount(&self)->Option<i64> {
        if self.wages<=0 || self.wages%8!=0 || self.goods.iter().any(|&v|v<=0){return None;}
        self.goods.iter().try_fold(self.wages,|x,&y|x.checked_add(y)).filter(|&n|n<=MAX_AMOUNT)
    }
    fn reference(&self,edge:&str)->String {
        format!("{edge}:{}:{}:{}:{:?}",self.grade,self.at,self.center,self.permit.as_ref().map(|p|(p.issued,p.limit)))
    }
}
fn bill(edge:&str,day:i64)->String {format!("surface:{edge}:{day}")}
impl Maintenance {
    pub(super) fn empty(&self)->bool {self.signed.is_empty() && self.receipts.is_empty()}
    pub(super) fn retain(&self,live:&mut crate::formal_ledger::Retention) {
        for (edge,rows) in &self.receipts {live.ids.extend(rows.iter().map(|r|bill(edge,r.day)));}
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn road_shift_materials(&self,edge:&str,day:i64)->Option<(u8,[(&'static str,i64);3])> {
        let source=edge.strip_prefix("paid-road:")?;
        let grade=self.transport.paid_roads().filter(|r|r.0==source && r.6<=day).last()?.4;
        Some((grade,quantities(grade,8,false)))
    }
    pub(in crate::formal_bootstrap) fn road_crew_authorized(&self,edge:&str,gov:&str)->bool {
        self.transport.road_work_open(edge) && self.road_drill_authorized(edge,gov)
    }
    pub(in crate::formal_bootstrap) fn road_drill_authorized(&self,edge:&str,gov:&str)->bool {
        let Some(source)=edge.strip_prefix("paid-road:") else{return false};
        let Some(site)=self.road_sites().get(source) else{return false};
        self.road_owner(site)==Some(gov)
            && site.crosses.iter().all(|&d|self.administration().get(d).is_some_and(|row|
                row.occupation==crate::administrative::Occupation::Unoccupied))
            && self.public_works_authorized(gov,self.player_directs(gov).then_some(self.player.as_str()))
            && !GOODS.into_iter().any(|g|self.org_registry.allocation.stopped(gov,g)
                || self.org_registry.allocation.stopped(edge,g))
            && self.finance.roads.contracts.get(source).is_some_and(|rows|
                rows.iter().any(|w|w.finished(site)) && rows.iter().all(|w|w.clean(&self.ledger,source)))
    }

    fn maintenance_bid(&self,edge:&str,gov:&str,day:i64,at:usize)->Option<Repair> {
        if !self.road_crew_authorized(edge,gov) {return None;}
        let site=self.road_sites().get(edge.strip_prefix("paid-road:")?)?;
        let center=&self.administrative_market_book()?.districts.get(site.districts.get(at)?)?.0;
        let econ=&self.macro_economy;
        let node=econ.local.get(center)?;
        if self.market_unit_at(&site.ends[at])?!=node.unit {return None;}
        let market=econ.markets().get(&node.unit)?.id.clone();
        let wage=node.paid_sector_work(day*DAY)[1].0?.checked_mul(8)?;
        let (grade,kit)=self.road_shift_materials(edge,day)?;
        let [wood,tools,cement]=kit.map(|(g,n)|econ.construction_input_quote(&node.unit,center,g,n).ok());
        let row=Repair{owner:gov.into(),center:center.clone(),market,at,day,wages:wage,
            grade,goods:[wood?,tools?,cement?],permit:None};
        let total=row.amount()?;
        let manual=self.player_directs(gov);
        let cash=self.ledger.default_account(gov)?;
        let free=i128::from(self.discretionary_cash(gov))-i128::from(self.wages.unpaid_for(cash.account_id));
        if total>cash.available || i128::from(total)>free/if manual {1}else{28}
            || !manual && self.fiscal_standing(gov).is_none_or(|s|s.under_pressure) {return None;}
        Some(row)
    }

    pub(super) fn road_maintenance_choices(&self,gov:&str)->Vec<(String,String)> {
        let mut rows=Vec::new();
        let day=self.clock.current_day();
        let desk=&self.finance.roads.maintenance;
        let money=self.organization_currency(gov);
        for (edge,p) in &desk.signed {
            if p.owner==gov {rows.push((format!("stop:{edge}"),format!("撤回养护 · {edge} · 第{}日限{}",p.issued+1,money.amount(p.limit))));}
        }
        for (edge,n,_) in self.transport.road_work() {
            let Some(site)=edge.strip_prefix("paid-road:").and_then(|s|self.road_sites().get(s)) else{continue};
            if self.road_owner(site)!=Some(gov){continue;}
            let name=self.road_name(site);
            rows.push((String::new(),format!("{name} · 货运磨耗待修{n}位")));
            if desk.signed.contains_key(edge){continue;}
            for at in 0..2 {
                let Some(q)=self.maintenance_bid(edge,gov,day+1,at) else{continue};
                let total=q.amount().unwrap();
                let station=self.transport.network().node_label(&site.ends[at]).unwrap_or(&site.ends[at]);
                let [wood,tools,cement]=quantities(q.grade,8,false).map(|p|p.1);
                rows.push((format!("{at}:{}:{total}:{edge}",q.grade),format!(
                    "签次日养护 · {name} · {station}修1位 · 木{wood}千克、机械{tools}千分组、水泥{cement}千克、8工时 · 合计限{}",money.amount(total))));
            }
        }
        rows
    }

    pub(super) fn order_road_maintenance(&mut self,gov:&str,key:&str)->io::Result<()> {
        if !self.player_directs(gov) || key.is_empty() || !self.road_maintenance_choices(gov).iter().any(|r|r.0==key){
            return Err(invalid("养护工令已变"));
        }
        let orders=&mut self.finance.roads.maintenance.signed;
        if let Some(edge)=key.strip_prefix("stop:"){orders.remove(edge);}
        else {
            let mut parts=key.splitn(4,':');
            let at=parts.next().unwrap().parse().unwrap();
            let grade=parts.next().unwrap().parse().unwrap();
            let limit=parts.next().unwrap().parse().unwrap();
            orders.insert(parts.next().unwrap().into(),Permit{owner:gov.into(),issued:self.clock.current_day(),at,limit,grade});
        }
        Ok(())
    }

    pub(super) fn settle_road_maintenance(&mut self,day:i64,minute:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        if day*DAY!=minute {return Ok(());}
        let queue=self.transport.road_work().map(|(edge,_,_)|edge.to_owned()).collect::<Vec<_>>();
        let mut changed=false;
        let mut active=BTreeSet::new();
        for edge in queue {
            let Some(site)=edge.strip_prefix("paid-road:").and_then(|s|self.road_sites().get(s)) else{continue};
            let Some(gov)=self.road_owner(site).map(str::to_owned) else{continue};
            let districts=site.districts;
            let permit=self.finance.roads.maintenance.signed.get(&edge).cloned();
            let manual=self.player_directs(&gov);
            if manual!=permit.is_some() || permit.as_ref().is_some_and(|p|p.owner!=gov || p.issued!=day-1)
                || !manual && active.contains(&gov) {continue;}
            for at in 0..2 {
                let Some(mut q)=self.maintenance_bid(&edge,&gov,day,at) else{continue};
                if permit.as_ref().is_some_and(|p|p.at!=at || p.grade!=q.grade || p.limit<q.amount().unwrap()){continue;}
                q.permit=permit.clone();
                let Some(input)=local.get_mut(&q.center) else{continue};
                let Some(hours)=input.resources.district_budget(districts[at]) else{continue};
                if !(*hours>=8. && input.hours>=8. && input.classes[0]*input.people>=1.){continue;}
                let id=bill(&edge,day);
                let seller=Ledger::market_account_id(&q.market);
                let Ok(worker)=self.ledger.opening_class_account(&q.center,0) else{continue};
                let node=&self.macro_economy.local[&q.center];
                let unit=node.unit.clone();
                let goods=q.amount().unwrap()-q.wages;
                if self.ledger.has_payment_batch(&id) || self.ledger.retired_order(&id)
                    || node.receipts_due>MAX_AMOUNT-goods || self.ledger.room_for_receipt(&worker).unwrap_or(0)<q.wages
                    || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<goods {continue;}
                let payer=self.ledger.treasury_account(&gov)?;
                let ledger=&mut self.ledger;
                self.macro_economy.purchase_construction_inputs(&unit,&q.center,&quantities(q.grade,8,false),|prices|{
                    if prices!=q.goods.as_slice(){return Err(invalid("道路养护物料变价"));}
                    ledger.with_market_seller(&q.market,|l|l.batch_payment(&id,&[
                        PaymentLeg{id:&format!("{id}:lumber"),from:&payer,to:&seller,amount:prices[0],kind:"goods",reference:"lumber"},
                        PaymentLeg{id:&format!("{id}:machinery"),from:&payer,to:&seller,amount:prices[1],kind:"goods",reference:"machinery"},
                        PaymentLeg{id:&format!("{id}:cement"),from:&payer,to:&seller,amount:prices[2],kind:"goods",reference:"cement"},
                        PaymentLeg{id:&format!("{id}:wage"),from:&payer,to:&worker,amount:q.wages,kind:"wage",reference:&q.reference(&edge)},
                    ],minute,&BTreeMap::new()))
                })?;
                *hours-=8.;
                input.hours-=8.;
                self.transport.repair_surface(&edge);
                self.finance.roads.maintenance.receipts.entry(edge.clone()).or_default().push(q);
                if let Some(key)=edge.strip_prefix("paid-road:") {self.observe_road(&gov,key,day,true);}
                active.insert(gov);
                changed=true;
                break;
            }
        }
        self.finance.roads.maintenance.signed.retain(|_,p|p.issued>=day);
        if changed {self.refresh_administrative_markets();}
        Ok(())
    }
}

impl Maintenance {
    pub(super) fn observed_at(&self,gov:&str,key:&str,grade:u8,day:i64,live:Option<&Ledger>)->Option<usize> {
        let edge=format!("paid-road:{key}");
        let rows=self.receipts.get(&edge)?;
        let r=&rows[rows.binary_search_by_key(&day,|v|v.day).ok()?];
        if r.owner!=gov || r.grade!=grade {return None;}
        if let Some(l)=live {
            let id=bill(&edge,day);
            if l.disputed(&id) || GOODS.into_iter().chain(["wage"]).any(|g|l.disputed(&format!("{id}:{g}"))) {return None;}
        }
        Some(r.at)
    }
}

impl InitialWorld {
    pub(super) fn validate_road_maintenance(&self,b:&Book)->io::Result<()> {
        let bad=||invalid("养护工令、领料、工资或已恢复载位不符");
        let day=self.clock.current_day();
        let desk=&b.maintenance;
        let valid=|p:&Permit|p.at<2 && (1..=MAX_AMOUNT).contains(&p.limit)
            && self.political_organization(&p.owner).is_some();
        for (edge,p) in &desk.signed {
            if !valid(p) || p.issued!=day || self.road_shift_materials(edge,day).is_none_or(|(g,_)|g!=p.grade){return Err(bad());}
        }
        for (edge,rows) in &desk.receipts {
            let source=edge.strip_prefix("paid-road:").ok_or_else(bad)?;
            let mut prior=self.transport.paid_roads().find(|r|r.0==source).ok_or_else(bad)?.6;
            if rows.is_empty(){return Err(bad());}
            for q in rows {
                let total=q.amount().ok_or_else(bad)?;
                if q.day<=prior || q.day>day || q.at>=2 || self.political_organization(&q.owner).is_none()
                    || self.road_shift_materials(edge,q.day).is_none_or(|(grade,_)|grade!=q.grade)
                    || q.permit.as_ref().is_some_and(|p|!valid(p) || p.issued!=q.day-1 || p.owner!=q.owner || p.at!=q.at || p.limit<total || p.grade!=q.grade)
                    || self.macro_economy.local.get(&q.center).and_then(|n|self.macro_economy.markets().get(&n.unit))
                        .is_none_or(|m|m.id!=q.market) {return Err(bad());}
                let worker=self.ledger.opening_class_account(&q.center,0)?;
                let seller=Ledger::market_account_id(&q.market);
                let payer=format!("account:treasury:{}",q.owner);
                let id=bill(edge,q.day);
                let wage=format!("{id}:wage");
                if !self.ledger.has_payment_batch(&id) || self.ledger.payment_minute(&wage)!=Some(q.day*DAY)
                    || !self.ledger.has_payment(&wage,&payer,&worker,q.wages,"wage",&q.reference(edge))
                    || GOODS.into_iter().zip(q.goods).any(|(g,amount)|{
                        let key=format!("{id}:{g}");
                        self.ledger.payment_minute(&key)!=Some(q.day*DAY) ||
                            !self.ledger.has_payment(&key,&payer,&seller,amount,"goods",g)
                    }) {return Err(bad());}
                prior=q.day;
            }
        }
        for (source,_,_,_,grade,_,_) in self.transport.paid_roads() {
            if grade!=1 {continue;}
            let edge=format!("paid-road:{source}");
            let n=desk.receipts.get(&edge).map_or(0,Vec::len)+self.engineer_surface_repairs(&edge);
            if n as u64!=self.transport.road_service_record(&edge){return Err(bad());}
        }
        Ok(())
    }
}
