//! Temperature exposure of cargo, and paid compression rooms and travelling holds.
//! Gross waybills do not change when food spoils: receive only the edible remainder.
use super::*;

pub(crate) const HOLD_TONNES:u32=130;
pub(super) const BUNKER_MINUTES:i64=28*MINUTES_PER_DAY;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Plant {
    pub(super) installed:bool,
    pub(super) running_until:i64,
    // Paid compressor load, not nominal capacity. One named consignment
    // may occupy spare slots for the rest of a shift, even if withdrawn.
    paid_load:u32,
    quay_used:bool,
    // Fitted chambers travel with their freight and are unloaded where it lands.
    // Build at most one per plant over its lifetime. Not an abstract renewable quota.
    pub(super) empty_holds:u32,
    pub(super) bunkered:bool,
}

impl Plant {
    pub(super) fn valid(self)->bool {
        self.paid_load<=HOLD_TONNES && (!self.quay_used || self.paid_load>0) && (self.paid_load==0 || self.running_until>=MINUTES_PER_DAY) && self.empty_holds<1_000_000 && self.running_until>=0 && (self.installed || self.running_until==0 && !self.bunkered)
    }
}

// Uncooled/cold limits in hours. Frozen fish and carcasses are not fresh milk:
// milk is chilled, not frozen and thawed. These are scenario shelf-life limits.
pub(crate) fn limits(g:&str)->Option<(i64,i64)> {
    Some(match g {
        "milk"=>(12,96), "meat"=>(24,24*100), "fish"=>(36,24*90),
        "butter"=>(24*7,24*84), "potatoes"=>(24*90,24*180),
        "bread"=>(8,8), _=>return None
    })
}
pub(super) fn refrigerated(g:&str)->bool {limits(g).is_some_and(|(a,b)| b>a)}
pub(crate) fn retention(g:&str, minutes:i64, powered:i64)->f64 {
    let Some((warm,cold))=limits(g) else {return 1.};
    let t=minutes.max(0);
    let chilled=t.min(powered.max(0));
    let effective=(t-chilled) as f64 + chilled as f64*warm as f64/cold as f64;
    if effective> (warm*60) as f64 {return 0.;}
    (1.-f64::from(warehouse::base_loss_bp(g).unwrap())/10_000.).powf(effective/MINUTES_PER_DAY as f64)
}

impl MacroEconomy {
    pub(crate) fn quay_shift(&self,center:&str)->Option<(i64,u32,bool)> {
        let p=self.warehouse(center)?.cold;
        (p.paid_load>0).then_some((p.running_until-MINUTES_PER_DAY,p.paid_load,p.quay_used))
    }

    pub(crate) fn spare_quay_load(&self,center:&str,now:i64)->Option<(i64,u32)> {
        let (start,load,used)=self.quay_shift(center)?;
        if used || now<start || !self.cold_hold_available(center,now) {return None;}
        let node=self.local.get(center)?;
        let occupied=["meat","fish","milk","butter","potatoes"].into_iter().filter_map(|g|{
            Some(self.freight_mass(g).ok()?.tonnes(node.goods.get(g)?.inventory))
        }).sum::<f64>().ceil() as u32;
        Some((start,load.saturating_sub(occupied)))
    }

    pub(crate) fn occupy_quay(&mut self,center:&str) {
        self.local.get_mut(center).unwrap().warehouse.as_mut().unwrap().cold.quay_used=true;
    }

    pub(crate) fn cold_hold_available(&self,center:&str,now:i64)->bool{
        self.warehouse(center).is_some_and(|w| w.cold.bunkered && w.cold.running_until>now)
    }

    pub(crate) fn voyage_cooling(&self,center:&str,g:&str,plan:&Plan,now:i64)->i64{
        if refrigerated(g) && plan.load_units()<=HOLD_TONNES && self.cold_hold_available(center,now)
            && plan.route().legs.iter().any(|l|l.mode==crate::transport::TransportMode::Shipping){
            BUNKER_MINUTES
        }else{0}
    }

    pub(super) fn unload_hold(&mut self,center:&str,row:&Shipment){
        if row.carriage.as_ref().is_some_and(|c|c.refrigerated_hold){
            let w=self.local.get_mut(center).and_then(|m|m.warehouse.as_mut()).expect("receiving store");
            // At most one chamber is ever built per market. A total loss sinks the chamber too.
            w.cold.empty_holds+=1;
        }
    }

