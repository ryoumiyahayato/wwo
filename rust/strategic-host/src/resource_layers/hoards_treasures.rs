//! Simulation-side caches. Cash stays in its original Ledger reservation until
//! paid out. Goods move from/to the caller's authoritative custody, never from
//! map entries. Call once per settled event, not during projection. Neither
//! access grants nor map markers are themselves authority to move assets.
use super::contract::{
    AccessRequirement, CommodityStack, ResourceAnchor, ResourceEntry, ResourceLayerKind, ResourceStatus,
    ResourceSummary, ResourceVisibility, StandardCommodity,
};
use crate::{
    administrative::AdminId,
    formal_bootstrap::{
        character_actions::LeverageDossier,
        finance::private_credit::{BankStatus, CommercialBank, PrivateCredit},
        market_party::OrgId,
        InitialWorld,
    },
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT},
    formal_save::{field, integer, invalid, lookup, map},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

// This is the private PROPRIETORS slot of producer_clearing/households.rs.
// Validate the canonical household wallet / account on every new freeze.
const PROPRIETORS: usize = 3;
const BP: u16 = 10_000;

/// Quantities are milli-units of existing catalog goods in the named wallet's
/// custody. An integration adapter must lend actual stock, not a quoted amount.
pub type Stock = BTreeMap<StandardCommodity, u64>;
pub struct Custody<'a> {
    pub owner: &'a str,
    pub stock: &'a mut Stock,
}

fn fraction(qty: u64, bp: u16) -> u64 {
    (u128::from(qty) * u128::from(bp) / u128::from(BP)) as u64
}

fn portable(id: StandardCommodity) -> bool {
    matches!(
        id.as_str(),
        "wheat"
            | "maize"
            | "rice"
            | "rye"
            | "potatoes"
            | "pulses"
            | "flour"
            | "jewelry_watches"
            | "silk_goods"
            | "porcelain_fine_glass"
            | "fine_clothing"
    )
}

fn split_stock(stock: &Stock, bp: u16, household: bool) -> Stock {
    stock
        .iter()
        .filter(|(k, _)| {
            !matches!(k.as_str(), "electricity_service" | "freight_service") && (!household || portable(**k))
        })
        .filter_map(|(&k, &n)| {
            let part = fraction(n, bp);
            (part > 0).then_some((k, part))
        })
        .collect()
}

fn add_stock(stock: &Stock, incoming: &Stock) -> io::Result<Stock> {
    let mut next = stock.clone();
    for (&key, &qty) in incoming {
        let cell = next.entry(key).or_default();
        *cell = cell.checked_add(qty).ok_or_else(|| invalid("cache stock overflow"))?;
    }
    Ok(next)
}

// Only called with a subset of this exact stock after settlement succeeds.
fn remove_stock(stock: &mut Stock, outgoing: &Stock) {
    for (key, qty) in outgoing {
        let left = stock[key] - qty;
        if left == 0 {
            stock.remove(key);
        } else {
            stock.insert(*key, left);
        }
    }
}

/// Bounded design parameters, not a historical estimate. The bank must be a
/// reachable local bank, not merely one present somewhere in the country.
pub struct Risk<'a> {
    pub local_bank: Option<&'a CommercialBank>,
    pub devaluation_bp: u16,
    pub unrest_bp: u16,
}

fn credible(bank: &CommercialBank) -> bool {
    bank.status == BankStatus::Operating && bank.capital() > 0
}

impl Risk<'_> {
    fn share(self) -> io::Result<u16> {
        if self.devaluation_bp > BP || self.unrest_bp > BP {
            return Err(invalid("invalid cache risk"));
        }
        let unbanked = if self.local_bank.is_some_and(credible) { 0 } else { 1_500 };
        Ok((unbanked + self.devaluation_bp / 3 + self.unrest_bp / 4).min(6_000))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ground {
    Land,
    NearShore,
    Other,
}

/// Classification is supplied by the authoritative geography lookup at the
/// actual loss point. Open ocean and unknown terrain cannot create wrecks.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum State {
    Owned,
    Buried,
    Wreck,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Search {
    Excavate,
    Salvage,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Seizure {
    Revolution,
    Warlord,
}

fn cache_account<'a>(ledger: &'a Ledger, owner: &str) -> Option<crate::formal_ledger::Balance<'a>> {
    if owner.starts_with("organization:") {
        // Civic property uses the delegated fund, not the bank's reserve wallet.
        ledger.org_fund(&OrgId::new(owner).ok()?)
    } else {
        ledger.default_account(owner)
    }
}

/// The formal evidence type currently describes a crisis, not a cache.
/// A trusted discovery event must link that specific record to a specific site.
/// An organization must also be explicitly named; belonging to the same
/// government or knowing the dossier number never confers access.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Link {
    dossier: LeverageDossier,
    organization: Option<OrgId>,
}

/// Short-lived, observer-bound proof. Obtain anew for every query or command.
pub struct Evidence<'a> {
    dossier: LeverageDossier,
    acting_for: Option<&'a OrgId>,
    minute: i64,
}

impl<'a> Evidence<'a> {
    pub fn current(
        world: &InitialWorld,
        actor: &str,
        id: u64,
        acting_for: Option<&'a OrgId>,
    ) -> Option<Self> {
        if !world.character_leverage_available(actor, id) {
            return None;
        }
        if let Some(org) = acting_for {
            if world.civic_leader(org.as_str()) != Some(actor) {
                return None;
            }
        }
        let dossier = world.character_leverage(actor).find(|d| d.id == id)?;
        Some(Self { dossier: dossier.clone(), acting_for, minute: world.clock().snapshot().total_minutes })
    }

    fn payee(&self) -> String {
        self.acting_for.map(|org| org.as_str().to_owned()).unwrap_or_else(|| self.dossier.owner.clone())
    }

