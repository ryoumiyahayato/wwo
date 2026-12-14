//! Read-side adapters. Nothing here changes ownership, extracts a unit of ore,
//! buys a shipment or posts a payment. Pass these simulation-side candidates
//! through map_projection before grouping, hit testing or rendering them.
use super::contract::{
    AccessRequirement as Access, CommodityStack, ResourceAnchor as Anchor, ResourceEntry as Entry,
    ResourceLayerKind as Layer, ResourceStatus as Status, ResourceSummary, ResourceVisibility as Visibility,
    StandardCommodity as Good,
};
use crate::{
    administrative::AdminId,
    battlefield_terrain::{BuildingState, CityParcelId},
    formal_bootstrap::{
        economy_read::{ShipmentStatus, TradeShipment},
        finance::private_credit::EnterpriseStatus,
        market_party::OrgId,
        market_quotes::MarketQuoteSnapshot,
        InitialWorld,
    },
    formal_macro::{resources::ResourceOpening, SettlementMode},
    military_grid::MilitaryCell,
    resource_geography::{
        Bounds, Category, Development, Directory, Geometry, LandGrid, Resource, ResourceType,
    },
};
use std::collections::{BTreeMap, BTreeSet};

fn entry(
    id: String,
    anchor: Anchor,
    kind: Layer,
    status: Status,
    title: String,
    detail: String,
    access: Access,
) -> Option<Entry> {
    let row = Entry {
        id,
        anchor,
        kind,
        status,
        stacks: Vec::new(),
        decay: None,
        visibility: if access == Access::None {
            Visibility::Public
        } else {
            Visibility::SecretIntel
        },
        access,
        regional_admin: None,
        observed_minute: None,
        hover: ResourceSummary {
            title,
            detail: Some(detail),
        },
    };
    row.is_well_formed().then_some(row)
}

fn units(milli: u64) -> String {
    format!("{}.{:03}", milli / 1000, milli % 1000)
}

fn measured(n: Option<u64>) -> String {
    n.map_or_else(|| "未记录".into(), units)
}

fn positive_milli(n: f64) -> Option<u64> {
    let value = (n * 1000.).floor();
    (1.0..i64::MAX as f64).contains(&value).then_some(value as u64)
}

#[derive(Clone, Copy, Debug)]
pub struct DistrictWork {
    pub contested: bool,
    /// Located hours only. Do not copy a catchment's unassigned hours to every district.
    pub annual_hours: Option<u64>,
}

impl DistrictWork {
    pub fn read(world: &InitialWorld, district: AdminId, annual_hours: Option<u64>) -> Option<Self> {
        Some(Self {
            contested: world.administration().get(district)?.contested,
            annual_hours,
        })
    }

    fn label(self) -> String {
        if self.contested {
            return "争夺中，停产 · 可用工时 0".into();
        }
        self.annual_hours
            .map_or_else(|| "工时未定位".into(), |h| format!("政区可用年工时 {h}"))
    }
}

fn work_label(work: Option<DistrictWork>) -> String {
    work.map_or_else(|| "政区工时未定位".into(), DistrictWork::label)
}

/// A completed survey can have a restricted distribution. Its key is the
/// verified dossier key, never a place name or an automatically generated ID.
#[derive(Default, Clone, Copy, Debug)]
pub struct MineObservation<'a> {
    pub surveyed: Option<(i32, &'a str)>,
    pub suspended: bool,
    /// A dated, site-specific extraction report. Market totals and geological
    /// potential are NOT site output; omit fields lacking such a report.
    pub today: Option<SiteExtraction>,
}

#[derive(Clone, Copy, Debug)]
pub struct SiteExtraction {
    pub commodity: Good,
    pub output_milli: u64,
    pub ceiling_milli: u64,
}

fn measured_extraction(site: &Resource, observation: MineObservation<'_>) -> Option<SiteExtraction> {
    observation.today.filter(|m| {
        Some(m.commodity.as_str()) == site.resource_type.commodity_id() && m.ceiling_milli >= m.output_milli
    })
}

/// Historical status is evidence only inside its validity interval. Never
/// infer survey or working status from the existence of a modern record.
pub fn mine_state(
    site: &Resource,
    year: i32,
    observation: MineObservation<'_>,
    contested: bool,
) -> Option<Status> {
    if site.resource_type.category() == Category::Renewable
        || !(site.valid_from..site.valid_to).contains(&year)
    {
        return None;
    }
    let survey = observation
        .surveyed
        .is_some_and(|(when, key)| when <= year && !key.trim().is_empty());
    let hidden = site.discovered_on.is_some_and(|d| d > year)
        || (matches!(
            site.development_status,
            Development::Unknown | Development::Geological
        ) && !site.discovered_on.is_some_and(|d| d <= year)
            && !site.first_production_year.is_some_and(|d| d <= year));
    if hidden && !survey {
        return Some(Status::Geological);
    }
    if site.last_production_year.is_some_and(|last| last < year)
        || (site.development_status == Development::Former && site.last_production_year.is_none())
    {
        return Some(Status::Former);
    }
    let working = measured_extraction(site, observation).is_some_and(|m| m.output_milli > 0)
        || (!hidden
            && site
                .first_production_year
                .map_or(site.development_status == Development::Working, |first| {
                    first <= year
                }));
    Some(if !working {
        Status::Discovered
    } else if contested || observation.suspended {
        Status::Suspended
    } else {
        Status::Working
    })
}

