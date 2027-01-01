//! One original improved Smet chamber. Completed coke stays with the operating
//! works. One live coal ticket and the latest completed ticket survive.
use super::*;
pub(super) const OVEN: &str = "site:yuzovka_chamber";
const COKE: u64 = NET * 65 / 100;
const WATER: u64 = 3029;
const DAY: i64 = MINUTES_PER_DAY;

#[derive(Clone,Copy,Debug,PartialEq)]
enum Stage { Warm(usize), Load, Quench, Clear }

impl Stage {
    fn goods(self)->[i64;3] {
        // Four days of external heat, paid as burned. First hour also
        // needs wood at twice the mass. No export of oven gas or heat.
        match self {
            Self::Warm(i)=>[1228+i64::from(i<2),if i==0 {103} else {0},0],
            Self::Quench=>[1,0,2],
            _=>[0;3],
        }
    }
    fn water(self)->u64 { if self==Self::Quench {WATER} else {0} }
    fn handling(self)->i64 {
        let kg=match self {Self::Warm(_)=>0, Self::Quench=>COKE, _=>NET};
        (kg as i64*15+999)/1000
    }
    fn at(i:usize)->Self { if i<4 {Self::Warm(i)} else {Self::Load} }
}

impl Firing {
    pub(super) fn retain(&self,cutoff:i64,live:&mut crate::formal_ledger::Retention) {
        for w in &self.paid {w.retain(cutoff,live);}
    }
    pub(super) fn valid(&self,ledger:&Ledger,now:i64,mine_time:i64)->bool {
        let Some(start)=self.paid.first().map(|w|w.minute) else {return false};
        if self.paid.len()>5 || mine_time<=0 || start>now || start<=mine_time || start-mine_time<2*DAY
            || self.interrupted_days>((start-mine_time)/DAY-2) as u64
            || self.spent_wood%103!=0 || self.spent_wood/103>self.interrupted_days
            || self.spent_wood/103<self.interrupted_days.div_ceil(4)
            || self.spent_coal<1228*self.interrupted_days || self.spent_coal>1229*self.interrupted_days
            || self.spent_pay<0 || self.spent_goods<0
            || (self.spent_pay>0)!=(self.interrupted_days>0)
            || (self.spent_goods>0)!=(self.interrupted_days>0) {return false;}
        self.paid.iter().enumerate().all(|(i,w)|w.minute==start.saturating_add(i as i64*DAY)
            && w.valid(ledger,now,Stage::at(i)))
    }
    fn next(&self,t:i64)->Stage {
        match self.paid.last() {
            None=>Stage::Warm(0),
            Some(w) if w.minute+DAY!=t=>if self.paid.len()==5 {Stage::Clear} else {Stage::Warm(0)},
            _ if self.paid.len()==5=>Stage::Quench,
            _=>Stage::at(self.paid.len()),
        }
    }
    fn bill(&self,last:Option<&Watch>)->String {
        let mut coal=i128::from(self.spent_coal);
        let mut wood=i128::from(self.spent_wood);
        let mut goods=i128::from(self.spent_goods);
        let mut wages=i128::from(self.spent_pay);
        let mut parts=0;
        for w in self.paid.iter().chain(last) {
            coal+=i128::from(w.inputs[0]);
            wood+=i128::from(w.inputs[1]);
            parts+=w.inputs[2];
            goods+=i128::from(w.materials);
            wages+=i128::from(w.wages);
        }
        format!("每 8 小时监工、炉工各 1 岗。含中断预热 {} 日，另耗煤 {coal} 千克、木 {wood} 千克、机械 {parts} 毫标准机组，料款 {goods}、工资 {wages} 生丁。",self.interrupted_days)
    }
}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Watch {
    minute:i64,
    watches:i64,
    wages:i64,
    materials:i64,
    inputs:[i64;3],
    water_l:u64,
}

#[derive(Clone,Debug,Default,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Firing {
    // Four consecutive paid preheats, then the first day under charge.
    paid:Vec<Watch>,
    interrupted_days:u64,
    spent_coal:u64,
    spent_wood:u64,
    spent_pay:i64,
    spent_goods:i64,
}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Yard {
    latest: Charge,
    last: Watch,
    loads:u64,
    spoiled:u64,
    withdrawn:u64,
    last_issue:Option<(i64,u64)>,
}