    fn valid(&self) -> bool {
        let d = &self.dossier;
        d.id != 0
            && !d.owner.is_empty()
            && !d.government.is_empty()
            && d.used.is_none()
            && d.collected_minute >= 0
            && (d.collected_minute..d.expires_minute).contains(&self.minute)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cache {
    owner: String,
    account: String,
    location: [f64; 2],
    state: State,
    holds: BTreeMap<String, i64>,
    stock: Stock,
    link: Option<Link>,
    changed: i64,
    last_raid: Option<i64>,
}

impl Cache {
    fn cash(&self) -> i64 {
        self.holds.values().sum()
    }
    fn accepts(&self, proof: &Evidence<'_>) -> bool {
        proof.valid()
            && proof.minute >= self.changed
            && self.link.as_ref().is_some_and(|link| {
                link.dossier == proof.dossier && proof.acting_for == link.organization.as_ref()
            })
    }

    fn check(&self, ledger: &Ledger, minute: i64) -> io::Result<()> {
        if minute < self.changed
            || minute < ledger.last_minute()
            || minute > MAX_AMOUNT
            || cache_account(ledger, &self.owner)
                .is_none_or(|w| w.account_id != self.account || w.reserved < self.cash())
        {
            return Err(invalid("stale cache settlement"));
        }
        Ok(())
    }
}

/// One per simulation. No deserialize-from-UI path, no independent wallet,
/// no periodic mint, and never reused IDs, including after a full recovery.
#[derive(Default, Serialize)]
pub struct HoardBook {
    last_id: u64,
    sites: BTreeMap<u64, Cache>,
    last_freeze: BTreeMap<String, i64>,
}

fn reserve_new(ledger: &mut Ledger, key: &str, owner: &str, amount: i64) -> io::Result<()> {
    let account = cache_account(ledger, owner).ok_or_else(|| invalid("missing cache owner"))?;
    let before = account.reserved;
    let id = account.account_id.to_owned();
    ledger.reserve(key, &id, amount)?;
    // reserve is idempotent on replay; a second cache must not count that hold.
    if cache_account(ledger, owner).unwrap().reserved == before {
        return Err(invalid("cache reservation already exists"));
    }
    Ok(())
}

impl HoardBook {
    pub(crate) fn last_issued_site(&self) -> u64 { self.last_id }

    /// Candidate selection never takes a caller-provided cache ID. Coordinates
    /// come from the formal actor's scene; no undiscovered assets are created.
    pub(crate) fn nearby_field_sites(&self, point: [f64; 2], radius_km: f64, owned: bool) -> Vec<u64> {
        if !ResourceAnchor::GeoCoord(point).is_valid() { return Vec::new(); }
        let mut sites = self.sites.iter().filter_map(|(&id, site)| {
            if (site.state == State::Owned) != owned { return None; }
            let km = crate::transport::map_data::distance_km(point, site.location);
            (km <= radius_km).then_some((km, id))
        }).collect::<Vec<_>>();
        sites.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        sites.into_iter().take(8).map(|(_, id)| id).collect()
    }

    pub(crate) fn observe_field_site(&self, id: u64, seen: i64, now: i64) -> Option<ResourceEntry> {
        let site = self.sites.get(&id)?;
        if !(site.changed..=now).contains(&seen) { return None; }
        let title = match site.state {
            State::Owned => return None,
            State::Buried => "无主窖藏",
            State::Wreck => "近岸沉船",
        };
        // Field recognition identifies an actual site, not its concealed
        // inventory or custody; use the original dossier/recovery rules for that.
        Some(ResourceEntry {
            id: format!("hoard:{id}"),
            kind: ResourceLayerKind::LostTreasureAndWreck,
            status: ResourceStatus::Unclaimed,
            anchor: ResourceAnchor::GeoCoord(site.location),
            stacks: Vec::new(),
            visibility: ResourceVisibility::SecretIntel,
            access: AccessRequirement::Intel(format!("hoard:{id}:survey:{seen}")),
            decay: None,
            regional_admin: None,
            observed_minute: Some(now),
            hover: ResourceSummary { title: title.to_owned(), detail: None },
        })
    }

    pub fn is_empty(&self) -> bool {
        self.last_id == 0 && self.sites.is_empty() && self.last_freeze.is_empty()
    }

    /// Read the actual district and only a commercial bank in the same
    /// catchment. A basket price spike is NOT evidence of paper depreciation;
    /// that extra pressure requires an explicit discount from the money domain.
    pub fn district_risk<'a>(
        world: &'a InitialWorld,
        district: AdminId,
        note_discount_bp: Option<u16>,
    ) -> Option<(&'a str, Risk<'a>)> {
        let state = world.administration().get(district)?;
        let center = state.market_id.as_deref()?;
        let local_bank = world.private_credit().banks().find(|bank| {
            credible(bank)
                && world
                    .organization(&bank.organization)
                    .and_then(|org| world.market_center_at(&org.place))
                    .as_deref()
                    == Some(center)
        });
        Some((
            center,
            Risk { local_bank, devaluation_bp: note_discount_bp.unwrap_or(0), unrest_bp: state.unrest_bp },
        ))
    }

    /// Query only explicitly bound, currently usable evidence for this actor.
    /// The returned entries still require layer 4's per-observer Intel keys.
    pub fn entries_for(
        &self,
        world: &InitialWorld,
        actor: &str,
        acting_for: Option<&OrgId>,
    ) -> Vec<ResourceEntry> {
        self.sites
            .iter()
            .filter_map(|(&id, site)| {
                let link = site.link.as_ref()?;
                if link.dossier.owner != actor || link.organization.as_ref() != acting_for {
                    return None;
                }
                let proof = Evidence::current(world, actor, link.dossier.id, acting_for)?;
                self.observe(id, Some(&proof))
            })
            .collect()
    }

    /// Cold sidecar for a future world-save adapter. A missing section only
    /// means an empty book when no orphaned cache claims exist in the ledger.
    /// Never run snapshot or reconstruction on a rendering frame.
    pub fn restore(saved: Option<serde_json::Value>, ledger: &Ledger, minute: i64) -> io::Result<Self> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Saved {
            last_id: u64,
            sites: BTreeMap<u64, Cache>,
            last_freeze: BTreeMap<String, i64>,
        }
        if !(ledger.last_minute()..=MAX_AMOUNT).contains(&minute) {
            return Err(invalid("invalid cache clock"));
        }
        let book = if let Some(raw) = saved {
            let Saved { last_id, sites, last_freeze } = serde_json::from_value(raw)?;
            Self { last_id, sites, last_freeze }
        } else {
            Self::default()
        };
        let snapshot = ledger.snapshot();
        let mut claims = BTreeMap::new();
        if let Some(rows) = lookup(map(&snapshot)?, "r1_reservations") {
            for pair in map(rows)? {
                let Some(key) = pair[0].as_str().filter(|key| key.starts_with("hoard:")) else {
                    continue;
                };
                let data = map(&pair[1])?;
                let owner =
                    field(data, "account_id")?.as_str().ok_or_else(|| invalid("missing cache account"))?;
                claims.insert(key, (owner, integer(field(data, "amount")?)?));
            }
        }
        let mut bound = std::collections::BTreeSet::new();
        let day = minute / MINUTES_PER_DAY;
        if book
            .last_freeze
            .iter()
            .any(|(owner, d)| !owner.starts_with("cohort:producers:") || !(0..=day).contains(d))
        {
            return Err(invalid("invalid household cache dates"));
        }
        for (&id, site) in &book.sites {
            let prefix = format!("hoard:{id}:");
            if id == 0
                || id > book.last_id
                || !(0..=minute).contains(&site.changed)
                || !ResourceAnchor::GeoCoord(site.location).is_valid()
                || site.last_raid.is_some_and(|d| !(0..=site.changed / MINUTES_PER_DAY).contains(&d))
                || site.holds.is_empty() && site.stock.is_empty()
                || site.stock.iter().any(|(k, &q)| {
                    q == 0
                        || matches!(k.as_str(), "electricity_service" | "freight_service")
                        || site.state == State::Owned && !portable(*k)
                })
                || site.state == State::Owned
                    && (!book.last_freeze.contains_key(&site.owner)
                        || !site.owner.ends_with(&format!(":{PROPRIETORS}"))
                        || site.account != format!("account:{}", site.owner))
                || site.link.as_ref().is_some_and(|l| {
                    l.dossier.id == 0
                        || !bound.insert(l.dossier.id)
                        || l.dossier.used.is_some()
                        || l.dossier.collected_minute > site.changed
                        || l.dossier.collected_minute >= l.dossier.expires_minute
                })
            {
                return Err(invalid("invalid saved cache"));
            }
            for (key, &amount) in &site.holds {
                if !key.starts_with(&prefix)
                    || amount <= 0
                    || claims.remove(key.as_str()) != Some((site.account.as_str(), amount))
                {
                    return Err(invalid("unbacked or duplicate cache claim"));
                }
            }
            site.check(ledger, minute)?;
        }
        if !claims.is_empty() {
            return Err(invalid("orphaned cache escrow"));
        }
        Ok(book)
    }