fn renewable(
    id: String,
    anchor: Anchor,
    title: String,
    description: String,
    work: Option<DistrictWork>,
) -> Option<Entry> {
    let status = if work.is_some_and(|w| w.contested) {
        Status::Contested
    } else {
        Status::Available
    };
    entry(
        id,
        anchor,
        Layer::NaturalBase,
        status,
        title,
        format!("{description} · {}", work_label(work)),
        Access::None,
    )
}

/// The district opening parser aggregates over source IDs and then discards
/// them. Retain just its reverse join (not a second simulation/inventory).
/// Several historical sources can describe the SAME district-good ceiling.
fn opening_binding(site: &Resource) -> Option<(AdminId, u64)> {
    #[derive(serde::Deserialize)]
    struct Links {
        sites: Vec<(AdminId, String, String)>,
        site_daily_limits: BTreeMap<String, f64>,
    }
    static LINKS: std::sync::OnceLock<BTreeMap<String, (AdminId, Good, u64)>> = std::sync::OnceLock::new();
    let links = LINKS.get_or_init(|| {
        let links: Links = serde_json::from_slice(include_bytes!(
            "../../../../data/world_map/historical/district_resources_1900.json"
        ))
        .expect("same embedded source as formal_macro::resources");
        let calibration = crate::resource_geography::endowments::calibration();
        links
            .sites
            .into_iter()
            .filter_map(|(district, key, id)| {
                let record = Directory::opening().by_id(&id)?;
                if record.resource_type.category() == Category::Renewable
                    || record.resource_type.commodity_id()? != key
                {
                    return None;
                }
                let good = Good::from_id(&key)?;
                let limit = *links.site_daily_limits.get(&key)?;
                let ceiling = calibration
                    .minerals
                    .iter()
                    .filter(|row| row.admin_id as usize == district.index() && row.commodity_id == key)
                    .map(|row| row.capacity_ceiling_milli)
                    .max()
                    .unwrap_or_else(|| (limit * 1000.).round() as u64);
                Some((id, (district, good, ceiling)))
            })
            .collect()
    });
    let &(district, good, ceiling) = links.get(&site.resource_id)?;
    (site.resource_type.commodity_id()? == good.as_str()).then_some((district, ceiling))
}

fn site_entry(
    site: &Resource,
    year: i32,
    work: Option<DistrictWork>,
    observation: MineObservation<'_>,
) -> Option<Entry> {
    if site.resource_id.trim().is_empty()
        || !(site.valid_from..site.valid_to).contains(&year)
        || matches!(&site.geometry, Geometry::Line(line) if line.is_empty())
        || matches!(&site.geometry, Geometry::Polygon(rings) if rings.first().is_none_or(Vec::is_empty))
    {
        return None;
    }
    let title = format!(
        "{} · {}",
        site.resource_type.name()[0],
        site.name_zh.as_deref().unwrap_or(&site.name)
    );
    let id = format!("site:{}", site.resource_id);
    let anchor = Anchor::GeoCoord(site.geometry.anchor());
    if site.resource_type.category() == Category::Renewable {
        return renewable(id, anchor, title, "史料地点，非开采量".into(), work);
    }
    let state = mine_state(site, year, observation, work.is_some_and(|w| w.contested))?;
    if state == Status::Geological {
        return None;
    }
    let access = match observation.surveyed {
        Some((when, key)) if when <= year && !key.trim().is_empty() => Access::Intel(key.into()),
        Some(_) => return None,
        None => Access::None,
    };
    let measured_site = measured_extraction(site, observation);
    let output = measured_site.map(|m| m.output_milli);
    if matches!(state, Status::Former | Status::Discovered) && output.is_some_and(|m| m > 0) {
        return None; // conflicting history, do not invent a reopening
    }
    // A mine that stopped mid-day may have produced earlier in that day.
    let mut detail = format!(
        "今日实产 {} · 日上限 {} · {}",
        measured(output),
        measured(measured_site.map(|m| m.ceiling_milli)),
        work_label(work)
    );
    if let Some((district, cap)) = opening_binding(site) {
        detail.push_str(&format!(
            " · 政区 {} 同品种共享潜力上限 {}/日（非单矿产量）",
            district.index(),
            units(cap)
        ));
    }
    // Production is a flow. Adding it to stacks would count it again as stock.
    entry(
        id,
        anchor,
        Layer::UndergroundDeposit,
        state,
        title,
        detail,
        access,
    )
}

