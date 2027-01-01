//! The two buyers share one intertie. Neither hiring order nor grants change.
use super::*;
const SUBJECT:&str="interconnected_dispatch";
const SETUP:i64=4;

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Incident {
    load:String, previous:[String;2], original:Reading, shortage:i64, balance:i64,
}

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Desk {
    day:i64, amount:i64, paused:bool,
    last:Option<Delivery>, cut:Option<Delivery>,
}

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Delivery {
    reading:Reading, previous:[String;2], curtailed:i64,
}

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Dispatch {
    case:Incident,
    order:Option<(i64,i64)>,
    desk:Option<Desk>,
}

fn key(f:&str,day:i64)->String {format!("dispatch:{f}:{day}")}

impl Dispatch {
    pub(super) fn receipts(&self,f:&str)->Vec<String> {
        let event=&self.case;
        let mut rows=event.previous.to_vec();
        rows.extend([event.original.generator.clone(),event.original.shift.clone()]);
        if let Some(d)=&self.desk {
            rows.push(key(f,d.day));
            for r in d.last.iter().chain(&d.cut) {
                rows.extend(r.previous.iter().cloned());
                rows.extend([r.reading.generator.clone(),r.reading.shift.clone()]);
            }
        }
        rows
    }
}

impl InitialWorld {
    fn running_load(&self,s:&Survey,load:&str,day:i64)->Option<[String;2]> {
        let p=self.funded_site_base(load)?;
        if day<3 || load==s.customer || self.credit_center(p).ok().as_ref()!=Some(&s.sink)
            || p.district_id!=self.funded_site_base(&s.customer)?.district_id
            || self.maintenance_principal(p)!=Some((p.organization(),load.into()))
            || self.org_registry.allocation.stopped(&p.organization(),"production") {return None;}
        let line=self.enterprises.lines.get(load)?;
        for t in day-2..=day {
            if line.method_on(t)?.inputs_milli.get(KWH).copied().unwrap_or(0)==0 {return None;}
        }
        Some([paid(&self.ledger,p,day-2)?,paid(&self.ledger,p,day-1)?])
    }

    fn protected_load(&self,s:&Survey)->bool {
        let Some(q)=self.enterprises.lines.get(&s.customer).map(|l|&l.plant) else {return true};
        self.player_directs(&q.organization()) || self.supply_mandate(q,&q.organization(),&s.sink).is_some()
    }

    pub(super) fn priority_load(&self,l:&Line,day:i64)->Option<String> {
        let d=l.dispatch.as_ref()?;
        let desk=d.desk.as_ref()?;
        if desk.paused || desk.day>=day || self.protected_load(&l.site) {return None;}
        self.running_load(&l.site,&d.case.load,day)?;
        Some(d.case.load.clone())
    }

    fn power_shortage(&self,f:&str,day:i64)->Option<(&str,i64)> {
        let stop=self.enterprises.industry_daily_stops.get(f)?;
        let a=stop.assessment.as_ref()?;
        if stop.day!=day || stop.reason!=StopReason::MissingMaterials || a.labor_batches<=0
            || a.commissioned_batches==Some(0) {return None;}
        let [miss]=a.missing_materials.as_slice() else {return None};
        let short=miss.required_milli-miss.local_milli-miss.reserve_milli;
        (miss.good==KWH && short>0).then_some((&a.center,short))
    }

    pub(super) fn record_conflicts(&mut self,day:i64,schedule:&Schedule) {
        if crate::calendar::date_at_day(day-1).0<1932 {return;}
        let mut live=BTreeMap::new();
        for (f,l) in &self.technology_v2.grid.lines {
            if l.dispatch.is_some() || l.last.as_ref().is_none_or(|r|r.day!=day) || self.protected_load(&l.site) {continue;}
            let Some((left,_))=schedule.generation.get(f) else {continue};
            let r=l.last.as_ref().unwrap();
            let balance=l.site.net((*left).min(self.macro_economy.public_kwh(&l.site.source)).min(LIMIT-r.sent));
            if balance<r.kwh {live.insert(l.site.sink.clone(),(f.clone(),balance));}
        }
        if live.is_empty() {return;}
        let mut conflicts=Vec::new();
        for load in self.enterprises.industry_daily_stops.keys() {
            let Some((sink,shortage))=self.power_shortage(load,day) else {continue};
            let Some((f,balance))=live.get(sink) else {continue};
            let l=&self.technology_v2.grid.lines[f];
            let original=l.last.as_ref().unwrap();
            if shortage<=*balance || shortage>original.kwh {continue;}
            let Some(previous)=self.running_load(&l.site,load,day) else {continue};
            let case=Incident{load:load.clone(),previous,original:original.clone(),shortage,balance:*balance};
            conflicts.push((f.clone(),case));
            live.remove(sink);
            if live.is_empty() {break;}
        }
        for (f,case) in conflicts {
            self.technology_v2.grid.lines.get_mut(&f).unwrap().dispatch=Some(Dispatch{case,desk:None,order:None});
        }
    }