    /// The caller binds the household's actual land location. A quiet, banked
    /// market does nothing; tiny remainders are not rounded up to free goods.
    pub fn freeze(
        &mut self,
        ledger: &mut Ledger,
        center: &str,
        source: Custody<'_>,
        location: [f64; 2],
        risk: Risk<'_>,
        minute: i64,
    ) -> io::Result<Option<u64>> {
        let owner = format!("cohort:producers:{center}:{PROPRIETORS}");
        let available = ledger.household_wallets(center, minute)?[PROPRIETORS].available;
        if center.is_empty()
            || source.owner != owner
            || minute < 0
            || ledger
                .default_account(&owner)
                .is_none_or(|a| a.account_id != format!("account:{owner}") || a.available != available)
        {
            return Err(invalid("not the proprietor wallet"));
        }
        let day = minute / MINUTES_PER_DAY;
        if self.last_freeze.get(&owner).is_some_and(|&d| day <= d) {
            return Ok(None);
        }
        let share = risk.share()?;
        let cash = fraction(available as u64, share) as i64;
        let goods = split_stock(source.stock, share, true);
        if cash == 0 && goods.is_empty() {
            return Ok(None);
        }
        let id = self.open(ledger, source, location, State::Owned, cash, goods, minute)?;
        self.last_freeze.insert(owner, day);
        Ok(Some(id))
    }

    /// Existing routed baggage only: the caller passes the affected manifest
    /// and the exact unencumbered purse assigned to this loss, not a city pool.
    pub fn lose_baggage(
        &mut self,
        ledger: &mut Ledger,
        source: Custody<'_>,
        cash: i64,
        location: [f64; 2],
        terrain_at: impl FnOnce([f64; 2]) -> Ground,
        minute: i64,
    ) -> io::Result<u64> {
        if !ResourceAnchor::GeoCoord(location).is_valid() {
            return Err(invalid("invalid loss point"));
        }
        let state = match terrain_at(location) {
            Ground::Land => State::Buried,
            Ground::NearShore => State::Wreck,
            Ground::Other => return Err(invalid("loss outside recoverable terrain")),
        };
        let goods = split_stock(source.stock, BP, false);
        self.open(ledger, source, location, state, cash, goods, minute)
    }