impl Watch {
    pub(super) fn retain(&self,cutoff:i64,live:&mut crate::formal_ledger::Retention) {
        if self.minute < cutoff {
            live.ids.insert(format!("private-wage:{OVEN}:{}",self.minute));
            if self.materials>0 { live.ids.insert(format!("factory-spot-inputs:{OVEN}:{}",self.minute)); }
        }
    }

    fn valid(&self,ledger:&Ledger,now:i64,stage:Stage) -> bool {
        let t=self.minute;
        let wage=format!("private-wage:{OVEN}:{t}");
        let material=format!("factory-spot-inputs:{OVEN}:{t}");
        t>0 && t<=now && t%DAY==0 && (1..=2).contains(&self.watches)
            && self.water_l==stage.water() && self.inputs==stage.goods()
            && self.wages>0 && ledger.payment_minute(&wage)==Some(t)
            && ledger.has_payment(&wage,ACCOUNT,&format!("account:cohort:producers:{CENTER}:0"),self.wages,"wage",OVEN)
            && if self.inputs==[0;3] {self.materials==0 && ledger.payment_minute(&material).is_none()}
                else {self.materials>0 && ledger.payment_minute(&material)==Some(t)
                    && ledger.has_payment(&material,ACCOUNT,SOURCE,self.materials,"goods",CENTER)}
    }
}

impl Charge {
    pub(super) fn last_watch(&self)->Option<i64> {
        self.firing.as_ref()?.paid.last().map(|w|w.minute)
    }
    pub(crate) fn charged(&self)->bool {
        self.firing.as_ref().is_some_and(|f|f.paid.len()==5)
    }
    pub(crate) fn oven_note(&self, now:i64) -> Option<String> {
        let f=self.firing.as_ref()?;
        let late=now-f.paid.last()?.minute>=DAY;
        let status=match (f.paid.len(),late) {
            (5,true)=>"缺连续班，冷炉隔离待清",
            (5,false)=>"装炉后已结 24 小时，尚未出焦",
            (_,true)=>"预热中断，净煤未装炉",
            _=>"预热中，净煤未装炉",
        };
        Some(format!("改良斯梅特单室，{status}。预热已结 {} / 4 日。{}",f.paid.len().min(4),f.bill(None)))
    }
}

// A proxy for one existing works pond. No opening stock, potable water,
// irrigation entitlement or carry-over. Normal annual rain is not a gauge.
fn pond(weather:Option<crate::l0_seasons::CropDay>)->bool {
    use crate::l0_seasons::{Season,Shock};
    weather.is_some_and(|w|w.shock==Shock::None && w.season!=Season::Winter)
        && AdminId::from_pixel(FIELD).and_then(crate::resource_geography::district_natural_traits)
            .and_then(|d|d.annual_precipitation_mm)
            .is_some_and(|mm|mm.is_finite() && (mm*4000./365.).floor()>=WATER as f64)
}

impl crate::formal_macro::MacroEconomy {
    fn chamber_quote(&self,minute:i64,ledger:&Ledger,bp:u16,watches:i64,
        hours:f64,adults:i64,protected:i64,weather:Option<crate::l0_seasons::CropDay>)
        ->Option<(Stage,Watch,i64,f64)> {
        let node=self.local.get(CENTER)?;
        let lot=node.yuzovka.as_deref()?;
        if lot.delivered? >= minute || lot.loss_kg!=0. || lot.picked_kg!=NET
            || minute%DAY!=0 || !(1..=2).contains(&watches) || !node.short_legs.started()
            || node.unit!="russian_empire" {return None;}
        let stage=lot.firing.as_ref().map_or(Stage::Warm(0),|f|f.next(minute));
        if stage!=Stage::Clear && !pond(weather) {return None;}
        let transfer=match stage {Stage::Warm(_)=>0,Stage::Quench=>COKE,_=>NET};
        if node.short_legs.remaining_dock < transfer as f64/1000. {return None;}
        let pay=self.pm_wages(CENTER,"coke_works",bp);
        let skilled=i64::from(pay("skilled_worker",None)?);
        let plain=i64::from(pay("laborer",None)?);
        // Three 8-hour watches. Clearing is one separate staffed shift.
        // Pumping costs one additional 16-person-hour shift on discharge.
        let crews=(if stage==Stage::Clear {1} else {3})+i64::from(stage==Stage::Quench);
        let hands=crews*2*watches+i64::from(transfer>0);
        let used=(crews*2*480+stage.handling()) as f64/60.;
        if hands>adults || used>hours {return None;}
        let wages=((skilled+plain)*480*crews+plain*stage.handling()+59999)/60000;
        let inputs=stage.goods();
        let mut cost=0.;
        for (id,q) in GOODS.into_iter().zip(inputs) {
            if q==0 {continue;}
            let amount=q as f64/1000.;
            let stock=node.goods.get(id)?;
            let claimed=self.industrial_orders.get(CENTER).and_then(|m|m.get(id))
                .map_or(0.,|q|(q.ordered-q.taken).max(0.)+q.pending_assets);
            if stock.inventory<amount+claimed+node.funded_daily_orders(id)+node.workshop_exports(id)
                || self.markets.get(&node.unit)?.commodities.get(id)?.inventory<amount {return None;}
            cost+=amount*stock.input_price();
        }
        let materials=cost.ceil() as i64;
        if !cost.is_finite() || (inputs!=[0;3] && materials<=0) || wages<=0
            || ledger.operating_cash(ACCOUNT,FIRM)<materials.checked_add(wages)?.checked_add(protected)?
            || ledger.room_for_receipt(SOURCE)?<materials
            || ledger.room_for_receipt(&format!("account:cohort:producers:{CENTER}:0"))?<wages {return None;}
        Some((stage,Watch {minute,watches,wages,materials,inputs,water_l:stage.water()},hands,used))
    }

