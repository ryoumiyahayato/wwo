//! A utility can build one intertie from its own public generation to
//! an adjacent industrial bus. The rail right of way does not carry power.
use super::*;
use crate::{
    formal_bootstrap::technology_v2::tariff_shift_present as shift_present,
    formal_clock::MINUTES_PER_DAY,
    formal_enterprise::IndustrialPlant,
    formal_ledger::{Ledger,PaymentLeg,MAX_AMOUNT},
    formal_macro::{LocalInputs,MacroEconomy,StopReason},
    transport::map_data::distance_km,
};
use serde::{Deserialize,Serialize};
#[path="industrial_grid/dispatch.rs"]
mod dispatch;

const TOPIC:&str="regional_power_grid";
const KWH:&str="electricity_service";
const TERM:i64=28;
const LIMIT:i64=6000;

#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Survey {
    day:i64, utility:String, customer:String, source:String, sink:String,
    from:String,to:String,edge:String,km:i64,output:String,short:i64,
}

impl Survey {
    // Game assumptions per route-km. One set of switching equipment for
    // both ends. Line loss is 1% plus 0.1 percentage point per km.
    fn lots(&self)->[(&'static str,i64);3] {
        [("copper",100*self.km),("lumber",180*self.km),("machinery",50)]
    }
    fn hours(&self)->i64 {12*self.km+16}
    fn net(&self,gross:i64)->i64 {gross*(990-self.km)/1000}
    fn gross(&self,net:i64)->i64 {(net*1000+989-self.km)/(990-self.km)}
}

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Contract {day:i64,edge:String,customer:String,limit:i64}

#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Reading {
    day:i64,firm:String,kwh:i64,sent:i64,generator:String,shift:String,
}

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Line {
    site:Survey, day:i64, costs:[i64;3], rate:i64, paused:bool, last:Option<Reading>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    dispatch:Option<dispatch::Dispatch>,
}

impl Line {
    fn key(&self)->String {format!("grid:{}:{}:{}:{}",self.site.utility,self.site.edge,self.site.customer,self.day)}
    fn cost(&self)->Option<i64> {
        if self.rate<=0 || self.costs.iter().any(|n|*n<=0) {return None;}
        self.costs.iter().try_fold(self.rate.checked_mul(self.site.hours())?,|v,n|v.checked_add(*n))
            .filter(|n|*n<=MAX_AMOUNT)
    }
    fn bills(&self,market:&str,workers:&str)->Vec<(String,String,i64,&'static str,String)> {
        let key=self.key();
        let mut rows=self.site.lots().into_iter().zip(self.costs).map(|((g,_),n)|
            (format!("{key}:{g}"),market.into(),n,"goods",g.into())).collect::<Vec<_>>();
        rows.push((format!("{key}:wire"),workers.into(),self.site.hours()*self.rate,"wage",self.site.source.clone()));
        rows
    }
}

#[derive(Default,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Grid {
    first:BTreeMap<String,Survey>,
    offers:BTreeMap<String,Survey>,
    signed:BTreeMap<String,Contract>,
    lines:BTreeMap<String,Line>,
}

impl Grid {
    pub(in crate::formal_bootstrap) fn empty(&self)->bool {
        self.first.is_empty() && self.offers.is_empty() && self.signed.is_empty() && self.lines.is_empty()
    }
    fn free(&self,s:&Survey)->bool {
        self.lines.values().all(|l|l.site.source!=s.source && l.site.sink!=s.source
            && l.site.source!=s.sink && l.site.sink!=s.sink)
    }
}

