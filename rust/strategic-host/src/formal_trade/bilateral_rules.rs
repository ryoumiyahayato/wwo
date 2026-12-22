//! Immutable trade policy derived from live diplomacy, customs and transport.
use super::{finance::CustomsEndpoint, organization_diplomacy::TradeRestrictions, InitialWorld};
use crate::transport::{ModeSet, TransportSegment};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::BTreeMap;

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

#[derive(Default)]
pub struct BilateralTradeRules {
    pub(super) owners: BTreeMap<String, Vec<String>>,
    pub(super) restrictions: BTreeMap<String, BTreeMap<String, TradeRestrictions>>,
    tariffs: Option<TariffTable>,
}

impl BilateralTradeRules {
    pub(super) fn is_empty(&self) -> bool { self.restrictions.is_empty() }

    pub(super) fn embargo_target(&self, place: &str) -> bool {
        self.owners.get(place).is_some_and(|owners| owners.iter().any(|owner|
            self.restrictions.values().any(|row| row.get(owner).is_some_and(|r| r.embargo))))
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
        let restriction = self.access(from, to);
        if restriction.embargo { None }
        else { Some(ModeSet::ALL) }
    }
}

impl InitialWorld {
    pub(super) fn embargo_trade_rules(&self) -> BilateralTradeRules {
        let mut policy = BilateralTradeRules::default();
        for (issuer, target, restriction) in self.active_trade_restrictions() {
            policy.restrictions.entry(issuer.into()).or_default().insert(target.into(), restriction);
        }
        if policy.is_empty() { return policy; }
        for (place, &district) in &self.administrative_opening.places {
            if let Some(owner) = self.administration().get(district).and_then(|r| r.controlling_government_org_id.as_deref()) {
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
        places: (&str, &str), value: i64) -> Vec<(String, i64)> {
        let Some((origin, destination)) = self.tariffs.as_ref().and_then(|t| t.pair(units, places)) else {
            return world.import_duties(units.0, units.1, Some(places), value);
        };
        destination.assess_from(origin, units.0 == units.1, value)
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
                target.uniform_rate(source, units.0 == units.1)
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