    pub(in crate::formal_bootstrap) fn dispatch_study(&self,owner:&str)->bool {
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return false};
        let Some(l)=self.technology_v2.grid.lines.get(f) else {return false};
        let Some(d)=&l.dispatch else {return false};
        !l.paused && self.open_grid(&l.site) && !self.protected_load(&l.site)
            && self.utility(f).is_some_and(|p|p.organization()==owner)
            && self.running_load(&l.site,&d.case.load,d.case.original.day).is_some()
            && self.enterprises.lines.get(&d.case.load).is_some_and(|q|q.plant.inputs.contains_key(KWH))
            && d.receipts(f).iter().all(|id|!self.ledger.disputed(id))
    }

    pub(in crate::formal_bootstrap) fn dispatch_record(&self,owner:&str,day:i64)->bool {
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return false};
        self.utility(f).is_some_and(|p|p.organization()==owner)
            && self.technology_v2.grid.lines.get(f).and_then(|l|l.dispatch.as_ref())
                .is_some_and(|d|d.case.original.day<=day)
    }
}

impl InitialWorld {
    pub(super) fn setup_desks(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        let mut pending=Vec::new();
        for (f,l) in &mut self.technology_v2.grid.lines {
            let Some(d)=l.dispatch.as_mut().filter(|d|d.desk.is_none()) else {continue};
            if d.order.is_some_and(|(start,_)|day-start>TERM) {d.order=None;}
            if !l.paused {pending.push(f.clone());}
        }
        for f in pending {
            let l=&self.technology_v2.grid.lines[&f];
            let s=&l.site;
            let Some(p)=self.utility(&f) else {continue};
            let owner=p.organization();
            if !self.technology_known_by(&owner,SUBJECT,day-1) || !self.dispatch_study(&owner)
                || self.org_registry.allocation.stopped(&owner,"upkeep") {continue;}
            let Some(wallet)=self.ledger.default_account(&f) else {continue};
            if wallet.account_id!=p.account() || self.wages.unpaid_for(wallet.account_id)>0 {continue;}
            let free=wallet.available-self.ledger.dividend_guard(wallet.account_id,&f);
            let limit=if self.player_directs(&owner) {
                let Some((start,limit))=l.dispatch.as_ref().unwrap().order else {continue};
                if start>=day {continue;}
                limit.min(free)
            } else {free/4};
            let minute=day*MINUTES_PER_DAY;
            let Some(amount)=self.macro_economy.local[&s.source].paid_sector_work(minute)[1].0
                .and_then(|rate|rate.checked_mul(SETUP)).filter(|n|*n>0 && *n<=limit) else {continue};
            let Some(input)=local.get_mut(&s.source) else {continue};
            let Some(pool)=input.resources.district_budget(p.district_id) else {continue};
            let Ok(worker)=self.ledger.opening_class_account(&s.source,0) else {continue};
            if self.macro_economy.spare_hours(&s.source,input.hours).min(*pool)<SETUP as f64
                || self.ledger.room_for_receipt(&worker).unwrap_or(0)<amount {continue;}
            let account=p.account();
            self.ledger.transfer(&key(&f,day),&account,&worker,amount,minute,"wage",&s.source)?;
            input.hours-=SETUP as f64;
            *pool-=SETUP as f64;
            let d=self.technology_v2.grid.lines.get_mut(&f).unwrap().dispatch.as_mut().unwrap();
            d.order=None;
            d.desk=Some(Desk{day,amount,paused:false,last:None,cut:None});
        }
        Ok(())
    }

    pub(super) fn priority_delivery(&mut self,f:&str,r:Reading,denied:i64) {
        let l=&self.technology_v2.grid.lines[f];
        let Some(previous)=self.running_load(&l.site,&r.firm,r.day) else {return};
        let curtailed=self.power_shortage(&l.site.customer,r.day)
            .filter(|(center,short)|*center==l.site.sink && *short<=denied.min(r.kwh))
            .map_or(0,|(_,short)|short);
        let d=self.technology_v2.grid.lines.get_mut(f).unwrap().dispatch.as_mut().unwrap().desk.as_mut().unwrap();
        if curtailed>0 {d.cut=Some(Delivery{reading:r.clone(),previous:previous.clone(),curtailed});}
        d.last=Some(Delivery{reading:r,previous,curtailed});
    }