    fn open(
        &mut self,
        ledger: &mut Ledger,
        source: Custody<'_>,
        location: [f64; 2],
        state: State,
        cash: i64,
        goods: Stock,
        minute: i64,
    ) -> io::Result<u64> {
        if !ResourceAnchor::GeoCoord(location).is_valid()
            || minute < ledger.last_minute()
            || !(0..=MAX_AMOUNT).contains(&minute)
            || cash < 0
            || cash == 0 && goods.is_empty()
        {
            return Err(invalid("invalid or empty cache"));
        }
        let id = self.last_id.checked_add(1).ok_or_else(|| invalid("cache IDs exhausted"))?;
        let account = cache_account(ledger, source.owner)
            .ok_or_else(|| invalid("missing cache source"))?
            .account_id
            .to_owned();
        let mut holds = BTreeMap::new();
        if cash > 0 {
            let key = format!("hoard:{id}:principal");
            reserve_new(ledger, &key, source.owner, cash)?;
            holds.insert(key, cash);
        }
        remove_stock(source.stock, &goods);
        self.sites.insert(
            id,
            Cache {
                owner: source.owner.into(),
                account,
                location,
                state,
                holds,
                stock: goods,
                link: None,
                changed: minute,
                last_raid: None,
            },
        );
        self.last_id = id;
        Ok(id)
    }

    /// A verified wartime extinction event leaves the real principal locked
    /// in situ as escrow; no duplicate orphan balance is created.
    pub fn orphan(&mut self, id: u64, minute: i64) -> io::Result<()> {
        let site = self.owned(id, minute)?;
        site.state = State::Buried;
        site.link = None;
        site.changed = minute;
        Ok(())
    }

    fn owned(&mut self, id: u64, minute: i64) -> io::Result<&mut Cache> {
        self.sites
            .get_mut(&id)
            .filter(|s| s.state == State::Owned && s.changed <= minute && minute <= MAX_AMOUNT)
            .ok_or_else(|| invalid("inactive household cache"))
    }

    /// Optional conversion at a confirmed market fill, never at a UI estimate.
    /// Only purchased physical stock enters the cache; no synthetic valuables.
    pub fn buy_into_cache(
        &mut self,
        ledger: &mut Ledger,
        id: u64,
        seller: Custody<'_>,
        lot: CommodityStack,
        price_centimes: i64,
        minute: i64,
    ) -> io::Result<()> {
        let site = self.owned(id, minute)?;
        site.check(ledger, minute)?;
        if !portable(lot.commodity)
            || lot.quantity_milli == 0
            || !(1..=MAX_AMOUNT).contains(&price_centimes)
            || seller.stock.get(&lot.commodity).copied().unwrap_or_default() < lot.quantity_milli
        {
            return Err(invalid("cache purchase not backed by seller stock"));
        }
        let amount = (u128::from(lot.quantity_milli) * price_centimes as u128).div_ceil(1_000);
        let amount = i64::try_from(amount).map_err(|_| invalid("cache price overflow"))?;
        let goods = Stock::from([(lot.commodity, lot.quantity_milli)]);
        let next = add_stock(&site.stock, &goods)?;
        site.pay(ledger, id, seller.owner, amount, minute, "goods")?;
        remove_stock(seller.stock, &goods);
        site.stock = next;
        site.changed = minute;
        Ok(())
    }

    /// Credit recovery deposits the principal through the actual funded
    /// banking operation, including its liability and required reserve. It
    /// must not merely release free cash or create a monetary voucher.
    pub fn deposit(
        &mut self,
        ledger: &mut Ledger,
        credit: &mut PrivateCredit,
        id: u64,
        bank: &str,
        home: Custody<'_>,
        minute: i64,
    ) -> io::Result<()> {
        let site = self.owned(id, minute)?;
        site.check(ledger, minute)?;
        let row = credit
            .banks
            .get(bank)
            .filter(|b| credible(b))
            .ok_or_else(|| invalid("no solvent local deposit bank"))?;
        let order = format!("hoard:{id}:deposit");
        let hold = format!("private_credit:reserve:{bank}");
        if home.owner != site.owner
            || credit.external_orders.contains_key(&order)
            || credit.flows.contains_key(&format!("private_credit:{order}"))
            || ledger.org_account(&OrgId::new(&row.organization)?).is_none_or(|b| b.account_id != row.account)
            || !ledger.can_refresh_reserve(&hold, &row.account)
        {
            return Err(invalid("invalid cache depositor, bank reserve or order"));
        }
        let next = add_stock(home.stock, &site.stock)?;
        let cash = site.cash();
        if cash > 0 {
            // Preflight above ensures reserve refresh cannot fail after the
            // bank debit. Restore all released escrow on rejected orders.
            let mut released = Vec::new();
            let result = (|| {
                for (key, &amount) in &site.holds {
                    ledger.release(key, amount)?;
                    released.push((key, amount));
                }
                credit.fund(ledger, &order, bank, &site.owner, cash, minute, true, false)
            })();
            if let Err(err) = result {
                for (key, amount) in released {
                    ledger.reserve(key, &site.account, amount)?;
                }
                return Err(err);
            }
        }
        *home.stock = next;
        self.sites.remove(&id);
        Ok(())
    }

    /// Called by the authority resolver with the actual controlling party,
    /// its local control and this district's unrest. One raid per day, no
    /// rounding up. Warlord coercion forces further flight of spendable cash.
    pub fn seize(
        &mut self,
        ledger: &mut Ledger,
        id: u64,
        mode: Seizure,
        control_bp: u16,
        recipient: Custody<'_>,
        unrest_bp: &mut u16,
        minute: i64,
    ) -> io::Result<()> {
        let site = self.owned(id, minute)?;
        site.check(ledger, minute)?;
        let day = minute / MINUTES_PER_DAY;
        if !(1..=BP).contains(&control_bp) || *unrest_bp > BP || site.last_raid == Some(day) {
            return Err(invalid("no further control over this cache"));
        }
        let goods = split_stock(&site.stock, control_bp, false);
        let next = add_stock(recipient.stock, &goods)?;
        let cash = fraction(site.cash() as u64, control_bp) as i64;
        if cash == 0 && goods.is_empty() {
            return Err(invalid("no recoverable share"));
        }
        let shock = if mode == Seizure::Warlord { control_bp / 4 } else { 0 };
        let available = cache_account(ledger, &site.owner).unwrap().available;
        let flight = fraction(available as u64, shock) as i64;
        let key = format!("hoard:{id}:flight:{day}");
        if flight > 0 {
            reserve_new(ledger, &key, &site.owner, flight)?;
        }
        if let Err(err) = site.pay(ledger, id, recipient.owner, cash, minute, "crisis_enforcement") {
            if flight > 0 {
                ledger.release(&key, flight)?;
            }
            return Err(err);
        }
        if flight > 0 {
            site.holds.insert(key, flight);
        }
        remove_stock(&mut site.stock, &goods);
        *recipient.stock = next;
        *unrest_bp = (*unrest_bp + shock).min(BP);
        site.last_raid = Some(day);
        site.changed = minute;
        if site.holds.is_empty() && site.stock.is_empty() {
            self.sites.remove(&id);
        }
        Ok(())
    }

