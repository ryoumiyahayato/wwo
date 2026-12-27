//! Salvage is a second destination for *already debited* game inventory.
//! No casualty-to-item conversions or prices. A pile belongs to a place and
//! date, not the moving army. It survives disbandment in the native ArmyBook.
use super::{invalid, local_id, same_space, strategic, InitialWorld};
use crate::{
    administrative::AdminId,
    formal_ledger::MAX_AMOUNT,
    military_grid::MilitaryCell,
    resource_layers::contract::{
        AccessRequirement, CommodityStack, DecayProgress, ResourceAnchor, ResourceEntry, ResourceLayerKind,
        ResourceStatus, ResourceSummary, ResourceVisibility, StandardCommodity,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

const LIFETIME: i64 = 12;
type Inventory = BTreeMap<String, i64>;
type Goods = BTreeMap<StandardCommodity, i64>;

fn durable(g: &str) -> bool {
    matches!(g, "small_arms" | "steel" | "machinery")
}
fn perishable(g: &str) -> bool {
    matches!(g, "preserved_food" | "ammunition")
}
fn valid_amount(n: i64) -> bool {
    (1..=MAX_AMOUNT).contains(&n)
}

/// The rounded-off odd milli is retired, never rounded up into a new unit.
fn split(losses: impl Iterator<Item = (StandardCommodity, i64)>) -> Goods {
    losses
        .filter_map(|(good, lost)| (valid_amount(lost) && lost >= 2).then_some((good, lost / 2)))
        .collect()
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
struct Site {
    cell: MilitaryCell,
    district: AdminId,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Pile {
    site: Site,
    born: i64,
    last_day: i64,
    /// A different army, a missed day or renewed fighting resets a sweep.
    clearing: Option<String>,
    goods: Goods,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SalvageBook {
    piles: Vec<Pile>,
    /// Custody moves here when the marker expires. No phantom market credit:
    /// the catchment adapter must accept a whole lot before its removal.
    steel_returns: Vec<(AdminId, i64)>,
    /// Do not falsify today's purchase receipts, or put consumables into the
    /// durable-only depot. This separate recovered supply can be drawn once.
    supplies: BTreeMap<String, Inventory>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Control {
    Fighting,
    Stationed { army: String, owner: String },
    Unclaimed,
}

fn credit(stock: &mut Inventory, id: &str, quantity: i64) -> bool {
    let old = stock.get(id).copied().unwrap_or(0);
    if !(0..=MAX_AMOUNT).contains(&old) || !valid_amount(quantity) || quantity > MAX_AMOUNT - old {
        return false;
    }
    stock.insert(id.to_owned(), old + quantity);
    true
}

impl SalvageBook {
    pub(super) fn is_empty(&self) -> bool {
        self.piles.is_empty() && self.steel_returns.is_empty() && self.supplies.is_empty()
    }

    fn add(&mut self, site: Site, day: i64, goods: Goods) {
        if goods.is_empty() {
            return;
        }
        // Same-day drops share a marker, never rejuvenate yesterday's stock.
        // Saturated stacks remain separate lots, not silently clipped.
        if let Some(pile) = self.piles.iter_mut().find(|p| {
            p.site == site
                && p.born == day
                && goods
                    .iter()
                    .all(|(g, n)| p.goods.get(g).copied().unwrap_or(0) <= MAX_AMOUNT - n)
        }) {
            for (g, n) in goods {
                *pile.goods.entry(g).or_default() += n;
            }
        } else {
            self.piles.push(Pile {
                site,
                born: day,
                last_day: day,
                clearing: None,
                goods,
            });
        }
    }

    fn tick(
        &mut self,
        day: i64,
        controls: &BTreeMap<Site, Control>,
        depots: &mut BTreeMap<String, Inventory>,
    ) {
        self.piles.retain_mut(|pile| {
            if pile.last_day >= day {
                return true;
            }
            let age = day - pile.born;
            if age >= LIFETIME {
                for (good, n) in &pile.goods {
                    if good.as_str() == "steel" {
                        let district = pile.site.district;
                        if let Some((_, amount)) = self
                            .steel_returns
                            .iter_mut()
                            .find(|(d, qty)| *d == district && *qty <= MAX_AMOUNT - n)
                        {
                            *amount += n;
                        } else {
                            self.steel_returns.push((district, *n));
                        }
                    }
                }
                // Remaining lost items are written off, never turned into steel.
                return false;
            }
            let elapsed = day - pile.last_day;
            let previous = pile.clearing.take();
            pile.last_day = day;
            if let Some(Control::Stationed { army, owner }) = controls.get(&pile.site) {
                let ready = pile.site.cell.size_km == 5 || (elapsed == 1 && previous.as_ref() == Some(army));
                pile.clearing = Some(army.clone());
                if ready {
                    pile.goods.retain(|g, n| {
                        let store = if durable(g.as_str()) {
                            &mut *depots
                        } else {
                            &mut self.supplies
                        };
                        !credit(store.entry(owner.clone()).or_default(), g.as_str(), *n)
                    });
                }
            }
            // Linear spoilage over the remaining days. Advance the physical
            // stock once per day even when the caller crossed multiple dates.
            for left in ((LIFETIME - age + 1)..=(LIFETIME - age + elapsed)).rev() {
                pile.goods.retain(|good, n| {
                    if perishable(good.as_str()) {
                        *n -= (*n + left - 1) / left;
                    }
                    *n > 0
                });
            }
            !pile.goods.is_empty()
        });
    }

    fn validate(
        &self,
        day: i64,
        district_exists: impl Fn(AdminId) -> bool,
        owner_exists: impl Fn(&str) -> bool,
    ) -> io::Result<()> {
        let valid = self.piles.iter().all(|p| {
            matches!(p.site.cell.size_km, 5 | 25)
                && strategic(p.site.cell)
                && district_exists(p.site.district)
                && (0..=day).contains(&p.born)
                && (p.born..=day).contains(&p.last_day)
                && day - p.born < LIFETIME
                && p.clearing.as_ref().is_none_or(|id| {
                    p.last_day > p.born && id.len() <= 128 && id.strip_prefix("army:").is_some_and(local_id)
                })
                && !p.goods.is_empty()
                && p.goods
                    .iter()
                    .all(|(g, n)| (durable(g.as_str()) || perishable(g.as_str())) && valid_amount(*n))
        }) && self
            .steel_returns
            .iter()
            .all(|(d, n)| district_exists(*d) && valid_amount(*n))
            && self.supplies.iter().all(|(owner, stock)| {
                owner_exists(owner)
                    && !stock.is_empty()
                    && stock.iter().all(|(g, n)| perishable(g) && valid_amount(*n))
            });
        if valid {
            Ok(())
        } else {
            Err(invalid("invalid saved battlefield salvage"))
        }
    }
}

impl Pile {
    fn project(&self, day: i64, control: &Control, lot: usize) -> ResourceEntry {
        let age = (day - self.born).clamp(0, LIFETIME);
        let status = match control {
            Control::Fighting => ResourceStatus::Locked,
            Control::Stationed { .. } => ResourceStatus::Clearing,
            Control::Unclaimed if age > 0 => ResourceStatus::Decaying,
            Control::Unclaimed => ResourceStatus::Recoverable,
        };
        let site = self.site;
        ResourceEntry {
            id: format!(
                "battlefield:{}:{}:{}:{}",
                site.cell.id(),
                site.district.index(),
                self.born,
                lot
            ),
            anchor: if site.cell.size_km == 5 {
                ResourceAnchor::Cell5(site.cell)
            } else {
                ResourceAnchor::Cell25(site.cell)
            },
            kind: ResourceLayerKind::UnclearedBattlefield,
            stacks: self
                .goods
                .iter()
                .map(|(&commodity, &n)| CommodityStack {
                    commodity,
                    quantity_milli: n as u64,
                })
                .collect(),
            status,
            decay: DecayProgress::from_basis_points((age * 10_000 / LIFETIME) as u16),
            visibility: ResourceVisibility::Public,
            access: AccessRequirement::None,
            regional_admin: None,
            observed_minute: None,
            hover: ResourceSummary {
                title: "未打扫战场".into(),
                detail: Some(format!(
                    "{} · 剩余 {} 天",
                    match control {
                        Control::Fighting => "交火中，无法拾取",
                        Control::Stationed { .. } => "驻军清理中",
                        Control::Unclaimed => "可拾取",
                    },
                    LIFETIME - age
                )),
            },
        }
    }
}

impl InitialWorld {
    /// Resolve actual deployment, not home province or the camera grid.
    fn loss_site(&self, id: &str) -> Option<Site> {
        let army = self.armies.units.get(id)?;
        let contact = self
            .land_battle_record()
            .filter(|battle| self.armies.engaged(id) && self.armies.contact_battle_id() == Some(battle.id));
        let cell = match contact.map_or(army.cell, |battle| battle.cell()) {
            cell if cell.size_km == 50 => MilitaryCell::at_with_topology(army.point, 25, self.military_grid_topology())?,
            cell if cell.size_km == 1 => cell.parent()?,
            cell => cell,
        };
        if !strategic(cell) || !matches!(cell.size_km, 5 | 25) {
            return None;
        }
        let district = if MilitaryCell::at_with_topology(army.point, cell.size_km, self.military_grid_topology()) == Some(cell) {
            self.deployed_district(army)?
        } else {
            // A coarser attacker may share a deployment with a finer defender.
            self.administrative_opening.district_at(cell.interior_point()?)?
        };
        self.administration().get(district)?;
        Some(Site { cell, district })
    }

    pub(super) fn capture_battlefield_salvage(&mut self, id: &str, before: &Inventory) {
        if before.is_empty() {
            return;
        }
        let after = &self.armies.units[id].ordnance.equipment_milli;
        let retained = split(before.iter().filter_map(|(g, n)| {
            if !durable(g) {
                return None;
            }
            let actual_loss = n.checked_sub(after.get(g).copied().unwrap_or(0))?;
            Some((StandardCommodity::from_id(g)?, actual_loss))
        }));
        if !retained.is_empty() {
            if let Some(site) = self.loss_site(id) {
                self.armies.salvage.add(site, self.clock.current_day(), retained);
            }
        }
    }

    /// For a retreat adapter: surrender only the real abandoned cargo, never
    /// the purchase record or a pre-combat issue containing expended supplies.
    /// Transfer out of the source bag exactly once, leaving unrelated goods.
    pub fn deposit_abandoned_cargo(&mut self, id: &str, abandoned: &mut Inventory) {
        let Some(site) = self.loss_site(id) else {
            return;
        };
        let retained = split(abandoned.iter().filter_map(|(g, n)| {
            if !durable(g) && !perishable(g) {
                return None;
            }
            Some((StandardCommodity::from_id(g)?, *n))
        }));
        abandoned.retain(|g, n| !(valid_amount(*n) && (durable(g) || perishable(g))));
        self.armies.salvage.add(site, self.clock.current_day(), retained);
    }

    fn salvage_control(&self, site: Site) -> Control {
        if self.land_battle_in_progress()
            && self
                .land_battle_record()
                .is_some_and(|battle| battle.occupies_cell(site.cell))
        {
            return Control::Fighting;
        }
        let controller = self
            .administration()
            .get(site.district)
            .and_then(|row| row.controlling_government_org_id.as_deref());
        let mut held = Control::Unclaimed;
        for (id, army) in &self.armies.units {
            if army.strength == 0 || !same_space(army.cell, site.cell) || self.army_unavailable_for_land(id) {
                continue;
            }
            if self.armies.engaged(id) || self.armies.pending.contains(id) || self.army_enemy(id).is_some() {
                return Control::Fighting;
            }
            if held == Control::Unclaimed
                && army.destination.is_none()
                && controller == Some(army.organization.as_str())
                && MilitaryCell::at_with_topology(army.point, site.cell.size_km, self.military_grid_topology()) == Some(site.cell)
                && self.deployed_district(army) == Some(site.district)
            {
                held = Control::Stationed {
                    army: id.clone(),
                    owner: army.organization.as_str().to_owned(),
                };
            }
        }
        held
    }

    pub(super) fn settle_battlefield_salvage(&mut self) {
        let day = self.clock.current_day();
        let sites: BTreeSet<_> = self
            .armies
            .salvage
            .piles
            .iter()
            .filter(|p| p.last_day < day)
            .map(|p| p.site)
            .collect();
        if sites.is_empty() {
            return;
        }
        let controls = sites.into_iter().map(|s| (s, self.salvage_control(s))).collect();
        self.armies.salvage.tick(day, &controls, &mut self.armies.depots);
    }

    pub(in crate::formal_bootstrap) fn salvage_matches_grid_topology(&self) -> bool {
        let topology = self.military_grid_topology();
        self.armies.salvage.piles.iter().all(|pile| {
            let cell = pile.site.cell;
            cell.band.is_some() && cell.topology() == topology
        })
    }

    pub(super) fn validate_battlefield_salvage(&self) -> io::Result<()> {
        self.armies.salvage.validate(
            self.clock.current_day(),
            |d| self.administration().get(d).is_some(),
            |o| self.political_organization(o).is_some(),
        )
    }

    /// For the authorized local guerrilla/civilian inventory adapter only.
    /// The caller checks claimant identity and passes its actual location and
    /// stock, not a clicked map coordinate. Reject overflow before debiting.
    pub fn collect_unclaimed_salvage(
        &mut self,
        cell: MilitaryCell,
        district: AdminId,
        good: StandardCommodity,
        limit: i64,
        stock: &mut Inventory,
    ) -> i64 {
        let site = Site { cell, district };
        if !valid_amount(limit)
            || !matches!(cell.size_km, 5 | 25)
            || !strategic(cell)
            || self.salvage_control(site) != Control::Unclaimed
        {
            return 0;
        }
        let day = self.clock.current_day();
        let mut accepted = 0;
        self.armies.salvage.piles.retain_mut(|p| {
            if p.site != site || day - p.born >= LIFETIME || accepted == limit {
                return true;
            }
            if let Some(amount) = p.goods.get_mut(&good) {
                let take = (*amount).min(limit - accepted);
                if credit(stock, good.as_str(), take) {
                    accepted += take;
                    *amount -= take;
                    p.clearing = None;
                    if *amount == 0 {
                        p.goods.remove(&good);
                    }
                }
            }
            !p.goods.is_empty()
        });
        accepted
    }

    /// Only an authoritative whole-lot receipt can consume a consignment.
    /// No direct macro writes and no fabricated market sale, imports or cash.
    pub fn settle_reclaimed_steel(
        &mut self,
        mut receive: impl FnMut(&mut crate::formal_macro::MacroEconomy, &str, i64) -> bool,
    ) {
        let Some(book) = self.administrative_market_book.as_ref() else {
            return;
        };
        let economy = &mut self.macro_economy;
        self.armies.salvage.steel_returns.retain(|&(district, n)| {
            let Some((center, _)) = book.districts.get(&district) else {
                return true;
            };
            if !economy.local.contains_key(center) {
                return true;
            }
            !receive(economy, center, n)
        });
    }

    pub fn draw_recovered_supply(
        &mut self,
        owner: &str,
        good: StandardCommodity,
        limit: i64,
        stock: &mut Inventory,
    ) -> i64 {
        if !valid_amount(limit) {
            return 0;
        }
        let supplies = &mut self.armies.salvage.supplies;
        let Some(row) = supplies.get_mut(owner) else {
            return 0;
        };
        let Some(quantity) = row.get_mut(good.as_str()) else {
            return 0;
        };
        let take = limit.min(*quantity);
        if !credit(stock, good.as_str(), take) {
            return 0;
        }
        *quantity -= take;
        if *quantity == 0 {
            row.remove(good.as_str());
        }
        if row.is_empty() {
            supplies.remove(owner);
        }
        take
    }

    /// Independent pressure, not a write to the validated WarExhaustion
    /// component. It disappears immediately when picked up or expired.
    pub fn battlefield_unrest_bp(&self, district: AdminId) -> u16 {
        let Some(g) = StandardCommodity::from_id("small_arms") else {
            return 0;
        };
        let day = self.clock.current_day();
        let mut milli = 0i64;
        for p in &self.armies.salvage.piles {
            if p.site.district != district || day - p.born >= LIFETIME {
                continue;
            }
            if let Some(n) = p.goods.get(&g) {
                if self.salvage_control(p.site) == Control::Unclaimed {
                    milli = (milli + n).min(100_000);
                }
            }
        }
        ((milli + 999) / 1000) as u16
    }

    pub fn battlefield_resource_entries(&self) -> Vec<ResourceEntry> {
        let day = self.clock.current_day();
        let mut lots = BTreeMap::<_, usize>::new();
        self.armies
            .salvage
            .piles
            .iter()
            .filter(|p| day - p.born < LIFETIME)
            .map(|p| {
                let lot = lots.entry((p.site, p.born)).or_default();
                let entry = p.project(day, &self.salvage_control(p.site), *lot);
                *lot += 1;
                entry
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        administrative::AdministrativeOpening,
        formal_bootstrap::WorldBootstrap,
        formal_clock::MINUTES_PER_DAY,
        formal_save::{read_native_slot, write_native_slot},
    };
    use serde_json::json;

    const OWNER: &str = "organization:gov_empire_of_japan";
    const ARMY: &str = "army:salvage";
    fn key(g: &str) -> StandardCommodity {
        StandardCommodity::from_id(g).unwrap()
    }
    fn fixture(scale: u8) -> (WorldBootstrap, InitialWorld) {
        let mut b = WorldBootstrap::load().unwrap();
        // Same registry fragment as formal_army/supply_tests.rs. A made-up
        // admin ID would conflict with the validated historical office seat.
        let region = "administrative_region:codh_jp_13";
        let state = "state:empire_of_japan";
        let opening = json!({
            "admin": [{"id":region, "admin_id":9544, "level":2,"registration":{"polity_id":state}}],
            "admin_state": [{"region_id":region, "admin_id":9544, "state":{
                "legal_polity_id":state, "controlling_government_org_id":OWNER, "occupation":"unoccupied"
            }}],
            "administrative_places":{"place:tokyo":9544}
        });
        b.set_test_administration(
            AdministrativeOpening::decode(&serde_json::to_vec(&opening).unwrap()).unwrap(),
        );
        let mut world = b.create("empire_of_japan").unwrap();
        world
            .recruit_army(ARMY, OWNER, "place:tokyo", 1000, scale)
            .unwrap();
        (b, world)
    }

    #[test]
    fn real_loss_delta_rounds_down_without_counting_fired_or_purchased_goods() {
        let (_, mut w) = fixture(50);
        let equipment = Inventory::from([
            ("small_arms".into(), 100_013),
            ("steel".into(), 301_000),
            ("machinery".into(), 10_007),
        ]);
        w.armies.units.get_mut(ARMY).unwrap().ordnance.equipment_milli = equipment.clone();
        w.armies
            .units
            .get_mut(ARMY)
            .unwrap()
            .ordnance
            .field_stores_milli
            .insert("ammunition".into(), 9000);
        let cash = w.ledger.snapshot();
        assert!(w.record_tactical_losses(ARMY, 1001, 0).is_err());
        assert!(w.armies.salvage.is_empty());
        w.record_tactical_losses(ARMY, 100, 0).unwrap();
        let entries = w.battlefield_resource_entries();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].is_well_formed());
        assert!(matches!(entries[0].anchor,ResourceAnchor::Cell25(c) if c.size_km == 25));
        assert_eq!(entries[0].stacks.len(), 3);
        for stack in &entries[0].stacks {
            let good = stack.commodity.as_str();
            let actual = equipment[good] - w.armies.units[ARMY].ordnance.equipment_milli[good];
            assert!(actual > 0);
            assert_eq!(stack.quantity_milli, (actual / 2) as u64);
            assert_eq!(actual, stack.quantity_milli as i64 + (actual + 1) / 2);
        }
        w.record_tactical_losses(ARMY, 0, 1).unwrap();
        w.record_army_deaths(ARMY, 5).unwrap(); // attrition isn't a second battle
        assert_eq!(entries, w.battlefield_resource_entries());
        assert!(cash == w.ledger.snapshot());
    }

    #[test]
    fn consecutive_stationary_days_required_no_replay_or_partial_overflow() {
        let site = Site {
            cell: MilitaryCell::at([139.7, 35.7], 25).unwrap(),
            district: AdminId::from_pixel(9544).unwrap(),
        };
        let mut book = SalvageBook::default();
        let mut depots = BTreeMap::new();
        book.add(site, 0, [(key("steel"), 12)].into());
        let hold = [(
            site,
            Control::Stationed {
                army: ARMY.into(),
                owner: OWNER.into(),
            },
        )]
        .into();
        book.tick(1, &hold, &mut depots);
        book.tick(1, &hold, &mut depots);
        assert!(depots.is_empty());
        book.tick(2, &[(site, Control::Fighting)].into(), &mut depots);
        book.tick(3, &hold, &mut depots);
        assert!(depots.is_empty());
        depots.insert(OWNER.into(), [("steel".into(), MAX_AMOUNT - 11)].into());
        book.tick(4, &hold, &mut depots);
        assert_eq!(book.piles[0].goods[&key("steel")], 12);
        assert_eq!(depots[OWNER]["steel"], MAX_AMOUNT - 11);
        depots.get_mut(OWNER).unwrap().insert("steel".into(), 200);
        book.tick(5, &hold, &mut depots);
        book.tick(5, &hold, &mut depots);
        assert!(book.is_empty());
        assert_eq!(depots[OWNER]["steel"], 212);
    }

    #[test]
    fn live_lock_then_abandoned_location_and_unrest_follow_actual_stock() {
        let (_, mut w) = fixture(5);
        let site = w.loss_site(ARMY).unwrap();
        let mut bag = Inventory::from([("small_arms".into(), 5001), ("coffee".into(), 10)]);
        w.deposit_abandoned_cargo(ARMY, &mut bag);
        w.deposit_abandoned_cargo(ARMY, &mut bag);
        assert_eq!(bag, Inventory::from([("coffee".into(), 10)]));
        let mut got = Inventory::new();
        let grab = |world: &mut InitialWorld, c, out: &mut Inventory| {
            world.collect_unclaimed_salvage(c, site.district, key("small_arms"), 10_000, out)
        };
        assert_eq!(grab(&mut w, site.cell, &mut got), 0);
        w.armies.pending.push_back(ARMY.into());
        let locked = w.battlefield_resource_entries();
        assert_eq!(locked[0].status, ResourceStatus::Locked);
        assert_eq!(locked[0].anchor, ResourceAnchor::Cell5(site.cell));
        assert_eq!(grab(&mut w, site.cell, &mut got), 0);
        w.armies.pending.clear();
        w.disband_army(OWNER, ARMY).unwrap();
        w.start_land_battle(site.cell, crate::land_battle::LandBattle::new([0., 0.]))
            .unwrap();
        assert_eq!(w.battlefield_resource_entries()[0].status, ResourceStatus::Locked);
        assert_eq!(grab(&mut w, site.cell, &mut got), 0);
        assert_eq!(w.battlefield_unrest_bp(site.district), 0);
        w.finish_land_battle();
        assert_eq!(w.battlefield_unrest_bp(site.district), 3);
        assert_eq!(grab(&mut w, site.cell.parent().unwrap(), &mut got), 0);
        got.insert("small_arms".into(), MAX_AMOUNT);
        assert_eq!(grab(&mut w, site.cell, &mut got), 0);
        got.clear();
        assert_eq!(grab(&mut w, site.cell, &mut got), 2500);
        assert_eq!(grab(&mut w, site.cell, &mut got), 0);
        assert_eq!(got["small_arms"], 2500);
        assert!(w.battlefield_resource_entries().is_empty());
        assert_eq!(w.battlefield_unrest_bp(site.district), 0);
    }

    #[test]
    fn spoilage_expiry_and_rejected_steel_receipt_are_lossless() {
        let (_, mut w) = fixture(25);
        let site = w.loss_site(ARMY).unwrap();
        let mut abandoned = Inventory::from([
            ("steel".into(), 247),
            ("ammunition".into(), 2400),
            ("preserved_food".into(), 4800),
        ]);
        w.deposit_abandoned_cargo(ARMY, &mut abandoned);
        assert!(abandoned.is_empty());
        let mut depots = BTreeMap::new();
        let open = [(site, Control::Unclaimed)].into();
        let book = &mut w.armies.salvage;
        book.tick(6, &open, &mut depots);
        book.tick(6, &open, &mut depots);
        let pile = &book.piles[0];
        assert_eq!(pile.goods[&key("ammunition")], 600);
        assert_eq!(pile.goods[&key("preserved_food")], 1200);
        assert_eq!(
            pile.project(6, &Control::Unclaimed, 0)
                .decay
                .unwrap()
                .basis_points(),
            5000
        );
        book.add(site, 6, [(key("steel"), 75)].into());
        book.tick(12, &open, &mut depots);
        assert_eq!(book.piles.len(), 1);
        assert_eq!(book.piles[0].born, 6);
        assert_eq!(book.steel_returns, [(site.district, 123)]);
        book.tick(18, &open, &mut depots);
        assert!(book.piles.is_empty());
        assert!(depots.is_empty());
        w.settle_reclaimed_steel(|_, _, _| panic!("uncached or missing market"));
        w.refresh_administrative_markets();
        let center = w.stock_center(w.market_unit_at("place:tokyo").unwrap(), "place:tokyo");
        let mut rejected = 0;
        w.settle_reclaimed_steel(|_, destination, n| {
            assert_eq!(destination, center);
            rejected += n;
            false
        });
        assert_eq!(rejected, 198);
        assert_eq!(w.armies.salvage.steel_returns, [(site.district, 198)]);
        let restored: SalvageBook =
            serde_json::from_value(serde_json::to_value(&w.armies.salvage).unwrap()).unwrap();
        w.armies.salvage = restored;
        let mut receipt = Inventory::new();
        w.settle_reclaimed_steel(|_, destination, n| {
            destination == center && credit(&mut receipt, "steel", n)
        });
        w.settle_reclaimed_steel(|_, _, _| panic!("duplicate delivery"));
        assert_eq!(receipt["steel"], 198);
        assert!(w.armies.salvage.is_empty());
    }

    #[test]
    fn native_wwob_v2_round_trip_legacy_default_and_formal_daily_sweep() {
        let (b, mut w) = fixture(5);
        let old = w.snapshot();
        assert!(old["armies"].get("salvage").is_none());
        assert!(b
            .restore_native(serde_json::from_value(old).unwrap())
            .unwrap()
            .armies
            .salvage
            .is_empty());
        let mut cargo = Inventory::from([("small_arms".into(), 244), ("ammunition".into(), 48)]);
        w.deposit_abandoned_cargo(ARMY, &mut cargo);
        let mut bad = w.snapshot();
        bad["armies"]["salvage"]["piles"][0]["goods"]["coffee"] = json!(10);
        assert!(b.restore_native(serde_json::from_value(bad).unwrap()).is_err());
        let mut stale = w.snapshot();
        stale["armies"]["salvage"]["piles"][0]["born"] = json!(1);
        assert!(b.restore_native(serde_json::from_value(stale).unwrap()).is_err());
        let path = std::env::temp_dir().join(format!("wwo-p74-salvage-{}.wwob", std::process::id()));
        write_native_slot(&path, &w).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..5], b"WWOB\x02");
        let mut replay = read_native_slot(&path, &b).unwrap();
        write_native_slot(&path, &replay).unwrap();
        assert!(
            bytes == std::fs::read(&path).unwrap(),
            "native bytes changed after restore"
        );
        std::fs::remove_file(path).unwrap();
        assert_eq!(
            w.battlefield_resource_entries(),
            replay.battlefield_resource_entries()
        );
        for world in [&mut w, &mut replay] {
            world
                .advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
                .unwrap();
            world.settle_battlefield_salvage();
            assert!(world.battlefield_resource_entries().is_empty());
            assert_eq!(world.military_depot(OWNER).unwrap()["small_arms"], 122);
            let mut supply = Inventory::new();
            assert_eq!(
                world.draw_recovered_supply(OWNER, key("ammunition"), 30, &mut supply),
                24
            );
            assert_eq!(
                world.draw_recovered_supply(OWNER, key("ammunition"), 30, &mut supply),
                0
            );
            assert_eq!(supply["ammunition"], 24);
            assert!(world.armies.salvage.is_empty());
        }
        assert!(w.snapshot() == replay.snapshot(), "save continuity diverged");
    }
}
