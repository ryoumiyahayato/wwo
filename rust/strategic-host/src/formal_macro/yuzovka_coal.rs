//! A single captive load from the Central shaft to the works. No sale,
//! coke credit, reuse of oven gas or right to install another steam pump.
use crate::{administrative::AdminId, formal_clock::MINUTES_PER_DAY, formal_ledger::{Ledger, SOURCE}};
use serde::{Deserialize, Serialize};
mod oven;
pub(crate) use oven::Yard;

pub(crate) const CENTER: &str = "market:center:hub:russian_empire:yuzovka";
pub(crate) const FIRM: &str = "firm:new_russia_yuzovka";
const ACCOUNT: &str = "account:new_russia_yuzovka";
const SITE: &str = "site:yuzovka_central";
const FIELD: u16 = 867;
const RAW: u64 = 5015;
// St Hilda hand-picking, Forster & Ayton (1892), pp. 26–27, as a proxy.
// The ash remaining in the picked coal is not a second refuse stream.
const NET: u64 = RAW * 98 / 100;
const GOODS: [&str; 3] = ["coal", "timber", "machinery"];

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Charge {
    minute: i64,
    delivered: Option<i64>,
    raw_kg: u64,
    picked_kg: u64,
    cars: i64,
    jobs: [i64;3],
    watches: i64,
    haul_minutes: i64,
    // kg of coal and timber, thousandths of a 3500 kg machinery unit.
    inputs_milli: [i64;3],
    materials: i64,
    wages: i64,
    loss_kg: f64,
    #[serde(default, skip_serializing_if="Option::is_none")]
    firing: Option<Box<oven::Firing>>,
    // Only one paid train may follow a physically loaded cold oven.
    #[serde(default,skip_serializing_if="Option::is_none")]
    next: Option<Box<Charge>>,
}

fn source(d: &crate::mineral_lifecycle::Deposit) -> bool {
    d.discovered() && d.anchor() == [37.80,48.10]
}

// Eight 40-pood tubs at the later recorded size, used only to bound
// one 300-pood chamber. Charge both ends at the short-haul handling rate.
const CARS: i64 = (RAW as i64 + 654) / 655;
const HANDLING: i64 = (RAW as i64 * 30 + 999) / 1000;

impl Charge {
    pub(crate) fn notes(&self) -> [String;3] {
        let [coal,timber,parts] = self.inputs_milli;
        let [hands,skilled,engineers] = self.jobs;
        let delivery = self.delivered.map_or_else(|| "厂内在途".to_owned(), |minute|
            format!("第 {minute} 分钟交厂封存"));
        [
            format!("中央井第 {} 分钟采出 {} 千克，拣矸 {} 千克，净煤 {} 千克，{} 车。{}{}。",
                self.minute,self.raw_kg,self.raw_kg-self.picked_kg,self.picked_kg,self.cars,delivery,
                if self.firing.is_none() {"，尚未炼焦"} else {""}),
            format!("实领煤 {coal} 千克、原木 {timber} 千克、机械 {parts} 毫标准机组（{:.1} 千克），已付料款 {} 生丁。",
                parts as f64 * 3.5,self.materials),
            format!("普通工 {hands} 岗、技工 {skilled} 岗、工程技工 {engineers} 岗、井车工 1 岗，各 8 小时分 {} 班。另计装卸 {} 分钟。合付工资 {} 生丁。",
                self.watches,self.haul_minutes,self.wages),
        ]
    }

    pub(super) fn stock(&self, good: &str) -> f64 {
        if good == "coal" { (self.picked_kg as f64 - self.loss_kg) / 1000.
            + self.next.as_ref().map_or(0.,|n| n.stock(good)) } else { 0. }
    }

    pub(super) fn storage_loss(&mut self, rate: f64) -> f64 {
        let loss = self.stock("coal") * rate;
        self.loss_kg += loss * 1000.;
        loss
    }

