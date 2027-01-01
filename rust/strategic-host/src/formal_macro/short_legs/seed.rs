//! The breeding farm's consignment stays sealed across the hub. It is never
//! admitted to the common grain shelf or the ordinary arrivals manifest.
use super::*;
use crate::formal_macro::PRICE_SCALE;

// Two 100 kg samples. The source crew grades and seals the pair in one shift.
const TONNES: f64 = 0.2;
const PREP: f64 = 4.;

impl MacroEconomy {
    // Return the grain invoice, prepaid cart fare and travel days. Every leg
    // must belong to the existing overland collection network of this station.
    pub(crate) fn seed_quote(&self, center:&str, day:i64, input:&mut LocalInputs,
        origin:AdminId, plots:[AdminId;2], good:&str) -> Option<(i64,i64,[i64;3])> {
        let node=self.local.get(center)?;
        let book=&node.short_legs;
        input.resources.short_leg_station()?;
        if plots[0]==plots[1] || book.last_day!=Some(day) || book.remaining_dock<TONNES
            || self.inputs.commodities[*self.inputs.indexes.get(good)?].unit_mass_kg!=1000
            || book.origin.get(&origin)?.get(good)?.units<TONNES {return None;}
        let src=input.resources.short_leg(origin)?;
        let left=input.resources.short_leg(plots[0])?;
        let right=input.resources.short_leg(plots[1])?;
        if src.days()+left.days().max(right.days())>crate::formal_macro::ag_modernization::seed::LIFE {
            return None;
        }
        let work=PREP+TONNES*src.cart_hours();
        let free=input.hours-self.industrial_hours.get(center).copied().unwrap_or_default();
        if free.min(*input.resources.district_budget(origin)?)<work {return None;}
        let fare=|leg:Leg,n:f64| (leg.fee_per_tonne()*n).ceil().max(1.) as i64;
        let freight=fare(src,TONNES)+fare(left,TONNES/2.)+fare(right,TONNES/2.);
        let price=crate::formal_household::demand::precise_expense(200,
            node.goods.get(good)?.ask_ticks() as u64);
        let cost=i64::try_from(price).ok().filter(|&n|(1..=MAX_AMOUNT).contains(&n))?;
        (node.receipts_due<=MAX_AMOUNT-cost).then_some((cost,freight,[src.days(),left.days(),right.days()]))
    }

    pub(crate) fn ship_seed(&mut self,center:&str,day:i64,input:&mut LocalInputs,
        origin:AdminId,good:&str,cost:i64) {
        let node=self.local.get_mut(center).unwrap();
        let book=&mut node.short_legs;
        let goods=book.origin.get_mut(&origin).unwrap();
        let stock=goods.get_mut(good).unwrap();
        stock.units-=TONNES;
        stock.since=day;
        if stock.units<=0. {goods.remove(good);}
        if goods.is_empty() {book.origin.remove(&origin);}
        let work=PREP+TONNES*input.resources.short_leg(origin).unwrap().cart_hours();
        book.remaining_dock-=TONNES;
        *input.resources.district_budget(origin).unwrap()-=work;
        input.hours-=work;
        // named_source already excluded the whole harvest from hub release.
        node.history.fill(&mut self.trade_sequence,self.inputs.indexes[good],
            node.goods[good].ask_ticks() as f64 / PRICE_SCALE as f64,TONNES);
        node.record_paid_order(good,TONNES);
        Self::update_producer_receipts(&mut self.producer_receipts,node,cost);
    }

    pub(crate) fn transfer_seed(&mut self,center:&str,day:i64,input:&mut LocalInputs,
        plots:[AdminId;2],days:[i64;3]) -> bool {
        let Some(node)=self.local.get_mut(center) else {return false};
        let book=&mut node.short_legs;
        if book.last_day!=Some(day) || book.remaining_dock<2.*TONNES
            || input.resources.short_leg_station().is_none() {return false;}
        let mut shifts=[0.;2];
        for (i,&d) in plots.iter().enumerate() {
            let Some(leg)=input.resources.short_leg(d) else {return false};
            if leg.days()!=days[i+1] {return false;}
            shifts[i]=(leg.cart_hours()+UNLOAD_HOURS_PER_TONNE)*TONNES/2.;
        }
        let work=shifts[0]+shifts[1];
        if input.hours-self.industrial_hours.get(center).copied().unwrap_or_default()<work {return false;}
        // A pair of unlocated workforces can share one reserve.
        let Some(first)=input.resources.district_budget(plots[0]) else {return false};
        if *first<shifts[0] {return false;}
        *first-=shifts[0];
        if !input.resources.district_budget(plots[1]).is_some_and(|h| {
            if *h<shifts[1] {return false;}
            *h-=shifts[1];
            true
        }) {
            *input.resources.district_budget(plots[0]).unwrap()+=shifts[0];
            return false;
        }
        input.hours-=work;
        book.remaining_dock-=2.*TONNES;
        true
    }
}