    pub(crate) fn work_chamber(&mut self,minute:i64,ledger:&mut Ledger,bp:u16,watches:i64,
        hours:&mut f64,adults:&mut i64,protected:i64,weather:Option<crate::l0_seasons::CropDay>)
        ->std::io::Result<i64> {
        let Some((stage,watch,hands,used))=self.chamber_quote(minute,ledger,bp,watches,*hours,*adults,
            protected,weather) else {return Ok(0)};
        let node=self.local.get_mut(CENTER).unwrap();
        let mut firing=node.yuzovka.as_ref().unwrap().firing.clone().unwrap_or_default();
        if stage==Stage::Warm(0) {
            for old in firing.paid.drain(..) {
                firing.interrupted_days+=1;
                firing.spent_coal+=old.inputs[0] as u64;
                firing.spent_wood+=old.inputs[1] as u64;
                firing.spent_pay=firing.spent_pay.checked_add(old.wages)
                    .ok_or_else(||crate::formal_macro::invalid("chamber wage overflow"))?;
                firing.spent_goods=firing.spent_goods.checked_add(old.materials)
                    .ok_or_else(||crate::formal_macro::invalid("chamber cost overflow"))?;
            }
        }
        node.fund_owner_wages(ledger,CENTER,minute,ACCOUNT,FIRM,OVEN,watch.materials,watch.wages)?;
        for (id,milli) in GOODS.into_iter().zip(watch.inputs) {
            if milli==0 {continue;}
            let units=milli as f64/1000.;
            let stock=node.goods.get_mut(id).unwrap();
            node.history.fill(&mut self.trade_sequence,self.inputs.indexes[id],stock.input_price(),units);
            #[cfg(test)]
            crate::formal_macro::l1_split_ledger::mutation(Some(CENTER),id,
                crate::formal_macro::l1_split_ledger::Kind::Industry,units,stock.inventory);
            stock.inventory-=units;
            self.markets.get_mut(&node.unit).unwrap().commodities.get_mut(id).unwrap().inventory-=units;
            let order=self.industrial_orders.entry(CENTER.into()).or_default().entry(id.into()).or_default();
            order.ordered+=units;
            order.taken+=units;
        }
        let transfer=match stage {Stage::Warm(_)=>0,Stage::Quench=>COKE,_=>NET};
        node.short_legs.remaining_dock-=transfer as f64/1000.;
        if matches!(stage,Stage::Clear|Stage::Quench) {
            let latest=*node.yuzovka.take().unwrap();
            let (mut loads,mut spoiled,withdrawn,last_issue)=node.yuzovka_coke.as_ref()
                .map_or((0,0,0,None),|y|(y.loads,y.spoiled,y.withdrawn,y.last_issue));
            #[cfg(test)] {
                use crate::formal_macro::l1_split_ledger::{mutation,Kind};
                let input=NET as f64/1000.;
                mutation(Some(CENTER),"coal",if stage==Stage::Clear {Kind::Loss} else {Kind::Industry},input,input);
                if stage==Stage::Quench {
                    mutation(Some(CENTER),"coke",Kind::Recipe,COKE as f64/1000.,(loads*COKE-withdrawn) as f64/1000.);
                }
            }
            if stage==Stage::Quench {loads+=1;} else {spoiled+=1;}
            node.yuzovka_coke=Some(Box::new(Yard{latest,last:watch,loads,spoiled,withdrawn,last_issue}));
        } else {
            firing.paid.push(watch);
            node.yuzovka.as_mut().unwrap().firing=Some(firing);
        }
        *hours-=used;
        *adults-=hands;
        *self.industrial_hours.entry(CENTER.into()).or_default()+=used;
        self.record_factory_shift(CENTER,OVEN,Default::default(),used,0.);
        Ok((hands+watches-1)/watches)
    }
}