    /// Intelligence bridge only. The authoritative discovery record must bind
    /// this exact site and dossier. Never call for all crises in an area.
    pub fn bind_discovery(&mut self, id: u64, proof: &Evidence<'_>) -> io::Result<()> {
        if !proof.valid()
            || self.sites.iter().any(|(&k, s)| {
                k != id && s.link.as_ref().is_some_and(|link| link.dossier.id == proof.dossier.id)
            })
        {
            return Err(invalid("invalid cache discovery"));
        }
        let site = self
            .sites
            .get_mut(&id)
            .filter(|s| s.changed <= proof.minute)
            .ok_or_else(|| invalid("inactive cache discovery"))?;
        if site.link.as_ref().is_some_and(|link| proof.minute < link.dossier.expires_minute) {
            return Err(invalid("already linked cache discovery"));
        }
        site.changed = proof.minute;
        site.link = Some(Link { dossier: proof.dossier.clone(), organization: proof.acting_for.cloned() });
        Ok(())
    }

    /// No public marker, geography-derived estimate, or even an opaque
    /// placeholder for observers lacking the current, exactly matching clue.
    pub fn observe(&self, id: u64, evidence: Option<&Evidence<'_>>) -> Option<ResourceEntry> {
        let proof = evidence?;
        let site = self.sites.get(&id).filter(|site| site.accepts(proof))?;
        let (kind, status, title) = match site.state {
            State::Owned => (ResourceLayerKind::PrivateHoards, ResourceStatus::Frozen, "民间窖藏"),
            State::Buried => (ResourceLayerKind::LostTreasureAndWreck, ResourceStatus::Unclaimed, "无主窖藏"),
            State::Wreck => (ResourceLayerKind::LostTreasureAndWreck, ResourceStatus::Unclaimed, "近岸沉船"),
        };
        Some(ResourceEntry {
            id: format!("hoard:{id}"),
            kind,
            status,
            anchor: ResourceAnchor::GeoCoord(site.location),
            stacks: site
                .stock
                .iter()
                .map(|(&commodity, &quantity_milli)| CommodityStack { commodity, quantity_milli })
                .collect(),
            visibility: ResourceVisibility::SecretIntel,
            access: AccessRequirement::Intel(format!("hoard:{id}:dossier:{}", proof.dossier.id)),
            decay: None,
            regional_admin: None,
            observed_minute: Some(proof.minute),
            hover: ResourceSummary {
                title: title.into(),
                detail: Some(format!("封存现金 {} 生丁", site.cash())),
            },
        })
    }

    /// Full snapshot for ViewerScope::DebugGlobal only. Never expose this to a
    /// default player or public observer view.
    pub fn debug_entries(&self, minute: i64) -> Vec<ResourceEntry> {
        let observed_minute = (minute >= 0).then_some(minute);
        self.sites
            .iter()
            .map(|(&id, site)| {
                let (kind, status, title) = match site.state {
                    State::Owned => (ResourceLayerKind::PrivateHoards, ResourceStatus::Frozen, "民间窖藏"),
                    State::Buried => (ResourceLayerKind::LostTreasureAndWreck, ResourceStatus::Unclaimed, "无主窖藏"),
                    State::Wreck => (ResourceLayerKind::LostTreasureAndWreck, ResourceStatus::Unclaimed, "近岸沉船"),
                };
                let access = match (&site.link, site.state) {
                    (Some(link), _) => AccessRequirement::Intel(format!("hoard:{id}:dossier:{}", link.dossier.id)),
                    (None, State::Owned) => {
                        if site.owner.starts_with("organization:") {
                            AccessRequirement::Organization(OrgId::new(&site.owner).expect("validated cache owner"))
                        } else {
                            AccessRequirement::Intel(format!("hoard:{id}:unlinked"))
                        }
                    }
                    (None, State::Buried | State::Wreck) => AccessRequirement::Intel(format!("hoard:{id}:unlinked")),
                };
                ResourceEntry {
                    id: format!("hoard:{id}"),
                    kind,
                    status,
                    anchor: ResourceAnchor::GeoCoord(site.location),
                    stacks: site
                        .stock
                        .iter()
                        .map(|(&commodity, &quantity_milli)| CommodityStack { commodity, quantity_milli })
                        .collect(),
                    visibility: ResourceVisibility::SecretIntel,
                    access,
                    decay: None,
                    regional_admin: None,
                    observed_minute,
                    hover: ResourceSummary {
                        title: title.into(),
                        detail: Some(format!("封存现金 {} 生丁", site.cash())),
                    },
                }
            })
            .collect()
    }

    /// Possession, expiry, linked source, mode, and actual recipient are checked
    /// again. A stale map entry (or even its access key) is not accepted.
    pub fn recover(
        &mut self,
        ledger: &mut Ledger,
        id: u64,
        search: Search,
        proof: &Evidence<'_>,
        recipient: Custody<'_>,
        minute: i64,
    ) -> io::Result<()> {
        let site = self
            .sites
            .get_mut(&id)
            .filter(|site| {
                site.accepts(proof)
                    && proof.minute == minute
                    && proof.payee() == recipient.owner
                    && matches!(
                        (site.state, search),
                        (State::Buried, Search::Excavate) | (State::Wreck, Search::Salvage)
                    )
            })
            .ok_or_else(|| invalid("no authorized recovery"))?;
        site.check(ledger, minute)?;
        let next = add_stock(recipient.stock, &site.stock)?;
        site.pay(ledger, id, recipient.owner, site.cash(), minute, "asset_trade")?;
        *recipient.stock = next;
        self.sites.remove(&id);
        Ok(())
    }
}