fn paid(ledger:&Ledger,p:&IndustrialPlant,day:i64)->Option<String> {
    let minute=day*MINUTES_PER_DAY;
    [p.production_payment_reference(minute),format!("private-wage:{}:{minute}",p.site())].into_iter()
        .find(|id|!ledger.disputed(id) && shift_present(ledger,p,day as u32,id))
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn local_utility_shift(&self,center:&str,day:i64)->bool {
        self.enterprises.industry_daily_batches.iter().any(|(key,n)|{
            if *n<=0 {return false;}
            let Some(p)=self.utility(key) else {return false};
            self.credit_center(p).is_ok_and(|c|c==center) && paid(&self.ledger,p,day).is_some()
        })
    }
    fn grid_station(&self,center:&str)->Option<&str> {
        self.administrative_market_book()?.nodes.get(center)?.resources.short_leg_station()
    }

    // Historical dedicated and captive plants never enter this whitelist.
    fn utility(&self,firm:&str)->Option<&IndustrialPlant> {
        let p=self.funded_site_base(firm)?;
        (p.recipe=="thermal_power" && (p.is_market_opening() || self.enterprises.workshops.contains_key(firm)
            || self.enterprises.construction.plant(firm).is_some())).then_some(p)
    }

    fn grid_distance(&self,from:&str,to:&str,edge:&str)->Option<i64> {
        if !self.transport.direct_grid_edges(from).any(|(id,end)|id==edge && end==to) {return None;}
        let net=self.transport.network();
        let km=distance_km(net.node_coordinates(from)?,net.node_coordinates(to)?).ceil() as i64;
        (1..=160).contains(&km).then_some(km)
    }

    fn open_grid(&self,s:&Survey)->bool {
        let Some(p)=self.utility(&s.utility) else {return false};
        let Some(q)=self.funded_site_base(&s.customer) else {return false};
        let net=self.transport.network();
        let Some(g)=self.fiscal_district_owner(p.district_id) else {return false};
        p.polity==q.polity && p.district_id!=q.district_id && s.source!=s.sink
            && self.grid_station(&s.source)==Some(s.from.as_str()) && self.grid_station(&s.sink)==Some(s.to.as_str())
            && self.administrative_opening.station_district(net,&s.from)==Some(p.district_id)
            && self.administrative_opening.station_district(net,&s.to)==Some(q.district_id)
            && self.fiscal_district_owner(q.district_id)==Some(g)
            && self.credit_center(p).ok().as_ref()==Some(&s.source) && self.credit_center(q).ok().as_ref()==Some(&s.sink)
            && self.maintenance_principal(p)==Some((p.organization(),s.utility.clone()))
            && !self.org_registry.allocation.stopped(&p.organization(),"production")
            && net.availability(&s.edge).is_some_and(|r|r.open && r.cause.is_none())
            && self.grid_distance(&s.from,&s.to,&s.edge)==Some(s.km)
    }

    fn grid_surveys(&self,day:i64)->Vec<Survey> {
        let mut needs=BTreeMap::<&str,Vec<(&str,&str,i64)>>::new();
        for (firm,stop) in &self.enterprises.industry_daily_stops {
            if stop.day!=day || !matches!(stop.reason,StopReason::MissingMaterials) {continue;}
            let Some(a)=&stop.assessment else {continue};
            let [miss]=a.missing_materials.as_slice() else {continue};
            if miss.good!=KWH || a.labor_batches<=0 || a.commissioned_batches==Some(0) {continue;}
            let Some(station)=self.grid_station(&a.center) else {continue};
            let Some(p)=self.funded_site_base(firm) else {continue};
            if self.maintenance_principal(p)!=Some((p.organization(),firm.clone())) {continue;}
            if self.enterprises.lines.get(firm).and_then(|l|l.method_on(day))
                .and_then(|m|m.inputs_milli.get(KWH)).is_none_or(|n|
                    i64::from(n.div_ceil(p.batch_scale()))!=miss.required_milli) {continue;}
            let short=miss.required_milli-miss.local_milli-miss.reserve_milli;
            if short>0 {needs.entry(station).or_default().push((firm,&a.center,short));}
        }
        if needs.is_empty() {return Vec::new();}
        let mut rows=Vec::new();
        for (firm,n) in &self.enterprises.industry_daily_batches {
            if *n<=0 || self.technology_v2.grid.lines.contains_key(firm) {continue;}
            let Some(line)=self.enterprises.lines.get(firm).filter(|l|l.plant.recipe=="thermal_power") else {continue};
            let Some(p)=self.utility(firm) else {continue};
            let Ok(source)=self.credit_center(p) else {continue};
            let Some(from)=self.grid_station(&source) else {continue};
            let Some(output)=paid(&self.ledger,p,day) else {continue};
            let spare=self.macro_economy.public_kwh(&source).min(line.plant.outputs[KWH].saturating_mul(*n)).min(LIMIT);
            if spare<=0 {continue;}
            'link: for (edge,to) in self.transport.direct_grid_edges(from) {
                let Some(loads)=needs.get(to) else {continue};
                let Some(km)=self.grid_distance(from,to,edge) else {continue};
                for &(customer,sink,short) in loads {
                    let site=Survey{day,utility:firm.clone(),customer:customer.into(),source:source.clone(),
                        sink:sink.into(),from:from.into(),to:to.into(),edge:edge.into(),km,output:output.clone(),short};
                    if site.net(spare)>=short && self.technology_v2.grid.free(&site) && self.open_grid(&site) {
                        rows.push(site);
                        break 'link;
                    }
                }
            }
        }
        rows
    }
}