    fn cold_invoice(&mut self,ledger:&mut Ledger,center:&str,minute:i64,job:&str,wage:i64,
        lots:&[(&str,i64)])->io::Result<bool>{
        let node=&self.local[center];
        let unit=node.unit.clone();
        let market=self.markets[&unit].id.clone();
        let (Ok(payer),Ok(worker))=(ledger.opening_proprietor_account(center),ledger.opening_class_account(center,0)) else{return Ok(false)};
        let seller=Ledger::market_account_id(&market);
        let Some(cost)=lots.iter().try_fold(0_i64,|v,&(g,q)|v.checked_add(self.construction_input_quote(&unit,center,g,q).ok()?)) else{return Ok(false)};
        let Some(total)=cost.checked_add(wage) else{return Ok(false)};
        let hold = warehouse::fee_hold(center);
        // Public custody income may pay for this fixed store and its
        // compressor crew, not a travelling chamber's shipboard bunker.
        let public = if job == "bunker" { 0 }
            else { ledger.public_transport_operating_cash(&hold).min(total) };
        if cost>MAX_AMOUNT-node.receipts_due || ledger.opening_cash_available(&payer)?<total-public ||
            ledger.room_for_receipt(&worker).unwrap_or(0)<wage || ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<cost{return Ok(false)}
        let order=format!("cold:{job}:{center}:{minute}");
        if ledger.has_payment_batch(&order) { return Ok(false); }
        let ids=lots.iter().map(|(g,_)|format!("{order}:{g}")).collect::<Vec<_>>();
        let payroll=format!("{order}:wage");
        self.purchase_construction_inputs(&unit,center,lots,|prices|{
            if prices.iter().try_fold(wage, |sum, price| sum.checked_add(*price)) != Some(total) {
                return Err(invalid("warehouse invoice changed before payment"));
            }
            let public_payroll = format!("{payroll}:custody");
            let public_ids: Vec<_> = ids.iter().map(|id| format!("{id}:custody")).collect();
            let mut room = public;
            let mut legs = Vec::new();
            let components = std::iter::once((
                payroll.as_str(), public_payroll.as_str(), worker.as_str(), wage, "wage", center
            )).chain(lots.iter().zip(&ids).zip(&public_ids).zip(prices).map(
                |(((&(g,_),id),public_id),&amount)|
                    (id.as_str(), public_id.as_str(), seller.as_str(), amount, "goods", g)));
            for (id, public_id, to, amount, kind, reference) in components {
                let paid = amount.min(room);
                room -= paid;
                if paid > 0 {
                    legs.push(PaymentLeg { id: public_id, from: TRANSPORT_ACCOUNT,
                        to, amount: paid, kind, reference });
                }
                if amount > paid {
                    legs.push(PaymentLeg { id, from: &payer, to, amount: amount - paid, kind, reference });
                }
            }
            let releases = if public > 0 { BTreeMap::from([(hold.as_str(), public)]) }
                else { BTreeMap::new() };
            ledger.with_market_seller(&market,|l|l.batch_payment(&order,&legs,minute,&releases))
        })?;
        Ok(true)
    }

    pub(super) fn refrigerate(&mut self,ledger:&mut Ledger,minute:i64)->io::Result<()>{
        let day=minute/MINUTES_PER_DAY;
        let jobs=self.local.iter().filter_map(|(center,node)|{
            let w=node.warehouse.as_ref()?;
            if w.last_close_minute.is_some_and(|at| minute <= at) { return None; }
            let review=u8::try_from(day.rem_euclid(28)).ok()? == crate::formal_population::ethos::regional_review_slot(center);
            if !w.cold.installed && !review {return None;}
            let tonnes=["meat","fish","milk","butter","potatoes"].into_iter().filter_map(|g|{
                Some(self.freight_mass(g).ok()?.tonnes(node.goods.get(g)?.inventory))
            }).sum::<f64>();
            (tonnes>=1. && w.cold.running_until<=minute).then(||(center.clone(),w.cold,review,tonnes))
        }).collect::<Vec<_>>();
        for (id,mut plant,review,tonnes) in jobs{
            if !plant.installed{
                if tonnes<32. || !self.cold_invoice(ledger,&id,minute,"plant",15_000,
                    &[("steel",6000),("machinery",3000),("copper",1000),("lumber",8000),("industrial_chemicals",250)])? {continue}
                plant.installed=true;plant.empty_holds+=1;
                self.local.get_mut(&id).unwrap().warehouse.as_mut().unwrap().cold=plant;
            }
            let load=tonnes.min(f64::from(HOLD_TONNES)).ceil() as i64;
            // Coal-fired compressor; daily steam and refrigerant makeup cannot be banked.
            if self.cold_invoice(ledger,&id,minute,"room",300,&[("coal",load*23),("industrial_chemicals",2)])?{
                plant.running_until=minute+MINUTES_PER_DAY;
                plant.paid_load=load as u32;
                plant.quay_used=false;
            }
            if review && plant.running_until>minute && !plant.bunkered && plant.empty_holds>0
                && self.cold_invoice(ledger,&id,minute,"bunker",28*300,
                    &[("coal",28*3000),("industrial_chemicals",28*2)])?{
                plant.empty_holds-=1;plant.bunkered=true;
            }
            self.local.get_mut(&id).unwrap().warehouse.as_mut().unwrap().cold=plant;
        }
        Ok(())
    }
}