impl Cache {
    /// Atomically release only our own holds alongside a real ledger debit.
    /// The reserved balance is not a second source of money.
    fn pay(
        &mut self,
        ledger: &mut Ledger,
        id: u64,
        recipient: &str,
        amount: i64,
        minute: i64,
        kind: &str,
    ) -> io::Result<()> {
        let target = cache_account(ledger, recipient)
            .filter(|a| a.account_id != self.account)
            .ok_or_else(|| invalid("unfunded or identical cache recipient"))?
            .account_id
            .to_owned();
        if amount == 0 {
            return Ok(());
        }
        if amount < 0 || amount > self.cash() {
            return Err(invalid("insufficient frozen cash"));
        }
        let mut releases = BTreeMap::new();
        let mut remaining = self.holds.clone();
        let mut due = amount;
        for (key, &balance) in &self.holds {
            let debit = balance.min(due);
            releases.insert(key.as_str(), debit);
            if debit == balance {
                remaining.remove(key);
            } else {
                remaining.insert(key.clone(), balance - debit);
            }
            due -= debit;
            if due == 0 {
                break;
            }
        }
        let reference = format!("hoard:{id}");
        let batch = format!("{reference}:{kind}:{minute}");
        let receipt = format!("{batch}:transfer");
        let leg = PaymentLeg {
            id: &receipt,
            from: &self.account,
            to: &target,
            amount,
            kind,
            reference: &reference,
        };
        ledger.batch_payment(&batch, &[leg], minute, &releases)?;
        self.holds = remaining;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{
        character_actions::{LeverageSource, LeverageUse},
        dynamic_crises::CrisisKind,
        finance::private_credit::BankPolicy,
        organization_diplomacy::{DiplomaticAction, DiplomaticOrder},
    };

    const HOME: &str = "cohort:producers:town:3";
    const PERSON: &str = "person:reader";
    const FUND: &str = "organization:union";
    const BANK: &str = "organization:bank";
    const POINT: [f64; 2] = [8., 50.];

    fn goods(id: &str) -> StandardCommodity {
        StandardCommodity::from_id(id).unwrap()
    }
    fn custody<'a>(owner: &'a str, stock: &'a mut Stock) -> Custody<'a> {
        Custody { owner, stock }
    }
    fn ledger() -> Ledger {
        let mut book = Ledger::initialize_people([(PERSON, 3_000)]).unwrap();
        book.open_org_fund(&OrgId::new(FUND).unwrap()).unwrap();
        book.open_household_accounts("town", [400, 0, 0, 10_000, 0]).unwrap();
        book
    }
    fn bank(ledger: &mut Ledger) -> PrivateCredit {
        let mut credit = PrivateCredit::default();
        credit.register_bank(ledger, BANK, BankPolicy::default()).unwrap();
        credit.fund(ledger, "capital", BANK, PERSON, 1_000, 0, false, false).unwrap();
        credit
    }
    fn freeze(book: &mut HoardBook, ledger: &mut Ledger, home: &mut Stock) -> u64 {
        book.freeze(
            ledger,
            "town",
            custody(HOME, home),
            POINT,
            Risk { local_bank: None, devaluation_bp: 0, unrest_bp: 0 },
            1,
        )
        .unwrap()
        .unwrap()
    }
    fn dossier(id: u64) -> LeverageDossier {
        LeverageDossier {
            id,
            owner: PERSON.into(),
            government: "government:g".into(),
            source: LeverageSource::DynamicCrisis { crisis: 5, kind: CrisisKind::Famine },
            collected_minute: 1,
            expires_minute: 45,
            used: None,
        }
    }
    fn proof(dossier: &LeverageDossier) -> Evidence<'_> {
        Evidence { dossier: dossier.clone(), acting_for: None, minute: 3 }
    }
    fn conserved(ledger: &Ledger) {
        assert_eq!(ledger.cash_conservation(), (13_400, 13_400));
    }

    #[test]
    fn risk_drains_spendable_proprietor_cash_only_once_per_day() {
        let mut l = ledger();
        let credit = bank(&mut l);
        let modern = credit.banks().next();
        let risk = |devaluation_bp, unrest_bp| Risk { local_bank: modern, devaluation_bp, unrest_bp };
        assert_eq!(risk(0, 0).share().unwrap(), 0);
        assert!(risk(900, 0).share().unwrap() > 0);
        assert!(risk(0, 900).share().unwrap() > 0);
        assert!(risk(10_001, 0).share().is_err());
        l.reserve("elder", "account:cohort:producers:town:3", 2_000).unwrap();
        let mut home = Stock::from([(goods("wheat"), 1_000), (goods("steel"), 100)]);
        let mut book = HoardBook::default();
        assert!(book.freeze(&mut l, "town", custody(PERSON, &mut home), POINT, risk(100, 0), 0).is_err());
        assert_eq!(
            book.freeze(&mut l, "town", custody(HOME, &mut home), POINT, risk(0, 0), 0).unwrap(),
            None
        );
        let id = freeze(&mut book, &mut l, &mut home);
        assert_eq!(book.sites[&id].cash(), 1_200);
        assert_eq!(home[&goods("wheat")], 850);
        assert_eq!(home[&goods("steel")], 100);
        assert_eq!(l.household_wallets("town", 1).unwrap()[PROPRIETORS].available, 6_800);
        assert_eq!(l.household_wallets("town", 1).unwrap()[0].available, 400);
        assert_eq!(
            book.freeze(&mut l, "town", custody(HOME, &mut home), POINT, risk(5_000, 0), 2).unwrap(),
            None
        );
        assert!(book.observe(id, None).is_none());
        conserved(&l);
    }

