//! Economic geography only. A geological record has no authority to create output.
use super::{AdminId, InitialWorld};
use crate::resource_geography::{Development, ResourceType};
use serde::Serialize;
use std::{collections::BTreeMap, sync::OnceLock};

pub enum ResourceArea<'a> { District(AdminId), CensusProvince(&'a str), MarketNode(&'a str) }

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DistrictResources {
    pub admin: AdminId,
    pub polity: String,
    pub province: Option<String>,
    pub node: Option<String>,
    pub renewables: Vec<RenewableSlot>,
    pub deposits: Vec<ProvenDeposit>,
    pub occurrences: Vec<OccurrenceCount>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RenewableSlot {
    pub commodity: String,
    pub daily_capacity_milli: u64,
    pub season: Option<HarvestPhase>,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum HarvestPhase { Sowing, Growing, Harvest, Dormant }
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum ReserveBand { Exhausted, UnderOneYear, UnderTenYears, TenYearsOrMore }
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProvenDeposit {
    pub commodity: Option<String>,
    pub bullion: Option<String>,
    pub remaining: ReserveBand,
    pub depth: u8,
    pub day_cap_milli: u64,
    /// Thousandths of the catalogue unit (or milligrams for specie), never a forecast.
    pub extracted_today_milli: Option<u64>,
    pub extraction_bp_of_working_capacity: Option<u16>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OccurrenceCount {
    pub mineral: String,
    pub commodity: Option<String>,
    pub status: String,
    pub records: u32,
}
type GeoRow = (u16, ResourceType, Development, u32);

fn occurrences() -> &'static BTreeMap<u16, Vec<(ResourceType, Development, u32)>> {
    static SITES: OnceLock<BTreeMap<u16, Vec<(ResourceType, Development, u32)>>> = OnceLock::new();
    SITES.get_or_init(|| {
        let rows: Vec<GeoRow> = serde_json::from_str(include_str!("../mineral_lifecycle/occurrences_1900.json"))
            .expect("embedded economic occurrence index");
        let mut map: BTreeMap<_,Vec<_>> = BTreeMap::new();
        for (id, mineral, status, count) in rows {
            map.entry(id).or_default().push((mineral,status,count));
        }
        map
    })
}

impl InitialWorld {
    /// Public read-only L0 agricultural/renewable seasonal slots for a district.
    pub fn district_renewable_slots(&self, district: AdminId) -> Vec<RenewableSlot> {
        let Some(slot) = self.district_resources.districts.get(&district) else {
            return Vec::new();
        };
        let day = self.clock().current_day();
        let mut renewables = Vec::new();
        for (index, daily, seasonal) in slot.annual_slots() {
            let good = self.macro_economy.resource_commodity(index);
            let base = if good == "salt" { slot.sea_salt_milli } else {
                if crate::mineral_lifecycle::market_mineral(good) { continue; }
                (daily * 1000.).round() as u64
            };
            if base == 0 { continue; }
            let crop = seasonal.then(|| crate::l0_seasons::crop_day(day, slot.point));
            let units = crop.map_or(base, |c| (u128::from(base) * u128::from(c.output_bp) / 10_000) as u64);
            use crate::l0_seasons::CropPhase as Phase;
            renewables.push(RenewableSlot { commodity: good.into(), daily_capacity_milli: units,
                season: crop.map(|c| match c.phase { Phase::Sowing => HarvestPhase::Sowing,
                    Phase::Growing => HarvestPhase::Growing, Phase::Harvest => HarvestPhase::Harvest,
                    Phase::Dormant => HarvestPhase::Dormant }) });
        }
        renewables.sort_by(|a,b| a.commodity.cmp(&b.commodity));
        renewables
    }

    pub fn query_resources(&self, area: ResourceArea<'_>, scope: &crate::resource_layers::contract::ViewerScope) -> Vec<DistrictResources> {
        // Precise occurrence rows are a host diagnostic, not a player disclosure API.
        // UI consumers use mineral_site_live_states and resource_layer_entries.
        if !scope.is_debug_global() { return Vec::new(); }
        let opening = &self.district_resources;
        let centers = self.administrative_market_book.as_ref().map(|b| &b.resource_centers);
        let day = self.clock().current_day();
        let view = |(&admin, slot): (&AdminId, &std::sync::Arc<crate::formal_macro::resources::DistrictSlots>)| {
            let node = centers.and_then(|c| c.get(&admin));
            let number = admin.index() as u16;
            let renewables = self.district_renewable_slots(admin);
            let deposits = self.minerals().district(number).filter(|(_,m)| m.discovered()).map(|(good,m)| {
                let capacity = m.working_capacity_milli();
                let remaining = match m.reserve_milli() {
                    0 => ReserveBand::Exhausted,
                    n if n < capacity.saturating_mul(365) => ReserveBand::UnderOneYear,
                    n if n < capacity.saturating_mul(3650) => ReserveBand::UnderTenYears,
                    _ => ReserveBand::TenYearsOrMore,
                };
                let bullion = matches!(good, "gold"|"silver");
                let actual = m.extraction_at(day);
                ProvenDeposit { commodity: (!bullion).then(|| good.to_owned()), bullion: bullion.then(|| good.to_owned()),
                    remaining, depth: m.working_depth(), day_cap_milli: m.seam_allowance(),
                    extracted_today_milli: actual, extraction_bp_of_working_capacity: actual.filter(|_| capacity > 0).map(|n|
                        (u128::from(n)*10_000/u128::from(capacity)) as u16) }
            }).collect();
            let occurrences = occurrences().get(&number).into_iter().flatten().map(|&(kind,status,n)| {
                let status = match status { Development::Discovered=>"discovered", Development::Working=>"working",
                    Development::Geological=>"geological", Development::Former=>"former", Development::Unknown=>"unknown" };
                OccurrenceCount { mineral: kind.id().into(), commodity: kind.commodity_id().map(str::to_owned),
                    status: status.into(), records: n }
            }).collect();
            DistrictResources { admin, polity: slot.polity.clone(), province:slot.parent.as_deref().map(str::to_owned),
                node: node.cloned(), renewables, deposits, occurrences }
        };
        match area {
            ResourceArea::District(id) => opening.districts.get_key_value(&id).into_iter().map(view).collect(),
            ResourceArea::CensusProvince(id) => opening.districts.iter().filter(|(_,s)| s.parent.as_deref()==Some(id)).map(view).collect(),
            ResourceArea::MarketNode(id) => opening.districts.iter().filter(|(admin,_)|
                centers.and_then(|c| c.get(*admin)).is_some_and(|node| node == id)).map(view).collect(),
        }
    }
}