#[derive(Default)]
pub(in crate::formal_bootstrap) struct Schedule {
    lines:BTreeMap<String,Survey>,
    quotas:BTreeMap<String,dispatch::Quota>,
    protected:BTreeMap<String,i64>,
    generation:BTreeMap<String,(i64,String)>,
    flows:Vec<(String,String,i64,i64,String)>,
}

pub(in crate::formal_bootstrap) struct Reservation {
    site:Survey, prior:i64, offered:i64, rate:i64,
}

impl Schedule {
    pub(in crate::formal_bootstrap) fn protect(&mut self,center:&str,p:&IndustrialPlant,batches:usize) {
        if let Some(need)=self.protected.get_mut(center) {
            let rate=p.inputs.get(KWH).copied().unwrap_or(0);
            *need=need.saturating_add(rate.saturating_mul(batches as i64));
        }
    }

    pub(in crate::formal_bootstrap) fn reserve(&mut self,economy:&mut MacroEconomy,center:&str,
        p:&IndustrialPlant,batches:i64)->Option<Reservation> {
        if batches<=0 {return None;}
        let s=self.lines.get(center)?;
        let rate=*p.inputs.get(KWH)?;
        if rate<=0 {return None;}
        let (made,_)=self.generation.get(&s.utility)?;
        let free=economy.public_kwh(&s.source).min(*made).saturating_sub(self.protected[&s.source]);
        let prior=economy.bus_kwh(center);
        let offered=self.quotas.get_mut(&s.utility)?.offer(s,&p.firm(),free,prior,rate,batches);
        if offered<=0 || offered+prior<rate {return None;}
        economy.bridge_kwh(&s.source,center,offered,0);
        Some(Reservation{site:s.clone(),prior,offered,rate})
    }