    pub(super) fn desk_choices(&self,l:&Line,owner:&str,rows:&mut Vec<(String,String)>) {
        let Some(d)=&l.dispatch else {return};
        let c=&d.case;
        let now=self.clock.current_day();
        let money=self.organization_currency(owner);
        let Some(q)=self.funded_site_base(&c.load) else {return};
        let Some(original)=self.funded_site_base(&l.site.customer) else {return};
        rows.push((String::new(),format!("第{}日 · {}连开两日后缺{}度停工 · {}实收{}度 · 剩余可送{}度",
            c.original.day,q.name,c.shortage,original.name,c.original.kwh,c.balance)));
        if let Some(desk)=&d.desk {
            let status=if desk.paused {"已暂停"} else if l.paused || !self.open_grid(&l.site) {"线路停送"}
                else if self.protected_load(&l.site) {"原户保供"} else {"按班补电"};
            rows.push((String::new(),format!("{} · 调度席已付{} · {status}",q.name,money.amount(desk.amount))));
            if let Some(a)=&desk.last {
                let r=&a.reading;
                rows.push((String::new(),format!("第{}日 · {}调入{}度 · 线损{}度",r.day,q.name,r.kwh,r.sent-r.kwh)));
            }
            if let Some(a)=&desk.cut {
                rows.push((String::new(),format!("第{}日 · {}限电停班 · 缺{}度",a.reading.day,original.name,a.curtailed)));
            }
            rows.push((format!("desk-switch:{}:{}",desk.day,desk.paused),
                if desk.paused {"恢复连续厂调度"} else {"停用调度席，恢复原户独用"}.into()));
        } else if let Some((start,limit))=d.order {
            rows.push((format!("desk-stop:{start}"),format!("撤回调度席委托 · 上限{} · 第{}日到期",money.amount(limit),start+TERM)));
        } else if self.technology_known_by(owner,SUBJECT,now) && self.dispatch_study(owner) {
            let Some(a)=self.ledger.default_account(&l.site.utility) else {return};
            let limit=(a.available-self.ledger.dividend_guard(a.account_id,&l.site.utility))/10;
            if limit<=0 {return;}
            rows.push((String::new(),format!("{}连开两日后按原班序补一批 · {}可能限电 · 原户保供时停调",q.name,original.name)));
            rows.push((format!("desk:{now}:{limit}:{}",c.load),format!("签调度席 · 一次{SETUP}工时 · 28日上限{}",money.amount(limit))));
        }
    }

    pub(super) fn desk_adoption(&self,l:&Line,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        let Some(d)=&l.dispatch else {return};
        let Some(q)=self.funded_site_base(&d.case.load) else {return};
        if let Some((day,_))=d.order {out.signed(SUBJECT,day,&q.name,"调度席待排工");}
        if let Some(a)=&d.desk {
            out.installed(SUBJECT,a.day,&q.name,"设调度席");
            if let Some(r)=&a.last {
                out.used(SUBJECT,r.reading.day,&q.name,r.reading.kwh,"度");
                out.used(TOPIC,r.reading.day,&q.name,r.reading.kwh,"度");
            }
        }
    }
}

impl Dispatch {
    pub(super) fn sign(&mut self,key:&str,day:i64)->io::Result<()> {
        if key.starts_with("desk-switch:") {
            let desk=self.desk.as_mut().ok_or_else(||invalid("调度席尚未设立"))?;
            desk.paused=!desk.paused;
        } else if key.starts_with("desk-stop:") {self.order=None;}
        else {
            let limit=key.split(':').nth(2).and_then(|n|n.parse().ok()).ok_or_else(||invalid("调度席金额无效"))?;
            self.order=Some((day,limit));
        }
        Ok(())
    }
}

