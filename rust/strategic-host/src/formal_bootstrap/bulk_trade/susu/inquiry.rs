//! One read-only view of the last real clearing. A probe ignores port stock
//! only. It is never a shipment or an authorization to draw the buyer's cash.
use super::*;

impl Passage {
    pub(super) fn from_lot(lot: &Lot) -> Option<Self> {
        let (_, call) = lot.plan.bunker_stops().next()?;
        let fare = lot.plan.fare_centimes();
        Some(Self {
            tonnes: lot.units, slots: lot.plan.load_units(), fuel_kg: call.kg,
            goods: lot.value, fare, duties_and_premium: lot.landed - lot.value - fare,
            landed: lot.landed, departure: lot.plan.first_departure_minute(),
            arrival: lot.plan.arrival_minute(),
        })
    }
}

/// Market-side figures stay on their own side of the strait.
pub struct PortStatement {
    pub minute: i64,
    pub buyer: Option<Buyer>,
    pub terminal: Option<Terminal>,
    pub probe: Option<PassageTerms>,
    pub offer: Option<PassageTerms>,
    pub dispatched: Option<PassageTerms>,
    pub bunker_offer: Option<PassageTerms>,
    pub bunker_dispatch: Option<PassageTerms>,
}

pub struct Buyer {
    pub daily: f64, pub shelf: f64, pub inbound: f64, pub short: f64,
    pub price: f64, pub surplus_coal: Option<f64>,
}

pub struct Terminal {
    pub tank: f64, pub pipeline: f64, pub spare: f64, pub price: f64,
    pub bunker: f64, pub committed: f64, pub request: Option<f64>,
}

pub struct PassageTerms {
    pub tonnes: f64, pub slots: u32, pub fuel_kg: i64, pub value: i64,
    pub fare: i64, pub charges: i64, pub total: i64, pub leave: i64, pub due: i64,
}

impl From<&Passage> for PassageTerms {
    fn from(p: &Passage) -> Self {
        Self { tonnes: p.tonnes, slots: p.slots, fuel_kg: p.fuel_kg, value: p.goods,
            fare: p.fare, charges: p.duties_and_premium, total: p.landed,
            leave: p.departure, due: p.arrival }
    }
}

impl InitialWorld {
    pub(super) fn susu_opening_receipt(&self, book: &InboundBook) -> Option<OilInquiry> {
        let seller = self.macro_economy.local.get(CENTER)?;
        let port = seller.susu.as_ref()?;
        let buyer = self.macro_economy.local.get(SG_CENTER)?;
        let good = "kerosene";
        let daily = buyer.funded_daily_orders(good);
        let shelf = buyer.bulk_inventory(good);
        let inbound = book.all.get(&(SG_CENTER.into(), good.into())).copied().unwrap_or(0.);
        let gap = (SPOT_DAYS * daily - shelf - inbound).max(0.);
        let ask = seller.goods[good].unit_price() + 2.;
        let bid = buyer.goods[good].unit_price();
        let spare = self.susu_spare(CENTER, good);
        let delivery = self.susu_delivery_terms(inbound, port.pending() == 0. && spare > 0.);
        let stage = |pump: bool| {
            let available = port.stock(good) + if pump && port.pending() == 0. {
                spare.min(SHIFT_KG as f64 / 1000.)
            } else { 0. };
            let short = delivery.as_ref().map_or(gap, |d| if pump { d.probe_need_t } else { d.tank_need_t });
            if short < 0.001 { "covered" }
            else if spare == 0. && seller.goods[good].inventory < SPOT_DAYS * seller.funded_daily_orders(good)
                && !(self.economic_opening.industry_susu_tank() && port.stock(good) >= 0.001) { "reserved" }
            else if available < 0.001 { "no_oil" }
            else if bid <= ask || ask <= 0. { "no_spread" }
            else { "terms_or_route" }
        };
        Some(OilInquiry {
            minute: self.clock.snapshot().total_minutes, funded_daily_t: daily,
            shelf_t: shelf, inbound_t: inbound, deficit_t: gap,
            buyer_centimes_t: bid, seller_centimes_t: ask, exportable_t: spare,
            tank_t: port.stock(good), pending_t: port.pending(), bunker_t: port.bunker(),
            committed_bunker_t: self.susu_fuel_room(CENTER).0,
            probe_stage: stage(true), probe: None, offer_stage: stage(false), offer: None,
            dispatched: None, singapore_coal_spare_t: None, requested_bunker_t: None,
            bunker_offer: None, bunker_dispatch: None,
            delivery,
        })
    }

    pub(crate) fn susu_inquiry_record(&self) -> Option<&OilInquiry> {
        self.macro_economy.susu_inquiry.as_deref()
    }

    /// Outer None denies access. Inner None means no retained inquiry.
    pub fn player_susu_statement(&self) -> Option<Option<PortStatement>> {
        if !self.economic_opening.industry_susu() || self.ensure_no_incomplete_day().is_err() {
            return None;
        }
        let gov = self.appointed_government()?;
        if !self.player_commands_government(gov) { return None; }
        let home = self.sources.polities().get(self.opening_source())?;
        let mut authority = self.organization_directory.governments.for_polity(&home.runtime_id())?;
        while let Some(next) = self.political_successor(authority) { authority = next; }
        if gov != authority { return None; }
        let unit = self.domestic_market()?;
        let buyer = self.macro_economy.local.get(SG_CENTER)?.unit == unit;
        let port = self.macro_economy.local.get(CENTER)?.unit == unit;
        if buyer == port { return None; }
        Some(self.susu_inquiry_record().map(|r| PortStatement {
            minute: r.minute,
            buyer: buyer.then_some(Buyer { daily: r.funded_daily_t, shelf: r.shelf_t,
                inbound: r.inbound_t, short: r.deficit_t, price: r.buyer_centimes_t,
                surplus_coal: r.singapore_coal_spare_t }),
            terminal: port.then_some(Terminal { tank: r.tank_t, pipeline: r.pending_t,
                spare: r.exportable_t, price: r.seller_centimes_t, bunker: r.bunker_t,
                committed: r.committed_bunker_t, request: r.requested_bunker_t }),
            probe: r.probe.as_ref().map(Into::into), offer: r.offer.as_ref().map(Into::into),
            dispatched: r.dispatched.as_ref().map(Into::into),
            bunker_offer: r.bunker_offer.as_ref().map(Into::into),
            bunker_dispatch: r.bunker_dispatch.as_ref().map(Into::into),
        }))
    }
}
