//! Transient receipt of the actual daily port inquiry. Never used for settlement.
#[derive(serde::Serialize)]
pub(crate) struct OilInquiry {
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