impl InitialWorld {
    pub(super) fn valid_dispatch(&self,l:&Line,now:i64)->bool {
        let Some(d)=&l.dispatch else {return true};
        let s=&l.site;
        let Some(p)=self.utility(&s.utility) else {return false};
        let Some(base)=self.funded_site_base(&s.customer) else {return false};
        let c=&d.case;
        let Some(q)=self.funded_site_base(&c.load) else {return false};
        let Some(line)=self.enterprises.lines.get(&c.load) else {return false};
        let valid=|r:&Reading,prev:&[String;2],customer:&IndustrialPlant,amount:i64| {
            (l.day+1..=now).contains(&r.day) && r.day>=3 && r.firm==customer.firm()
                && (1..=LIMIT).contains(&r.kwh) && r.sent==s.gross(r.kwh) && r.sent<=LIMIT
                && (r.day-2..=r.day).all(|day|line.method_on(day).and_then(|m|m.inputs_milli.get(KWH))
                    .is_some_and(|n|*n>0 && (day<r.day || i64::from(n.div_ceil(q.batch_scale()))>=amount)))
                && shift_present(&self.ledger,q,(r.day-2) as u32,&prev[0])
                && shift_present(&self.ledger,q,(r.day-1) as u32,&prev[1])
                && shift_present(&self.ledger,p,r.day as u32,&r.generator)
                && shift_present(&self.ledger,customer,r.day as u32,&r.shift)
        };
        let t=c.original.day;
        if q.district_id!=base.district_id || q.polity!=p.polity || c.load==s.customer
            || !valid(&c.original,&c.previous,base,c.shortage) || crate::calendar::date_at_day(t-1).0<1932
            || c.balance<0 || c.balance>=c.shortage || c.shortage>c.original.kwh
            || c.balance>s.net(LIMIT-c.original.sent)
            || l.last.as_ref().is_none_or(|r|r.day<t) {return false;}
        if let Some((start,limit))=d.order {
            return d.desk.is_none() && (t..=now).contains(&start) && now-start<=TERM
                && (1..=MAX_AMOUNT).contains(&limit) && self.technology_known_by(&p.organization(),SUBJECT,start);
        }
        let Some(desk)=&d.desk else {return true};
        let Ok(worker)=self.ledger.opening_class_account(&s.source,0) else {return false};
        let id=key(&s.utility,desk.day);
        if !(t+1..=now).contains(&desk.day) || !self.technology_known_by(&p.organization(),SUBJECT,desk.day-1)
            || desk.amount<=0 || desk.amount%SETUP!=0 || self.ledger.payment_minute(&id)!=Some(desk.day*MINUTES_PER_DAY)
            || !self.ledger.has_payment(&id,&p.account(),&worker,desk.amount,"wage",&s.source) {return false;}
        if desk.cut.as_ref().is_some_and(|a|a.curtailed<=0 || desk.last.as_ref().is_none_or(|b|b.reading.day<a.reading.day)) {
            return false;
        }
        desk.last.iter().chain(&desk.cut).all(|a|{
            let r=&a.reading;
            r.day>desk.day && valid(r,&a.previous,q,r.kwh) && (0..=r.kwh).contains(&a.curtailed)
                && (a.curtailed==0 || self.enterprises.lines.get(&s.customer).and_then(|v|v.method_on(r.day))
                    .and_then(|m|m.inputs_milli.get(KWH)).is_some_and(|n|i64::from(n.div_ceil(base.batch_scale()))>=a.curtailed))
                && l.last.as_ref().is_none_or(|first|first.day!=r.day ||
                    a.curtailed==0 && first.sent<=LIMIT-r.sent && first.generator==r.generator)
        })
    }
}

#[derive(Default)]
pub(super) struct Quota {
    load:String, sent:i64, priority_kwh:i64, denied:i64,
}

impl Quota {
    pub(super) fn for_load(load:String)->Self {Self{load,..Self::default()}}
    pub(super) fn denied(&self)->i64 {self.denied}
    pub(super) fn commit(&mut self,firm:&str,kwh:i64,sent:i64) {
        self.sent+=sent;
        if self.load==firm {self.priority_kwh=kwh;}
    }

    // No capacity is held in advance. An earlier original shift takes its
    // full contractual quantity. A preceding continuity shift can draw only
    // the deficit on its first batch. An idle shift consumes nothing.
    pub(super) fn offer(&mut self,s:&Survey,firm:&str,free:i64,prior:i64,rate:i64,batches:i64)->i64 {
        let left=LIMIT-self.sent;
        let available=s.net(free.clamp(0,left));
        let demand=if firm==s.customer {
            let needed=rate-prior;
            if self.priority_kwh>=needed && available<needed {
                self.denied=needed;
            }
            rate.saturating_mul(batches)
        } else if firm==self.load {rate} else {return 0};
        (demand-prior).min(available)
    }
}