    pub(super) fn retain(&self, cutoff: i64, live: &mut crate::formal_ledger::Retention) {
        if let Some(firing) = &self.firing { firing.retain(cutoff,live); }
        if let Some(next)=&self.next { next.retain(cutoff,live); }
        if self.minute < cutoff {
            live.ids.insert(format!("private-wage:{SITE}:{}",self.minute));
            live.ids.insert(format!("factory-spot-inputs:{SITE}:{}",self.minute));
        }
    }

    fn backed(&self, ledger:&Ledger, now:i64, mine:&crate::mineral_lifecycle::Deposit) -> bool {
        let t = self.minute;
        let wage = format!("private-wage:{SITE}:{t}");
        let materials = format!("factory-spot-inputs:{SITE}:{t}");
        t > 0 && t <= now && t % MINUTES_PER_DAY == 0 && self.raw_kg == RAW && self.picked_kg == NET
            && self.cars == CARS && self.haul_minutes == HANDLING && (1..=2).contains(&self.watches)
            && self.delivered == t.checked_add(MINUTES_PER_DAY).filter(|&due|due <= now)
            // Grade and lift factors are each bounded by four. Never
            // reprice an old delivery at the mine's later working depth.
            && (77..=305).contains(&self.jobs[0]) && (41..=161).contains(&self.jobs[1])
            && (10..=37).contains(&self.jobs[2])
            && (101..=302).contains(&self.inputs_milli[0]) && self.inputs_milli[1] == 81
            && (3..=6).contains(&self.inputs_milli[2]) && self.loss_kg == 0.
            && source(mine) && mine.extracted_milli() >= RAW
            && mine.extraction_at(t / MINUTES_PER_DAY).is_none_or(|n| n >= RAW)
            && self.materials > 0 && self.wages > 0
            && ledger.payment_minute(&wage) == Some(t) && ledger.payment_minute(&materials) == Some(t)
            && ledger.has_payment(&wage, ACCOUNT, &format!("account:cohort:producers:{CENTER}:0"),self.wages,"wage",SITE)
            && ledger.has_payment(&materials, ACCOUNT, SOURCE,self.materials,"goods",CENTER)
    }
}

impl super::MacroEconomy {
    pub(crate) fn validate_yuzovka_charge(&self, enabled:bool, chamber:bool, repeat:bool, batches:i64,
        ledger:&Ledger, now:i64) -> std::io::Result<()> {
        let mut booked = 0u64;
        for (id,node) in &self.local {
            if let Some(ticket) = &node.yuzovka {
                if !enabled || id != CENTER || node.unit != "russian_empire"
                    || ticket.firing.as_ref().is_some_and(|f| !chamber || !f.valid(ledger,now,ticket.minute,repeat))
                    || !ticket.continuity(repeat,node.yuzovka_coke.as_deref())
                    || !self.minerals.get(FIELD,"coal").is_some_and(|d|ticket.backed(ledger,now,d)) {
                    return Err(super::invalid("invalid Yuzovka Central shaft delivery"));
                }
                booked = 1;
                if let Some(next)=&ticket.next {
                    if !repeat || !ticket.can_follow(next.minute) || next.next.is_some() || next.firing.is_some()
                        || !self.minerals.get(FIELD,"coal").is_some_and(|d|
                            d.extracted_milli()>=2*RAW && next.backed(ledger,now,d)) {
                        return Err(super::invalid("invalid second Yuzovka pit train"));
                    }
                    booked+=1;
                }
            }
            if let Some(yard) = &node.yuzovka_coke {
                if !enabled || !chamber || id!=CENTER || node.unit!="russian_empire"
                    || !self.minerals.get(FIELD,"coal").is_some_and(|d|
                        yard.valid(ledger,now,d,node.yuzovka.as_deref(),batches,repeat)) {
                    return Err(super::invalid("invalid captive coke balance"));
                }
            }
        }
        if enabled {
            let archive = self.local.get(CENTER).and_then(|n|n.yuzovka_coke.as_deref());
            let active = self.local.get(CENTER).and_then(|n|n.yuzovka.as_deref());
            let mut receipts=0u64;
            let mut last=None;
            for r in ledger.personal_receipts(FIRM).filter(|r|!r.incoming && r.kind=="wage") {
                if r.reference==SITE {receipts+=1;}
                if r.reference==oven::OVEN {last=last.max(Some(r.minute));}
            }
            if receipts<booked+u64::from(archive.is_some())
                || receipts>booked+archive.map_or(0,Yard::cycles)
                || last!=active.and_then(Charge::last_watch).or_else(||archive.map(Yard::last_watch)) {
                return Err(super::invalid("missing Yuzovka captive charge or wage"));
            }
        }
        Ok(())
    }