/// Opening LUH2 cells plus the complete historical directory. Use a cheap
/// administrative raster lookup at the supplied point, never a nearest city.
/// Coarse LUH2 blocks have no independent identity or single district.
pub fn geography<'a>(
    bounds: Bounds,
    level: usize,
    year: i32,
    mut work_at: impl FnMut([f64; 2]) -> Option<DistrictWork>,
    mut observation: impl FnMut(&Resource) -> MineObservation<'a>,
) -> Vec<Entry> {
    let mut out = Vec::new();
    for &kind in ResourceType::ALL {
        if let Some(grid) = LandGrid::opening(kind) {
            if year >= grid.year() {
                for cell in grid.in_view(bounds, level) {
                    let Some(bp @ 1..=10000) = cell.fraction_bp else {
                        continue;
                    };
                    let b = cell.bounds();
                    let xy = [(b.west + b.east) / 2., (b.south + b.north) / 2.];
                    let work = if cell.steps == 1 { work_at(xy) } else { None };
                    let key = cell.resource_id().unwrap_or_else(|| {
                        format!(
                            "luh2-overview:{}:{}:{}:{}",
                            kind.id(),
                            cell.steps,
                            cell.col,
                            cell.row
                        )
                    });
                    out.extend(renewable(
                        key,
                        Anchor::GeoCoord(xy),
                        kind.name()[0].into(),
                        format!("{} 年覆盖率 {}.{:02}%", grid.year(), bp / 100, bp % 100),
                        work,
                    ));
                }
            }
        }
        for site in Directory::opening().in_view(kind, bounds, year) {
            let report = observation(site);
            if mine_state(site, year, report, false) == Some(Status::Geological) {
                continue;
            }
            out.extend(site_entry(site, year, work_at(site.geometry.anchor()), report));
        }
    }
    out
}

/// Reuse the district slot that formal_macro/resources populated from actual
/// coastline and the existing fish yield. No point is inferred out in the sea.
pub(crate) fn fisheries(
    world: &InitialWorld,
    slots: &ResourceOpening,
    bounds: Bounds,
    mut annual_hours: impl FnMut(AdminId) -> Option<u64>,
) -> Vec<Entry> {
    let Some(index) = world.macro_economy().trade_index("fish") else {
        return vec![];
    };
    slots
        .districts
        .values()
        .filter_map(|slot| {
            let [x, y] = slot.point;
            let in_lon = if bounds.west <= bounds.east {
                (bounds.west..=bounds.east).contains(&x)
            } else {
                x >= bounds.west || x <= bounds.east
            };
            if !in_lon || !(bounds.south..=bounds.north).contains(&y) {
                return None;
            }
            let cap = *slot.eligible_limits_milli.get(&index)?;
            if cap == 0 {
                return None;
            }
            renewable(
                format!("fishery:{}", slot.id.index()),
                Anchor::Admin(slot.id),
                ResourceType::Fishery.name()[0].into(),
                format!("沿岸日潜力 {}，非现货", units(cap)),
                DistrictWork::read(world, slot.id, annual_hours(slot.id)),
            )
        })
        .collect()
}

// ---- Published stocks, verified organization stocks and live consignments ----

fn spot(source: &str, anchor: Anchor, good: Good, report: &MarketQuoteSnapshot, now: i64) -> Option<Entry> {
    if source.trim().is_empty()
        || !(0..=now).contains(&report.observed_minute)
        || !report.production.is_finite()
        || report.production < 0.
    {
        return None;
    }
    let n = positive_milli(report.inventory)?;
    let mut row = entry(
        format!("spot:{source}:{}", good.as_str()),
        anchor,
        Layer::PublicAndPrivateStock,
        Status::PublicStock,
        format!("公开现货 · {}", good.as_str()),
        format!(
            "电报 {source} · 库存 {} · 市场日报产出 {:.3}",
            units(n),
            report.production
        ),
        Access::None,
    )?;
    row.observed_minute = Some(report.observed_minute);
    row.stacks.push(CommodityStack {
        commodity: good,
        quantity_milli: n,
    });
    Some(row)
}

/// The public view has no live-price or live-inventory fallback. A catchment
/// is represented once at its own center or at a verified district of origin.
pub fn public_stocks(
    world: &InitialWorld,
    source: &str,
    district: Option<AdminId>,
    goods: &[Good],
) -> Vec<Entry> {
    let Some(observer) = world
        .player_current_place()
        .and_then(|p| world.market_center_at(p))
    else {
        return vec![];
    };
    let economy = world.macro_economy();
    let Some(local) = economy.local.get(source) else {
        return vec![];
    };
    if !world.can_read_polity_record(&local.unit) {
        return vec![];
    }
    let anchor = match source.strip_prefix("market:center:") {
        Some(place) if world.can_read_place_record(place) => Anchor::Place(place.into()),
        Some(_) => return vec![],
        None => match district {
            Some(id)
                if world
                    .administration()
                    .get(id)
                    .and_then(|s| s.market_id.as_deref())
                    == Some(source) =>
            {
                Anchor::Admin(id)
            }
            _ => return vec![],
        },
    };
    let now = world.clock().snapshot().total_minutes;
    goods
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|good| {
            let snap = world.market_quote_snapshot(&observer, source, good.as_str())?;
            spot(source, anchor.clone(), good, snap, now)
        })
        .collect()
}