    #[test]
    fn no_duplicate_escrow_even_if_reserved_id_replayed() {
        let mut l = ledger();
        let mut home = Stock::from([(goods("wheat"), 1_000)]);
        l.reserve("hoard:1:principal", "account:cohort:producers:town:3", 1_304).unwrap();
        let before = l.snapshot();
        let mut book = HoardBook::default();
        assert!(book
            .freeze(
                &mut l,
                "town",
                custody(HOME, &mut home),
                POINT,
                Risk { local_bank: None, devaluation_bp: 0, unrest_bp: 0 },
                1
            )
            .is_err());
        assert_eq!(before, l.snapshot());
        assert_eq!(home[&goods("wheat")], 1_000);
        assert!(book.sites.is_empty());
    }

    #[test]
    fn purchases_use_real_stock_and_deposit_books_a_real_liability() {
        let mut l = ledger();
        let mut credit = bank(&mut l);
        let mut book = HoardBook::default();
        let jewel = goods("jewelry_watches");
        let mut seller = Stock::from([(jewel, 1_000)]);
        let mut home = Stock::from([(goods("rice"), 5_000)]);
        let id = freeze(&mut book, &mut l, &mut home);
        let lot = CommodityStack { commodity: jewel, quantity_milli: 1_000 };
        let before = l.snapshot();
        assert!(book.buy_into_cache(&mut l, id, custody(PERSON, &mut seller), lot, 1_501, 2).is_err());
        assert_eq!(l.snapshot(), before);
        assert_eq!(seller[&jewel], 1_000);
        book.buy_into_cache(&mut l, id, custody(PERSON, &mut seller), lot, 500, 2).unwrap();
        assert!(book.buy_into_cache(&mut l, id, custody(PERSON, &mut seller), lot, 500, 3).is_err());
        assert!(seller.is_empty());
        assert_eq!(l.default_account(PERSON).unwrap().cash, 2_500);
        assert_eq!(l.default_account(HOME).unwrap().reserved, 1_000);
        assert!(book.deposit(&mut l, &mut credit, id, "missing", custody(HOME, &mut home), 3).is_err());
        assert_eq!(home[&goods("rice")], 4_250);
        book.deposit(&mut l, &mut credit, id, BANK, custody(HOME, &mut home), 3).unwrap();
        assert_eq!(home[&jewel], 1_000);
        assert_eq!(home[&goods("rice")], 5_000);
        assert_eq!(credit.banks().next().unwrap().deposits[HOME], 1_000);
        assert_eq!(l.default_account(HOME).unwrap().available, 8_500);
        assert!(book.sites.is_empty());
        conserved(&l);
    }

    #[test]
    fn partial_revolutionary_control_confiscates_only_the_corresponding_share() {
        let mut l = ledger();
        let mut book = HoardBook::default();
        let mut home = Stock::from([(goods("wheat"), 1_000)]);
        let mut recipient = Stock::new();
        let mut unrest = 800;
        let id = freeze(&mut book, &mut l, &mut home);
        assert!(book
            .seize(&mut l, id, Seizure::Revolution, 0, custody(FUND, &mut recipient), &mut unrest, 2)
            .is_err());
        book.seize(&mut l, id, Seizure::Revolution, 4_000, custody(FUND, &mut recipient), &mut unrest, 2)
            .unwrap();
        assert_eq!(l.default_account(FUND).unwrap().cash, 600);
        assert_eq!(l.default_account(HOME).unwrap().reserved, 900);
        assert_eq!(recipient[&goods("wheat")], 60);
        assert_eq!(book.sites[&id].stock[&goods("wheat")], 90);
        assert_eq!(unrest, 800);
        assert!(book
            .seize(&mut l, id, Seizure::Revolution, BP, custody(FUND, &mut recipient), &mut unrest, 3)
            .is_err());
        book.seize(
            &mut l,
            id,
            Seizure::Revolution,
            BP,
            custody(FUND, &mut recipient),
            &mut unrest,
            MINUTES_PER_DAY,
        )
        .unwrap();
        assert!(book.sites.is_empty());
        assert_eq!(recipient[&goods("wheat")] + home[&goods("wheat")], 1_000);
        conserved(&l);
    }

    #[test]
    fn warlord_rejection_is_atomic_then_real_extraction_drives_flight_and_unrest() {
        let mut l = ledger();
        let mut credit = bank(&mut l);
        let mut book = HoardBook::default();
        let mut home = Stock::from([(goods("rye"), 600)]);
        let mut recipient = Stock::new();
        let mut unrest = 9_000;
        let id = freeze(&mut book, &mut l, &mut home);
        let before = l.snapshot();
        assert!(book
            .seize(&mut l, id, Seizure::Warlord, 5_000, custody("absent", &mut recipient), &mut unrest, 2)
            .is_err());
        assert_eq!(l.snapshot(), before);
        assert_eq!(unrest, 9_000);
        assert!(recipient.is_empty());
        book.seize(&mut l, id, Seizure::Warlord, 5_000, custody(FUND, &mut recipient), &mut unrest, 2)
            .unwrap();
        assert_eq!(unrest, BP);
        assert_eq!(l.default_account(FUND).unwrap().cash, 750);
        assert_eq!(l.default_account(HOME).unwrap().reserved, 750 + 1_062);
        assert_eq!(book.sites[&id].cash(), 1_812);
        assert_eq!(recipient[&goods("rye")], 45);
        let mut reopened = Ledger::restore(&l.snapshot(), true).unwrap();
        let saved = serde_json::to_value(&book).unwrap();
        assert!(HoardBook::restore(None, &reopened, 2).is_err());
        let mut tampered = saved.clone();
        tampered["sites"]["1"]["holds"]["hoard:1:principal"] = serde_json::json!(751);
        assert!(HoardBook::restore(Some(tampered), &reopened, 2).is_err());
        let mut loaded = HoardBook::restore(Some(saved.clone()), &reopened, 2).unwrap();
        assert_eq!(serde_json::to_value(&loaded).unwrap(), saved);
        loaded.deposit(&mut reopened, &mut credit, id, BANK, custody(HOME, &mut home), 3).unwrap();
        assert_eq!(credit.banks().next().unwrap().deposits[HOME], 1_812);
        assert_eq!(reopened.default_account(HOME).unwrap().reserved, 0);
        conserved(&reopened);
    }

