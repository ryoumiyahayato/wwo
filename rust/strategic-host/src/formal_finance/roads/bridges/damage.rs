//! One interruption per open span. A direct hit takes one as-built metre
//! out of service. A separate proof shift follows the usual curing interval.
use super::*;
use crate::transport::{SegmentAvailability,InterruptionCause};

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Hit {
    minute:i64,point:[f64;2],metre:u32,
    pub(super) previous:SegmentAvailability,
    pub(super) work:Vec<Day>,
    pub(super) permit:Option<Permit>,
}

// The 7 m deck uses the transport_approach width in build_procedural_city.
// Project onto the two recorded banks, without extending the ends or adding
// any blast radius. Convert chainage to the original paid metre intervals.
fn direct(s:&Site,p:[f64;2])->Option<u32> {
    let [a,b]=s.banks?;
    let scale=6_371_000_f64.to_radians();
    let cos=((a[1]+b[1])*0.5).to_radians().cos();
    let xy=|q:[f64;2]| [((q[0]-a[0]+180.).rem_euclid(360.)-180.)*scale*cos,(q[1]-a[1])*scale];
    let [x,y]=xy(b);
    let [u,v]=xy(p);
    let n=x*x+y*y;
    let t=(x*u+y*v)/n;
    if !(0.0..=1.0).contains(&t) || (x*v-y*u).abs()>3.5*n.sqrt() {return None;}
    let span=s.span_mm?;
    Some(((t*f64::from(span)/1000.).floor() as u32).min(span.div_ceil(1000)-1))
}

