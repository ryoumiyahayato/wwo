//! Paid, district-scoped policy commands. The journal supplies cooldowns and the political aftermath.
use super::super::{army::ArmySupply, invalid, local_id, InitialWorld, MINUTES_PER_DAY};
use crate::administrative::AdminId;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DistrictAction {
    GrainRelief { good: String, quantity_milli: i64 },
    PublicOrder { army: String },
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DistrictOrder {
    pub id: String,
    pub government: String,
    pub district: AdminId,
    pub action: DistrictAction,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DistrictDecision {
    pub order: DistrictOrder,
    pub minute: i64,
    pub market: String,
    pub price: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    price_ticks: Option<i64>,
    pub paid: i64,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct DistrictPolicy {
    #[serde(default)]
    entries: BTreeMap<String, DistrictDecision>,
    #[serde(skip)]
    last_security: BTreeMap<AdminId, (i64, String)>,
}

impl DistrictPolicy {
    pub(super) fn is_empty(&self) -> bool { self.entries.is_empty() }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn close_district_history(&mut self, now: i64, live: &mut crate::formal_ledger::Retention) {
        let book = &mut self.regime.district_policy;
        book.entries.retain(|id, r| {
            let payment = format!("district_policy:{id}");
            if r.minute >= now - crate::formal_ledger::WINDOW || self.ledger.disputed(&payment)
                || matches!(r.order.action, DistrictAction::PublicOrder { .. })
                    && now / MINUTES_PER_DAY - r.minute / MINUTES_PER_DAY < 42 {
                live.ids.insert(payment);
                true
            } else { false }
        });
        book.last_security.retain(|_, (day, _)| now / MINUTES_PER_DAY - *day < 42);
    }

    pub fn district_decisions(&self) -> impl Iterator<Item = &DistrictDecision> {
        self.regime.district_policy.entries.values()
    }

    pub(in crate::formal_bootstrap) fn security_age(&self, district: AdminId) -> Option<i64> {
        let (day, owner) = self.regime.district_policy.last_security.get(&district)?;
        (self
            .administration()
            .get(district)?
            .controlling_government_org_id
            .as_ref()
            == Some(owner))
        .then(|| self.clock.current_day() - day)
    }
    pub(in crate::formal_bootstrap) fn district_backlash(&self, district: AdminId) -> u16 {
        // Political reaction persists six weeks, beyond the seven-day initial intervention.
        self.security_age(district)
            .filter(|age| (0..42).contains(age))
            .map_or(0, |age| ((42 - age) * 8) as u16)
    }
    #[cfg(test)]
    fn effective_district_unrest(&self, district: AdminId, market: u16) -> u16 {
        self.district_unrest_with_crises(district, market, self.crisis_unrest_bp(district))
    }

    pub(in crate::formal_bootstrap) fn district_unrest_with_crises(&self, district: AdminId, market: u16, crisis: i32) -> u16 {
        let base = (i32::from(market) + i32::from(self.war_unrest_bp(district))
            + crisis).clamp(0, 10_000) as u16;
        match self.security_age(district) {
            Some(age @ 0..=6) => base - (base / 4).min(((7 - age) * 120) as u16),
            Some(7..=41) => base.saturating_add(self.district_backlash(district)).min(10_000),
            _ => base,
        }
    }

    pub(in crate::formal_bootstrap) fn can_police(&self, owner: &str, district: AdminId, army: &str) -> bool {
        self.regime
            .district_policy
            .last_security
            .get(&district)
            .is_none_or(|(day, _)| self.clock.current_day() - day >= 42)
            && self.can_garrison(owner, district, army)
    }

    /// Shared deployment and readiness predicate for public order and crises.
    /// The recruiting district is historical and supplies no current authority.
    pub(in crate::formal_bootstrap) fn can_garrison(&self, owner: &str, district: AdminId, army: &str) -> bool {
        self.political_successor(owner).is_none()
            && self.administration().get(district)
                .and_then(|row| row.controlling_government_org_id.as_deref()) == Some(owner)
            && !self.army_unavailable_for_land(army)
            && !self.armies.pending.iter().any(|id| id == army)
            && self.armies().get(army).is_some_and(|a| {
                a.government == owner && self.home_commands_army(a)
                    && a.strength >= 50
                    && a.supply == ArmySupply::Connected
                    && a.destination.is_none()
                    && !self.armies.engaged(army)
                    && self.deployed_district(a) == Some(district)
            })
    }

    pub fn apply_district_order(&mut self, order: DistrictOrder) -> io::Result<()> {
        if let Some(old) = self.regime.district_policy.entries.get(&order.id) {
            return if old.order == order {
                Ok(())
            } else {
                Err(invalid("district order ID conflict"))
            };
        }
        let state = self
            .administration()
            .get(order.district)
            .ok_or_else(|| invalid("unknown district"))?;
        if !local_id(&order.id)
            || order.id.len() > 200
            || !self.diplomatic_actor(&order.government)
            || state.controlling_government_org_id.as_ref() != Some(&order.government)
            || state.contested
        {
            return Err(invalid("district order requires effective administrative control"));
        }
        let book = self
            .administrative_market_book()
            .ok_or_else(|| invalid("missing market catchment"))?;
        let center = book
            .districts
            .get(&order.district)
            .ok_or_else(|| invalid("unserved policy district"))?
            .0
            .clone();
        let unit = book.nodes[&center].unit.clone();
        let market = self.macro_economy.markets()[&unit].id.clone();
        let (price, price_ticks, cost, kind) = match &order.action {
            DistrictAction::GrainRelief { good, quantity_milli } => {
                if *quantity_milli <= 0 || *quantity_milli > self.macro_economy.relief_limit(&center, good) {
                    return Err(invalid("no distributable staple stock or unmet meals"));
                }
                let (p, c) = self
                    .macro_economy
                    .credit_spot_quote(&unit, &center, good, *quantity_milli)?;
                (p, Some(self.macro_economy.local[&center].goods[good].price_ticks()), c, "purchase")
            }
            DistrictAction::PublicOrder { army } => {
                if state.unrest_bp < 2000 || !self.can_police(&order.government, order.district, army) {
                    return Err(invalid("insufficient local unrest, available garrison or cooldown"));
                }
                // Seven days of extra duty; charge for at most one 500-person detachment.
                let cost = 7 * self.armies()[army].strength.min(500) as i64;
                (1, None, cost, "service_fee")
            }
        };
        let payer = self
            .ledger
            .default_account(&order.government)
            .filter(|a| a.available >= cost)
            .ok_or_else(|| invalid("insufficient free treasury balance"))?
            .account_id
            .to_owned();
        self.ledger.ensure_market_seller(&market)?;
        let to = format!("account:market_receipts:{market}");
        let payment = format!("district_policy:{}", order.id);
        let minute = self.clock.snapshot().total_minutes;
        let ledger = &mut self.ledger;
        let pay = |amount| ledger.transfer(&payment, &payer, &to, amount, minute, kind, &order.id);
        match &order.action {
            DistrictAction::GrainRelief { good, quantity_milli } => {
                self.macro_economy
                    .distribute_relief(&unit, &center, good, *quantity_milli, pay)?;
            }
            DistrictAction::PublicOrder { .. } => {
                let mut pay = pay;
                pay(cost)?;
                self.regime
                    .district_policy
                    .last_security
                    .insert(order.district, (minute / MINUTES_PER_DAY, order.government.clone()));
            }
        }
        self.regime.district_policy.entries.insert(
            order.id.clone(),
            DistrictDecision {
                order,
                minute,
                market,
                price,
                price_ticks,
                paid: cost,
            },
        );
        self.administrative_markets = None;
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn restore_district_policy(&mut self) -> io::Result<()> {
        let mut security = BTreeMap::new();
        let mut dates = BTreeMap::<AdminId, Vec<i64>>::new();
        for (id, r) in &self.regime.district_policy.entries {
            let kind = match &r.order.action {
                DistrictAction::GrainRelief { good, quantity_milli } => {
                    use crate::{formal_household::demand::precise_expense, formal_macro::PRICE_SCALE};
                    let ticks = r.price_ticks.unwrap_or_else(|| r.price.saturating_mul(PRICE_SCALE));
                    if !self.macro_economy.is_staple(good)
                        || !(1..=1_000_000_000).contains(quantity_milli)
                        || r.price <= 0
                        || !(PRICE_SCALE..=i64::from(i32::MAX) * PRICE_SCALE).contains(&ticks)
                        || (ticks + PRICE_SCALE / 2) / PRICE_SCALE != r.price
                        || precise_expense(*quantity_milli as u64, ticks as u64) != r.paid as u64
                    {
                        return Err(invalid("invalid saved relief invoice"));
                    }
                    "purchase"
                }
                DistrictAction::PublicOrder { army } => {
                    if self
                        .armies()
                        .get(army)
                        .is_none_or(|a| a.government != r.order.government)
                        || !(350..=3500).contains(&r.paid)
                        || r.paid % 7 != 0
                        || r.price != 1 || r.price_ticks.is_some()
                    {
                        return Err(invalid("invalid saved garrison order"));
                    }
                    dates
                        .entry(r.order.district)
                        .or_default()
                        .push(r.minute / MINUTES_PER_DAY);
                    let entry = security.entry(r.order.district).or_insert((-1, String::new()));
                    if r.minute / MINUTES_PER_DAY > entry.0 {
                        *entry = (r.minute / MINUTES_PER_DAY, r.order.government.clone());
                    }
                    "service_fee"
                }
            };
            let payment = format!("district_policy:{id}");
            if &r.order.id != id
                || !local_id(id)
                || id.len() > 200
                || self.administration().get(r.order.district).is_none()
                || self.political_organization(&r.order.government).is_none()
                || !(0..=self.clock.snapshot().total_minutes).contains(&r.minute)
                || self.ledger.payment_minute(&payment) != Some(r.minute)
                || !self.ledger.has_payment(
                    &payment,
                    &format!("account:treasury:{}", r.order.government),
                    &format!("account:market_receipts:{}", r.market),
                    r.paid,
                    kind,
                    id,
                )
            {
                return Err(invalid("district order lacks matching budget and receipt"));
            }
        }
        for days in dates.values_mut() {
            days.sort();
            if days.windows(2).any(|a| a[1] - a[0] < 42) {
                return Err(invalid("overlapping public order operations"));
            }
        }
        self.regime.district_policy.last_security = security;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{bulk_trade::tests::three_continent_bootstrap, WorldBootstrap};
    const OWNER: &str = "organization:gov_empire_of_japan";
    fn setup() -> (WorldBootstrap, InitialWorld, AdminId, String) {
        let b = three_continent_bootstrap();
        let mut w = b.create("country_fra").unwrap();
        w.refresh_administrative_markets();
        let d = w.administrative_opening.places["place:tokyo"];
        let c = w.stock_center("empire_of_japan", "place:tokyo");
        let local = w.macro_economy.local.get_mut(&c).unwrap();
        local.nutrition = 0.4;
        local.satisfaction = 0.5;
        let wheat = local.goods.get_mut("wheat").unwrap();
        wheat.demanded = 20.;
        wheat.unmet = 10.;
        w.macro_economy.set_test_local_inventory(&c, "wheat", 10.);
        w.refresh_administrative_markets();
        (b, w, d, c)
    }
    fn fund(w: &mut InitialWorld) {
        let treasury = w.ledger.treasury_account(OWNER).unwrap();
        w.macro_economy
            .fund_scenario_treasury("empire_of_japan", &mut w.ledger, &treasury, 0, 10_000)
            .unwrap();
    }
    fn restore_legacy(b: &WorldBootstrap, w: &InitialWorld) {
        let mut snapshot = w.snapshot();
        snapshot["regime"].as_object_mut().unwrap().remove("district_policy");
        let old = b.restore_native(serde_json::from_value(snapshot).unwrap()).unwrap();
        assert_eq!(old.district_decisions().count(), 0);
    }
    #[test]
    fn relief_preserves_cash_and_transfers_only_paid_staples_to_households() {
        let (b, mut w, d, c) = setup();
        restore_legacy(&b, &w);
        let order = DistrictOrder {
            id: "grain_test".into(),
            government: OWNER.into(),
            district: d,
            action: DistrictAction::GrainRelief {
                good: "wheat".into(),
                quantity_milli: 1000,
            },
        };
        let treasury = w.ledger.treasury_account(OWNER).unwrap();
        let available = w.ledger.default_account(OWNER).unwrap().available;
        if available > 0 {
            w.ledger.reserve("relief_fixture_hold", &treasury, available).unwrap();
        }
        let unfunded = w.ledger.cash_conservation();
        assert!(w.apply_district_order(order.clone()).is_err());
        assert_eq!(w.ledger.cash_conservation(), unfunded);
        assert_eq!(w.macro_economy.local[&c].goods["wheat"].inventory, 10.);
        if available > 0 {
            w.ledger.release("relief_fixture_hold", available).unwrap();
        }
        fund(&mut w);
        let before = w.ledger.cash_conservation();
        let cash = w.ledger.default_account(OWNER).unwrap().available;
        let goods = w.macro_economy.local[&c].goods["wheat"];
        w.macro_economy.set_test_local_inventory(&c, "wheat", 0.);
        assert!(w.apply_district_order(order.clone()).is_err());
        assert_eq!(w.ledger.default_account(OWNER).unwrap().available, cash);
        w.macro_economy.set_test_local_inventory(&c, "wheat", 10.);
        let national = w.macro_economy.markets()["empire_of_japan"].commodities["wheat"].inventory;
        w.apply_district_order(order.clone()).unwrap();
        w.apply_district_order(order).unwrap();
        assert_eq!(national - 1., w.macro_economy.markets()["empire_of_japan"].commodities["wheat"].inventory);
        let local = &w.macro_economy.local[&c];
        assert_eq!(local.goods["wheat"].inventory, 9.);
        assert_eq!(local.goods["wheat"].consumed, goods.consumed + 1.);
        assert!(local.nutrition > 0.4 && local.satisfaction > 0.5);
        assert_eq!(
            w.ledger.default_account(OWNER).unwrap().available,
            cash - goods.price_centimes
        );
        assert_eq!(before, w.ledger.cash_conservation());
        let loaded = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        assert_eq!(loaded.district_decisions().count(), 1);
        assert_eq!(loaded.macro_economy.local[&c].goods["wheat"].inventory, 9.);
    }
    #[test]
    fn policing_requires_paid_local_garrison_and_preserves_stock_cooldown_and_backlash() {
        let (b, mut w, d, c) = setup();
        restore_legacy(&b, &w);
        let order = DistrictOrder {
            id: "police_test".into(),
            government: OWNER.into(),
            district: d,
            action: DistrictAction::PublicOrder {
                army: "army:guard".into(),
            },
        };
        let unfunded = w.ledger.cash_conservation();
        assert!(w.apply_district_order(order.clone()).is_err());
        assert_eq!(w.ledger.cash_conservation(), unfunded);
        w.recruit_army("army:guard", OWNER, "place:tokyo", 75, 5).unwrap();
        w.refresh_administrative_markets();
        assert!(w.apply_district_order(order.clone()).is_err());
        fund(&mut w);
        let before = w.ledger.cash_conservation();
        let inventory = w.macro_economy.local[&c].goods.clone();
        let cash = w.ledger.default_account(OWNER).unwrap().available;
        let initial = w.effective_district_unrest(d, 5000);
        let views = w.district_ideology_bps(d).unwrap();
        w.apply_district_order(order.clone()).unwrap();
        w.apply_district_order(order.clone()).unwrap();
        assert_eq!(w.ledger.default_account(OWNER).unwrap().available, cash - 7 * 75);
        assert_eq!(before, w.ledger.cash_conservation());
        for (g, r) in inventory {
            assert_eq!(r.inventory, w.macro_economy.local[&c].goods[&g].inventory);
        }
        assert!(w.effective_district_unrest(d, 5000) < initial && w.effective_district_unrest(d, 5000) > 0);
        assert!(w.district_ideology_bps(d).unwrap()[3] > views[3]);
        let mut restored = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        assert!(restored
            .apply_district_order(DistrictOrder {
                id: "repeat".into(),
                ..order
            })
            .is_err());
        restored.clock.advance_minutes(7 * MINUTES_PER_DAY).unwrap();
        assert!(restored.effective_district_unrest(d, 5000) > initial);
        restored.clock.advance_minutes(35 * MINUTES_PER_DAY).unwrap();
        assert_eq!(restored.effective_district_unrest(d, 5000), initial);
    }
}