    // Only paid, live ore carriage can substantiate missing ore. All open
    // coke commitments, including carts, are protected by the caller.
    pub(crate) fn central_order(&self, plant:&crate::formal_enterprise::IndustrialPlant,
        a:&super::PlantAssessment, ledger:&Ledger, coke:f64, transport:&crate::transport::operations::Operations) -> bool {
        if a.center != CENTER || a.labor_batches <= 0 || !a.commissioned_batches.is_some_and(|n|n>0)
            || a.replacement_margin <= 0. || a.rounded_surplus < 0
            || !a.available_cash.is_some_and(|cash|cash >= a.required_cash)
            || !coke.is_finite() || coke < 0. { return false; }
        if !a.missing_materials.iter().any(|m|m.good=="coke")
            || !plant.outputs.get("pig_iron").is_some_and(|&lot| self.plant_commission(plant,CENTER,"pig_iron",lot)>0) {
            return false;
        }
        // A later regular shift may already have used the observed shelf.
        let mut short = false;
        for (id,&kg) in &plant.inputs {
            let shelf = (self.local[CENTER].goods[id].inventory.max(0.)*1000.).floor() as i64;
            let deficit = kg.saturating_sub(plant.remaining_material_milli(id)).saturating_sub(shelf);
            if deficit <= 0 { continue; }
            match id.as_str() {
                "coke" => short = deficit > (coke * 1000.).ceil() as i64,
                "iron_ore" => {
                    let paid = self.fulfillable_shipments().filter(|s|s.commodity=="iron_ore" && s.deliverable_with(transport)
                        && self.receiving_market(s)==CENTER && s.carriage.as_ref().is_some_and(|c|
                            matches!(c.settlement, super::SettlementMode::OpenMarket) && c.fare_centimes>0
                            && s.check_payments(c,ledger,&self.markets[&s.origin].id,&self.markets[&s.destination].id)))
                        .map(|s|s.received_units()).sum::<f64>();
                    if (paid*1000.).floor() < deficit as f64 { return false; }
                }
                _ => return false,
            }
        }
        short
    }

    pub(crate) fn receive_central_charge(&mut self, minute:i64) {
        if let Some(ticket) = self.local.get_mut(CENTER).and_then(|n|n.yuzovka.as_mut()) {
            if ticket.minute.checked_add(MINUTES_PER_DAY) == Some(minute) {
                ticket.delivered = Some(minute);
            }
            if let Some(next)=ticket.next.as_mut().filter(|n|n.minute.checked_add(MINUTES_PER_DAY)==Some(minute)) {
                next.delivered=Some(minute);
            }
        }
    }

    pub(crate) fn chamber_need(&self,plant:&crate::formal_enterprise::IndustrialPlant,
        a:&super::PlantAssessment,due:f64)->(i64,f64) {
        // The shift copy already includes the real captive balance plus
        // prepaid goods. Keep newly arrived stock and open commitments separate.
        let shelf=(self.local[CENTER].goods["coke"].inventory.max(0.)*1000.).floor() as i64;
        let net=plant.inputs["coke"].saturating_sub(plant.remaining_material_milli("coke"))
            .saturating_sub(shelf).saturating_sub((due*1000.).ceil() as i64);
        (net,a.replacement_margin.min(a.rounded_surplus as f64))
    }

    pub(crate) fn follow_order(&self,t:i64,(kg,margin):(i64,f64))->Option<(i64,f64)> {
        let load=self.local[CENTER].yuzovka.as_ref()?;
        let after=kg-oven::COKE as i64;
        (after>0 && load.can_follow(t) && load.next.is_none()).then_some((after,margin))
    }