fn store(
    id: String,
    owner: &OrgId,
    anchor: Anchor,
    goods: &BTreeMap<String, i64>,
    military: bool,
) -> Option<Entry> {
    if owner.as_str().trim().is_empty() {
        return None;
    }
    let mut row = entry(
        id,
        anchor,
        Layer::PublicAndPrivateStock,
        Status::PrivateStock,
        if military { "军仓" } else { "私仓" }.into(),
        format!("所属组织 {}", owner.as_str()),
        Access::Organization(owner.clone()),
    )?;
    for (key, &n) in goods {
        if n == 0 {
            continue;
        }
        row.stacks.push(CommodityStack {
            commodity: Good::from_id(key)?,
            quantity_milli: n.try_into().ok()?,
        });
    }
    (!row.stacks.is_empty()).then_some(row)
}

/// Bind the material_stock reader at the bootstrap boundary. Reuse the
/// settlement's net balance (opening consumed, credit and disposals applied)
/// and the credit operator chain, not purchased totals or opening equipment.
pub(crate) fn plant_entries<'a>(
    world: &InitialWorld,
    mut material_stock: impl FnMut(&str) -> Option<&'a BTreeMap<String, i64>>,
) -> Vec<Entry> {
    let credit = world.private_credit();
    let sites: BTreeMap<_, _> = credit.sites().map(|s| (s.organization.as_str(), s)).collect();
    world
        .industrial_plants()
        .filter_map(|(plant, _)| {
            let org = plant.organization();
            let owner = world.market_org_id(credit.active_operator(&org)?).ok()?;
            let line = plant.shift_stock(material_stock(&plant.firm()), sites.get(org.as_str()).copied());
            store(
                format!("plant:{}", plant.site()),
                &owner,
                Anchor::Admin(plant.district_id),
                line.initial_materials(),
                false,
            )
        })
        .collect()
}

/// A strategic reserve is a single organization balance, not one copy per
/// formation or per barracks. Supply only its confirmed recorded anchor.
pub fn military_store(world: &InitialWorld, owner: &OrgId, anchor: Anchor) -> Option<Entry> {
    let id = owner.as_str();
    world.political_organization(id)?;
    store(
        format!("depot:{id}"),
        owner,
        anchor,
        world.military_depot(id)?,
        true,
    )
}

#[derive(Clone, Copy, Debug, Default)]
pub enum DetentionOutcome {
    #[default]
    Unresolved,
    Confiscated,
    Intercepted,
}

fn transit(read: &TradeShipment<'_>, outcome: DetentionOutcome) -> Option<Entry> {
    let cargo = read.shipment;
    let at = read.at?;
    if cargo.id.trim().is_empty() || at.trim().is_empty() {
        return None;
    }
    let (status, title) = match read.status {
        ShipmentStatus::Held => match outcome {
            DetentionOutcome::Unresolved => (Status::Detained, "！断路滞留"),
            DetentionOutcome::Confiscated => (Status::Confiscated, "！政权充公"),
            DetentionOutcome::Intercepted => (Status::Intercepted, "！游击队截流"),
        },
        ShipmentStatus::InTransit => (Status::InTransit, "在途"),
        ShipmentStatus::Returning => (Status::InTransit, "返航"),
        // Arrivals are already in receiving stock; a schedule isn't motion.
        ShipmentStatus::Scheduled | ShipmentStatus::Delivered | ShipmentStatus::LegacyInTransit => {
            return None
        }
    };
    let carriage = cargo.carriage.as_ref()?;
    if status != Status::InTransit && !carriage.held {
        return None;
    }
    let access = match cargo.settlement() {
        SettlementMode::InternalReference(t) => Access::Organization(t.buyer.organization().clone()),
        SettlementMode::OpenMarket => Access::None,
        // No registered owner is supplied on an administrative allocation.
        SettlementMode::DirectAllocation => return None,
    };
    let mut row = entry(
        format!("shipment:{}", cargo.id),
        Anchor::Place(at.into()),
        Layer::InTransitAndDetained,
        status,
        title.into(),
        format!("最近到达站 {at}"),
        access,
    )?;
    if status == Status::InTransit || status == Status::Detained {
        row.stacks.push(CommodityStack {
            commodity: Good::from_id(&cargo.commodity)?,
            quantity_milli: positive_milli(cargo.units)?,
        });
    }
    // A resolved outcome is a historical marker. It never grants a second
    // physical copy of the lot after the real transfer to its new owner.
    Some(row)
}

/// Return/liquidation in detention.rs already removes the original lot.
/// A held flag is NOT by itself evidence of confiscation or interception.
pub fn shipments(world: &InitialWorld, mut confirmed: impl FnMut(&str) -> DetentionOutcome) -> Vec<Entry> {
    world
        .trade_shipments()
        .filter_map(|read| {
            let outcome = if read.status == ShipmentStatus::Held {
                confirmed(&read.shipment.id)
            } else {
                DetentionOutcome::Unresolved
            };
            transit(&read, outcome)
        })
        .collect()
}