    pub(in crate::formal_bootstrap) fn finish(&mut self,economy:&mut MacroEconomy,ledger:&Ledger,day:i64,
        center:&str,p:&IndustrialPlant,batches:i64,reservation:Option<Reservation>,pending:Option<&str>) {
        if let Some(r)=reservation {
            let net=(batches*r.rate-r.prior).clamp(0,r.offered);
            let sent=r.site.gross(net);
            economy.bridge_kwh(&r.site.source,center,net-r.offered,sent-net);
            if net>0 {
                let (available,output)=self.generation.get_mut(&r.site.utility).unwrap();
                *available-=sent;
                self.quotas.get_mut(&r.site.utility).unwrap().commit(&p.firm(),net,sent);
                self.flows.push((r.site.utility,p.firm(),net,sent,output.clone()));
            }
        }
        if batches<=0 || !self.protected.contains_key(center) {return;}
        if p.recipe=="thermal_power" {
            // A backed clearing invoice is posted after the last shift.
            let id=paid(ledger,p,day).or_else(|| {
                let bill=p.production_payment_reference(day*MINUTES_PER_DAY);
                (pending==Some(bill.as_str()) && !ledger.disputed(&bill)).then_some(bill)
            });
            if let Some(id)=id {
                self.generation.insert(p.firm(),(p.outputs[KWH].saturating_mul(batches),id));
            }
        } else if let Some(rate)=p.inputs.get(KWH) {
            let floor=self.protected.get_mut(center).unwrap();
            *floor=floor.saturating_sub(rate.saturating_mul(batches)).max(0);
        }
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn grid_schedule(&self,day:i64)->Schedule {
        let mut schedule=Schedule::default();
        for l in self.technology_v2.grid.lines.values() {
            let s=&l.site;
            if !l.paused && l.day<day && self.open_grid(s)
                && self.funded_site_base(&s.customer).is_some_and(|p|
                    self.maintenance_principal(p)==Some((p.organization(),s.customer.clone()))) {
                schedule.lines.insert(s.sink.clone(),s.clone());
                let load=self.priority_load(l,day).unwrap_or_default();
                schedule.quotas.insert(s.utility.clone(),dispatch::Quota::for_load(load));
                schedule.protected.insert(s.source.clone(),0);
            }
        }
        schedule
    }

    pub(in crate::formal_bootstrap) fn settle_grid(&mut self,day:i64,mut schedule:Schedule,
        local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        if crate::calendar::date_at_day(day-1).0<1910 {return Ok(());}
        for (utility,firm,kwh,sent,generator) in std::mem::take(&mut schedule.flows) {
            if self.utility(&utility).is_none_or(|p|!shift_present(&self.ledger,p,day as u32,&generator)) {
                return Err(invalid("联络线发电班次未结款"));
            }
            let Some(shift)=self.funded_site_base(&firm).and_then(|p|paid(&self.ledger,p,day)) else {continue};
            let reading=Reading{day,firm,kwh,sent,generator,shift};
            if self.technology_v2.grid.lines[&utility].site.customer==reading.firm {
                self.technology_v2.grid.lines.get_mut(&utility).unwrap().last=Some(reading);
            } else {
                self.priority_delivery(&utility,reading,schedule.quotas[&utility].denied());
            }
        }
        self.record_conflicts(day,&schedule);
        self.setup_desks(day,local)?;
        let book=&mut self.technology_v2.grid;
        book.signed.retain(|_,c|day-c.day<=TERM);
        book.offers.retain(|_,s|day-s.day<=TERM);
        for site in self.grid_surveys(day) {
            if !self.technology_v2.grid.free(&site) {continue;}
            let firm=&site.utility;
            let p=self.utility(firm).unwrap();
            let owner=p.organization();
            let book=&mut self.technology_v2.grid;
            book.first.entry(firm.clone()).or_insert_with(||site.clone());
            book.offers.insert(firm.clone(),site.clone());
            if !self.technology_known_by(&owner,TOPIC,day-1) {continue;}
            let Some(input)=local.get_mut(&site.source) else {continue};
            if let Some(line)=self.wire_quote(&site,input) {
                self.connect_grid(line,input)?;
            }
        }
        Ok(())
    }

    fn wire_quote(&self,s:&Survey,input:&mut LocalInputs)->Option<Line> {
        let day=s.day;
        let p=self.utility(&s.utility)?;
        let cap=if self.player_directs(&p.organization()) {
            self.technology_v2.grid.signed.get(&s.utility).filter(|c|c.edge==s.edge && c.customer==s.customer
                && (1..=TERM).contains(&(day-c.day)))?.limit
        } else {MAX_AMOUNT};
        let minute=day*MINUTES_PER_DAY;
        let market=&self.macro_economy;
        let rate=market.local[&s.source].paid_sector_work(minute)[1].0?;
        let mut costs=[0;3];
        for ((g,n),price) in s.lots().into_iter().zip(&mut costs) {
            *price=market.construction_input_quote(&p.polity,&s.source,g,n).ok()?;
        }
        let l=Line{site:s.clone(),day,costs,rate,paused:false,last:None,dispatch:None};
        let total=l.cost()?;
        let pay=s.hours()*rate;
        let seller=Ledger::market_account_id(&market.markets()[&p.polity].id);
        let worker=self.ledger.opening_class_account(&s.source,0).ok()?;
        let wallet=self.ledger.default_account(&s.utility)?;
        let free=wallet.available-self.ledger.dividend_guard(wallet.account_id,&s.utility);
        if wallet.account_id!=p.account() || self.wages.unpaid_for(wallet.account_id)>0
            || self.org_registry.allocation.stopped(&p.organization(),"upkeep")
            || total>cap.min(free) || cap==MAX_AMOUNT && total>free/4
            || market.spare_hours(&s.source,input.hours).min(*input.resources.district_budget(p.district_id)?)<s.hours() as f64
            || market.local[&s.source].receipts_due>MAX_AMOUNT-(total-pay)
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<total-pay
            || self.ledger.room_for_receipt(&worker)?<pay {return None;}
        Some(l)
    }

    fn connect_grid(&mut self,l:Line,input:&mut LocalInputs)->io::Result<()> {
        let s=&l.site;
        let p=self.utility(&s.utility).unwrap();
        let district=p.district_id;
        let from=p.account();
        let unit=p.polity.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let worker=self.ledger.opening_class_account(&s.source,0)?;
        let rows=l.bills(&Ledger::market_account_id(&market),&worker);
        let legs=rows.iter().map(|(id,to,n,kind,r)|PaymentLeg{id,from:&from,to,amount:*n,kind,reference:r}).collect::<Vec<_>>();
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&s.source,&s.lots(),|prices|{
            if prices!=l.costs {return Err(invalid("联络线工料价格已变"));}
            ledger.with_market_seller(&market,|v|v.batch_payment(&l.key(),&legs,l.day*MINUTES_PER_DAY,&BTreeMap::new()))
        })?;
        *input.resources.district_budget(district).unwrap()-=s.hours() as f64;
        input.hours-=s.hours() as f64;
        let book=&mut self.technology_v2.grid;
        book.offers.remove(&s.utility);
        book.signed.remove(&s.utility);
        book.lines.insert(s.utility.clone(),l);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn grid_study_site(&self,owner:&str)->bool {
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return false};
        self.technology_v2.grid.offers.get(f).is_some_and(|s|self.utility(f).is_some_and(|p|p.organization()==owner)
            && self.open_grid(s) && self.technology_v2.grid.free(s) && !self.ledger.disputed(&s.output))
    }