    // A dedicated pit tram, one driver plus both handling ends. The shared
    // warehouse takes custody at dispatch but the charge is sealed in transit.
    fn central_quote(&self, input:&super::LocalInputs, other:bool, minute:i64, ledger:&Ledger,
        bp:u16, watches:i64, hours:f64, adults:i64, protected:i64, queue:bool)
        -> Option<(Charge,super::resources::ResourceDay,i64,f64)> {
        let node = self.local.get(CENTER)?;
        let field = AdminId::from_pixel(FIELD)?;
        let deposit = self.minerals.get(FIELD,"coal")?;
        let tonnes = RAW as f64 / 1000.;
        let index = self.commodity_index("coal")?;
        if node.unit != "russian_empire" || node.yuzovka.is_some()!=queue || !source(deposit)
            || node.yuzovka.as_ref().is_some_and(|c| c.next.is_some() || !c.can_follow(minute))
            || !input.resources.is_mineral(index) || deposit.shaft_closed(minute / MINUTES_PER_DAY)
            || minute <= 0 || minute % MINUTES_PER_DAY != 0 || !(1..=2).contains(&watches)
            || !node.short_legs.started() || node.short_legs.remaining_dock < tonnes
            || self.free_indoor_tonnes(CENTER)? < NET as f64/1000. { return None; }
        // Scale the existing steam drainage rate, not the later annual
        // output of the whole mine. Grade increases the paid working time.
        let pm = crate::tech_pm::catalog().method("coal_mine.steam_drainage").ok()?;
        let batch = i64::from(*pm.outputs_milli.get("coal")?);
        if batch != 25_000 || pm.hours_per_worker != 8 || pm.labor.len()!=3 { return None; }
        let rate = pm.daily_hours() as f64 * 1000. / batch as f64;
        let nominal = rate * tonnes;
        let effort = input.resources.mine_hours(field,index,tonnes,nominal);
        if !effort.is_finite() || effort <= 0. { return None; }
        let pay = self.pm_wages(CENTER,"coal_mine",bp);
        let mut jobs = [0i64;3];
        let mut wage_ticks = 0i64;
        let mut posts = 0i64;
        for (slot,job) in jobs.iter_mut().zip(&pm.labor) {
            *slot = (f64::from(job.workers)*RAW as f64 / batch as f64 * (effort/nominal).max(1.)).ceil() as i64;
            let hourly = i64::from(pay(&job.occupation_id,job.skill_id.as_deref())?);
            posts = posts.checked_add(*slot)?;
            wage_ticks = wage_ticks.checked_add(slot.checked_mul(480)?.checked_mul(hourly)?)?;
        }
        let driver = i64::from(pay("skilled_worker",None)?);
        let porter = i64::from(pay("laborer",None)?);
        wage_ticks = wage_ticks.checked_add(driver*480 + porter*HANDLING)?;
        let wages = wage_ticks.checked_add(59999)? / 60000;
        let used = (posts+1) as f64*8. + HANDLING as f64/60.;
        let people = (posts+1)*watches + 1;
        if used > hours || people > adults || wages <= 0 { return None; }

        let [fuel,parts] = input.resources.named_lift_cost(field,index,tonnes);
        let mut inputs_milli = [0;3];
        let mut cost = 0.;
        for ((id,extra),milli) in GOODS.into_iter().zip([fuel,0,parts]).zip(&mut inputs_milli) {
            *milli = (i64::from(*pm.inputs_milli.get(id)?)*RAW as i64 + batch-1)/batch + extra;
            let amount = *milli as f64 / 1000.;
            let stock = node.goods.get(id)?;
            let claimed = self.industrial_orders.get(CENTER).and_then(|m|m.get(id))
                .map_or(0.,|q|(q.ordered-q.taken).max(0.)+q.pending_assets);
            if stock.inventory < amount + claimed + node.funded_daily_orders(id) + node.workshop_exports(id)
                || self.markets.get(&node.unit)?.commodities.get(id)?.inventory < amount { return None; }
            cost += amount * stock.input_price();
        }
        let materials = cost.ceil() as i64;
        if materials <= 0 || ledger.operating_cash(ACCOUNT,FIRM) < materials.checked_add(wages)?.checked_add(protected)?
            || ledger.room_for_receipt(SOURCE)? < materials
            || ledger.room_for_receipt(&format!("account:cohort:producers:{CENTER}:0"))? < wages { return None; }
        let mut draw = input.resources.clone();
        let prior = if other { Some(std::mem::replace(draw.district_budget(field)?,hours)) } else { None };
        let mined = |r:&super::resources::ResourceDay| r.mine_lots().into_iter()
            .find(|&(id,i,_)|id==field && i==index).map_or(0,|(_,_,kg)|kg);
        let (lifted,h) = draw.extract_staffed_shift(index,tonnes,rate,field,hours,true,0.);
        if (lifted-tonnes).abs()>1e-9 || mined(&draw).checked_sub(mined(&input.resources)) != Some(RAW)
            || (h-effort).abs()>1e-6 || h>used { return None; }
        let left = draw.district_budget(field)?;
        if let Some(saved) = prior { *left=saved; }
        else if *left >= used-h { *left -= used-h; } else { return None; }
        draw.last_draw.clear();
        Some((Charge {minute,delivered:None,raw_kg:RAW,picked_kg:NET,cars:CARS,jobs,watches,
            haul_minutes:HANDLING,inputs_milli,materials,wages,loss_kg:0.,firing:None,next:None},draw,people,used))
    }

