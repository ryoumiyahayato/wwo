//! Immutable trade policy derived from live diplomacy, customs and transport.
use super::{
    diplomacy_bridge::BilateralStatus, finance::{CustomsEndpoint, TreatyDutySchedule},
    organization_diplomacy::TradeRestrictions, InitialWorld,
};
use crate::{
    diplomacy_v2::{Clause, ComparableRate, Export, Import, Ledger, TariffClass},
    transport::{ModeSet, TransportSegment},
};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

impl InitialWorld {
    // Ordinary commercial access makes a rail application eligible; it never
    // grants the lease itself. Both states still sign the specified segment.
    pub(in crate::formal_bootstrap) fn rail_concession_permitted(&self, host:&str, foreign:&str)->bool {
        let instruments=self.opening_commercial_instruments();
        self.diplomacy_status_bridge(instruments.as_ref()).bilateral(host,foreign).is_some_and(|r|
            r.conflict != super::organization_diplomacy::Conflict::War
            && !r.exporter_embargoes_importer && !r.importer_embargoes_exporter
            && (r.mutual_trade_agreement || r.peace_mfn || r.import_terms.is_some_and(|t|t.has_commercial_clause)))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CorridorTradeRules {
    pub from: String,
    pub to: String,
    pub embargoed: bool,
    pub blockaded: bool,
    pub open: bool,
    /// A single applicable rate. None means mixed jurisdictions or no market endpoint.
    pub uniform_import_bp: Option<u16>,
}

#[derive(Default)]
struct TariffTable {
    markets: BTreeMap<String, CustomsEndpoint>,
    places: BTreeMap<String, CustomsEndpoint>,
}

impl TariffTable {
    fn endpoint(&self, unit: &str, place: &str) -> Option<&CustomsEndpoint> {
        self.places.get(place).or_else(|| self.markets.get(unit))
    }

    fn pair(&self, units: (&str, &str), places: (&str, &str)) -> Option<(&CustomsEndpoint, &CustomsEndpoint)> {
        Some((self.endpoint(units.0, places.0)?, self.endpoint(units.1, places.1)?))
    }
}

/// The formal treaty journal still owns formal embargoes and agreements.
/// Historical commercial instruments add specific, directional clauses.
#[derive(serde::Deserialize)]
struct PreferenceBand { from_day: i64, until_day: i64, numerator: u16, denominator: u16 }

#[derive(serde::Deserialize)]
struct ImperialSchedule { origin: String, destination: String, goods: [String; 2], rates: Vec<PreferenceBand> }

fn imperial_schedule() -> &'static ImperialSchedule {
    static SCHEDULE: std::sync::OnceLock<ImperialSchedule> = std::sync::OnceLock::new();
    SCHEDULE.get_or_init(|| serde_json::from_str(include_str!(
        "../../../../data/diplomacy_v2/imperial_preferences_1900.json")).expect("invalid imperial tariff schedule"))
}

// Legal coverage is schedule-specific, not the market's inventory category.
enum CustomsProduct {
    Service,
    Physical(QingScheduleClass),
}

enum QingScheduleClass {
    Listed,
    Unenumerated,
    Exempt,
    MixedOrRestricted,
}

fn customs_product(good: &str) -> Option<CustomsProduct> {
    use QingScheduleClass::*;
    let class = match good {
        "electricity_service" | "freight_service" => return Some(CustomsProduct::Service),
        // Statutes at Large 12, 1070–1078: import AND export lists, Rules I–V.
        "coal" | "raw_cotton" | "cotton_cloth" | "wool_cloth" | "copper" | "pig_iron"
        | "steel" | "timber" | "lumber" | "hides" | "wool" | "raw_silk" | "tea"
        | "copper_ore" | "pulses" | "vegetable_oil" => Listed,
        "wheat" | "rye" | "maize" | "rice" | "flour" | "soap" => Exempt,
        // Same ordinary Rule I class for every unit; none appear in either list.
        "coke" | "cement" | "machinery" | "crude_petroleum" | "limestone"
        | "phosphate_guano" | "paper_pulp" => Unenumerated,
        // These pooled SKUs do not prove exemption, a specific unit/grade, or
        // eligibility for an unenumerated tariff. Do not silently assign one.
        "potatoes" | "milk" | "railway_equipment" | "bread" | "meat" | "fish" | "butter"
        | "preserved_food" | "sugar" | "salt"
        | "coffee" | "cocoa" | "tobacco" | "oilseeds" | "livestock" | "jute"
        | "natural_rubber" | "iron_ore" | "kerosene" | "nitrates" | "sulfur"
        | "industrial_chemicals" | "clothing" | "leather_goods" | "candles_matches"
        | "paper" | "glass" | "small_arms" | "ammunition" | "fine_clothing" | "silk_goods"
        | "perfume_cosmetics" | "jewelry_watches" | "porcelain_fine_glass"
        | "fine_wine_spirits" | "cigars" => MixedOrRestricted,
        _ => return None,
    };
    Some(CustomsProduct::Physical(class))
}

#[derive(Default)]
struct CommercialRules {
    ports: BTreeMap<String, BTreeMap<(String,String), u16>>,
    preference: Option<(String, String, u16, u16)>,
    instruments: Option<Ledger>,
    polity: BTreeMap<String, String>,
    pairs: BTreeMap<String, BTreeMap<String, BilateralStatus>>,
    goods_bans: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    ordinary_unenumerated: BTreeMap<String, BTreeMap<String, u16>>,
}

impl CommercialRules {
    fn read(world: &InitialWorld) -> Self {
        let instruments = world.opening_commercial_instruments();
        let bridge = world.diplomacy_status_bridge(instruments.as_ref());
        let polity: BTreeMap<String, String> = world.controlling_polities().into_iter()
            .filter_map(|(government, polity)| {
                let polity = polity.strip_prefix("state:")?;
                world.diplomatic_actor(&government).then(|| (government, polity.to_owned()))
            }).collect();
        let governments: BTreeMap<&str, &str> = polity.iter()
            .map(|(government, id)| (id.as_str(), government.as_str())).collect();
        let mut pairs = BTreeMap::<String, BTreeMap<String, BilateralStatus>>::new();
        let mut remember = |exporter: &str, importer: &str| {
            if let Some(status) = bridge.bilateral(exporter, importer) {
                if status.mutual_trade_agreement || status.import_terms.is_some_and(|t| t.has_commercial_clause) {
                    pairs.entry(exporter.into()).or_default().insert(importer.into(), status);
                }
            }
        };
        for (a, b) in world.active_trade_agreements() {
            remember(a, b);
            remember(b, a);
        }
        let mut goods_bans = BTreeMap::<String, BTreeMap<String, BTreeSet<String>>>::new();
        let mut ordinary_unenumerated = BTreeMap::<String, BTreeMap<String,u16>>::new();
        if let Some(ledger) = &instruments {
            for instrument in ledger.records().values().filter(|i| ledger.active(&i.id)) {
                for clause in &instrument.clauses {
                    match clause {
                        Clause::Mfn { importer, origin }
                        | Clause::DutyFree { importer, origin, .. }
                        | Clause::SpecificCap { importer, origin, .. } => {
                            if let (Some(a), Some(b)) = (governments.get(origin.as_str()), governments.get(importer.as_str())) {
                                remember(a, b);
                            }
                        }
                        Clause::UnenumeratedCap { importer, origin, bp } => {
                            if let (Some(a), Some(b)) = (governments.get(origin.as_str()), governments.get(importer.as_str())) {
                                remember(a, b);
                                // Only the authenticated ordinary (not port or union)
                                // catch-all schedule supplies an actual peer quote.
                                if importer == "qing_empire" && ledger.day() < 19020101
                                    && matches!(instrument.id.as_str(), "qing_britain_tariff_1858" | "qing_us_tariff_1858")
                                {
                                    ordinary_unenumerated.entry(importer.clone()).or_default()
                                        .entry((*a).into()).and_modify(|v| *v = (*v).min(*bp)).or_insert(*bp);
                                }
                            }
                        }
                        Clause::CustomsUnion { a, b } => {
                            if let (Some(a), Some(b)) = (governments.get(a.as_str()), governments.get(b.as_str())) {
                                remember(a, b);
                                remember(b, a);
                            }
                        }
                        Clause::Embargo { exporter, destination, item: Export::Good(good) }
                            if ledger.embargoed(exporter, destination, &Export::Good(good.clone())) => {
                            if let (Some(a), Some(b)) = (governments.get(exporter.as_str()), governments.get(destination.as_str())) {
                                goods_bans.entry((*a).into()).or_default()
                                    .entry((*b).into()).or_default().insert(good.clone());
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        let historical = imperial_schedule();
        let preference = (|| {
            let origin = world.government_scaffold_for_polity(&historical.origin)?;
            let target = world.government_scaffold_for_polity(&historical.destination)?;
            if world.fiscal_subject(&target.organization)?.1.anchor != origin.anchor
                || !world.diplomatic_actor(&origin.organization) { return None; }
            let day = world.clock.current_day();
            let band = historical.rates.iter().find(|r| (r.from_day..r.until_day).contains(&day)
                && r.numerator > 0 && r.denominator >= r.numerator)?;
            Some((origin.organization.clone(), target.organization.clone(), band.numerator, band.denominator))
        })();
        let mut ports = BTreeMap::<String,BTreeMap<(String,String),u16>>::new();
        for (port, host, other, cap, _) in world.commercial_ports() {
            let Some(d) = world.administrative_opening.station_district(world.transport.network(), port) else {continue};
            let importer = world.fiscal_district_owner(d).unwrap_or(host);
            for terminal in world.treaty_port_terminals(port) {
                ports.entry(terminal).or_default().entry((importer.into(), other.into()))
                    .and_modify(|previous| *previous = (*previous).min(cap)).or_insert(cap);
            }
        }
        Self { instruments, polity, pairs, goods_bans, ordinary_unenumerated, preference, ports }
    }

    fn banned(&self, exporter: &str, importer: &str, good: &str) -> bool {
        self.goods_bans.get(exporter).and_then(|row| row.get(importer))
            .is_some_and(|goods| goods.contains(good))
    }

    fn ordinary_comparisons<'a>(&'a self, importer: &'a str, exporter: &str, importer_polity: &'a str,
        exporter_polity: &str, good: &'a str, class: TariffClass, base: u16, day: u32,
    ) -> Vec<ComparableRate<'a>> {
        if class != TariffClass::UnenumeratedTaxable { return Vec::new(); }
        self.ordinary_unenumerated.get(importer_polity).into_iter().flatten()
            .filter_map(|(peer, cap)| {
                if peer == exporter || self.banned(peer, importer, good) { return None; }
                let status = self.pairs.get(peer)?.get(importer)?;
                if status.conflict == super::organization_diplomacy::Conflict::War
                    || status.exporter_embargoes_importer || status.importer_embargoes_exporter {
                    return None;
                }
                let origin = self.polity.get(peer)?;
                (origin != importer_polity && origin != exporter_polity).then_some(ComparableRate {
                    as_of: day, importer: importer_polity, origin, good, ordinary_like_goods: true, bp: base.min(*cap),
                })
            }).collect()
    }

    fn rate(&self, importer: &str, exporter: &str, good: Option<&str>, base: u16) -> u16 {
        if base == 0 { return 0; }
        let Some(status) = self.pairs.get(exporter).and_then(|row| row.get(importer)) else { return base; };
        let (Some(ledger), Some(importer_polity), Some(origin)) =
            (&self.instruments, self.polity.get(importer), self.polity.get(exporter)) else { return base; };
        let Some(terms) = status.import_terms.filter(|terms| terms.has_commercial_clause) else { return base; };
        let good = good.unwrap_or_default();
        let subject_to_1858_schedule = importer_polity == "qing_empire" && ledger.day() < 19020101;
        let class = match customs_product(good) {
            Some(CustomsProduct::Physical(_))
                if importer_polity == "ottoman_empire" && matches!(good, "flour" | "sugar") =>
                    TariffClass::ScheduleListed,
            Some(CustomsProduct::Physical(QingScheduleClass::Listed)) if subject_to_1858_schedule =>
                TariffClass::ScheduleListed,
            Some(CustomsProduct::Physical(QingScheduleClass::Unenumerated)) if subject_to_1858_schedule =>
                TariffClass::UnenumeratedTaxable,
            Some(CustomsProduct::Physical(QingScheduleClass::Exempt))
                if subject_to_1858_schedule && self.ordinary_unenumerated.get(importer_polity)
                    .is_some_and(|rates| rates.contains_key(exporter)) => TariffClass::DutyFree,
            _ => TariffClass::Unknown,
        };
        let comparisons = if terms.most_favoured_nation {
            self.ordinary_comparisons(importer, exporter, importer_polity, origin, good, class, base, ledger.day())
        } else { Vec::new() };
        // A newer host peace agreement can grant MFN even if it has no archival
        // instrument. Apply the very same ordinary peer quotes in that case.
        let standard = if status.peace_mfn { comparisons.iter().fold(base, |v, peer| v.min(peer.bp)) } else { base };
        ledger.tariff(&Import {
            importer: importer_polity, origin, good, class,
            // The official freight invoice contains fungible SKU, never a
            // grain/refining-grade declaration. Classifying a SKU is not proof
            // of a wheat/other flour or raw/refined sugar grade.
            grade: None, base_bp: Some(standard), comparisons: &comparisons,
            free_circulation: true,
        }).ad_valorem_bp.unwrap_or(standard)
    }

}

#[derive(Default)]
pub struct BilateralTradeRules {
    pub(super) owners: BTreeMap<String, Vec<String>>,
    pub(super) restrictions: BTreeMap<String, BTreeMap<String, TradeRestrictions>>,
    tariffs: Option<TariffTable>,
    commercial: CommercialRules,
}

impl BilateralTradeRules {
    // The treasury remains the counterparty even after a change of control
    // at the undelivered destination. A buyback cannot reverse a banned sale.
    pub(super) fn relief_buyback_allowed(&self, owner: &str, source: &str, good: &str) -> bool {
        self.is_empty() || self.owners.get(source).is_some_and(|buyers| !buyers.is_empty()
            && buyers.iter().all(|buyer| {
                let open = |a: &str, b: &str| !self.restrictions.get(a)
                    .and_then(|row| row.get(b)).is_some_and(|r| r.embargo)
                    && !self.commercial.banned(a, b, good);
                open(owner, buyer) && open(buyer, owner)
            }))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.restrictions.is_empty() && self.commercial.goods_bans.is_empty()
    }

    pub(super) fn embargo_target(&self, place: &str) -> bool {
        self.owners.get(place).is_some_and(|owners| owners.iter().any(|owner|
            self.restrictions.values().any(|row| row.get(owner).is_some_and(|r| r.embargo))
            || self.commercial.goods_bans.values().any(|row| row.contains_key(owner))))
    }

    pub(super) fn access(&self, from: &str, to: &str) -> TradeRestrictions {
        let mut result = TradeRestrictions::default();
        if let (Some(origins), Some(destinations)) = (self.owners.get(from), self.owners.get(to)) {
            for row in origins.iter().filter_map(|a| self.restrictions.get(a)) {
                for restriction in destinations.iter().filter_map(|b| row.get(b)) {
                    result.embargo |= restriction.embargo;
                }
            }
        }
        result
    }

    pub(crate) fn modes(&self, origin: &str, destination: &str, centers: Option<&[String; 2]>) -> Option<ModeSet> {
        let (from, to) = centers.map_or((origin, destination), |[a,b]| (a.as_str(), b.as_str()));
        (!self.access(from, to).embargo).then_some(ModeSet::ALL)
    }

    pub(crate) fn modes_for_good(&self, origin: &str, destination: &str,
        centers: Option<&[String; 2]>, good: &str,
    ) -> Option<ModeSet> {
        let (from, to) = centers.map_or((origin, destination), |[a,b]| (a.as_str(), b.as_str()));
        if let (Some(sources), Some(targets)) = (self.owners.get(from), self.owners.get(to)) {
            if sources.iter().any(|a| targets.iter().any(|b| self.commercial.banned(a, b, good))) {
                return None;
            }
        }
        self.modes(origin, destination, centers)
    }

    pub(super) fn treaty_duty_schedule(&self, source: &CustomsEndpoint, destination: &CustomsEndpoint,
        domestic: bool, good: Option<&str>,
    ) -> Option<TreatyDutySchedule> {
        if matches!(good.and_then(customs_product), Some(CustomsProduct::Service)) {
            return destination.treaty_schedule(source, domestic, |_, _, _| 0);
        }
        if self.commercial.pairs.is_empty() && self.commercial.preference.is_none() && self.commercial.ports.is_empty() { return None; }
        let qualified = good.and_then(|id| imperial_schedule().goods.iter().position(|g| g == id))
            .is_some_and(|index| source.local_fabrics[index]);
        let ports = destination.local_station.as_ref().and_then(|p| self.commercial.ports.get(p));
        destination.treaty_schedule(source, domestic, |importer, exporter, base| {
            let ordinary = self.commercial.rate(importer, exporter, good, base);
            let ordinary = ports.and_then(|r| r.get(&(importer.to_owned(),exporter.to_owned())))
                .map_or(ordinary, |cap| ordinary.min(*cap));
            if let Some((seller, buyer, n, d)) = &self.commercial.preference {
                if qualified && seller == exporter && buyer == importer {
                    return ordinary.min((u32::from(base) * u32::from(*n) / u32::from(*d)) as u16);
                }
            }
            ordinary
        })
    }

    pub(super) fn assess_duty(&self, source: &CustomsEndpoint, destination: &CustomsEndpoint,
        domestic: bool, good: Option<&str>, value: i64,
    ) -> Vec<(String, i64)> {
        self.treaty_duty_schedule(source, destination, domestic, good)
            .map_or_else(|| destination.assess_from(source, domestic, value), |q| q.assess(value))
    }
}

impl InitialWorld {
    pub(super) fn embargo_trade_rules(&self) -> BilateralTradeRules {
        self.embargo_rules_at(None)
    }

    // PM closes before the diplomatic journal expires. Freight access uses
    // directional embargoes and the dated goods bans, not tariff preferences.
    pub(super) fn kit_landing_trade_rules(&self) -> BilateralTradeRules {
        self.embargo_rules_at(Some(self.clock.current_day()))
    }

    fn embargo_rules_at(&self, expiry_day: Option<i64>) -> BilateralTradeRules {
        let mut policy = BilateralTradeRules { commercial: CommercialRules::read(self), ..Default::default() };
        for (issuer, target, restriction) in self.active_trade_restrictions() {
            if let Some(day) = expiry_day {
                if let Some(pair) = self.bilateral_relation(issuer, target) {
                    let mut bans = pair.treaties.iter().filter(|t|
                        t.kind == super::organization_diplomacy::TreatyKind::Embargo
                            && t.issuer.as_deref() == Some(issuer)).peekable();
                    if bans.peek().is_some() && bans.all(|t| t.until_day.is_some_and(|end| i64::from(end) <= day)) {
                        continue;
                    }
                }
            }
            policy.restrictions.entry(issuer.into()).or_default().insert(target.into(), restriction);
        }
        if policy.is_empty() { return policy; }
        for (place, &district) in &self.administrative_opening.places {
            if let Some(owner) = self.jurisdiction_controller(district) {
                policy.owners.insert(place.clone(), vec![owner.into()]);
                // A quoted route uses the operational node, including city aliases.
                // Keep its actual controller instead of falling back to the whole country.
                if let Some(node) = self.transport.network().routing_node(place).filter(|node| *node != place) {
                    let owners = policy.owners.entry(node.into()).or_default();
                    if !owners.iter().any(|government| government == owner) { owners.push(owner.into()); }
                }
            }
        }
        // Aggregate fallback has no more precise contracting government. Its route
        // must be open to the represented jurisdictions. Located centers use their own controller.
        let units: Vec<_> = self.macro_economy.markets().keys().collect();
        let jurisdictions: Vec<_> = units.into_par_iter().map(|unit| {
            let owners: Vec<_> = self.customs_shares(unit, None).into_keys().flatten().collect();
            (unit, owners)
        }).collect();
        for (unit, owners) in jurisdictions {
            if let Some(place) = self.transport.network().area_node(unit) {
                policy.owners.entry(place.into()).or_insert_with(|| owners.clone());
            }
            policy.owners.insert(unit.clone(), owners);
        }
        for station in self.transport.network().nodes() {
            if let Some(owners) = self.transport.network().unit_at(&station.id).and_then(|u| policy.owners.get(u)).cloned() {
                policy.owners.entry(station.id.clone()).or_insert(owners);
            }
        }
        policy
    }

    /// A new read-only projection; never a second diplomatic or treasury ledger.
    pub fn bilateral_trade_rules(&self) -> BilateralTradeRules {
        let mut rules = self.trade_policy();
        let mut rates = BTreeMap::new();
        let markets = self.macro_economy.markets().keys().map(|unit|
            (unit.clone(), self.cached_customs_endpoint(unit, "", &mut rates))).collect();
        let places = self.administrative_opening.places.keys().map(|place|
            (place.clone(), self.cached_customs_endpoint("", place, &mut rates))).collect();
        rules.tariffs = Some(TariffTable { markets, places });
        rules
    }
}

impl BilateralTradeRules {
    pub(super) fn duties(&self, world: &InitialWorld, units: (&str, &str),
        places: (&str, &str), good: &str, value: i64) -> Vec<(String, i64)> {
        let Some((origin, destination)) = self.tariffs.as_ref().and_then(|t| t.pair(units, places)) else {
            let source = world.customs_endpoint(units.0, places.0);
            let target = world.customs_endpoint(units.1, places.1);
            return self.assess_duty(&source, &target, units.0 == units.1, Some(good), value);
        };
        self.assess_duty(origin, destination, units.0 == units.1, Some(good), value)
    }

    pub(super) fn corridor(&self, world: &InitialWorld, segment: &TransportSegment) -> Vec<CorridorTradeRules> {
        let network = world.transport.network();
        let available = network.availability(&segment.id).is_some_and(|a| a.open && a.capacity_units > 0);
        let direction = |from: &str, to: &str| {
            let embargoed = self.access(from, to).embargo;
            // Route finding and this report read the same real naval restrictions;
            // a treaty journal alone cannot close a port.
            let blockaded = network.blocked_for_trip(from, to).contains(&segment.id);
            let uniform_import_bp = (|| {
                let units = (world.market_unit_at(from)?, world.market_unit_at(to)?);
                let (source, target) = self.tariffs.as_ref()?.pair(units, (from, to))?;
                let domestic = units.0 == units.1;
                if self.treaty_duty_schedule(source, target, domestic, None).is_some() {
                    return None;
                }
                target.uniform_rate(source, domestic)
            })();
            CorridorTradeRules {
                from: from.into(), to: to.into(), embargoed, blockaded,
                open: available && !embargoed && !blockaded, uniform_import_bp,
            }
        };
        let mut result = vec![direction(&segment.from, &segment.to)];
        if segment.bidirectional { result.push(direction(&segment.to, &segment.from)); }
        result
    }
}