    pub(in crate::formal_bootstrap) fn grid_record(&self,owner:&str,day:i64)->bool {
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return false};
        self.technology_v2.grid.first.get(f).is_some_and(|s|s.day<=day && self.utility(f).is_some_and(|p|p.organization()==owner))
    }

    pub(in crate::formal_bootstrap) fn grid_choices(&self,owner:&str)->Vec<(String,String)> {
        let mut rows=Vec::new();
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return rows};
        let Some(p)=self.utility(f) else {return rows};
        if !self.player_directs(owner) || self.maintenance_principal(p)!=Some((owner.into(),f.into())) {return rows;}
        let now=self.clock.current_day();
        let money=self.organization_currency(owner);
        let book=&self.technology_v2.grid;
        if let Some(l)=book.lines.get(f) {
            let q=self.funded_site_base(&l.site.customer).unwrap();
            let status=if l.paused {"已停送"} else if self.open_grid(&l.site) {"在役"} else {"线路或辖权中断"};
            rows.push((String::new(),format!("向{}送电 · {}公里 · 已付{} · {status}",q.name,l.site.km,money.amount(l.cost().unwrap()))));
            if let Some(r)=&l.last {
                rows.push((String::new(),format!("第{}日 · 送出{}度 · 实用{}度 · 线损{}度",r.day,r.sent,r.kwh,r.sent-r.kwh)));
            }
            rows.push((format!("pause:{}:{}",l.day,l.paused),if l.paused {"恢复送电"} else {"暂停送电"}.into()));
            self.desk_choices(l,owner,&mut rows);
        } else if let Some(c)=book.signed.get(f) {
            rows.push((format!("cancel:{}",c.day),format!("撤回联络线建设 · 上限{} · 第{}日到期",money.amount(c.limit),c.day+TERM)));
        } else if let Some(s)=book.offers.get(f) {
            let q=self.funded_site_base(&s.customer).unwrap();
            rows.push((String::new(),format!("第{}日 · {}缺电{}度 · 联络线{}公里 · 铜{}公斤、木料{}千分单位、机械50千分单位、{}工时",
                s.day,q.name,s.short,s.km,s.lots()[0].1,s.lots()[1].1,s.hours())));
            if self.technology_known_by(owner,TOPIC,now) && self.open_grid(s) && book.free(s) {
                if let Some(a)=self.ledger.default_account(f) {
                    let free=a.available-self.ledger.dividend_guard(a.account_id,f);
                    for limit in [free/10,free/2].into_iter().filter(|n|*n>0) {
                        rows.push((format!("wire:{now}:{limit}:{}:{}",s.edge,s.customer),
                            format!("批准建设并送电 · 28日工料上限{} · 再有实缺与余电才开工",money.amount(limit))));
                    }
                }
            }
        }
        rows
    }

    pub(in crate::formal_bootstrap) fn sign_grid(&mut self,owner:&str,key:&str)->io::Result<()> {
        self.ensure_no_incomplete_day()?;
        self.check_leisure()?;
        if key.is_empty() || !self.grid_choices(owner).iter().any(|(k,_)|k==key) {return Err(invalid("联络线授权已变化"));}
        let f=self.organization(owner).unwrap().firm.clone().unwrap();
        let day=self.clock.current_day();
        let b=&mut self.technology_v2.grid;
        if key.starts_with("desk") {
            return b.lines.get_mut(&f).and_then(|l|l.dispatch.as_mut())
                .ok_or_else(||invalid("调度席无受电厂"))?.sign(key,day);
        } else if key.starts_with("pause:") {
            let l=b.lines.get_mut(&f).unwrap();
            l.paused=!l.paused;
        } else if key.starts_with("cancel:") {b.signed.remove(&f);}
        else {
            let s=&b.offers[&f];
            let limit=key.split(':').nth(2).unwrap().parse().map_err(|_|invalid("线路金额无效"))?;
            b.signed.insert(f,Contract{day,edge:s.edge.clone(),customer:s.customer.clone(),limit});
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn grid_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has(TOPIC) {return;}
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return};
        if let Some(l)=self.technology_v2.grid.lines.get(f) {
            let Some(q)=self.funded_site_base(&l.site.customer) else {return};
            out.installed(TOPIC,l.day,&q.name,format!("联络线{}公里",l.site.km));
            self.desk_adoption(l,out);
            if let Some(r)=&l.last {out.used(TOPIC,r.day,&q.name,r.kwh,"度");}
        } else if let Some(c)=self.technology_v2.grid.signed.get(f) {
            if let Some(q)=self.funded_site_base(&c.customer) {out.signed(TOPIC,c.day,&q.name,"待核工料与供需");}
        }
    }

    pub(in crate::formal_bootstrap) fn grid_receipts(&self)->impl Iterator<Item=String>+'_ {
        let b=&self.technology_v2.grid;
        b.first.values().chain(b.offers.values()).map(|s|s.output.clone()).chain(b.lines.values().flat_map(|l|{
            let key=l.key();
            let mut ids=vec![l.site.output.clone(),format!("{key}:wire")];
            ids.extend(l.site.lots().map(|(g,_)|format!("{key}:{g}")));
            if let Some(r)=&l.last {ids.extend([r.generator.clone(),r.shift.clone()]);}
            if let Some(d)=&l.dispatch {ids.extend(d.receipts(&l.site.utility));}
            ids
        }))
    }

    fn survey_valid(&self,f:&str,s:&Survey,now:i64)->bool {
        let Some(p)=self.utility(f) else {return false};
        let Some(q)=self.funded_site_base(&s.customer) else {return false};
        s.utility==f && s.source!=s.sink && p.district_id!=q.district_id && p.polity==q.polity
            && (1..=now).contains(&s.day) && crate::calendar::date_at_day(s.day-1).0>=1910
            && self.grid_distance(&s.from,&s.to,&s.edge)==Some(s.km)
            && (1..=s.net(LIMIT)).contains(&s.short) && self.enterprises.lines.get(&s.customer)
                .and_then(|l|l.method_on(s.day)).is_some_and(|m|m.inputs_milli.get(KWH)
                    .is_some_and(|n|i64::from(n.div_ceil(q.batch_scale()))>=s.short))
            && [&s.source,&s.sink].into_iter().all(|c|self.macro_economy.local.get(c).is_some_and(|n|n.unit==p.polity))
            && shift_present(&self.ledger,p,s.day as u32,&s.output)
    }

    pub(in crate::formal_bootstrap) fn validate_grid(&self)->io::Result<()> {
        let b=&self.technology_v2.grid;
        let now=self.clock.current_day();
        if b.first.iter().any(|(f,s)|!self.survey_valid(f,s,now))
            || b.offers.iter().any(|(f,s)|!self.survey_valid(f,s,now) || now-s.day>TERM
                || b.first.get(f).is_none_or(|a|a.day>s.day) || b.lines.contains_key(f))
            || b.signed.iter().any(|(f,c)|!(0..=now).contains(&c.day) || now-c.day>TERM
                || !(1..=MAX_AMOUNT).contains(&c.limit) || b.lines.contains_key(f)
                || self.utility(f).is_none_or(|p|!self.technology_known_by(&p.organization(),TOPIC,c.day))
                || self.funded_site_base(&c.customer).is_none() || self.transport.network().segment(&c.edge).is_none()) {
            return Err(invalid("联络线勘测或委托无效"));
        }
        let mut connected=BTreeSet::new();
        for (f,l) in &b.lines {
            let s=&l.site;
            if !self.survey_valid(f,s,now) || l.day!=s.day || l.cost().is_none()
                || b.first.get(f).is_none_or(|a|a.day>s.day)
                || !connected.insert(&s.source) || !connected.insert(&s.sink) {return Err(invalid("联络线重复或无勘测"));}
            let p=self.utility(f).unwrap();
            if !self.valid_dispatch(l,now) {return Err(invalid("调度席用工、连续班或限电记录不符"));}
            let worker=self.ledger.opening_class_account(&s.source,0)?;
            let market=Ledger::market_account_id(&self.macro_economy.markets()[&p.polity].id);
            if !self.technology_known_by(&p.organization(),TOPIC,l.day-1) || !self.ledger.has_payment_batch(&l.key())
                || l.bills(&market,&worker).into_iter().any(|(id,to,n,kind,r)|
                    self.ledger.payment_minute(&id)!=Some(l.day*MINUTES_PER_DAY)
                    || !self.ledger.has_payment(&id,&p.account(),&to,n,kind,&r)) {return Err(invalid("联络线工料凭据不符"));}
            if let Some(r)=&l.last {
                let q=self.funded_site_base(&s.customer).unwrap();
                if !(l.day+1..=now).contains(&r.day) || r.firm!=s.customer || !(1..=LIMIT).contains(&r.kwh)
                    || r.sent!=s.gross(r.kwh) || r.sent>LIMIT
                    || !shift_present(&self.ledger,p,r.day as u32,&r.generator)
                    || !shift_present(&self.ledger,q,r.day as u32,&r.shift) {return Err(invalid("电网实供班次不符"));}
            }
        }
        Ok(())
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn repeater_power_centers(&self,day:i64)->std::collections::BTreeSet<String> {
        self.enterprises.industry_daily_batches.iter().filter_map(|(key,n)|{
            if *n<=0 {return None;}
            let p=self.utility(key)?;
            if ![day,day-1].into_iter().any(|d|d>0 && paid(&self.ledger,p,d).is_some()) {return None;}
            self.credit_center(p).ok()
        }).collect()
    }
}
