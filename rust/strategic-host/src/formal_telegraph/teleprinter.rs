//! Both printed copies index one signed order. A missing terminal never
//! changes the mode of an already approved duty.
use super::*;

impl Meeting {
    pub(super) fn wait(&self)->i64 {if self.print {5} else {CONNECT}}
    pub(super) fn stage(&self)->Stage {if self.print {Stage::PrintDuty} else {Stage::Duty}}
    pub(super) fn terms(&self)->&'static str {
        if self.print {"电传转抄5分钟 · 每局纸1、电4"} else {"人工转抄15分钟 · 每局电3"}
    }
}

impl InitialWorld {
    fn printer_demand(&self,c:&Circuit,day:i64)->bool {
        let desk=&self.telegraph.phones.trunks.desk;
        let edge=&c.route.edge;
        self.technology_known_by(&c.route.gov,LONG,day-1)
            && self.switch_prices(c,day).is_some_and(|fee|self.merchant_session(c,day,fee,true).is_some()
                || [desk.current.get(edge),desk.copies.get(edge)].into_iter().flatten().any(|s|{
                    let m=&s.meeting;
                    m.consult.is_none() && s.result.is_some() && (1..=28).contains(&(day-m.day))
                        && !self.ledger.disputed(&m.batch()) && m.ids().iter().all(|id|!self.ledger.disputed(id))
                        && s.paid.keys().all(|a|{
                            let b=self.telegraph.phones.stations[a].site.batch(m.day);
                            !self.ledger.disputed(&b) && !self.ledger.disputed(&format!("{b}:pay"))
                                && m.stage().lots().iter().all(|(g,_)|!self.ledger.disputed(&format!("{b}:{g}")))
                        })
                }))
    }
    pub(in crate::formal_bootstrap) fn teleprinter_site(&self,gov:&str)->bool {
        let day=self.clock.current_day()+1;
        self.telegraph.phones.trunks.lines.values().any(|c|c.route.gov==gov && self.printer_demand(c,day))
    }
    pub(in super::super::super) fn printer_site(&self,gov:&str,a:&str,day:i64)->bool {
        let n=&self.telegraph.phones;
        !n.terminals.contains_key(a) && self.technology_known_by(gov,"teleprinters",day-1)
            && n.trunks.lines.values().any(|c|c.route.gov==gov && c.route.centers.iter().any(|v|v==a)
                && !n.trunks.desk.consent.values().any(|m|m.day==day && m.edge==c.route.edge)
                && self.printer_demand(c,day))
    }
    pub(super) fn dual_terminal(&self,r:&Route,day:i64,live:bool)->bool {
        let n=&self.telegraph.phones;
        r.centers.iter().all(|a|n.terminals.get(a).is_some_and(|w|w.day<day && (!live || {
            let b=n.stations[a].site.batch(w.day);
            !self.ledger.disputed(&b) && !self.ledger.disputed(&format!("{b}:pay"))
                && w.step.lots().iter().all(|(g,_)|!self.ledger.disputed(&format!("{b}:{g}")))
        })))
    }
    pub(super) fn printer_copies(&self,owner:&str)->Vec<(String,String)> {
        let lines=&self.telegraph.phones.trunks;
        let mut rows=Vec::new();
        for s in lines.desk.current.values().chain(lines.desk.copies.values()) {
            let m=&s.meeting;
            let r=&lines.lines[&m.edge].route;
            if !m.print || r.gov!=owner || s.result.is_none(){continue;}
            for (i,a) in r.centers.iter().enumerate(){
                rows.push((String::new(),format!("{a} 局存联 · {} 第{}日第{}分钟 · {} / {} 与 {} / {} 互核货批 #{} {} {} 毫单位至 {} · 本端接通费{}分 · {}",
                    m.edge,m.day,m.wait(),m.who[0].org,m.who[0].actor,m.who[1].org,m.who[1].actor,m.lot,m.good,m.qty,m.destination,m.fee[i],m.ids()[i])));
            }
        }
        rows
    }
    pub(in super::super::super) fn checked_phone_bill(&self,site:&Site,w:&Shift,step:Stage,reference:&str)->Option<i64> {
        if w.step!=step || !(1..=1_000_000).contains(&w.rate) || w.prices.len()!=step.lots().len(){return None;}
        let b=site.batch(w.day);
        let wage=format!("{b}:pay");
        let payer=format!("account:treasury:{}",site.owner);
        let worker=self.ledger.opening_class_account(&site.center,0).ok()?;
        let seller=Ledger::market_account_id(&site.market);
        let mut total=w.rate*step.hours();
        if !self.ledger.has_payment_batch(&b) || self.ledger.payment_minute(&wage)!=Some(w.day*DAY)
            || !self.ledger.has_payment(&wage,&payer,&worker,total,"wage",reference){return None;}
        for ((g,_),&cost) in step.lots().iter().zip(&w.prices) {
            let id=format!("{b}:{g}");
            if cost<=0 || self.ledger.payment_minute(&id)!=Some(w.day*DAY)
                || !self.ledger.has_payment(&id,&payer,&seller,cost,"goods",g){return None;}
            total=total.checked_add(cost).filter(|&v|v<=MAX_AMOUNT)?;
        }
        Some(total)
    }
    pub(in super::super::super) fn validate_printers(&self)->io::Result<()> {
        let net=&self.telegraph.phones;
        let mut crews=BTreeSet::new();
        for (a,w) in &net.terminals {
            let s=net.stations.get(a).ok_or_else(||invalid("未设局即装机"))?;
            let gov=&s.site.owner;
            if !(1..=self.clock.current_day()).contains(&w.day) || !crews.insert((gov,w.day))
                || !self.technology_known_by(gov,"teleprinters",w.day-1)
                || !net.trunks.lines.values().any(|c|c.route.gov==*gov && c.route.centers.contains(a)
                    && c.remaining()==[0,0] && c.paid.last().is_some_and(|p|p.day<w.day))
                || self.checked_phone_bill(&s.site,w,Stage::Printer,&s.site.reference(Stage::Printer)).is_none_or(|bill|
                    w.permit.as_ref().is_some_and(|p|p.site!=s.site || p.step!=w.step || p.signer.is_empty()
                        || p.signed<0 || p.signed>=w.day || w.day-p.signed>28 || !(bill..=MAX_AMOUNT).contains(&p.limit)
                        || !self.technology_known_by(gov,"teleprinters",p.signed)))
                {return Err(invalid("电传终端工料、线路或签发日不符"));}
        }
        Ok(())
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn printer_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has("teleprinters"){return;}
        let n=&self.telegraph.phones;
        for (a,w) in &n.terminals {
            if n.stations[a].site.owner==owner {
                out.installed("teleprinters",w.day,a.as_str(),"自动接线终端及纸带试印");
            }
        }
        for s in n.trunks.desk.current.values().chain(n.trunks.desk.copies.values()) {
            let m=&s.meeting;
            if m.print && s.result.is_some() && n.trunks.lines[&m.edge].route.gov==owner
                && !self.ledger.disputed(&m.batch()) && m.ids().iter().all(|id|!self.ledger.disputed(id)) {
                out.used("teleprinters",m.day,m.edge.as_str(),1,"份双局接线令");
            }
        }
    }
}