impl InitialWorld {
    pub(super) fn bridge_repair_choices(&self,gov:&str,out:&mut Vec<(String,String)>) {
        let now=self.clock.current_day();
        for (k,v) in &self.finance.roads.bridges.damage {
            let h=v.last().unwrap();
            if h.work.len()==2 {continue;}
            let s=&self.road_sites()[k];
            let name=self.road_name(s);
            if let Some(p)=&h.permit {
                if p.owner==gov {
                    out.push((format!("river:fix:stop:{k}"),format!("撤回次日修桥工令 · {name} · 限{}",
                        self.organization_currency(gov).amount(p.limit))));
                }
            }
            if self.road_owner(s)!=Some(gov){continue;}
            let stage=if let Some(r)=h.work.first(){format!("原段已重建，最早第{}日另付复验",r.day+CURE)}
                else{"待重建受损一米，养护28日后另付复验".into()};
            out.push((String::new(),format!("{name} · 第{}日桥面第{}米中弹封路 · {stage}",h.minute/DAY,h.metre+1)));
            if h.permit.is_some(){continue;}
            for at in 0..2 {
                let Some(q)=self.repair_quote(k,at,gov,now+1) else{continue};
                let cap=q.total().unwrap();
                let place=self.transport.network().node_label(&s.ends[at]).unwrap_or(&s.ends[at]);
                let work=if q.proof(){"复验原核载"}else{"重建受损桥段"};
                let lots=q.lots().into_iter().map(|(g,n)|match g{
                    "machinery"=>format!("机械{n}千分组"),"steel"=>format!("钢{n}千克"),
                    "lumber"=>format!("木材{n}千克"),_=>format!("水泥{n}千克")
                }).collect::<Vec<_>>().join("、");
                out.push((format!("river:fix:{at}:{}:{cap}:{k}",q.load),format!(
                    "签次日{work} · {name} · {place} · {}吨 · {lots}、{}工时 · 合计限{}",
                    q.load/1000,q.hours(),self.organization_currency(gov).amount(cap))));
            }
        }
    }
    pub(super) fn sign_bridge_repair(&mut self,gov:&str,key:&str)->io::Result<()> {
        let now=self.clock.current_day();
        let damage=&mut self.finance.roads.bridges.damage;
        let bad=||invalid("断桥工令已变");
        if let Some(k)=key.strip_prefix("stop:"){
            damage.get_mut(k).and_then(|v|v.last_mut()).ok_or_else(bad)?.permit=None;
            return Ok(());
        }
        let mut f=key.splitn(4,':');
        let at=f.next().and_then(|s|s.parse().ok()).ok_or_else(bad)?;
        let load=f.next().and_then(|s|s.parse().ok()).ok_or_else(bad)?;
        let limit=f.next().and_then(|s|s.parse().ok()).ok_or_else(bad)?;
        let h=damage.get_mut(f.next().ok_or_else(bad)?).and_then(|v|v.last_mut()).ok_or_else(bad)?;
        h.permit=Some(Permit{owner:gov.into(),issued:now,at,load,limit});
        Ok(())
    }
    pub(super) fn validate_bridge_damage(&self,book:&Book,crew:&mut BTreeSet<(String,i64)>)->io::Result<()> {
        let bad=||invalid("桥面弹着位置、抢修工料、核载时间或通行限制不符");
        let now=self.clock.current_day();
        let b=&book.bridges;
        let mut closed=self.transport.paid_bridges().filter_map(|(k,_,_)|
            self.transport.paid_bridge_out(&format!("paid-road:{k}")).then_some(k)).collect::<BTreeSet<_>>();
        for (k,rows) in &b.damage {
            let s=self.road_sites().get(k).ok_or_else(bad)?;
            let base=book.contracts.get(k).and_then(|v|v.first()).filter(|w|w.finished(s)).ok_or_else(bad)?;
            let mut open=base.shifts.last().ok_or_else(bad)?.day*DAY;
            let edge=format!("paid-road:{k}");
            let cap=self.transport.network().segment(&edge).ok_or_else(bad)?.profile.capacity_units;
            if rows.is_empty(){return Err(bad());}
            for (i,h) in rows.iter().enumerate() {
                if h.minute<open || h.minute>self.clock.snapshot().total_minutes || h.work.len()>2
                    || !(-180.0..=180.0).contains(&h.point[0]) || !(-90.0..=90.0).contains(&h.point[1])
                    || direct(s,h.point)!=Some(h.metre) || h.previous.capacity_units>cap
                    || h.previous.cause==Some(InterruptionCause::BrokenBridge)
                    || h.previous.open && h.previous.capacity_units==cap && h.previous.cause.is_some()
                    || h.work.len()<2 && (i+1!=rows.len() || !closed.remove(k.as_str())) {return Err(bad());}
                let old=b.builds[k].iter().find(|r|r.start<=h.metre && h.metre<r.start+r.length).ok_or_else(bad)?;
                let mut earliest=h.minute/DAY+1;
                for (j,q) in h.work.iter().enumerate() {
                    if q.day<earliest || q.day>now || q.at>=2 || q.hit!=Some(h.minute)
                        || q.load!=old.load || q.span!=old.span || q.start!=h.metre || q.length!=u32::from(j==0)
                        || !(1..=1_000_000).contains(&q.rate) || q.prices.len()!=q.lots().len()
                        || self.political_organization(&q.owner).is_none() || !self.technology_known_by(&q.owner,TOPIC,q.day-1)
                        || !crew.insert((q.owner.clone(),q.day))
                        || self.macro_economy.local.get(&q.center).is_none_or(|n|n.unit!=q.unit)
                        || self.macro_economy.markets().get(&q.unit).is_none_or(|m|m.id!=q.market){return Err(bad());}
                    let total=q.total().ok_or_else(bad)?;
                    if q.permit.is_some_and(|(d,n)|d!=q.day-1 || n<total || n>MAX_AMOUNT){return Err(bad());}
                    let batch=q.batch(k);
                    let payer=format!("account:treasury:{}",q.owner);
                    let worker=self.ledger.opening_class_account(&q.center,0)?;
                    let seller=Ledger::market_account_id(&q.market);
                    let pay=format!("{batch}:wage");
                    if !self.ledger.has_payment_batch(&batch) || self.ledger.payment_minute(&pay)!=Some(q.day*DAY)
                        || !self.ledger.has_payment(&pay,&payer,&worker,i64::from(q.hours())*q.rate,"wage",k)
                        || q.lots().into_iter().zip(&q.prices).any(|((g,_),&amount)|{
                            let line=format!("{batch}:{g}");
                            self.ledger.payment_minute(&line)!=Some(q.day*DAY)
                                || !self.ledger.has_payment(&line,&payer,&seller,amount,"goods",g)
                        }) {return Err(bad());}
                    earliest=q.day+CURE;
                    if j==1 {open=q.day*DAY;}
                }
                if h.permit.as_ref().is_some_and(|p|h.work.len()==2 || p.issued<now-1 || p.issued>now
                    || p.issued+1<earliest || p.load!=old.load || p.at>=2 || !(1..=MAX_AMOUNT).contains(&p.limit)
                    || self.political_organization(&p.owner).is_none() || !self.technology_known_by(&p.owner,TOPIC,p.issued)){
                    return Err(bad());
                }
            }
        }
        if !closed.is_empty(){return Err(bad());}
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn record_bridge_hits(&mut self,hits:&[[f64;2]]) {
        let broken=self.transport.paid_bridges().filter_map(|(key,_,_)|{
            let edge=format!("paid-road:{key}");
            if self.transport.paid_bridge_out(&edge){return None;}
            let site=self.road_sites().get(key)?;
            hits.iter().find_map(|&p|Some((key.to_owned(),p,direct(site,p)?)))
        }).collect::<Vec<_>>();
        if broken.is_empty(){return;}
        let minute=self.clock.snapshot().total_minutes;
        for (key,point,metre) in broken {
            let Some(previous)=self.transport.break_paid_bridge(&format!("paid-road:{key}")) else{continue};
            self.finance.roads.bridges.damage.entry(key).or_default().push(
                Hit{minute,point,metre,previous,work:Vec::new(),permit:None});
        }
        self.refresh_administrative_markets();
    }
    pub(in crate::formal_bootstrap) fn bridge_damage_day(&self,edge:&str)->Option<i64> {
        let h=self.finance.roads.bridges.damage.get(edge.strip_prefix("paid-road:")?)?.last()?;
        (h.work.len()<2 && self.transport.paid_bridge_out(edge)).then_some(h.minute/DAY)
    }
    pub(in crate::formal_bootstrap) fn bridge_survey_target(&self,edge:&str,owner:&str,station:&str)->Option<[f64;2]> {
        let s=self.road_sites().get(edge.strip_prefix("paid-road:")?)?;
        if self.road_owner(s)!=Some(owner){return None;}
        self.bridge_survey_record(edge,owner,station,self.bridge_damage_day(edge)?,self.clock.current_day())
    }
    pub(in crate::formal_bootstrap) fn bridge_survey_record(&self,edge:&str,owner:&str,station:&str,
        damage_day:i64,day:i64)->Option<[f64;2]> {
        let k=edge.strip_prefix("paid-road:")?;
        let s=self.road_sites().get(k)?;
        if day<damage_day || self.political_organization(owner).is_none(){return None;}
        self.finance.roads.bridges.damage.get(k)?.iter().find(|h|h.minute/DAY==damage_day
            && h.work.get(1).is_none_or(|q|q.day>=day))?;
        Some(s.approaches?[s.ends.iter().position(|p|p==station)?])
    }
    fn repair_quote(&self,k:&str,at:usize,gov:&str,day:i64)->Option<Day> {
        let b=&self.finance.roads.bridges;
        let h=b.damage.get(k)?.last()?;
        let s=self.road_sites().get(k)?;
        let edge=format!("paid-road:{k}");
        let manual=self.player_directs(gov);
        if h.work.len()>=2 || h.minute/DAY>=day || !self.transport.paid_bridge_out(&edge)
            || self.road_owner(s)!=Some(gov) || !self.technology_known_by(gov,TOPIC,day-1)
            || !self.public_works_authorized(gov,manual.then_some(self.player.as_str()))
            || !manual && self.fiscal_standing(gov).is_none_or(|v|v.under_pressure)
            || !b.clear(k,&self.ledger) || !self.finance.roads.contracts.get(k)?.iter().all(|w|w.clean(&self.ledger,k))
            || h.work.first().is_some_and(|q|day-q.day<CURE || !q.clear(k,&self.ledger)){return None;}
        let r=b.builds.get(k)?.iter().find(|r|r.start<=h.metre && h.metre<r.start+r.length)?;
        let center=self.administrative_market_book()?.districts.get(s.districts.get(at)?)?.0.clone();
        let node=self.macro_economy.local.get(&center)?;
        let unit=node.unit.clone();
        if self.market_unit_at(&s.ends[at])?!=unit{return None;}
        let market=self.macro_economy.markets().get(&unit)?.id.clone();
        let rate=node.paid_sector_work(day*DAY)[1].0.filter(|n|(1..=1_000_000).contains(n))?;
        let mut q=Day{hit:Some(h.minute),owner:gov.into(),at,day,center,unit,market,span:r.span,load:r.load,
            start:h.metre,length:u32::from(h.work.is_empty()),rate,prices:vec![],permit:None};
        for (good,n) in q.lots(){
            if self.org_registry.allocation.stopped(gov,good) || self.org_registry.allocation.stopped(&edge,good){return None;}
            q.prices.push(self.macro_economy.construction_input_quote(&q.unit,&q.center,good,n).ok()?);
        }
        let cash=self.ledger.default_account(gov)?;
        let free=i128::from(self.discretionary_cash(gov))-i128::from(self.wages.unpaid_for(cash.account_id));
        let total=q.total()?;
        (total<=cash.available && i128::from(total)<=free/if manual {1}else{28}).then_some(q)
    }
    pub(in crate::formal_bootstrap::finance::corridor_works::roads) fn repair_damaged_bridges(
        &mut self,day:i64,minute:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<BTreeSet<String>> {
        let mut busy=BTreeSet::new();
        let mut keys=Vec::new();
        for (k,hits) in &mut self.finance.roads.bridges.damage {
            let h=hits.last_mut().unwrap();
            if h.permit.as_ref().is_some_and(|p|p.issued<day-1){h.permit=None;}
            if h.work.len()<2 {keys.push(k.clone());}
        }
        for k in keys {
            let s=&self.road_sites()[&k];
            let Some(gov)=self.road_owner(s) else{continue};
            let permit=self.finance.roads.bridges.damage[&k].last().unwrap().permit.as_ref();
            if busy.contains(gov) || self.player_directs(gov)!=permit.is_some(){continue;}
            let candidate=(0..2).find_map(|at|{
                let mut q=self.repair_quote(&k,at,gov,day)?;
                if let Some(p)=permit {
                    if p.owner!=gov || p.at!=at || p.issued!=day-1 || q.total()? > p.limit {return None;}
                    q.permit=Some((p.issued,p.limit));
                }
                let input=local.get_mut(&q.center)?;
                let hours=*input.resources.district_budget(s.districts[at])?;
                let time=f64::from(q.hours());
                (input.hours.is_finite() && hours.is_finite() && input.hours>=time && hours>=time
                    && (input.classes[0]*input.people).floor()*8.>=time).then_some(q)
            });
            if let Some(q)=candidate {
                busy.insert(q.owner.clone());
                self.pay_bridge(&k,q,minute,local)?;
            }
        }
        Ok(busy)
    }
}