// ---- Surviving parcels, marked landmarks, and locally certified labor ----

/// A ticket from a physical inspection, not a second inventory or an order.
/// A demolition offer and a repair offer are exclusive alternatives.
#[derive(Clone, Copy, Debug, Default)]
pub struct RuinAssessment {
    pub replacement_centimes: Option<u64>,
    pub recoverable_steel_milli: Option<u64>,
    pub recoverable_machinery_milli: Option<u64>,
}
impl RuinAssessment {
    /// Round a half-centime up; a positive quote cannot become a free repair.
    pub fn repair_centimes(self) -> Option<u64> {
        self.replacement_centimes
            .filter(|&n| n > 0)
            .map(|n| n.div_ceil(2))
    }

    pub fn salvage(self) -> Vec<CommodityStack> {
        [
            ("steel", self.recoverable_steel_milli),
            ("machinery", self.recoverable_machinery_milli),
        ]
        .into_iter()
        .filter_map(|(key, n)| {
            Some(CommodityStack {
                commodity: Good::from_id(key)?,
                quantity_milli: n.filter(|&q| q > 0)?,
            })
        })
        .collect()
    }
}

fn ruin(parcel: &CityParcelId, cell: MilitaryCell, damaged: bool, report: RuinAssessment) -> Option<Entry> {
    if parcel.city_id.trim().is_empty() {
        return None;
    }
    let [x, y] = parcel.parcel_id;
    let price = report
        .repair_centimes()
        .map_or_else(|| "待估".into(), |p| format!("{p} 生丁"));
    let detail = format!(
        "半价修复 {price} / 拆解回收：钢材 {}、机械 {}（未入库）",
        measured(report.recoverable_steel_milli),
        measured(report.recoverable_machinery_milli)
    );
    entry(
        format!("ruin:{}:{x}:{y}", parcel.city_id),
        Anchor::Cell5(cell),
        Layer::RuinsHeritageAndSoftFactors,
        if damaged {
            Status::Damaged
        } else {
            Status::Abandoned
        },
        if damaged { "战损废墟" } else { "倒闭厂址" }.into(),
        detail,
        Access::None,
    )
}

/// The caller resolves the actual parcel, not the nearest city or the 25 km
/// battle center. A completed repair, demolition or transfer supersedes old
/// events. An unprofitable or suspended firm is not an abandoned building.
pub fn ruins(
    world: &InitialWorld,
    mut inspect: impl FnMut(&CityParcelId) -> Option<(MilitaryCell, RuinAssessment)>,
) -> Vec<Entry> {
    let closed: BTreeSet<_> = world
        .private_credit()
        .sites()
        .filter(|s| s.status == EnterpriseStatus::Closed)
        .map(|s| s.organization.as_str())
        .collect();
    let mut parcels = BTreeSet::new();
    for record in world.construction_records() {
        if record.phase() != crate::formal_bootstrap::ConstructionPhase::Completed {
            continue;
        }
        let Some(economy) = record.economy.as_ref() else {
            continue;
        };
        if closed.contains(economy.plant.organization().as_str()) {
            parcels.insert(&record.project.parcel);
        }
    }
    let damage: BTreeSet<_> = world
        .land_battle_history()
        .iter()
        .chain(world.land_battle_record())
        .flat_map(|battle| battle.parcel_events())
        .filter(|e| e.building == BuildingState::Damaged)
        .map(|e| &e.parcel)
        .collect();
    parcels.extend(
        damage
            .into_iter()
            .filter(|parcel| world.city_parcel_is_damaged(parcel)),
    );
    parcels
        .into_iter()
        .filter_map(|parcel| {
            if world
                .city_parcel_battle_event(parcel)
                .is_some_and(|e| e.building == BuildingState::Cleared)
            {
                return None;
            }
            let (cell, report) = inspect(parcel)?;
            ruin(parcel, cell, world.city_parcel_is_damaged(parcel), report)
        })
        .collect()
}

/// The binary owns Place and its official PlaceFilter::Heritage. Pass
/// that filter's result rather than maintaining another list of map symbols.
pub fn heritage(place_id: &str, name: &str, matches_heritage: bool) -> Option<Entry> {
    if !matches_heritage || name.trim().is_empty() {
        return None;
    }
    entry(
        format!("heritage:{place_id}"),
        Anchor::Place(place_id.into()),
        Layer::RuinsHeritageAndSoftFactors,
        Status::Heritage,
        name.into(),
        "考古：提升声望 / 盗掘：合法性大幅下降".into(),
        Access::None,
    )
}