    #[test]
    fn no_marker_for_unlinked_spent_expired_wrong_actor_or_wrong_source_dossiers() {
        let mut l = ledger();
        let mut book = HoardBook::default();
        let id = freeze(&mut book, &mut l, &mut Stock::new());
        let clue = dossier(7);
        assert!(book.observe(id, Some(&proof(&clue))).is_none());
        book.bind_discovery(id, &proof(&clue)).unwrap();
        assert_eq!(book.observe(id, Some(&proof(&clue))).unwrap().status, ResourceStatus::Frozen);
        book.orphan(id, 3).unwrap();
        assert!(book.observe(id, Some(&proof(&clue))).is_none());
        let next = dossier(8);
        book.bind_discovery(id, &proof(&next)).unwrap();
        let visible = book.observe(id, Some(&proof(&next))).unwrap();
        assert!(visible.is_well_formed());
        assert_eq!(visible.visibility, ResourceVisibility::SecretIntel);
        assert_eq!(visible.access, AccessRequirement::Intel(format!("hoard:{id}:dossier:8")));
        assert_eq!(visible.regional_admin, None);
        assert_eq!(visible.anchor, ResourceAnchor::GeoCoord(POINT));
        assert!(book.observe(id, None).is_none());
        let mut other = next.clone();
        other.owner = "person:other".to_owned();
        let mut false_source = next.clone();
        false_source.source = LeverageSource::DynamicCrisis { crisis: 9, kind: CrisisKind::Famine };
        let mut used = next.clone();
        used.used = Some(LeverageUse {
            minute: 2,
            order: DiplomaticOrder {
                id: "decision".into(),
                issuer: "a".into(),
                counterparty: "b".into(),
                decision: DiplomaticAction::DeclareWar,
            },
            choices: [None; 4],
            accepted: false,
            committed_sequence: None,
            office_history: 0,
        });
        let before = l.snapshot();
        for wrong in [&clue, &other, &false_source, &used] {
            assert!(book.observe(id, Some(&proof(wrong))).is_none());
            assert!(book
                .recover(&mut l, id, Search::Excavate, &proof(wrong), custody(PERSON, &mut Stock::new()), 3)
                .is_err());
        }
        let expired = Evidence { minute: 45, ..proof(&next) };
        assert!(book.observe(id, Some(&expired)).is_none());
        assert!(book
            .recover(&mut l, id, Search::Excavate, &expired, custody(PERSON, &mut Stock::new()), 45)
            .is_err());
        assert!(book
            .recover(&mut l, id, Search::Excavate, &proof(&next), custody(FUND, &mut Stock::new()), 3)
            .is_err());
        assert_eq!(l.snapshot(), before);
        book.recover(&mut l, id, Search::Excavate, &proof(&next), custody(PERSON, &mut Stock::new()), 3)
            .unwrap();
        assert_eq!(l.default_account(PERSON).unwrap().cash, 4_500);
        assert!(book.observe(id, Some(&proof(&next))).is_none());
        conserved(&l);
    }

    #[test]
    fn coastal_wreck_requires_a_linked_organization_and_correct_recovery_verb() {
        let mut l = ledger();
        let mut book = HoardBook::default();
        let mut baggage = Stock::from([(goods("steel"), 2_350)]);
        let mut received = Stock::new();
        assert!(book
            .lose_baggage(&mut l, custody(HOME, &mut baggage), 100, POINT, |_| Ground::Other, 1)
            .is_err());
        assert!(book
            .lose_baggage(&mut l, custody(HOME, &mut baggage), 10_001, POINT, |_| Ground::NearShore, 1)
            .is_err());
        assert_eq!(baggage[&goods("steel")], 2_350);
        let id = book
            .lose_baggage(&mut l, custody(HOME, &mut baggage), 100, POINT, |_| Ground::NearShore, 1)
            .unwrap();
        assert!(baggage.is_empty());
        let clue = dossier(9);
        let org: OrgId = serde_json::from_value(serde_json::json!("union")).unwrap();
        let other: OrgId = serde_json::from_value(serde_json::json!("other")).unwrap();
        let grant = Evidence { acting_for: Some(&org), ..proof(&clue) };
        let mismatch = Evidence { acting_for: Some(&other), ..proof(&clue) };
        book.bind_discovery(id, &grant).unwrap();
        assert!(book.observe(id, Some(&mismatch)).is_none());
        assert!(book.observe(id, Some(&proof(&clue))).is_none());
        assert!(book.observe(id, None).is_none());
        assert_eq!(book.observe(id, Some(&grant)).unwrap().stacks[0].quantity_milli, 2_350);
        assert!(book.recover(&mut l, id, Search::Excavate, &grant, custody(FUND, &mut received), 3).is_err());
        assert!(book
            .recover(&mut l, id, Search::Salvage, &grant, custody(PERSON, &mut received), 3)
            .is_err());
        received.insert(goods("steel"), u64::MAX);
        let before = l.snapshot();
        assert!(book.recover(&mut l, id, Search::Salvage, &grant, custody(FUND, &mut received), 3).is_err());
        assert_eq!(l.snapshot(), before);
        received.clear();
        book.recover(&mut l, id, Search::Salvage, &grant, custody(FUND, &mut received), 3).unwrap();
        assert_eq!(received[&goods("steel")], 2_350);
        assert_eq!(l.default_account(FUND).unwrap().cash, 100);
        assert!(book.recover(&mut l, id, Search::Salvage, &grant, custody(FUND, &mut received), 3).is_err());
        conserved(&l);
    }
}
