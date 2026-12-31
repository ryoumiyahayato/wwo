//! Transient receipt of the actual daily port inquiry. Never used for settlement.
#[derive(serde::Serialize)]
pub(crate) struct OilInquiry {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<DeliveryTerms>,
    pub minute: i64,
    pub funded_daily_t: f64,
    pub shelf_t: f64,
    pub inbound_t: f64,
    pub deficit_t: f64,
    pub buyer_centimes_t: f64,
    pub seller_centimes_t: f64,
    pub exportable_t: f64,
    pub tank_t: f64,
    pub pending_t: f64,
    pub bunker_t: f64,
    pub committed_bunker_t: f64,
    pub probe_stage: &'static str,
    pub probe: Option<Passage>,
    pub offer_stage: &'static str,
    pub offer: Option<Passage>,
    pub dispatched: Option<Passage>,
    pub singapore_coal_spare_t: Option<f64>,
    pub requested_bunker_t: Option<f64>,
    pub bunker_offer: Option<Passage>,
    pub bunker_dispatch: Option<Passage>,
}

// Internal clearing tape. No foreign cash, stock or voucher fields cross
// the government statement boundary.
#[derive(serde::Serialize, Default)]
pub(crate) struct DeliveryTerms {
    pub recurring_t: f64,
    pub pending_once_t: f64,
    pub local_output_t: f64,
    pub route_minutes: u64,
    pub fare_floor_per_slot: u64,
    pub tonnes_per_slot: f64,
    pub probe_ready: i64,
    pub probe_due: i64,
    pub probe_need_t: f64,
    pub tank_due: i64,
    pub tank_need_t: f64,
    pub probe_room: Option<BuyerRoom>,
    pub dispatch_room: Option<BuyerRoom>,
    pub dispatch_stage: Option<&'static str>,
}

#[derive(serde::Serialize)]
pub(crate) struct BuyerRoom {
    pub market_held: Option<i64>,
    pub trade_cash: i64,
    pub receiving_limit: f64,
    pub voucher_fees_and_goods: i64,
    pub voucher_goods_only: i64,
    pub tonnes: f64,
    pub slots: u32,
    pub fare_floor: u64,
    pub goods: i64,
    pub duties_and_premium: i64,
    pub bid_ceiling: f64,
}

#[derive(serde::Serialize)]
pub(crate) struct Passage {
    pub tonnes: f64,
    pub slots: u32,
    pub fuel_kg: i64,
    pub goods: i64,
    pub fare: i64,
    pub duties_and_premium: i64,
    pub landed: i64,
    pub departure: i64,
    pub arrival: i64,
}