impl Yard {
    pub(in crate::formal_macro) fn retain(&self,cutoff:i64,live:&mut crate::formal_ledger::Retention) {
        self.latest.retain(cutoff,live);
        self.last.retain(cutoff,live);
    }

    pub(super) fn valid(&self,ledger:&Ledger,now:i64,mine:&crate::mineral_lifecycle::Deposit,
        active:Option<&Charge>,batches:i64) -> bool {
        let t=self.last.minute;
        let cold=self.last.water_l==0;
        self.loads.saturating_add(self.spoiled)>0 && self.loads.saturating_add(self.spoiled) <= (t.max(0)/DAY) as u64/8
            && self.latest.backed(ledger,now,mine)
            && self.last.valid(ledger,now,if cold {Stage::Clear} else {Stage::Quench})
            && self.latest.firing.as_ref().is_some_and(|f|f.valid(ledger,now,self.latest.minute)
                && f.paid.len()==5 && if cold {self.spoiled>0 && f.paid[4].minute<t-DAY}
                    else {self.loads>0 && f.paid[4].minute==t-DAY})
            && active.is_none_or(|c| c.minute>t)
            && u128::from(mine.extracted_milli()) >= (u128::from(self.cycles())+u128::from(active.is_some()))*u128::from(RAW)
            && self.withdrawn<=self.loads*COKE && self.withdrawn<= (batches.max(0) as u64).saturating_mul(6000)
            && self.loads*COKE-self.withdrawn < 6000+COKE
            && match self.last_issue {
                None => self.withdrawn==0,
                Some((at,kg)) => at>8*DAY && at<=now && at%DAY==0 && kg>0 && kg<=self.withdrawn && kg<6000+COKE
                    && (cold || at>t || self.withdrawn<=(self.loads-1)*COKE),
            }
    }

    pub(super) fn cycles(&self)->u64 { self.loads+self.spoiled }
    pub(super) fn last_watch(&self)->i64 { self.last.minute }
    pub(crate) fn available(&self) -> i64 { (self.loads*COKE-self.withdrawn) as i64 }
    pub(in crate::formal_macro) fn stock(&self,good:&str) -> f64 {
        if good=="coke" { self.available() as f64/1000. } else {0.}
    }
    pub(crate) fn issue(&mut self,minute:i64,kg:i64) {
        if kg<=0 { return; }
        assert!(kg<=self.available() && self.last.minute < minute);
        #[cfg(test)]
        crate::formal_macro::l1_split_ledger::mutation(Some(CENTER),"coke",
            crate::formal_macro::l1_split_ledger::Kind::Industry,kg as f64/1000.,self.stock("coke"));
        self.withdrawn+=kg as u64;
        self.last_issue=Some((minute,kg as u64));
    }

    pub(crate) fn notes(&self) -> Vec<String> {
        let f=self.latest.firing.as_ref().unwrap();
        let mut rows=self.latest.notes().to_vec();
        let result=if self.last.water_l==0 {format!("清冷炉，隔离 {NET} 千克，无出焦")}
            else {format!("48 小时出焦 {COKE} 千克，淬水 {WATER} 升")};
        rows.push(format!("改良斯梅特单室第 {} 分钟{result}。{}",self.last.minute,f.bill(Some(&self.last))));
        rows.push(format!("累计冷损 {} 千克，出焦 {} 千克，高炉实领 {} 千克，余 {} 千克。",
            self.spoiled*NET,self.loads*COKE,self.withdrawn,self.available()));
        if let Some((minute,kg)) = self.last_issue {
            rows.push(format!("最近一次高炉领焦在第 {minute} 分钟，实领 {kg} 千克。"));
        }
        rows
    }
}