/// A modeled skilled pool, not a census of unemployed workers. The caller
/// must supply sector reservations at the same district scope. Missing
/// assignments are unknown, not an implicit zero. No economic effect.
pub fn skill_pool(
    district: AdminId,
    regional_admin: AdminId,
    supply: &crate::formal_population::workforce::LaborSupply,
    mut assigned: impl FnMut(&str) -> Option<u64>,
    contested: bool,
) -> Option<Entry> {
    let mut free = 0_u64;
    for key in ["manufacturing", "construction", "textiles"] {
        let n = supply.sectors.iter().find(|s| s.id == key)?.workers;
        free = free.checked_add(n.checked_sub(assigned(key)?)?)?;
    }
    let detail = if contested {
        "争夺中，生产可用技工 0".into()
    } else {
        format!("制造、建筑及纺织合计剩余 {free} 人（按政区工种估算）")
    };
    let mut row = entry(
        format!("skills:{}", district.index()),
        Anchor::Admin(district),
        Layer::RuinsHeritageAndSoftFactors,
        Status::SkillPool,
        "技工余量".into(),
        detail,
        Access::None,
    )?;
    row.regional_admin = Some(regional_admin);
    row.visibility = Visibility::RegionalEstimate;
    Some(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_macro::{Shipment, TradeCarriage};
    use crate::formal_population::workforce::{LaborSector, LaborSupply};

    fn coal() -> &'static Resource {
        Directory::opening().by_id("history:lens-pit-9-coal").unwrap()
    }
    fn owner() -> OrgId {
        serde_json::from_str(r#""organization:fixture""#).unwrap()
    }
    fn district() -> AdminId {
        AdminId::from_pixel(53).unwrap()
    }
    fn anchor() -> Anchor {
        Anchor::Admin(district())
    }

    #[test]
    fn real_directory_is_catalog_bound_and_preserves_shared_district_scope() {
        let binding = opening_binding(coal()).expect("opening historical pit slot");
        assert!(binding.1 > 0);
        let mine = site_entry(coal(), 1900, None, MineObservation::default()).unwrap();
        assert_eq!(mine.status, Status::Working);
        assert!(mine.hover.detail.as_ref().unwrap().contains("今日实产 未记录"));
        assert!(mine.hover.detail.as_ref().unwrap().contains("共享潜力上限"));
        assert!(mine.stacks.is_empty());
        assert_eq!(Category::ALL.len(), 9);
        let mut hydro = 0;
        for &kind in ResourceType::ALL {
            if let Some(good) = kind.commodity_id() {
                assert!(Good::from_id(good).is_some());
            }
            for site in Directory::opening().in_view(kind, Bounds::WORLD, 1900) {
                let row = site_entry(site, 1900, None, MineObservation::default());
                if let Some(row) = row {
                    assert!(row.is_well_formed());
                    assert_ne!(row.status, Status::Geological);
                    if kind == ResourceType::Hydropower {
                        assert_eq!(row.kind, Layer::NaturalBase);
                        hydro += 1;
                    }
                }
            }
        }
        assert!(hydro > 0);
    }

    fn dated() -> Resource {
        serde_json::from_value(serde_json::json!({
          "resource_id":"test:geology","resource_type":"coal","kind":"deposit",
          "name":"survey fixture","geometry":{"shape":"point","coordinates":[10,43]},
          "valid_from":1890,"valid_to":1920,"discovered_on":1902,
          "first_production_year":1906,"last_production_year":1912,
          "development_status":"working","evidence_status":"confirmed","source":"fixture"
        }))
        .unwrap()
    }

    #[test]
    fn five_stages_never_leak_unexplored_sites_or_repeat_history() {
        let site = dated();
        let obs = MineObservation::default();
        assert_eq!(mine_state(&site, 1900, obs, false), Some(Status::Geological));
        assert!(site_entry(&site, 1900, None, obs).is_none());
        assert_eq!(mine_state(&site, 1902, obs, false), Some(Status::Discovered));
        assert_eq!(mine_state(&site, 1906, obs, false), Some(Status::Working));
        assert_eq!(mine_state(&site, 1906, obs, true), Some(Status::Suspended));
        assert_eq!(mine_state(&site, 1907, obs, false), Some(Status::Working));
        assert_eq!(mine_state(&site, 1913, obs, false), Some(Status::Former));
        assert_eq!(mine_state(&site, 1920, obs, false), None);
        let survey = MineObservation {
            surveyed: Some((1900, "survey:1")),
            ..obs
        };
        let row = site_entry(&site, 1900, None, survey).unwrap();
        assert_eq!(row.status, Status::Discovered);
        assert_eq!(row.access, Access::Intel("survey:1".into()));
        assert_eq!(row.visibility, Visibility::SecretIntel);
        assert!(site_entry(&site, 1899, None, survey).is_none());
    }

    #[test]
    fn actual_production_is_not_new_inventory_and_wrong_reports_cannot_promote_a_site() {
        let site = dated();
        let mut obs = MineObservation {
            today: Some(SiteExtraction {
                commodity: Good::from_id("coal").unwrap(),
                output_milli: 1250,
                ceiling_milli: 5000,
            }),
            ..Default::default()
        };
        let row = site_entry(&site, 1907, None, obs).unwrap();
        let text = row.hover.detail.unwrap();
        assert!(text.contains("1.250") && text.contains("5.000"));
        assert!(row.stacks.is_empty());
        obs.today.as_mut().unwrap().commodity = Good::from_id("steel").unwrap();
        assert_eq!(mine_state(&site, 1904, obs, false), Some(Status::Discovered));
        obs.today.as_mut().unwrap().commodity = Good::from_id("coal").unwrap();
        obs.today.as_mut().unwrap().output_milli = 5001;
        assert!(measured_extraction(&site, obs).is_none());
    }

    #[test]
    fn contested_luh2_cells_stop_without_overwriting_the_source() {
        let bounds = Bounds {
            west: 1.,
            east: 4.,
            south: 47.,
            north: 50.,
        };
        // This window contains measured zeros, not missing forest observations.
        let forest = LandGrid::opening(ResourceType::Forest).unwrap();
        assert_eq!(
            forest
                .in_view(bounds, 0)
                .filter(|cell| cell.fraction_bp == Some(0))
                .count(),
            144
        );
        let zero = geography(bounds, 0, 1900, |_| None, |_| MineObservation::default());
        assert!(!zero
            .iter()
            .any(|row| row.hover.title == ResourceType::Forest.name()[0]));
        // Expand until all three historical land uses have positive evidence.
        let bounds = Bounds {
            west: -1.,
            east: 8.,
            south: 45.,
            north: 52.,
        };
        let read = |contested| {
            geography(
                bounds,
                0,
                1900,
                |_| {
                    Some(DistrictWork {
                        contested,
                        annual_hours: Some(457),
                    })
                },
                |_| MineObservation::default(),
            )
        };
        let before = read(false);
        let frozen = read(true);
        assert_eq!(before.len(), frozen.len());
        for kind in [
            ResourceType::AgriculturalLand,
            ResourceType::Forest,
            ResourceType::Pasture,
        ] {
            let index = before
                .iter()
                .position(|r| r.hover.title == kind.name()[0])
                .unwrap();
            assert_eq!(before[index].status, Status::Available);
            assert_eq!(frozen[index].status, Status::Contested);
            assert_eq!(before[index].id, frozen[index].id);
            assert!(frozen[index].hover.detail.as_deref().unwrap().contains("工时 0"));
        }
        assert_eq!(read(false), before);
    }

    #[test]
    fn quote_keeps_observation_and_rejects_future_or_invalid_stock() {
        let mut snapshot = MarketQuoteSnapshot {
            observed_minute: 20,
            unit_centimes: 1,
            change_bp: None,
            volume: None,
            inventory: 3.2508,
            production: 1.,
            demand: 1.,
            unmet: 0.,
            price_index_bp: 10000,
            bid_funded: false,
        };
        let good = Good::from_id("steel").unwrap();
        let source = "market:center:place:test";
        assert!(spot(source, anchor(), good, &snapshot, 19).is_none());
        let row = spot(source, anchor(), good, &snapshot, 30).unwrap();
        assert_eq!(row.id, "spot:market:center:place:test:steel");
        assert_eq!(row.observed_minute, Some(20));
        assert_eq!(row.stacks[0].quantity_milli, 3250);
        assert_eq!(row.visibility, Visibility::Public);
        for n in [f64::NAN, -1., f64::INFINITY, 0.0009] {
            snapshot.inventory = n;
            assert!(spot(source, anchor(), good, &snapshot, 30).is_none());
        }
    }

    #[test]
    fn organization_stores_are_not_public_and_reject_invalid_balances() {
        let mut goods = BTreeMap::from([("steel".into(), 1700), ("coal".into(), 0)]);
        for military in [true, false] {
            let row = store("store:1".into(), &owner(), anchor(), &goods, military).unwrap();
            assert_eq!(row.access, Access::Organization(owner()));
            assert_eq!(row.visibility, Visibility::SecretIntel);
            assert_eq!(row.stacks.len(), 1);
            assert_eq!(row.stacks[0].quantity_milli, 1700);
            assert!(row.is_well_formed());
        }
        goods.insert("steel".into(), -1);
        assert!(store("bad".into(), &owner(), anchor(), &goods, false).is_none());
        goods.insert("steel".into(), 10);
        goods.insert(String::new(), 1);
        assert!(store("bad".into(), &owner(), anchor(), &goods, false).is_none());
    }

    fn lot(settlement: SettlementMode) -> Shipment {
        Shipment {
            id: "s1".into(),
            origin: "a".into(),
            destination: "b".into(),
            commodity: "wheat".into(),
            units: 2.5,
            value_centimes: 45,
            dispatch_hour: 1,
            arrival_hour: 3,
            route_id: "route".into(),
            carriage: Some(TradeCarriage {
                settlement,
                reservation: 1,
                from: "a".into(),
                fare_centimes: 2,
                arrival_minute: 180,
                held: true,
                held_since: Some(90),
                returning: false,
                centers: None,
                stock_markets: None,
                mass_slots: None,
            }),
        }
    }

    fn shipment(s: &Shipment) -> TradeShipment<'_> {
        TradeShipment {
            shipment: s,
            status: ShipmentStatus::Held,
            at: Some("place:transfer"),
            arrival_minute: None,
            load_units: None,
            goods_payment: None,
            freight_payment: None,
            refund: None,
        }
    }

    #[test]
    fn stranded_lot_uses_last_station_and_cannot_duplicate_resolved_goods() {
        let cargo = lot(SettlementMode::OpenMarket);
        let mut data = shipment(&cargo);
        let held = transit(&data, DetentionOutcome::Unresolved).unwrap();
        assert_eq!(held.anchor, Anchor::Place("place:transfer".into()));
        assert_eq!(held.status, Status::Detained);
        assert!(held.hover.title.contains('！'));
        assert_eq!(held.stacks[0].quantity_milli, 2500);
        for (outcome, expected) in [
            (DetentionOutcome::Confiscated, Status::Confiscated),
            (DetentionOutcome::Intercepted, Status::Intercepted),
        ] {
            let end = transit(&data, outcome).unwrap();
            assert_eq!(end.status, expected);
            assert!(end.stacks.is_empty());
        }
        data.status = ShipmentStatus::Delivered;
        assert!(transit(&data, DetentionOutcome::Unresolved).is_none());
        data.status = ShipmentStatus::Returning;
        assert_eq!(
            transit(&data, DetentionOutcome::Intercepted).unwrap().status,
            Status::InTransit
        );
        data.at = None;
        assert!(transit(&data, DetentionOutcome::Unresolved).is_none());
        let hidden = lot(SettlementMode::DirectAllocation);
        assert!(transit(&shipment(&hidden), DetentionOutcome::Unresolved).is_none());
    }

    #[test]
    fn internal_consignments_are_buyer_only() {
        let terms: crate::formal_macro::Agreement = serde_json::from_value(serde_json::json!({
            "seller":{"org":"organization:seller","firm":"s","account":"a"},
            "buyer":{"org":"organization:fixture","firm":"b","account":"b"},"unit_centimes":1
        }))
        .unwrap();
        let cargo = lot(SettlementMode::InternalReference(Box::new(terms)));
        let row = transit(&shipment(&cargo), DetentionOutcome::Unresolved).unwrap();
        assert_eq!(row.visibility, Visibility::SecretIntel);
        assert_eq!(row.access, Access::Organization(owner()));
    }

    #[test]
    fn ruin_actions_are_exclusive_inspection_only_and_require_a_real_five_km_cell() {
        let parcel = CityParcelId {
            city_id: "place:fixture".into(),
            parcel_id: [-1, 5],
        };
        let appraisal = RuinAssessment {
            replacement_centimes: Some(101),
            recoverable_steel_milli: Some(20),
            recoverable_machinery_milli: Some(9),
        };
        assert_eq!(appraisal.repair_centimes(), Some(51));
        let goods = appraisal.salvage();
        assert_eq!(
            goods.iter().map(|g| g.commodity.as_str()).collect::<Vec<_>>(),
            ["steel", "machinery"]
        );
        assert_eq!(
            goods.iter().map(|g| g.quantity_milli).collect::<Vec<_>>(),
            [20, 9]
        );
        let five = MilitaryCell::at([12., 42.], 5).unwrap();
        assert!(ruin(&parcel, five.parent().unwrap(), true, appraisal).is_none());
        let row = ruin(&parcel, five, true, appraisal).unwrap();
        assert_eq!(row.status, Status::Damaged);
        assert!(row.stacks.is_empty());
        assert_eq!(
            ruin(&parcel, five, false, appraisal).unwrap().status,
            Status::Abandoned
        );
        assert!(RuinAssessment::default().salvage().is_empty());
        assert!(heritage("h", "name", false).is_none());
        assert_eq!(heritage("h", "name", true).unwrap().status, Status::Heritage);
    }

    #[test]
    fn sector_reservations_are_subtracted_once_and_never_filled_with_guesses() {
        let supply = LaborSupply {
            residents: 100,
            children: 0,
            students: 0,
            older: 0,
            caregivers: 0,
            potential_workers: 100,
            unresolved_activity: 0,
            unemployment: None,
            annual_labor_hours: 1,
            sectors: ["manufacturing", "textiles", "construction"]
                .into_iter()
                .map(|id| LaborSector {
                    id,
                    workers: 10,
                    annual_hours: 1,
                    skills: "fixture",
                    own_use_share: None,
                    alternatives: vec![],
                })
                .collect(),
            basis: "fixture",
        };
        let region = AdminId::from_pixel(2).unwrap();
        let row = skill_pool(district(), region, &supply, |_| Some(2), false).unwrap();
        assert_eq!(row.regional_admin, Some(region));
        assert_eq!(row.visibility, Visibility::RegionalEstimate);
        assert!(row.hover.detail.unwrap().contains("24 人"));
        assert!(skill_pool(district(), region, &supply, |_| None, false).is_none());
        assert!(skill_pool(district(), region, &supply, |_| Some(11), false).is_none());
        assert!(skill_pool(district(), region, &supply, |_| Some(1), true)
            .unwrap()
            .hover
            .detail
            .unwrap()
            .contains("技工 0"));
    }
}