    pub(crate) fn work_central_shaft(&mut self, input:&mut super::LocalInputs, other:bool,
        minute:i64, ledger:&mut Ledger, bp:u16, watches:i64, hours:&mut f64, adults:&mut i64,
        protected:i64, plan:Option<(i64,f64)>) -> std::io::Result<i64> {
        let queue=plan.is_some() && self.local[CENTER].yuzovka.is_some();
        let Some((ticket,draw,posts,used)) = self.central_quote(input,other,minute,ledger,bp,watches,
            *hours,*adults,protected,queue) else { return Ok(0) };
        if let Some(order)=plan {
            if !self.viable_train(ledger,bp,protected,order,&ticket,queue) { return Ok(0); }
        }
        let node = self.local.get_mut(CENTER).unwrap();
        node.fund_owner_wages(ledger,CENTER,minute,ACCOUNT,FIRM,SITE,ticket.materials,ticket.wages)?;
        for (id,milli) in GOODS.into_iter().zip(ticket.inputs_milli) {
            let units = milli as f64/1000.;
            let stock = node.goods.get_mut(id).unwrap();
            node.history.fill(&mut self.trade_sequence,self.inputs.indexes[id],stock.input_price(),units);
            #[cfg(test)]
            super::l1_split_ledger::mutation(Some(CENTER),id,super::l1_split_ledger::Kind::Industry,units,stock.inventory);
            stock.inventory -= units;
            self.markets.get_mut(&node.unit).unwrap().commodities.get_mut(id).unwrap().inventory -= units;
            let order = self.industrial_orders.entry(CENTER.into()).or_default().entry(id.into()).or_default();
            order.ordered += units;
            order.taken += units;
        }
        #[cfg(test)] {
            use super::l1_split_ledger::{mutation,Kind};
            mutation(Some(CENTER),"coal",Kind::Primary,RAW as f64/1000.,0.);
            mutation(Some(CENTER),"coal",Kind::Loss,(RAW-NET) as f64/1000.,RAW as f64/1000.);
        }
        node.short_legs.remaining_dock -= RAW as f64/1000.;
        if queue {node.yuzovka.as_mut().unwrap().next=Some(Box::new(ticket));}
        else {node.yuzovka = Some(Box::new(ticket));}
        input.resources = draw;
        *hours -= used;
        *adults -= posts;
        *self.industrial_hours.entry(CENTER.into()).or_default() += used;
        self.record_factory_shift(CENTER,SITE,Default::default(),used,0.);
        // Routine parts wear follows staffed positions, not relief headcount.
        Ok((posts-1)/watches + 1)
    }
}
