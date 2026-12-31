//! One first-leg waiting consignment per paid room shift. A bunkered hold
//! indicates an available connection only. No travelling chamber is allocated.
use super::*;
use crate::formal_macro::cold_chain;

const STUDY:&str="cold_storage_transshipment";

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Booking {
    center:String,
    market:String,
    start:i64,
    spare:u32,
    settled:Option<i64>,
}

impl Booking {
    pub(super) fn receipts(&self)->impl Iterator<Item=String> {
        let order=format!("cold:room:{}:{}",self.center,self.start);
        ["wage","coal","industrial_chemicals"].into_iter().flat_map(move |part|
            [format!("{order}:{part}"),format!("{order}:{part}:custody")])
    }

    fn paid(&self,ledger:&Ledger,new:bool)->bool {
        if !ledger.has_payment_batch(&format!("cold:room:{}:{}",self.center,self.start)) {return false;}
        let mut receipts=self.receipts();
        (0..3).all(|index|{
            let mut value=0_i64;
            for id in receipts.by_ref().take(2) {
                if let Some(p)=ledger.payment(&id) {
                    if p.minute!=self.start || new && ledger.disputed(&id) {return false;}
                    value=value.saturating_add(p.amount);
                }
            }
            if index==0 {value==300} else {value>0}
        })
    }

    fn minutes(&self,plan:&Plan,at:i64)->i64 {
        let Some((ready,sail))=plan.initial_quay_wait() else{return 0};
        // Reserve a warm handling hour in addition to the actual port transfer.
        (at.min(sail).min(self.start+MINUTES_PER_DAY)-ready-60).max(0)
    }
}

fn chills(g:&str)->bool {cold_chain::limits(g).is_some_and(|(warm,cold)|cold>warm)}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn cold_transfer_research_site(&self,owner:&str)->bool {
        let Some(org)=self.organization(owner) else{return false};
        if !org.is_merchant() || !org.goods.iter().any(|g|chills(g))
            || self.consignment_party(org).is_none() || !self.transport.has_local_shipping(&org.place)
        {return false;}
        let Some(unit)=self.market_unit_at(&org.place) else{return false};
        let center=self.stock_center(unit,&org.place);
        let now=self.clock.snapshot().total_minutes;
        let Some((start,_,_))=self.macro_economy.quay_shift(&center) else{return false};
        self.macro_economy.cold_hold_available(&center,now) && start<=now
            && self.macro_economy.local.get(&center).is_some_and(|node|org.goods.iter()
                .any(|g|chills(g)&&node.goods.get(g).is_some_and(|row|row.inventory>0.)))
            && (Booking{center,market:String::new(),start,spare:0,settled:None}).paid(&self.ledger,true)
    }

    fn valid_quay_lot(&self,lot:&FreightLot,b:&Booking,new:bool)->Option<()> {
        let leg=lot.dispatches.first()?;
        let owner=self.work_opening.organization(&lot.owner)?;
        let org=self.organization(owner)?;

        let fare=format!("transport:fare:{}",leg.reservation_id);
        let buy=format!("purchase:{}",lot.purchase_reference());
        let at=self.ledger.payment_minute(&fare)?;
        let payer=self.ledger.default_account(&lot.owner)?.account_id;
        if new && b.settled.is_some()
            || !org.is_merchant() || org.firm.as_deref()!=Some(lot.owner.as_str()) || org.place!=lot.origin
            || !org.goods.contains(&lot.good) || !chills(&lot.good)
            || lot.equipment.is_some() || lot.consignee_army.is_some()
            || self.transport.network().routing_node(&lot.origin)?!=self.transport.network().routing_node(&leg.from)?
            || !self.macro_economy.local.contains_key(&b.center)
            || !self.ledger.has_payment(&buy,payer,&Ledger::market_account_id(&b.market),lot.purchase_centimes,"purchase",&lot.purchase_reference())
            || new && b.center!=self.stock_center(self.market_unit_at(&org.place)?,&org.place)
            || b.start<0 || b.start>at || at>=b.start.checked_add(MINUTES_PER_DAY)?
            || !self.technology_known_by(owner,STUDY,at/MINUTES_PER_DAY-1)
            || self.ledger.payment_minute(&buy)?>at || self.ledger.payment_party(&buy,true)?!=lot.owner
            || leg.posted_fare(&self.ledger,payer).ok()?<=0
            || new && (self.ledger.disputed(&buy)||self.ledger.disputed(&fare))
            || b.spare>cold_chain::HOLD_TONNES || leg.mass_slots?>b.spare
            || leg.mass_slots?!=self.macro_economy.freight_mass(&lot.good).ok()?.slots_milli(lot.purchase_quantity()).ok()?
            || !b.paid(&self.ledger,new)
        {return None;}
        if let Some(minutes)=b.settled {
            let end=self.clock.snapshot().total_minutes.min(b.start+MINUTES_PER_DAY);
            if leg.landed.is_none() || minutes<=0 || minutes>end-at-60 {return None;}
        } else {
            let plan=self.transport.plan(leg.reservation_id)?;
            if !matches!(lot.state,FreightState::InTransit{reservation_id,..} if reservation_id==leg.reservation_id)
                || lot.dispatches.len()!=1 || plan.departure_minute()<at
                || b.minutes(plan,plan.arrival_minute())==0 {return None;}
        }
        Some(())
    }

    pub(super) fn reserve_quay(&mut self,id:u64) {
        let lot=&self.freight.lots[&id];
        if lot.dispatches.len()!=1 || !chills(&lot.good) {return;}
        let Some(org)=self.work_opening.organization(&lot.owner).and_then(|o|self.organization(o)) else{return};
        if !org.is_merchant() {return;}
        let Some(unit)=self.market_unit_at(&org.place) else{return};
        let center=self.stock_center(unit,&org.place);
        let now=self.clock.snapshot().total_minutes;
        let Some((start,spare))=self.macro_economy.spare_quay_load(&center,now) else{return};
        let Some(market)=self.macro_economy.markets().get(unit) else{return};
        let b=Booking{center,market:market.id.clone(),start,spare,settled:None};
        if self.valid_quay_lot(lot,&b,true).is_none() {return;}
        self.macro_economy.occupy_quay(&b.center);
        self.freight.quay.insert(id,b);
    }

    pub(super) fn quay_minutes(&self,lot:&FreightLot,at:i64)->i64 {
        let Some(b)=self.freight.quay.get(&lot.id) else{return 0};
        if let Some(minutes)=b.settled {return minutes;}
        self.transport.plan(lot.dispatches[0].reservation_id).map_or(0,|plan|b.minutes(plan,at))
    }

    pub(super) fn settle_quay(&mut self,id:u64,at:i64) {
        let Some(b)=self.freight.quay.get(&id) else{return};
        if b.settled.is_some() {return;}
        let minutes=self.quay_minutes(&self.freight.lots[&id],at);
        if minutes==0 {self.freight.quay.remove(&id);}
        else {self.freight.quay.get_mut(&id).unwrap().settled=Some(minutes);}
    }

    pub(in crate::formal_bootstrap) fn validate_quay(&self)->io::Result<()> {
        let mut shifts=BTreeSet::new();
        for (id,b) in &self.freight.quay {
            let ok=self.freight.lots.get(id).and_then(|lot|self.valid_quay_lot(lot,b,false)).is_some()
                && shifts.insert((&b.center,b.start))
                && self.macro_economy.quay_shift(&b.center).is_some_and(|(at,load,used)|
                    at>b.start || at==b.start && used && load>=b.spare);
            if !ok {return Err(invalid("invalid paid quay assignment"));}
        }
        Ok(())
    }
}
