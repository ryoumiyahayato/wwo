use super::*;
#[path = "formal_finance/remittances.rs"]
mod remittances;
#[path = "formal_migration/p114_manifest.rs"]
mod p114_manifest;
#[path = "formal_migration/p114_transport.rs"]
mod p114_transport;
// A migration map key is the physical origin in this save format.
fn migration_source(key: &str) -> &str { key }
#[path = "formal_migration/survivor_finance.rs"]
mod survivor_finance;
#[path = "formal_migration/landed_principal.rs"]
mod landed_principal;
#[path = "formal_migration/rail_fares.rs"]
mod rail_fares;
use self::p114_manifest::MigrationOriginal;
use crate::transport::{ModeSet, NodeCoverage, operations::Traffic};

// Reviews rank aggregate candidate pools, not individual intentions. No
// source is moved unless the existing household fare and seat booking succeeds.
const REVIEW_DAYS: i64 = 30;

// Keep the original review frequencies per residence, without forcing every
// household in the world to wait for the same seventh or thirtieth midnight.
fn review_slot(pool: &str, day: i64, interval: u64) -> bool {
    let slot = pool.bytes().fold(0_u64, |slot, b| slot.wrapping_mul(31).wrapping_add(u64::from(b)));
    slot % interval == day.rem_euclid(interval as i64) as u64
}
const FOOD_BURDEN_LIMIT: f64 = 0.5;
const COMMUNITY_PRESSURE_TRIGGER: i32 = 200;

type CommunityPressure = BTreeMap<String, BTreeMap<String, u16>>;

struct MigrationConditions {
    nutrition: f64,
    wage: f64,
    employed_hours_share: Option<f64>,
    food_burden: Option<f64>,
    contested: bool,
    government: Option<String>,
}

fn relative_improvement(from: f64, to: f64) -> f64 {
    (to - from) / to.abs().max(from.abs()).max(f64::EPSILON)
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MigrationState {
    #[serde(skip)]
    pub(super) revision: u64,
    pending: BTreeMap<String, Migration>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    terminals:BTreeMap<u64,p114_transport::Terminal>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    extinct_transit:BTreeMap<u64,p114_transport::Terminal>,
    // Only present if an already-purchased original ticket's concession
    // distribution failed. No pending fare, new credit or second booking.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    rail_fares_due: BTreeMap<String, u64>,
    // Open principal by market pair, retaining each original obligation identity.
    // No fare, balance estimate or later reservation can authorize a payment.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    landed_savings: BTreeMap<String, BTreeMap<String, LandedSavings>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    family_links: BTreeMap<String, BTreeMap<String, remittances::FamilyLink>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    community_pressure: BTreeMap<String, CommunityPressure>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LandedSavings {
    // Missing booking detail in old outstanding aggregates is not evidence.
    bookings: BTreeMap<u64, [i64; 5]>,
    amounts: [i64; 5],
    last_attempt_day: i64,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Migration {
    destination: String,
    // L: only these people remain reserved for a change of residence.
    members: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original: Option<MigrationOriginal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cohort: Option<CohortId>,
    reservation: u64,
    from: String,
    traversed: Vec<String>,
    /// Older native slots had no cash ownership for passengers. Migrate them
    /// explicitly after their saved local market accounts have been restored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    funds: Option<MigrationFunds>,
    // Absent only in journeys bought before population fares existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ticket: Option<PopulationTicket>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct MigrationFunds {
    source_market: String,
    destination_market: String,
    classes: [u64; 5],
    cash: [f64; 5],
    // v3 emits true AND false. Only admitted legacy shapes use the default;
    // the native wire gate rejects absent/null in every current manifest.
    #[serde(default)]
    ledger_backed: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct PopulationTicket {
    booking: u64,
    fare: i64,
    by_class: [i64; 5],
    carrier: String,
    segments: Vec<String>,
}

impl PopulationTicket {
    fn reference(&self) -> String { format!("transport:{}", self.booking) }
    fn receipt(&self, c: usize) -> String { format!("population-ticket:{}:{c}", self.booking) }
    /// A ledger batch proves the original payment; today's reservation supplies
    /// only the upper bound on when that payment could have occurred.
    fn verified_paid_minute(&self, world: &InitialWorld, funds: &MigrationFunds,
        reservation: u64, as_of: i64) -> Option<i64> {
        if self.booking == 0 || self.fare <= 0
            || self.by_class.iter().copied().map(i128::from).sum::<i128>() != i128::from(self.fare)
            || self.carrier != crate::formal_ledger::TRANSPORT_ACCOUNT && !world.ledger.is_carrier_account(&self.carrier)
            || self.by_class.iter().zip(funds.classes).any(|(&amount, n)| amount < 0 || amount > 0 && n == 0)
        { return None; }
        let journey = world.transport.migration_journey(reservation)?;
        let plan = world.transport.plan(reservation)?;
        // This full original batch validates class IDs, paying household,
        // carrier, currency, amount, kind, reference and a common paid minute;
        // after compaction its equivalent compact ledger record is used.
        let paid = world.ledger.population_fare_proof(self.booking, &funds.source_market,
            &self.carrier, self.by_class)?;
        (journey.anchor == self.booking && paid <= plan.first_departure_minute()
            && p114_transport::payment_precedes_journey(journey, paid, as_of)).then_some(paid)
    }
}

fn household_account(market: &str, class: usize) -> String {
    format!("account:cohort:producers:{market}:{class}")
}

impl MigrationState {
    pub(super) fn merge_cohorts(&mut self, changes: &BTreeMap<CohortId, CohortId>) {
        for row in self.pending.values_mut() {
            if let Some(new) = row.cohort.as_ref().and_then(|id| changes.get(id)) {
                row.cohort = Some(new.clone());
                self.revision += 1;
            }
        }
    }
}

impl MigrationFunds {
    fn valid(&self, members: u32) -> bool {
        self.classes.iter().map(|&n| u128::from(n)).sum::<u128>() == u128::from(members)
            && self.cash.iter().zip(self.classes).all(|(&cash, people)| {
                cash.is_finite() && cash >= 0. && (people > 0 || cash == 0.)
                    && (!self.ledger_backed || cash.fract() == 0. && cash <= crate::formal_ledger::MAX_AMOUNT as f64)
            })
            && (self.source_market != self.destination_market || self.cash == [0.; 5])
    }
}

// A cohort records age/sex, not household class. Reuse the source pool's
// existing household-class scenario, retaining its integer member allocation.
fn allocate_classes(members: u64, counts: [u64; 5]) -> [u64; 5] {
    let total: u128 = counts.iter().map(|&n| u128::from(n)).sum();
    if total == 0 { return [0, 0, 0, 0, members]; }
    let weighted = counts.map(|n| u128::from(n) * u128::from(members));
    let mut result = weighted.map(|n| (n / total) as u64);
    let mut remainder = std::array::from_fn::<_, 5, _>(|i| (weighted[i] % total, i));
    remainder.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let left = members - result.iter().sum::<u64>();
    for &(_, i) in remainder.iter().take(left as usize) { result[i] += 1; }
    result
}

// TwoSum retains the rounding residue of this cash calculation, including when
// subtracting two large balances would otherwise hide a lost centime.
fn migration_cash_sum(a: f64, b: f64) -> Option<(f64, f64)> {
    let sum = a + b;
    if !sum.is_finite() { return None; }
    let virtual_b = sum - a;
    Some((sum, (a - (sum - virtual_b)) + (b - virtual_b)))
}

// Compare the stored household change with the sum of its five class changes.
// Keep the at-most-twelve terms as a TwoSum expansion: cancelling large balances
// with an ordinary sum could hide the very centime this check must preserve.
fn household_transfer_residue(before_total: f64, after_total: f64, before: [f64; 5], after: [f64; 5]) -> Option<f64> {
    let mut parts = [0.; 12];
    let mut length = 0;
    let terms = [before_total, -after_total].into_iter()
        .chain(before.into_iter().zip(after).flat_map(|(old, new)| [-old, new]));
    for mut value in terms {
        let mut kept = 0;
        for i in 0..length {
            let (sum, tail) = migration_cash_sum(value, parts[i])?;
            if tail != 0. { parts[kept] = tail; kept += 1; }
            value = sum;
        }
        parts[kept] = value;
        length = kept + 1;
    }
    let residue = parts[..length].iter().sum::<f64>().abs();
    residue.is_finite().then_some(residue)
}

// Native slots retain fractional-centime doubles. Prefer a common representable
// debit/credit, rounding the transfer down rather than spending another batch's
// reservation. Some binary tails cannot survive in both balances without a new
// compensation ledger: permit only a strictly sub-centime residue, never a
// swallowed payment, and return its bound for the whole passenger manifest.
fn represented_migration_cash(source: f64, destination: f64, reserved: f64) -> Option<(f64, f64, f64)> {
    if [source, destination, reserved].into_iter().any(|v| !v.is_finite() || v < 0.) { return None; }
    if reserved == 0. { return Some((source, destination, 0.)); }
    let mut amount = reserved.min(source);
    let mut result = None;
    for _ in 0..4 {
        let (mut source_cash, error) = migration_cash_sum(source, -amount)?;
        // Raise a rounded-down source balance by one positive f64 step so the
        // actual withdrawal never exceeds this attempt's reserved amount.
        if error > 0. { source_cash = f64::from_bits(source_cash.to_bits() + 1); }
        let (debit, debit_tail) = migration_cash_sum(source, -source_cash)?;
        let (mut destination_cash, error) = migration_cash_sum(destination, debit)?;
        if error < 0. { destination_cash = f64::from_bits(destination_cash.to_bits() - 1); }
        if source_cash >= source || destination_cash <= destination { return None; }
        let (credit, credit_tail) = migration_cash_sum(destination_cash, -destination)?;
        let source_shortfall = (reserved - debit) - debit_tail;
        let destination_shortfall = (reserved - credit) - credit_tail;
        let mismatch = ((credit - debit) + (credit_tail - debit_tail)).abs();
        if source_shortfall < 0. || destination_shortfall < 0. { return None; }
        let residue = source_shortfall.max(destination_shortfall).max(mismatch);
        if !residue.is_finite() || residue >= 1. { return None; }
        result = Some((source_cash, destination_cash, residue));
        let next = amount.min(debit).min(credit);
        if (debit == credit && debit_tail == credit_tail) || next == amount { return result; }
        amount = next;
    }
    result
}

// A whole manifest must settle together. If one passenger share is smaller
// than a single representable step at either balance, the group can try another
// service without debiting its origin or rounding the destination credit up.
fn below_cash_resolution(amount: f64, source: f64, destination: f64) -> bool {
    amount > 0. && amount < 1. && source >= amount
        && (amount < source - source.next_down() || amount < destination.next_up() - destination)
}

pub struct BackgroundMigration<'a> {
    pub source: &'a str,
    pub destination: &'a str,
    pub members: u32,
    pub station: &'a str,
    pub blocked: bool,
    pub arrival_minute: i64,
}

impl InitialWorld {
    pub(super) fn reserved_migration_cash(&self, market: &str) -> [f64; 5] {
        let mut reserved = self.inflight_savings(market);
        if let Some(claims) = self.migration.landed_savings.get(market) {
            let mut due = [0_i128; 5];
            for claim in claims.values() {
                for (sum, amount) in due.iter_mut().zip(claim.amounts) { *sum += i128::from(amount); }
            }
            for (c, amount) in due.into_iter().enumerate().filter(|(_, v)| *v > 0) {
                // Checkout mirrors real wallets but floors its copy at the
                // reserved amount. An unfunded IOU must not raise that floor.
                let free = self.ledger.default_account(&format!("cohort:producers:{market}:{c}"))
                    .map_or(0, |a| a.available);
                let room = free.saturating_sub(reserved[c].ceil() as i64).max(0);
                reserved[c] += amount.min(i128::from(room)) as f64;
            }
        }
        reserved
    }

    fn inflight_savings(&self, market: &str) -> [f64; 5] {
        let mut reserved = [0.; 5];
        for funds in self.migration.pending.values().filter_map(|row| row.funds.as_ref())
            .filter(|funds| funds.source_market == market)
        {
            for (sum, cash) in reserved.iter_mut().zip(funds.cash) { *sum += cash; }
        }
        reserved
    }

    fn migration_market(&self, pool: &str) -> io::Result<String> {
        self.administrative_market_book.as_ref().and_then(|book| book.settlement_market(pool))
            .cloned().ok_or_else(|| invalid("迁移人口缺少正式市场账户。"))
    }

    fn migration_account_shares(&self, market: &str) -> io::Result<[f64; 5]> {
        let book = self.administrative_market_book.as_ref().filter(|book| book.nodes.contains_key(market))
            .ok_or_else(|| invalid("迁移市场不存在。"))?;
        let mut counts = [0; 5];
        for (pool, residents) in self.population.resident_pools()
            .filter(|(pool, _)| book.settlement_market(pool).is_some_and(|id| id == market))
        {
            for (sum, count) in counts.iter_mut().zip(self.population.market_classes(pool, residents)) { *sum += count; }
        }
        let total: u64 = counts.iter().sum();
        Ok(if total > 0 { counts.map(|n| n as f64 / total as f64) }
            else { [0., 0., 0., 0., 1.] })
    }

    fn initialize_migration_accounts(&mut self, market: &str) -> io::Result<()> {
        if self.macro_economy.local.get(market).is_some_and(|node| node.class_accounts.is_some()) { return Ok(()); }
        let shares = self.migration_account_shares(market)?;
        self.macro_economy.local.get_mut(market).ok_or_else(|| invalid("迁移市场账户不存在。"))?
            .initialize_household_accounts(shares);
        Ok(())
    }

    fn migration_balances(&self, market: &str) -> io::Result<[f64; 5]> {
        let node = self.macro_economy.local.get(market).ok_or_else(|| invalid("迁移市场账户不存在。"))?;
        Ok(match node.class_accounts {
            Some(accounts) => accounts.map(|a| a.cash),
            None => self.migration_account_shares(market)?.map(|s| s * node.household_cash),
        })
    }

    fn migration_pool_classes(&self, pool: &str) -> [u64; 5] {
        let residents = self.population.resident_pool(pool).unwrap_or(0);
        // Named residents use their own ledger, not LocalMarket household cash.
        allocate_classes(residents.saturating_sub(self.population.named_in_pool(pool)),
            self.population.market_classes(pool, residents))
    }

    fn migration_market_classes(&self, market: &str) -> [u64; 5] {
        let mut classes = [0; 5];
        if let Some(book) = &self.administrative_market_book {
            for (pool, _) in self.population.resident_pools()
                .filter(|(pool, _)| book.settlement_market(pool).is_some_and(|id| id == market))
            {
                for (sum, count) in classes.iter_mut().zip(self.migration_pool_classes(pool)) { *sum += count; }
            }
        }
        classes
    }

    fn migration_funding(&self, source: &str, destination: &str, members: u32, selected: Option<[u64;5]>) -> io::Result<(MigrationFunds,[i64;5])> {
        let source_market = self.migration_market(source)?;
        let destination_market = self.migration_market(destination)?;
        let residents = self.migration_pool_classes(source);
        let classes = selected.unwrap_or_else(|| allocate_classes(u64::from(members), residents));
        if classes.iter().zip(residents).any(|(&n, own)| n > own) {
            return Err(invalid("迁移人数超过原地阶层人数。"));
        }
        let mut available_people = self.migration_market_classes(&source_market);
        for funds in self.migration.pending.values().filter_map(|row| row.funds.as_ref())
            .filter(|funds| funds.source_market == source_market && funds.source_market != funds.destination_market)
        {
            for (count, leaving) in available_people.iter_mut().zip(funds.classes) { *count = count.saturating_sub(leaving); }
        }
        if classes.iter().zip(available_people).any(|(&leaving, count)| leaving > count) {
            return Err(invalid("迁移阶层人数超过未预留居民。"));
        }
        if !self.macro_economy.local.contains_key(&destination_market) { return Err(invalid("迁移目的账户不存在。")); }
        let reserved = self.reserved_migration_cash(&source_market);
        let balances = self.migration_balances(&source_market)?;
        let ledger_backed = self.macro_economy.local[&source_market].class_accounts
            .is_some_and(|a| a.iter().all(|row| row.unpaid_income.is_some()));
        let wallets = self.ledger.household_wallets(&source_market, self.clock.snapshot().total_minutes)?;
        let purchasing_power = std::array::from_fn(|c| {
            if classes[c] == 0 || available_people[c] == 0 { return 0; }
            let available = wallets[c].available.saturating_sub(reserved[c].ceil() as i64).max(0);
            (i128::from(available) * i128::from(classes[c]) / i128::from(available_people[c])) as i64
        });
        let cash = std::array::from_fn(|c| {
            if source_market == destination_market || classes[c] == 0 { 0. }
            else if ledger_backed {
                purchasing_power[c] as f64
            }
            else { (balances[c] - reserved[c]).max(0.) * (classes[c] as f64 / available_people[c] as f64) }
        });
        let funds = MigrationFunds { source_market, destination_market, classes, cash, ledger_backed };
        if !funds.valid(members) { return Err(invalid("迁移现金份额无效。")); }
        Ok((funds,purchasing_power))
    }

    fn prepare_migration_funds(&self, source: &str, destination: &str, members: u32) -> io::Result<MigrationFunds> {
        self.migration_funding(source, destination, members, None).map(|(funds,_)| funds)
    }

    pub(super) fn active_population_ticket_references(&self) -> impl Iterator<Item=String> + '_ {
        self.migration.pending.values().filter_map(|r| r.ticket.as_ref()).map(PopulationTicket::reference)
            .chain(self.migration.landed_savings.values().flat_map(|rows| rows.values())
                .flat_map(|r| r.bookings.keys())
                .filter(|id| self.migration.terminals.get(*id).is_some_and(|t|t.has_fare()))
                .map(|id| format!("transport:{id}")))
    }

    /// Freeze each share at departure, but keep ownership in the source account
    /// until arrival. The consumption engine excludes these pending reservations.
    pub(super) fn restore_migration_funds(&mut self) -> io::Result<()> {
        self.restore_migration_rail_books()?;
        if !self.valid_migration_rail_fares() {
            return Err(invalid("迁移铁路待分账与原付票不符。"));
        }
        let legacy: Vec<_> = self.migration.pending.iter().filter(|(_, row)| row.funds.is_none())
            .map(|(source, row)| (source.clone(), row.destination.clone(), row.members)).collect();
        for (source, destination, members) in legacy {
            let funds = self.prepare_migration_funds(&source, &destination, members)?;
            self.initialize_migration_accounts(&funds.source_market)?;
            self.initialize_migration_accounts(&funds.destination_market)?;
            self.migration.pending.get_mut(&source).unwrap().funds = Some(funds);
        }
        for (source, row) in &self.migration.pending {
            let funds = row.funds.as_ref().ok_or_else(|| invalid("迁移现金记录缺失。"))?;
            if !funds.valid(row.members) || funds.source_market != self.migration_market(source)?
                || funds.destination_market != self.migration_market(&row.destination)?
                || [&funds.source_market, &funds.destination_market].into_iter().any(|id|
                    self.macro_economy.local.get(id).is_none_or(|node| node.class_accounts.is_none()))
            { return Err(invalid("迁移现金与人口市场不符。")); }
        }
        self.validate_landed_principal()?;
        for (market, node) in &self.macro_economy.local {
            // An unpaid landed claim is not an assertion that cash is already
            // available. Only legacy/in-transit manifests require this backing.
            let reserved = self.inflight_savings(market);
            for (c, amount) in reserved.into_iter().enumerate() {
                let cash = node.class_accounts.as_ref().map_or(0., |accounts| accounts[c].cash);
                if !amount.is_finite() || amount > cash + cash.max(1.) * f64::EPSILON * 8. {
                    return Err(invalid("迁移预留现金超过源市场阶层余额。"));
                }
            }
        }
        Ok(())
    }

    pub(super) fn market_migrations(&self) -> impl ExactSizeIterator<Item = (&str, &str, u64)> {
        self.migration.pending.iter().map(|(source, row)| {
            (source.as_str(), row.destination.as_str(), u64::from(row.members))
        })
    }

    pub fn background_migrations(&self) -> impl Iterator<Item = BackgroundMigration<'_>> {
        self.migration.pending.keys().filter_map(|source| self.background_migration(source))
    }

    pub fn background_migration(&self, source: &str) -> Option<BackgroundMigration<'_>> {
        let (source, row) = self.migration.pending.get_key_value(source)?;
        let reservation = row.reservation;
        Some(BackgroundMigration {
            source,
            destination: &row.destination,
            members: row.members,
            station: self.transport.location(reservation)?,
            blocked: self.transport.held(reservation).is_some(),
            arrival_minute: self.transport.plan(reservation)?.arrival_minute(),
        })
    }

    pub(super) fn migration_reserved_at(&self, unit: &str) -> u64 {
        self.migration_reserved_cohort(unit, None)
    }

    pub(super) fn migration_reserved_cohort(&self, unit: &str, cohort: Option<&CohortId>) -> u64 {
        self.migration.pending.get(unit).filter(|row| row.cohort.as_ref() == cohort)
            .map_or(0, |row| u64::from(row.members))
    }

    fn migration_available(&self, source: &str, cohort: Option<&CohortId>) -> u64 {
        match cohort {
            Some(id) => self.population.cohort_members(source, id).unwrap_or(0)
                .saturating_sub(self.service.cohort_serving(source, id)),
            None => self.population.unclassified(source).unwrap_or(0),
        }
    }

    // Dataset identity only, independent of current market alignments, weather
    // or availability. The live resolver below may lawfully choose a fallback.
    fn migration_catalog_station(&self, unit: &str) -> Option<&str> {
        let network = self.transport.network();
        (if self.population.totals().contains_key(unit) {
            network.area_node(unit)
        } else {
            network.population_node(unit)
        }).and_then(|node| network.routing_node(node))
    }

    fn migration_node(&self, unit: &str) -> Option<&str> {
        let network = self.transport.network();
        let parent = self.population.parent_unit(unit)?;
        if unit == parent && self.population.partitions(parent).next().is_some() { return None; }
        let original = self.migration_catalog_station(unit);
        // Preserve the contracted endpoint even during temporary ice or closure.
        // A census identity by itself, however, is not a passenger station.
        if original.is_some_and(|node| matches!(network.coverage(node),
            NodeCoverage::Connected | NodeCoverage::Impassable)) { return original; }
        let book = self.administrative_market_book.as_ref()?;
        // Keep the previous fallback for entries with no catalogued identity.
        if original.is_none() {
            return network.routing_node(book.settlement_market(unit)?.strip_prefix("market:center:")?);
        }
        let assigned = book.pool_markets.get(unit)?;
        let stop = network.routing_node(assigned.strip_prefix("market:center:")?)?;
        // Being in the same large market is not proof of physical access.
        // Accept only a stop attested in this census subdivision or the same
        // specific administrative district, never a nearest-city shortcut.
        let local = network.population_at(stop) == Some(unit)
            || book.fixed_residence_district(unit).is_some_and(|district|
                self.administrative_opening.station_district(network, stop) == Some(district));
        local.then_some(stop).or(original)
    }

    fn connected_migration_units(&self, root: &str) -> Vec<String> {
        std::iter::once(root).chain(self.population.partitions(root).map(|(unit, _, _)| unit))
            .filter(|unit| self.migration_node(unit).is_some_and(|node| {
                self.transport.network().coverage(node) == NodeCoverage::Connected
            })).map(str::to_owned).collect()
    }

    /// Reserve one group of unclassified residents on the world's passenger services.
    pub fn dispatch_background_migration(
        &mut self, source: &str, destination: &str, members: u32, source_managed_background: u64,
    ) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        self.dispatch_migration(source, destination, None, members, source_managed_background)
    }

    /// Reserve a known group on existing passenger services. Civilian assignments
    /// at the origin must be supplied by the requesting domain.
    #[cfg(test)]
    pub(crate) fn dispatch_cohort_migration(
        &mut self, source: &str, destination: &str, cohort: &CohortId, members: u32,
        civilian_committed: u64,
    ) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        self.dispatch_migration(source, destination, Some(cohort), members, civilian_committed)
    }

    fn dispatch_migration(
        &mut self, source: &str, destination: &str, cohort: Option<&CohortId>, members: u32,
        protected: u64,
    ) -> io::Result<()> {
        self.book_migration_group(source, destination, cohort, members, protected, None)
    }

    fn book_migration_group(
        &mut self, source: &str, destination: &str, cohort: Option<&CohortId>, members: u32,
        protected: u64, selected: Option<[u64;5]>,
    ) -> io::Result<()> {
        if source == destination || self.migration.pending.contains_key(source) || members == 0
            || self.migration_available(source, cohort).saturating_sub(protected) < u64::from(members)
        {
            return Err(invalid("迁移批次超出可用背景人口，或该地区已有在途批次。"));
        }
        self.resume_migration_rail_fares(self.clock.snapshot().total_minutes)?;
        let from = self.migration_node(source)
            .ok_or_else(|| invalid("出发人口分区未绑定可用交通端点。"))?.to_owned();
        let to = self.migration_node(destination)
            .ok_or_else(|| invalid("到达人口分区未绑定可用交通端点。"))?.to_owned();
        let plan = self.transport.quote_service(&from, &to, ModeSet::ALL, members,
            self.clock.snapshot().total_minutes, Traffic::Migration)?;
        if self.administrative_market_book.is_none() { self.refresh_administrative_markets(); }
        let (mut funds, available) = self.migration_funding(source, destination, members, selected)?;
        let fare = plan.fare_centimes();
        if !(1..=crate::formal_ledger::MAX_AMOUNT).contains(&fare) { return Err(invalid("无有效客运报价。")); }
        let by_class = allocate_classes(fare as u64, funds.classes).map(|n| n as i64);
        if (0..5).any(|c| by_class[c] > available[c]) { return Err(invalid("迁出家庭现金不足以购买客票。")); }
        if funds.source_market != funds.destination_market {
            for (cash,cost) in funds.cash.iter_mut().zip(by_class) { *cash = (*cash - cost as f64).max(0.); }
        }
        survivor_finance::prepare_new_principal(&mut funds, members).map_err(invalid)?;
        if funds.ledger_backed {
            let current = self.migration_balances(&funds.source_market)?;
            let held = self.reserved_migration_cash(&funds.source_market);
            if (0..5).any(|c| current[c] - held[c] < by_class[c] as f64 + funds.cash[c]) {
                return Err(invalid("家庭现金不足以同时保留存款和购买客票。"));
            }
        }
        let carrier = plan.route().carrier_account_id.as_deref()
            .unwrap_or(crate::formal_ledger::TRANSPORT_ACCOUNT).to_owned();
        if carrier != crate::formal_ledger::TRANSPORT_ACCOUNT && !self.ledger.is_carrier_account(&carrier) {
            return Err(invalid("客运承运方无有效收款账户。"));
        }
        if funds.cash.iter().any(|&amount| amount > 0. && amount < 1.) {
            let from = self.migration_balances(&funds.source_market)?;
            let to = self.migration_balances(&funds.destination_market)?;
            if (0..5).any(|c| below_cash_resolution(funds.cash[c], from[c], to[c])) {
                return Err(invalid("目的地无法按预留份额接收迁移现金。"));
            }
        }
        // All fallible route/slot checks precede the money posting. Committing a
        // prepared reservation is infallible and consumes the same quoted seats.
        self.initialize_migration_accounts(&funds.source_market)?;
        self.initialize_migration_accounts(&funds.destination_market)?;
        let booking = self.transport.prepare_migration(plan)?;
        let ticket = PopulationTicket { booking: booking.id(), fare, by_class, carrier,
            segments: booking.plan().route().legs.iter().map(|l| l.segment_id.clone()).collect() };
        // Seal the actual post-fare principal, not a later rounded balance.
        // Build and validate all P1-14 state before posting any ticket payment.
        let original = MigrationOriginal::from_funds(&funds, members).map_err(invalid)?;
        let mut row = Migration {
            destination: destination.to_owned(), members, original: Some(original),
            cohort: cohort.cloned(), reservation: booking.id(), from, traversed: Vec::new(),
            funds: Some(funds), ticket: Some(ticket),
        };
        survivor_finance::initialize_survivor_hold(&mut row).map_err(invalid)?;
        let ticket = row.ticket.as_ref().expect("new paid migration");
        let funds = row.funds.as_ref().expect("funded before payment");
        let ids = std::array::from_fn::<_,5,_>(|c| ticket.receipt(c));
        let payers = std::array::from_fn::<_,5,_>(|c| household_account(&funds.source_market,c));
        let reference = ticket.reference();
        let legs = (0..5).filter(|&c| by_class[c] > 0).map(|c| crate::formal_ledger::PaymentLeg {
            id:&ids[c],from:&payers[c],to:&ticket.carrier,amount:by_class[c],kind:"transport_fare",reference:&reference,
        }).collect::<Vec<_>>();
        self.ledger.batch_payment(&format!("population-ticket:{}",ticket.booking), &legs,
            self.clock.snapshot().total_minutes, &BTreeMap::new())?;
        let reservation = booking.commit();
        if funds.ledger_backed {
            // Posted wallets (not accrued pay) own the cash. Mirror exactly
            // this fare debit; legacy decimal slots stay as-is.
            let node = self.macro_economy.local.get_mut(&funds.source_market).unwrap();
            for (account,spent) in node.class_accounts.as_mut().unwrap().iter_mut().zip(by_class) {
                account.cash -= spent as f64;
            }
            node.household_cash = node.class_accounts.unwrap().iter().map(|a| a.cash).sum();
        }
        self.migration.revision += 1;
        self.migration.pending.insert(source.to_owned(), row);
        self.settle_new_migration_rail_fares(source, reservation)
    }

    fn arrival_cash_mirrors(&self, source: &str, dest: &str, cash: [f64;5], ledger_backed: bool,
        other_inflight: [f64;5], minute: i64)
        -> io::Result<Option<([[f64;5];2], [f64;2])>> {
        let from = self.macro_economy.local.get(source)
            .ok_or_else(|| invalid("迁移源市场缺失。"))?;
        let to = self.macro_economy.local.get(dest)
            .ok_or_else(|| invalid("迁移目的市场缺失。"))?;
        let before = [from.class_accounts.ok_or_else(|| invalid("迁移源账户缺失。"))?.map(|a| a.cash),
            to.class_accounts.ok_or_else(|| invalid("迁移目的账户缺失。"))?.map(|a| a.cash)];
        if before.iter().flatten().chain([&from.household_cash, &to.household_cash])
            .any(|&n| !n.is_finite() || n < 0.) {
            return Err(invalid("迁移家庭账户余额无效。"));
        }
        // A completed trip is a population fact, not a successful savings
        // transfer. Prepare both mirrors without writing. If the reservation
        // cannot settle, leave the savings with their original households.
        let mut cash_mirrors = (|| {
            if source == dest || cash == [0.; 5] { return None; }
            let mut after = before;
            let mut residue = 0.;
            for (c, &reserved) in cash.iter().enumerate() {
                if reserved > before[0][c] + before[0][c].max(1.) * f64::EPSILON * 8.
                    || below_cash_resolution(reserved, before[0][c], before[1][c]) {
                    return None;
                }
                let (debit, credit, tail) = represented_migration_cash(before[0][c], before[1][c], reserved)?;
                after[0][c] = debit;
                after[1][c] = credit;
                residue += tail;
            }
            let totals = after.map(|class| class.iter().sum());
            for (i, node) in [from, to].into_iter().enumerate() {
                residue += household_transfer_residue(node.household_cash, totals[i], before[i], after[i])?;
            }
            // Never move less than the integer entitlement or leave a nonzero
            // difference between the mirrors. An unrepresentable pre-ledger
            // balance stays at its origin; it creates no fictional ledger debt.
            (residue == 0.).then_some((after, totals))
        })();
        let amounts = cash.map(|n| n as i64);
        if let (true, Some((after, _))) = (ledger_backed, &cash_mirrors) {
            let origin = self.ledger.household_wallets(source, minute)?;
            let destination = self.ledger.household_wallets(dest, minute)?;
            if (0..5).any(|c| amounts[c] > 0 && (amounts[c] > origin[c].available
                .saturating_sub(other_inflight[c].ceil() as i64)
                || after[0][c] < other_inflight[c]
                || amounts[c] > crate::formal_ledger::MAX_AMOUNT - destination[c].cash)) {
                cash_mirrors = None;
            }
        }
        Ok(cash_mirrors)
    }

    pub(super) fn settle_background_migrations(&mut self, minute: i64) -> io::Result<()> {
        self.resume_migration_rail_fares(minute)?;
        self.finish_extinct_transit(minute)?;
        let completed: Vec<_> = self.migration.pending.iter().filter_map(|(source, row)| {
            self.transport.completed(row.reservation).map(|_| source.clone())
        }).collect();
        if completed.is_empty() && (self.migration.landed_savings.is_empty() || minute % MINUTES_PER_DAY != 0) {
            return Ok(());
        }
        // The ledger's spendable balance excludes legal holds, but passenger
        // savings are reserved by the manifests. Price all arrivals against
        // the same starting holds, releasing each manifest only as it lands.
        let mut inflight = BTreeMap::<String,[f64;5]>::new();
        for funds in self.migration.pending.values().filter_map(|r| r.funds.as_ref()) {
            let held = inflight.entry(funds.source_market.clone()).or_default();
            for (sum, own) in held.iter_mut().zip(funds.cash) { *sum += own; }
        }
        self.retry_landed_savings(minute, &inflight)?;
        for source in completed {
            let row = &self.migration.pending[&source];
            let terminal=self.prepare_migration_terminal(&source,row,minute)?;
            let mut funds = row.funds.as_ref().ok_or_else(|| invalid("迁移现金记录缺失。"))?.clone();
            if !funds.valid(row.members) {
                return Err(invalid("迁移现金记录无效。"));
            }
            let held = inflight.get_mut(&funds.source_market).expect("pending source");
            survivor_finance::validate_survivors(row).map_err(invalid)?;
            if !funds.ledger_backed && funds.cash.iter().any(|p| p.fract() != 0.) {
                let backing = self.migration_balances(&funds.source_market)?;
                if (0..5).any(|c| held[c] > backing[c] + backing[c].max(1.) * f64::EPSILON * 8.) {
                    return Err(invalid("小数旧档预留本金超出原市场同类余额。"));
                }
            }
            for (sum, own) in held.iter_mut().zip(funds.cash) { *sum = (*sum - own).max(0.); }
            // An untouched pre-ledger slot may still be holding fractional
            // principal. Only the actual arrival releases its fractional tail;
            // the destination never receives a fraction or a made-up voucher.
            funds.cash = funds.cash.map(f64::floor);
            let cash_mirrors = self.arrival_cash_mirrors(&funds.source_market, &funds.destination_market,
                funds.cash, funds.ledger_backed, *held, minute)?;
            let amounts = funds.cash.map(|n| n as i64);
            let anchor=terminal.savings_booking();
            let payable=terminal.postable_principal()?;
            if payable != funds.ledger_backed.then_some(amounts).filter(|a| *a != [0;5]) {
                return Err(invalid("到站储蓄与原籍封存本金、原订及幸存阶层不符。"));
            }
            // Complete all checks before posting, committing census or installing an obligation.
            // A true pre-fare ledger reservation uses its observed original journey anchor;
            // an old mirror-only manifest never invents either a ticket or an unpaid ledger leg.
            let deferred=if let Some(due)=payable {
                if self.ledger.witnessed_savings(anchor)?.is_some() {
                    return Err(invalid("待迁原预约已经划过储蓄。"));
                }
                if cash_mirrors.is_none() {
                    let claim=self.migration.landed_savings.get(&funds.source_market).and_then(|r|r.get(&funds.destination_market));
                    if claim.is_some_and(|c|c.bookings.contains_key(&anchor)) {
                        return Err(invalid("同一迁移储蓄本金不能重复待划。"));
                    }
                    let mut sum=claim.map_or([0;5],|r|r.amounts);
                    for (n,add) in sum.iter_mut().zip(due) {
                        *n=n.checked_add(add).filter(|&v|v<=crate::formal_ledger::MAX_AMOUNT)
                            .ok_or_else(||invalid("到站储蓄市场对合计超限。"))?;
                    }
                    Some((sum,due))
                } else {None}
            } else {None};
            // The paid ticket already contains the five passenger classes.
            // Move trained members only from the salaried subgroup; clerks
            // are not automatically engineers. Keep the independent reading
            // marginal: only its guaranteed intersection can instruct.
            let moved_trades = row.ticket.is_some().then(|| {
                let pop=&self.population;
                let from=pop.market_classes(&source,pop.resident_pool(&source)?);
                let to=pop.market_classes(&row.destination,pop.resident_pool(&row.destination)?);
                if from.iter().zip(funds.classes).any(|(&n,m)| n<m) {return None;}
                let trained=pop.workforce_technicians(&source,from[2]);
                let trained_to=pop.workforce_technicians(&row.destination,to[2]);
                let travelling=allocate_classes(funds.classes[2],[trained,from[2]-trained,0,0,0])[0];
                let from=std::array::from_fn::<_,5,_>(|i|from[i]-funds.classes[i]);
                let to=std::array::from_fn::<_,5,_>(|i|to[i]+funds.classes[i]);
                Some((from,to,trained-travelling,trained_to+travelling,travelling,
                    pop.observed_literacy(&row.destination)[1]))
            }).flatten();
            if row.ticket.is_some() && moved_trades.is_none() {
                return Err(invalid("已购票迁移批次的实际阶类人数与原籍或目的地不符。"));
            }
            if self.migration_available(&source, row.cohort.as_ref()) < u64::from(row.members) {
                return Err(invalid("在途人口分组超过原居地可用人口。"));
            }
            let ledger = &mut self.ledger;
            self.population.transfer_arrival(&source, &row.destination, row.cohort.as_ref(),
                u64::from(row.members), minute, || {
                    if funds.ledger_backed && cash_mirrors.is_some() {
                        ledger.move_household_savings(&funds.source_market, &funds.destination_market,
                            anchor, minute, amounts)?;
                    }
                    Ok(())
                })?;
            if let Some((after, totals)) = cash_mirrors {
                for ((market, classes), total) in [&funds.source_market, &funds.destination_market]
                    .into_iter().zip(after).zip(totals)
                {
                    let node = self.macro_economy.local.get_mut(market).unwrap();
                    for (account, cash) in node.class_accounts.as_mut().unwrap().iter_mut().zip(classes) {
                        account.cash = cash;
                    }
                    node.household_cash = total;
                }
            }
            // Only distinct, physically arrived markets on actually booked rail or
            // sea tickets pass a municipal inspection workload. No route-wide broadcast.
            if funds.source_market != funds.destination_market
                && self.macro_economy.local[&funds.source_market].civic_health.under_notice()
                && row.ticket.as_ref().is_some_and(|t| t.segments.iter().any(|id|
                    self.transport.network().segment(id).is_some_and(|s|
                        matches!(s.mode, crate::transport::TransportMode::Rail | crate::transport::TransportMode::Shipping))))
            {
                self.macro_economy.local.get_mut(&funds.destination_market)
                    .expect("settled destination").civic_health.receive(row.members);
            }
            let mut teach=false;
            if let Some((from,to,remaining,resident,travelling,read_before))=moved_trades {
                if from.iter().any(|&n|n>0) {
                    self.population.set_market_classes(&source,from);
                    self.population.set_workforce_technicians(&source,remaining,from[2]);
                }
                self.population.set_market_classes(&row.destination,to);
                self.population.set_workforce_technicians(&row.destination,resident,to[2]);
                let readers=self.population.observed_literacy(&row.destination)[1]
                    .saturating_sub(read_before).min(u64::from(row.members));
                teach=funds.source_market!=funds.destination_market && travelling+readers>u64::from(row.members);
            }
            let family_stations = row.ticket.as_ref().and_then(|_| Some((
                self.migration_node(&source)?.to_owned(), self.migration_node(&row.destination)?.to_owned())));
            self.transport.finish(row.reservation);
            self.migration.revision += 1;
            self.migration.pending.remove(&source);
            self.record_migration_terminal(terminal);
            if let Some((sum,due))=deferred {
                let claim=self.migration.landed_savings.entry(funds.source_market.clone()).or_default()
                    .entry(funds.destination_market.clone()).or_default();
                claim.bookings.insert(anchor,due);
                claim.amounts=sum;
                claim.last_attempt_day=minute/MINUTES_PER_DAY;
            }
            if let Some((origin, destination)) = family_stations.filter(|_| funds.ledger_backed) {
                self.record_family_arrival(&funds, origin, destination, minute);
            }
            if teach {
                self.receive_workshop_technicians(&funds.source_market,&funds.destination_market);
            }
        }
        Ok(())
    }

    /// Set the current attendance/residence burden for a community under an
    /// actual government. Classification labels are the same opening/live
    /// culture and faith labels used by population, not passports or guesses.
    /// Calm is the default; no government starts with an invented restriction.
    pub fn set_migration_community_pressure(
        &mut self, government: &str, officer: &str, dimension: &str, label: &str, bp: u16,
    ) -> io::Result<()> {
        let label = label.trim().to_lowercase();
        if !self.government_signatory(government, officer)
            || !valid_community_pressure(dimension, &label, bp)
        {
            return Err(invalid("迁徙政策须由有实控的政府首长或代理人签署，群体与压力值须有效。"));
        }
        let book = &mut self.migration.community_pressure;
        if bp == 0 {
            if let Some(dimensions) = book.get_mut(government) {
                if let Some(rules) = dimensions.get_mut(dimension) {
                    rules.remove(&label);
                    if rules.is_empty() { dimensions.remove(dimension); }
                }
                if dimensions.is_empty() { book.remove(government); }
            }
        } else {
            book.entry(government.to_owned()).or_default()
                .entry(dimension.to_owned()).or_default().insert(label, bp);
        }
        Ok(())
    }

    fn migration_conditions(&self, pool: &str, inputs: &BTreeMap<String, crate::formal_macro::LocalInputs>) -> Option<MigrationConditions> {
        let book = self.administrative_market_book.as_ref()?;
        let center = book.pool_markets.get(pool)?;
        let market = self.macro_economy.local.get(center)?;
        let population = &book.nodes.get(center)?.population;
        // The manual/service household bucket tracks earned wages; do not
        // give a destination a pull signal because a few proprietors got rich.
        let wage = market.class_accounts.zip((population.classes[0] > 0).then_some(population.classes[0]))
            .map_or_else(|| market.income / population.residents.max(1) as f64,
                |(accounts, workers)| accounts[0].income / workers as f64)
            .max(0.);
        // Convert the cheapest available staple price per tonne to a real
        // one-kg daily benchmark. Unavailable food is a nutrition signal,
        // not an invented nominal price; a zero wage cannot buy a staple.
        let food_cost = crate::formal_livelihood::STAPLES.iter().filter_map(|good| {
            let row = market.goods.get(*good)?;
            (row.inventory >= 0.001).then_some(row.unit_price() / 1000.)
        }).min_by(f64::total_cmp);
        let food_burden = food_cost.filter(|_| wage > 0.).map(|cost| cost / wage);
        let portions = book.district_resident_portions(pool, center,
            self.population.resident_pool(pool)?, self.population.named_in_pool(pool));
        let mut government_residents = BTreeMap::<String, u64>::new();
        let mut contested = false;
        for (district, residents) in &portions {
            if let Some(row) = self.administration().get(*district) {
                contested |= row.contested;
                if let Some(owner) = &row.controlling_government_org_id {
                    *government_residents.entry(owner.clone()).or_default() += residents;
                }
            }
        }
        if portions.is_empty() {
            if let Some(row) = self.migration_node(pool)
                .and_then(|place| self.administrative_opening.station_district(self.transport.network(), place))
                .and_then(|district| self.administration().get(district)) {
                contested = row.contested;
                if let Some(owner) = &row.controlling_government_org_id {
                    government_residents.insert(owner.clone(), self.population.resident_pool(pool)?);
                }
            }
        }
        let government = government_residents.into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0))).map(|(owner, _)| owner);
        let employed_hours_share = inputs.get(center).and_then(|input|
            (input.hours.is_finite() && input.hours > 0. && market.worked_hours.is_finite())
                .then(|| (market.worked_hours / input.hours).clamp(0., 1.)));
        Some(MigrationConditions { nutrition: market.nutrition.clamp(0., 1.), wage, employed_hours_share,
            food_burden, contested, government })
    }

    fn migration_links(&self) -> BTreeMap<String, BTreeSet<String>> {
        let network = self.transport.network();
        // Sea and rail junctions may have no census owner. Trace through those
        // junctions until the next populated area, preserving direction. This
        // nominates destinations only: the actual passenger service still has
        // to quote every leg, charge the household and reserve physical seats.
        let mut next = BTreeMap::<&str, Vec<&str>>::new();
        let mut starts = BTreeMap::<&str, Vec<&str>>::new();
        for segment in network.segments() {
            if !network.availability(&segment.id).is_some_and(|a| a.open && a.capacity_units > 0) { continue; }
            for (from,to) in std::iter::once((&segment.from,&segment.to)).chain(
                segment.bidirectional.then_some((&segment.to,&segment.from))) {
                next.entry(from.as_str()).or_default().push(to);
                if let Some(root) = network.unit_at(from) {
                    starts.entry(root).or_default().push(to);
                }
            }
        }
        starts.into_iter().map(|(root, mut frontier)| {
            let mut reached = BTreeSet::new();
            let mut visited = BTreeSet::new();
            while let Some(node) = frontier.pop() {
                if !visited.insert(node) { continue; }
                if let Some(area) = network.unit_at(node) {
                    reached.insert(area.to_owned());
                } else if let Some(legs) = next.get(node) {
                    frontier.extend(legs.iter().copied());
                }
            }
            (root.to_owned(), reached)
        }).collect()
    }

    pub(super) fn prepare_migration_links(&mut self) {
        let revision = self.transport.network().availability_revision();
        if self.intraday.migration_links.as_ref().is_none_or(|(old, _)| *old != revision) {
            self.intraday.migration_links = Some((revision, self.migration_links()));
        }
    }

    pub(super) fn review_background_migration(&mut self, externally_managed: &BTreeMap<String, u64>,
        inputs: &BTreeMap<String, crate::formal_macro::LocalInputs>) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        self.resume_migration_rail_fares(now)?;
        let held: Vec<_> = self.migration.pending.iter().filter_map(|(source, row)| {
            let from = self.transport.held(row.reservation)?.to_owned();
            let to = self.migration_node(&row.destination)?.to_owned();
            Some((source.clone(), from, to))
        }).collect();
        for (source, from, to) in held {
            let row = self.migration.pending.get_mut(&source).expect("held migration exists");
            let passed: Vec<_> = self.transport.plan(row.reservation).expect("held reservation has a plan")
                .route().legs.iter().take(self.transport.completed_migration_legs(row.reservation).expect("held migration")).map(|leg| leg.segment_id.clone()).collect();
            let plan = if row.ticket.is_some() { self.transport.requote_held_migration(row.reservation, now) }
                else { self.transport.quote_service(&from, &to, ModeSet::ALL, row.contract_load(), now, Traffic::Migration) };
            let Ok(plan) = plan else { continue };
            if let Some(ticket) = &row.ticket {
                // A held passenger may board the same remaining contracted legs
                // without paying twice. An alternate carrier/itinerary is not
                // covered by that fare: wait for the paid corridor to reopen.
                if ticket.carrier != plan.route().carrier_account_id.as_deref().unwrap_or(crate::formal_ledger::TRANSPORT_ACCOUNT)
                    || !ticket.segments.iter().skip(row.traversed.len()+passed.len())
                    .eq(plan.route().legs.iter().map(|l| &l.segment_id)) { continue; }
            }
            if let Ok(reservation) = self.transport.rebook_held_migration(row.reservation,plan,!row.traversed.is_empty() || !passed.is_empty()) {
                row.reservation = reservation;
                row.from = from;
                row.traversed.extend(passed);
            }
        }

        let day = self.clock.current_day();
        self.prepare_migration_links();
        use rayon::prelude::*;
        let destinations = &self.intraday.migration_links.as_ref().expect("prepared routes").1;
        let roots = self.population.totals().keys().collect::<Vec<_>>();
        let units: BTreeMap<_, _> = roots.into_par_iter().map(|root| {
            (root.clone(), self.connected_migration_units(root))
        }).collect();
        // Booking changes cash and seats, but not these local conditions.
        // Compute once per pool instead of scanning stock and sovereignty for
        // each source/destination pair.
        let conditions: BTreeMap<_, _> = units.values().flatten().filter_map(|pool| {
            self.migration_conditions(pool, inputs).map(|current| (pool.as_str(), current))
        }).collect();
        let stations: BTreeMap<_, _> = units.values().flatten().filter_map(|p|
            self.migration_node(p).map(|station| (p.as_str(), station))).collect();
        let groups = destinations.iter().map(|(root, peers)| (root.clone(), peers.clone())).collect::<Vec<_>>();
        let ranked = groups.par_iter().map(|(source_root, neighbors)| {
            let mut targets = neighbors.clone();
            targets.insert(source_root.clone());
            let destinations: Vec<_> = targets.iter().filter_map(|root| units.get(root)).flatten().collect();
            units.get(source_root).into_iter().flatten().filter_map(|source| {
                let regular = review_slot(source, day, REVIEW_DAYS as u64);
                if (!regular && !review_slot(source, day, 7)) || self.migration.pending.contains_key(source) {
                    return None;
                }
                let origin = conditions.get(source.as_str())?;
                let hungry = displacement_review(origin.nutrition);
                let expensive = origin.food_burden.is_some_and(|burden| burden >= FOOD_BURDEN_LIMIT);
                let composition = if self.migration.community_pressure.is_empty() { None }
                    else { self.population.migration_community_counts(source) };
                let pressure = |market: &MigrationConditions| -> i32 {
                    let Some((count, groups)) = composition.as_ref() else { return 0; };
                    let Some(policy) = market.government.as_ref()
                        .and_then(|gov| self.migration.community_pressure.get(gov)) else { return 0; };
                    // Separate marginals cannot establish who belongs to both
                    // affected categories; use the greater pressure, not their sum.
                    ["culture", "religion"].into_iter().map(|key| {
                        let affected: u128 = policy.get(key).into_iter().flat_map(BTreeMap::iter)
                            .map(|(label, bp)| u128::from(groups[key].get(label).copied().unwrap_or(0)) * u128::from(*bp))
                            .sum();
                        (affected / u128::from(*count)).min(10_000) as i32
                    }).max().unwrap_or(0)
                };
                let local_pressure = pressure(origin);
                let displaced = origin.contested || hungry || expensive || local_pressure >= COMMUNITY_PRESSURE_TRIGGER;
                if !regular && !displaced { return None; }
                let source_station = stations.get(source.as_str());
                let mut targets: Vec<_> = destinations.iter().copied().filter_map(|target| {
                    if stations.get(target.as_str()) == source_station { return None; }
                    let current = conditions.get(target.as_str())?;
                    if current.contested { return None; }
                    let employment_gain = origin.employed_hours_share.zip(current.employed_hours_share)
                        .map_or(0., |(from, to)| to - from);
                    // A better-utilised paid labour market is a pull even at
                    // equal wages; unmeasured labour or unpaid jobs are not.
                    let jobs_pull = employment_gain > 0. && current.wage > 0.
                        && current.wage >= origin.wage && current.nutrition >= origin.nutrition;
                    let wage_pull = current.wage > origin.wage * 1.25
                        && current.nutrition >= origin.nutrition - 0.05;
                    let hunger_pull = hungry && current.nutrition > origin.nutrition + 0.1;
                    let food_savings = origin.food_burden.zip(current.food_burden).map_or(0., |(before, after)|
                        relative_improvement(after, before));
                    let prices_pull = expensive && food_savings >= 0.2
                        && current.nutrition >= origin.nutrition - 0.05;
                    let policy_change = local_pressure - pressure(current);
                    let policy_pull = policy_change >= COMMUNITY_PRESSURE_TRIGGER;
                    if !(origin.contested || hunger_pull || prices_pull || policy_pull || regular && (wage_pull || jobs_pull)) {
                        return None;
                    }
                    let score = current.nutrition - origin.nutrition
                        + 0.5 * relative_improvement(origin.wage, current.wage)
                        + 0.5 * food_savings + employment_gain + f64::from(policy_change) / 10_000.;
                    Some((score, target))
                }).collect();
                targets.sort_by(|a,b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
                let mut seen_stations = BTreeSet::new();
                let targets: Vec<_> = targets.into_iter().map(|(_,target)| target).filter(|t| seen_stations.insert(stations.get(t.as_str()))).collect();
                if targets.is_empty() { return None; }
                Some((source, targets, displaced))
            }).collect::<Vec<_>>()
        }).collect::<Vec<_>>();
        // A whole review shares the same settled population. Index it once so
        // penniless groups do not run fare queries for every distant candidate.
        let mut headcounts = BTreeMap::<String,[u64;5]>::new();
        if let Some(book) = &self.administrative_market_book {
            for (pool,_) in self.population.resident_pools() {
                if let Some(market) = book.settlement_market(pool) {
                    let counts = headcounts.entry(market.clone()).or_default();
                    for (sum,count) in counts.iter_mut().zip(self.migration_pool_classes(pool)) { *sum += count; }
                }
            }
        }
        for funds in self.migration.pending.values().filter_map(|r|r.funds.as_ref())
            .filter(|f|f.source_market != f.destination_market) {
            if let Some(counts) = headcounts.get_mut(&funds.source_market) {
                for (n,leaving) in counts.iter_mut().zip(funds.classes) { *n = n.saturating_sub(leaving); }
            }
        }
        for ((source_root, _), rows) in groups.into_iter().zip(ranked) {
            for (source, targets, displaced) in rows {
                let Ok(market) = self.migration_market(source) else {continue;};
                let Some(counts) = headcounts.get_mut(&market) else {continue;};
                let Ok(wallets) = self.ledger.household_wallets(&market, now) else {continue;};
                let reserved = self.reserved_migration_cash(&market);
                // All physical passenger legs cost at least one minor unit per
                // person. If nobody in the pool has even that much, stay home.
                let pool_classes = self.migration_pool_classes(source);
                let cash_per_resident: [i64;5] = std::array::from_fn(|c| {
                    let available = wallets[c].available.saturating_sub(reserved[c].ceil() as i64).max(0);
                    if counts[c] == 0 { 0 } else { (i128::from(available) / i128::from(counts[c])) as i64 }
                });
                if (0..5).all(|c| pool_classes[c]==0 || cash_per_resident[c] < 1) { continue; }
                // The cohort and the physical departure, not a worldwide
                // fixed quota per review, bound a group's size.
                // A root-level external responsibility has no leaf breakdown. Preserve it in
                // each candidate pool so a dispatch cannot draw residents assigned to it.
                let managed = externally_managed.get(&source_root).copied().unwrap_or(0)
                    .max(externally_managed.get(source).copied().unwrap_or(0));
                let available = self.migration_available(source, None).saturating_sub(managed);
                let members = u32::try_from(available).unwrap_or(u32::MAX);
                if members == 0 && managed == 0 {
                    let now = self.clock;
                    let candidates: Vec<_> = self.population.cohorts_in(source).filter_map(|(id, definition, _)| {
                        let available = self.migration_available(source, Some(id));
                        ((displaced || definition.age_bounds(now).is_some_and(|(min, _)| min >= 18))
                            && available > 0).then_some((id.clone(), available))
                    }).collect();
                    if let Some(index) = (self.clock.current_day() / REVIEW_DAYS).checked_rem(candidates.len() as i64) {
                        let (cohort, available) = &candidates[index as usize];
                        let members = u32::try_from(*available).unwrap_or(u32::MAX);
                        self.try_economic_migration(source, &targets, Some(cohort), members, 0, counts, &cash_per_resident)?;
                    }
                    continue;
                }
                if members == 0 { continue; }
                self.try_economic_migration(source, &targets, None, members, managed, counts, &cash_per_resident)?;
            }
        }
        Ok(())
    }

    // A small service may have seats for only part of a displaced household group.
    fn try_economic_migration(&mut self, source: &str, targets: &[&String], cohort: Option<&CohortId>, members: u32, protected: u64, counts: &mut [u64;5], cash_per_resident: &[i64;5]) -> io::Result<()> {
        for target in targets {
            // Quote one seat first. Every leg must be able to carry the batch.
            let Some((from,to)) = self.migration_node(source).zip(self.migration_node(target)).map(|(a,b)| (a.to_owned(),b.to_owned())) else { continue };
            let Ok(plan) = self.transport.quote_service(&from,&to,ModeSet::ALL,1,self.clock.snapshot().total_minutes,Traffic::Migration) else { continue };
            let seats = self.transport.route_load_limit(plan.route(), Traffic::Migration);
            let group = members.min(seats);
            if group == 0 { continue; }
            // Neighbouring households need not travel as one fare-guarantee
            // syndicate. Keep only paying members of this actual source batch;
            // never use the rest of a class's money to sponsor those leaving.
            let mut classes = allocate_classes(u64::from(group), self.migration_pool_classes(source));
            let base = i64::try_from(plan.route().cost_units).unwrap_or(i64::MAX);
            for (c, n) in classes.iter_mut().enumerate() {
                if cash_per_resident[c] < base { *n = 0; }
            }
            let mut paying = classes.iter().sum::<u64>() as u32;
            if paying == 0 { continue; }
            // A loaded departure can carry a queue surcharge. Narrow at most
            // five times (one class removed each time), without posting a fare
            // until an exact seated plan and every actual wallet can cover it.
            let booking = loop {
                let Ok(quote) = self.transport.quote_service(&from, &to, ModeSet::ALL, paying,
                    self.clock.snapshot().total_minutes, Traffic::Migration) else { break None; };
                let fare = quote.fare_centimes();
                if fare <= 0 { break None; }
                let costs = allocate_classes(fare as u64, classes);
                let before = paying;
                for c in 0..5 {
                    let cover = i128::from(cash_per_resident[c]) * i128::from(classes[c]);
                    if i128::from(costs[c]) > cover {
                        paying -= classes[c] as u32;
                        classes[c] = 0;
                    }
                }
                if paying == 0 { break None; }
                if paying == before {
                    let result = self.book_migration_group(source,target,cohort,paying,protected,Some(classes));
                    // No seat/insufficient fare is an ordinary failed offer.
                    // A failure *after* purchase is not; stop this close.
                    if result.is_err() && !self.migration.rail_fares_due.is_empty() { return result; }
                    break result.ok();
                }
            };
            if booking.is_some() {
                if let Some(funds) = &self.migration.pending[source].funds {
                    if funds.source_market != funds.destination_market {
                        for (n,leaving) in counts.iter_mut().zip(funds.classes) { *n=n.saturating_sub(leaving); }
                    }
                }
                return Ok(());
            }
        }
        Ok(())
    }

    pub(super) fn validate_migrations(&self, reservations: &mut BTreeSet<u64>) -> bool {
        let network = self.transport.network();
        let mut ticket_ids = BTreeSet::new();
        self.valid_migration_rail_fares() && self.valid_migration_terminals(reservations)
            && self.validate_landed_principal().is_ok() && self.valid_family_links() && self.migration.community_pressure.iter().all(|(government, rule)| {
            self.political_organization(government).is_some() && !rule.is_empty() &&
                rule.iter().all(|(dimension, labels)| !labels.is_empty() && labels.iter().all(|(label, &bp)|
                    bp > 0 && valid_community_pressure(dimension, label, bp)))
        }) && self.migration.pending.iter().all(|(source, row)| {
            let traversed = self.migration_node(source).and_then(|origin| {
                row.traversed.iter().try_fold(origin, |station, id| {
                    let segment = network.segment(id)?;
                    if segment.from == station { Some(segment.to.as_str()) }
                    else if segment.bidirectional && segment.to == station { Some(segment.from.as_str()) }
                    else { None }
                })
            });
            source != &row.destination && traversed == Some(row.from.as_str())
                && survivor_finance::validate_survivors(row).is_ok()
                && row.members > 0
                && self.transport.valid_migration_owner(row.reservation, row.ticket.as_ref().map(|t| t.booking), !row.traversed.is_empty())
                && self.migration_available(source, row.cohort.as_ref()) >= u64::from(row.members)
                && reservations.insert(row.reservation)
                && self.transport.traffic(row.reservation) == Some(Traffic::Migration)
                && self.transport.completed(row.reservation).is_none()
                && self.transport.plan(row.reservation).is_some_and(|plan| {
                    let valid_ticket = match &row.ticket {
                        None => !self.ledger.has_payment_batch(&format!("population-ticket:{}",row.reservation)),
                        Some(t) => row.original_funds().is_some_and(|f| t.verified_paid_minute(
                            self, &f, row.reservation, self.clock.snapshot().total_minutes).is_some()
                            && t.by_class == allocate_classes(t.fare as u64, f.classes).map(|n| n as i64))
                            && ticket_ids.insert(t.booking) && t.booking <= row.reservation
                            && (t.booking!=row.reservation || plan.fare_centimes()==t.fare)
                            && t.carrier == plan.route().carrier_account_id.as_deref().unwrap_or(crate::formal_ledger::TRANSPORT_ACCOUNT)
                            && t.segments.iter().eq(row.traversed.iter().chain(plan.route().legs.iter().map(|leg| &leg.segment_id))),
                    };
                    valid_ticket && plan.load_units() == row.contract_load() && plan.route().from == row.from
                        && Some(plan.route().to.as_str()) == self.migration_node(&row.destination)
                })
        })
    }
}

// A paid-success regression needs funded families, rather than relying on an
// unrelated opening's wealth distribution. Opening vouchers are test fixtures
// only. The actual purchase below always traverses the ordinary ledger.
#[cfg(test)]
impl InitialWorld {
    pub(super) fn fund_test_migration(&mut self, source: &str, destination: &str, members:u32) {
        if self.administrative_market_book.is_none() { self.refresh_administrative_markets(); }
        let market=self.migration_market(source).unwrap();
        let from=self.migration_node(source).unwrap().to_owned();
        let to=self.migration_node(destination).unwrap().to_owned();
        let now=self.clock.snapshot().total_minutes;
        let plan=self.transport.quote_service(&from,&to,ModeSet::ALL,members,now,Traffic::Migration).unwrap();
        let per_head=(plan.fare_centimes()+i64::from(members)-1)/i64::from(members)+4;
        let counts=self.migration_market_classes(&market);
        if self.ledger.default_account(&format!("cohort:producers:{market}:0")).is_none() {
            self.ledger.open_household_accounts(&market,[0;5]).unwrap();
        }
        let wallets=self.ledger.household_wallets(&market,now).unwrap();
        for c in 0..5 {
            let grant=(per_head*i64::try_from(counts[c]).unwrap()-wallets[c].available).max(0);
            if grant>0 {
                self.ledger.issue_currency(&format!("fixture:passengers:{market}:{c}"), &household_account(&market,c),grant,now).unwrap();
            }
        }
        let wallets=self.ledger.household_wallets(&market,now).unwrap();
        self.initialize_migration_accounts(&market).unwrap();
        let node=self.macro_economy.local.get_mut(&market).unwrap();
        for (a,w) in node.class_accounts.as_mut().unwrap().iter_mut().zip(wallets) {
            a.cash=w.cash as f64;
            a.unpaid_income=Some(0.);
        }
        node.household_cash=wallets.iter().map(|w| w.cash as f64).sum();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "administrative_region:france_arrondissement_751";
    const DESTINATION: &str = "us_city_new_york_new_york";

    fn cash_fixture() -> (WorldBootstrap, InitialWorld, String, String, CohortId) {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        world.refresh_administrative_markets();
        let source = world.migration_market(SOURCE).unwrap();
        let destination = world.migration_market(DESTINATION).unwrap();
        assert_ne!(source, destination);
        world.initialize_migration_accounts(&source).unwrap();
        world.initialize_migration_accounts(&destination).unwrap();
        // Fixed balances, independent of the production population-share helper.
        // Allocation is tested separately with the 100-resident fixture below.
        let node = world.macro_economy.local.get_mut(&source).unwrap();
        for (account, cash) in node.class_accounts.as_mut().unwrap().iter_mut().zip([1000., 0., 0., 0., 0.]) {
            account.cash = cash;
        }
        node.household_cash = 1000.;
        let node = world.macro_economy.local.get_mut(&destination).unwrap();
        for (i, account) in node.class_accounts.as_mut().unwrap().iter_mut().enumerate() {
            account.cash = if i == 0 { 200. } else { 0. };
        }
        node.household_cash = 200.;
        let cohort = world.population.cohorts_in(SOURCE).find(|(_, _, n)| *n >= 3).unwrap().0.clone();
        (bootstrap, world, source, destination, cohort)
    }

    // A real, accepted UK host opening. Leave the historical old-wallet fixture
    // and its independent opening regression untouched; the paid-ticket tests
    // use the ledger-backed liveness route rather than old float-only balances.
    fn paid_ticket_world() -> (WorldBootstrap, InitialWorld, String, CohortId) {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("british_isles_1900").unwrap();
        world.refresh_administrative_markets();
        let source = world.migration_market(SOURCE).unwrap();
        assert_ne!(source, world.migration_market(DESTINATION).unwrap());
        let cohort = world.population.cohorts_in(SOURCE).find(|(_, _, n)| *n >= 3).unwrap().0.clone();
        (bootstrap, world, source, cohort)
    }

    #[test]
    fn population_ticket_paid_distance_and_carrier_restore_no_replay() {
        let (bootstrap,mut w,source,cohort)=paid_ticket_world();
        w.fund_test_migration(SOURCE,DESTINATION,3);
        let (from,to)=(w.migration_node(SOURCE).unwrap().to_owned(),w.migration_node(DESTINATION).unwrap().to_owned());
        let expected=w.transport.quote_service(&from,&to,
            ModeSet::ALL,3,0,Traffic::Migration).unwrap();
        let before=w.ledger.household_wallets(&source,0).unwrap().map(|x|x.cash);
        let carrier=crate::formal_ledger::TRANSPORT_ACCOUNT;
        let before_carrier=w.ledger.default_account("service:formal_transport").unwrap().cash;
        let people=w.population.resident_pool(SOURCE);
        w.dispatch_cohort_migration(SOURCE,DESTINATION,&cohort,3,0).unwrap();
        let row=&w.migration.pending[SOURCE]; let ticket=row.ticket.as_ref().unwrap().clone();
        assert_eq!(ticket.fare,expected.fare_centimes());
        assert!(expected.arrival_minute()>0 && !expected.route().legs.is_empty());
        assert_eq!(row.reservation,ticket.booking);
        assert_eq!(ticket.carrier,carrier);
        assert_eq!(ticket.by_class.iter().sum::<i64>(),ticket.fare);
        let after=w.ledger.household_wallets(&source,0).unwrap().map(|x|x.cash);
        for i in 0..5 {assert_eq!(before[i]-after[i],ticket.by_class[i]);}
        assert_eq!(w.ledger.default_account("service:formal_transport").unwrap().cash-before_carrier,ticket.fare);
        assert_eq!(w.population.resident_pool(SOURCE),people);
        assert!(w.dispatch_cohort_migration(SOURCE,DESTINATION,&cohort,3,0).is_err());
        let mut saved=w.snapshot();
        let mut restored=bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
        assert_eq!(restored.ledger.household_wallets(&source,0).unwrap().map(|x|x.cash),after);
        assert_eq!(restored.migration.pending[SOURCE].ticket.as_ref(),Some(&ticket));
        let mut stripped=saved.clone();
        stripped["migration"]["pending"][SOURCE].as_object_mut().unwrap().remove("ticket");
        assert!(bootstrap.restore_native(serde_json::from_value(stripped).unwrap()).is_err());
        saved["migration"]["pending"][SOURCE]["ticket"]["fare"]=(ticket.fare+1).into();
        assert!(bootstrap.restore_native(serde_json::from_value(saved).unwrap()).is_err());
        let arrival=expected.arrival_minute();
        restored.clock.advance_minutes(arrival).unwrap();
        restored.transport.advance(arrival);
        restored.settle_background_migrations(arrival).unwrap();
        assert_eq!(restored.population.resident_pool(SOURCE),people.map(|n|n-3));
        assert_eq!(restored.ledger.default_account("service:formal_transport").unwrap().cash,before_carrier+ticket.fare);
        let (cash,issued)=restored.ledger.cash_conservation(); assert_eq!(cash,issued);
    }

    #[test]
    fn population_ticket_no_cash_or_blockade_leaves_cash_people_and_seats_unchanged() {
        let (_,mut w,source,cohort)=paid_ticket_world();
        let now=w.clock.snapshot().total_minutes;
        for (i,wallet) in w.ledger.household_wallets(&source,now).unwrap().into_iter().enumerate() {
            if wallet.available>0 {
                w.ledger.transfer(&format!("fixture:spent:{i}"),&household_account(&source,i),
                    crate::formal_ledger::SOURCE,wallet.available,now,"purchase","opening-goods").unwrap();
            }
        }
        let slots=serde_json::to_vec(w.transport.state()).unwrap();
        let people=w.population.resident_pool(SOURCE);
        assert!(w.dispatch_cohort_migration(SOURCE,DESTINATION,&cohort,3,0).unwrap_err().to_string().contains("现金不足"));
        assert_eq!(serde_json::to_vec(w.transport.state()).unwrap(),slots);
        assert_eq!(w.population.resident_pool(SOURCE),people);
        assert!(w.migration.pending.is_empty());
        w.fund_test_migration(SOURCE,DESTINATION,3);
        let origin=w.migration_node(SOURCE).unwrap().to_owned();
        let edges=w.transport.network().segments().filter(|s|s.from==origin||s.to==origin).map(|s|s.id.clone()).collect::<Vec<_>>();
        assert!(!edges.is_empty());
        for edge in edges {w.close_transport_segment(&edge,true).unwrap();}
        let wallets=w.ledger.household_wallets(&source,now).unwrap().map(|x|x.cash);
        let slots=serde_json::to_vec(w.transport.state()).unwrap();
        assert!(w.dispatch_cohort_migration(SOURCE,DESTINATION,&cohort,3,0).is_err());
        assert_eq!(serde_json::to_vec(w.transport.state()).unwrap(),slots);
        assert_eq!(w.ledger.household_wallets(&source,now).unwrap().map(|x|x.cash),wallets);
        assert_eq!(w.population.resident_pool(SOURCE),people);
        assert!(w.migration.pending.is_empty());
    }

    #[test]
    fn population_ticket_shares_passenger_seats_and_obeys_winter_ice() {
        let bootstrap=WorldBootstrap::load().unwrap();
        let mut ops=crate::transport::operations::Operations::restore(bootstrap.sources(),0,Default::default()).unwrap();
        let e=ops.network().segment("river:volga_caspian:0").unwrap().clone();
        assert!(!ops.network().availability(&e.id).unwrap().open);
        let modes=ModeSet::only(e.mode);
        assert!(ops.quote_service(&e.from,&e.to,modes,1,0,Traffic::Migration).is_err());
        let summer=182*MINUTES_PER_DAY;
        ops.advance(summer);
        let seats=ops.service_capacity(&e.id,&e.from).unwrap().seat_limit;
        assert!(seats>0 && ops.network().availability(&e.id).unwrap().open);
        let first=ops.quote_service(&e.from,&e.to,modes,seats,summer,Traffic::Passenger).unwrap();
        let first_end=first.arrival_minute();
        assert_eq!(first.route().legs.len(),1);
        ops.reserve(first).unwrap();
        if let Ok(queued)=ops.quote_service(&e.from,&e.to,modes,1,summer,Traffic::Migration) {
            assert!(queued.first_departure_minute()>=first_end);
        } else {
            ops.advance(first_end);
            assert!(ops.quote_service(&e.from,&e.to,modes,1,first_end,Traffic::Migration).is_ok());
        }
    }

    fn legacy_manifest(world: &mut InitialWorld, cohort: &CohortId) {
        let from=world.migration_node(SOURCE).unwrap().to_owned();
        let to=world.migration_node(DESTINATION).unwrap().to_owned();
        let plan=world.transport.quote_service(&from,&to,ModeSet::ALL,3,0,Traffic::Migration).unwrap();
        let reservation=world.transport.reserve_migration(plan).unwrap();
        let funds=world.prepare_migration_funds(SOURCE,DESTINATION,3).unwrap();
        world.migration.pending.insert(SOURCE.into(), Migration { destination:DESTINATION.into(),
            members:3,original:None,cohort:Some(cohort.clone()),reservation,from,traversed:vec![],funds:Some(funds),ticket:None });
    }

    // Encode a real pre-fare slot. Dropping a receipt from a stamped slot
    // must never be mistaken for a legitimate historical no-ticket fixture.
    fn old_cash_slot(world: &InitialWorld) -> serde_json::Value {
        let mut old = world.snapshot();
        old.as_object_mut().unwrap().remove("p114_committed_day");
        old.as_object_mut().unwrap().remove("p114_savings_version");
        for r in old["migration"]["pending"].as_object_mut().unwrap().values_mut() {
            if let Some(funds) = r.get_mut("funds").and_then(serde_json::Value::as_object_mut) {
                if funds.get("ledger_backed").and_then(serde_json::Value::as_bool) == Some(false) {
                    funds.remove("ledger_backed");
                }
            }
        }
        let ops = old["transport"].as_object_mut().unwrap();
        for field in ["migration_journey_version", "migration_audit_from", "migration_legacy_paid"] { ops.remove(field); }
        for reservation in ops.get_mut("reservations").unwrap().as_object_mut().unwrap().values_mut() {
            let fields = reservation.as_object_mut().unwrap();
            fields.remove("journey");
            fields.remove("migration_instant_hold");
            fields.remove("migration_rail_book");
        }
        old
    }

    // These precision fixtures deliberately use balances outside the whole save
    // admission domain. Use production legacy admission for the journey only.
    fn admit_old_cash_fixture(bootstrap: &WorldBootstrap, world: &mut InitialWorld) {
        let old = old_cash_slot(world);
        world.transport = Operations::restore(bootstrap.sources(), world.clock.snapshot().total_minutes,
            serde_json::from_value(old["transport"].clone()).unwrap()).unwrap();
        world.bind_p114_transport_legacy(false).unwrap();
        world.restore_migration_rail_books().unwrap();
        world.prepare_p114_migration_restore(false).unwrap();
    }

    fn set_fixed_cash_manifest(world: &mut InitialWorld) {
        // Explicit passenger manifest: three manual workers carry 100 centimes
        // each. Do not derive its cash or expected transfer from production math.
        let funds = world.migration.pending.get_mut(SOURCE).unwrap().funds.as_mut().unwrap();
        funds.classes = [3, 0, 0, 0, 0];
        funds.cash = [300., 0., 0., 0., 0.];
    }

    fn close(actual: f64, expected: f64) { assert!((actual - expected).abs() < 1e-6, "{actual} != {expected}"); }

    #[test]
    fn migration_cash_survives_a_native_slot_and_arrives_exactly_once() {
        let (bootstrap, mut world, source, destination, cohort) = cash_fixture();
        let before_source = world.macro_economy.local[&source].household_cash;
        let before_people = world.population.resident_pool(SOURCE).unwrap();
        legacy_manifest(&mut world, &cohort);
        set_fixed_cash_manifest(&mut world);
        close(world.macro_economy.local[&source].household_cash, before_source);
        close(world.reserved_migration_cash(&source).iter().sum(), 300.);
        let funds = world.migration.pending[SOURCE].funds.clone();
        let mut world = bootstrap.restore_native(serde_json::from_value(old_cash_slot(&world)).unwrap()).unwrap();
        assert_eq!(world.migration.pending[SOURCE].funds, funds);
        let arrival = world.background_migration(SOURCE).unwrap().arrival_minute;
        world.clock.advance_minutes(arrival).unwrap();
        world.transport.advance(arrival);
        world.settle_background_migrations(arrival).unwrap();
        close(world.macro_economy.local[&source].household_cash, 700.);
        close(world.macro_economy.local[&destination].household_cash, 500.);
        close(world.macro_economy.local[&source].household_cash + world.macro_economy.local[&destination].household_cash,
            1200.);
        assert_eq!(world.population.resident_pool(SOURCE), Some(before_people - 3));
        assert_eq!(world.reserved_migration_cash(&source), [0.; 5]);
        world.settle_background_migrations(arrival).unwrap();
        close(world.macro_economy.local[&destination].household_cash, 500.);
    }

    #[test]
    fn legacy_migration_freezes_saved_cash_without_minting_an_endowment() {
        let (bootstrap, mut world, source, destination, cohort) = cash_fixture();
        let node = world.macro_economy.local.get_mut(&source).unwrap();
        for account in node.class_accounts.as_mut().unwrap() { account.cash = 0.; }
        node.household_cash = 0.;
        legacy_manifest(&mut world, &cohort);
        let mut saved = old_cash_slot(&world);
        saved["migration"]["pending"][SOURCE].as_object_mut().unwrap().remove("funds");
        let restored = bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
        close(restored.macro_economy.local[&source].household_cash, 0.);
        close(restored.macro_economy.local[&destination].household_cash, 200.);
        assert_eq!(restored.reserved_migration_cash(&source), [0.; 5]);
    }

    #[test]
    fn migration_savings_belong_to_anonymous_households_not_named_residents() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("country_fra").unwrap();
        let source = world.migration_market(SOURCE).unwrap();
        let destination = world.migration_market(DESTINATION).unwrap();
        world.population = Population::initialize(BTreeMap::from([("source".into(), 100), ("destination".into(), 0)]));
        for i in 0..20 { world.population.claim(&format!("person:fixture:named:{i}"), "source").unwrap(); }
        assert_eq!(world.migration_pool_classes("source"), [30, 40, 8, 2, 0]);
        let book = world.administrative_market_book.as_mut().unwrap();
        book.pool_markets = BTreeMap::from([("source".into(), source.clone()), ("destination".into(), destination.clone())]);
        world.initialize_migration_accounts(&source).unwrap();
        world.initialize_migration_accounts(&destination).unwrap();
        let node = world.macro_economy.local.get_mut(&source).unwrap();
        // The 30/40/8/2 anonymous residents own respectively 100/200/300/400
        // centimes each. Named residents have separate personal ledgers.
        for (account, cash) in node.class_accounts.as_mut().unwrap().iter_mut().zip([3000., 8000., 2400., 800., 0.]) { account.cash = cash; }
        node.household_cash = 14200.;
        let partial = world.prepare_migration_funds("source", "destination", 8).unwrap();
        assert_eq!(partial.classes, [3, 4, 1, 0, 0]);
        assert_eq!(partial.cash, [300., 800., 300., 0., 0.]);
        let funds = world.prepare_migration_funds("source", "destination", 80).unwrap();
        assert_eq!(funds.classes, [30, 40, 8, 2, 0]);
        assert_eq!(funds.cash, [3000., 8000., 2400., 800., 0.]);
    }

    #[test]
    fn migration_cash_representation_preserves_fractional_balances() {
        assert_eq!(represented_migration_cash(1000.25, 200.125, 100.125), Some((900.125, 300.25, 0.)));
        let (source, destination, residue) = represented_migration_cash(1000.25, 100_000_000_000.125, 0.1).unwrap();
        // The shared binary grid permits 0.0999908447265625 centimes. Preserve
        // the existing quarter/eighth-centime balances; do not round to cents.
        assert_eq!(source, 1000.1500091552734375);
        assert_eq!(destination, 100_000_000_000.2249908447265625);
        assert!(residue < 0.00001);
        // A naive subtraction of the two large balances would hide this lost 1.
        assert!(represented_migration_cash(1e20, 1., 1e20).is_none());
    }

    #[test]
    fn migration_lands_once_with_unrepresentable_subcentime_savings_left_at_origin() {
        let (bootstrap, mut world, source, destination, cohort) = cash_fixture();
        let set_cash = |w: &mut InitialWorld, market: &str, cash: f64| {
            let node = w.macro_economy.local.get_mut(market).unwrap();
            node.class_accounts.as_mut().unwrap()[0].cash = cash;
            node.household_cash = cash;
        };
        legacy_manifest(&mut world, &cohort);
        set_fixed_cash_manifest(&mut world);
        let reserved = 3.137196237321335e-11;
        world.migration.pending.get_mut(SOURCE).unwrap().funds.as_mut().unwrap().cash[0] = reserved;
        set_cash(&mut world, &source, 0.6180834633705672);
        set_cash(&mut world, &destination, 700092.5405911187);
        let reservation = world.migration.pending[SOURCE].reservation;
        let arrival = world.background_migration(SOURCE).unwrap().arrival_minute;
        let people = [SOURCE, DESTINATION].map(|pool| world.population.resident_pool(pool));
        assert!(below_cash_resolution(reserved, 0.6180834633705672, 700092.5405911187));
        assert!(!below_cash_resolution(reserved, 0.6180834633705672, 100.));
        let mut world = bootstrap.restore_native(serde_json::from_value(old_cash_slot(&world)).unwrap()).unwrap();
        world.clock.advance_minutes(arrival).unwrap();
        world.transport.advance(arrival);
        world.settle_background_migrations(arrival).unwrap();
        let arrived = [people[0].map(|n| n - 3), people[1].map(|n| n + 3)];
        assert_eq!([SOURCE, DESTINATION].map(|p| world.population.resident_pool(p)), arrived);
        world.settle_background_migrations(arrival).unwrap();
        assert_eq!([SOURCE, DESTINATION].map(|p| world.population.resident_pool(p)), arrived);
        assert_eq!(world.macro_economy.local[&source].household_cash, 0.6180834633705672);
        assert_eq!(world.macro_economy.local[&destination].household_cash, 700092.5405911187);
        assert!(!world.migration.pending.contains_key(SOURCE));
        assert!(world.transport.plan(reservation).is_none());
        assert_eq!(world.reserved_migration_cash(&source), [0.; 5]);
    }

    #[test]
    fn migration_arrival_does_not_round_away_household_cash() {
        let (bootstrap, mut world, source, destination, cohort) = cash_fixture();
        legacy_manifest(&mut world, &cohort);
        set_fixed_cash_manifest(&mut world);
        world.migration.pending.get_mut(SOURCE).unwrap().funds.as_mut().unwrap().cash[0] = 1.;
        // All balances are below MAX_AMOUNT. At 2^52, ties round to even:
        // 1.5 + H = H + 2. An exact one-cent class transfer gives 0.5 and 2.5,
        // whose rebuilt totals are H and H + 2: the two summaries lose 2 cents.
        for market in [&source, &destination] {
            let node = world.macro_economy.local.get_mut(market).unwrap();
            for (account, cash) in node.class_accounts.as_mut().unwrap().iter_mut()
                .zip([1.5, 4_503_599_627_370_496., 0., 0., 0.]) { account.cash = cash; }
            node.household_cash = 4_503_599_627_370_498.;
        }
        // This is a valid native state, including its cash-backed reservation.
        let mut world = bootstrap.restore_native(serde_json::from_value(old_cash_slot(&world)).unwrap()).unwrap();
        let source_people = world.population.resident_pool(SOURCE);
        let destination_people = world.population.resident_pool(DESTINATION);
        let reservation = world.migration.pending[SOURCE].reservation;
        let arrival = world.background_migration(SOURCE).unwrap().arrival_minute;
        world.transport.advance(arrival);
        world.settle_background_migrations(arrival).unwrap();
        assert_eq!(world.population.resident_pool(SOURCE), source_people.map(|n| n - 3));
        assert_eq!(world.population.resident_pool(DESTINATION), destination_people.map(|n| n + 3));
        for market in [&source, &destination] {
            assert_eq!(world.macro_economy.local[market].household_cash, 4_503_599_627_370_498.);
            assert_eq!(world.macro_economy.local[market].class_accounts.unwrap().map(|a| a.cash),
                [1.5, 4_503_599_627_370_496., 0., 0., 0.]);
        }
        assert!(!world.migration.pending.contains_key(SOURCE));
        assert!(world.transport.plan(reservation).is_none());
    }

    #[test]
    fn migration_arrival_leaves_all_cash_when_a_payment_cannot_be_represented() {
        for cash in [1e18, 1e20] {
            let (bootstrap, mut world, source, destination, cohort) = cash_fixture();
            legacy_manifest(&mut world, &cohort);
            set_fixed_cash_manifest(&mut world);
            world.migration.pending.get_mut(SOURCE).unwrap().funds.as_mut().unwrap().cash[0] = 100.;
            let node = world.macro_economy.local.get_mut(&source).unwrap();
            node.class_accounts.as_mut().unwrap()[0].cash = 100.;
            node.household_cash = 100.;
            let node = world.macro_economy.local.get_mut(&destination).unwrap();
            node.class_accounts.as_mut().unwrap()[0].cash = cash;
            node.household_cash = cash;
            let source_people = world.population.resident_pool(SOURCE);
            let destination_people = world.population.resident_pool(DESTINATION);
            let reservation = world.migration.pending[SOURCE].reservation;
            admit_old_cash_fixture(&bootstrap, &mut world);
            let arrival = world.background_migration(SOURCE).unwrap().arrival_minute;
            world.transport.advance(arrival);
            for _ in 0..2 {
                world.settle_background_migrations(arrival).unwrap();
                assert_eq!(world.population.resident_pool(SOURCE), source_people.map(|n| n - 3));
                assert_eq!(world.population.resident_pool(DESTINATION), destination_people.map(|n| n + 3));
                assert_eq!(world.macro_economy.local[&source].household_cash, 100.);
                assert_eq!(world.macro_economy.local[&destination].household_cash, cash);
                assert!(!world.migration.pending.contains_key(SOURCE));
                assert!(world.transport.plan(reservation).is_none());
            }
        }
    }

    #[test]
    fn migration_keeps_unrepresentable_decimal_tail_at_origin_without_credit() {
        let (bootstrap, mut world, source, destination, cohort) = cash_fixture();
        legacy_manifest(&mut world, &cohort);
        set_fixed_cash_manifest(&mut world);
        world.migration.pending.get_mut(SOURCE).unwrap().funds.as_mut().unwrap().cash[0] = 100.;
        let node = world.macro_economy.local.get_mut(&destination).unwrap();
        node.class_accounts.as_mut().unwrap()[0].cash = 0.1;
        node.household_cash = 0.1;
        let before_source = world.population.resident_pool(SOURCE).unwrap();
        let before_destination = world.population.resident_pool(DESTINATION).unwrap();
        admit_old_cash_fixture(&bootstrap, &mut world);
        let arrival = world.background_migration(SOURCE).unwrap().arrival_minute;
        world.transport.advance(arrival);
        world.settle_background_migrations(arrival).unwrap();
        // 100. + the *stored* 0.1 has no exact f64 encoding. Preserving
        // zero difference now means the pre-ledger cash stays with its owner.
        assert_eq!(world.macro_economy.local[&source].household_cash, 1000.);
        assert_eq!(world.macro_economy.local[&destination].household_cash, 0.1);
        assert_eq!(world.population.resident_pool(SOURCE), Some(before_source - 3));
        assert_eq!(world.population.resident_pool(DESTINATION), Some(before_destination + 3));
        assert!(!world.migration.pending.contains_key(SOURCE));
    }

    #[test]
    fn oversized_migration_cash_is_rejected_before_moving_population() {
        let (bootstrap, mut world, source, destination, cohort) = cash_fixture();
        legacy_manifest(&mut world, &cohort);
        let people = world.population.resident_pool(SOURCE);
        let before_destination = world.macro_economy.local[&destination].household_cash;
        let funds = world.migration.pending.get_mut(SOURCE).unwrap().funds.as_mut().unwrap();
        let class = funds.classes.iter().position(|&n| n > 0).unwrap();
        let node = world.macro_economy.local.get_mut(&source).unwrap();
        node.class_accounts.as_mut().unwrap()[class].cash = 1_000_000_000.;
        node.household_cash = node.class_accounts.unwrap().iter().map(|a| a.cash).sum();
        funds.cash[class] = 1_000_000_000.5;
        admit_old_cash_fixture(&bootstrap, &mut world);
        let arrival = world.background_migration(SOURCE).unwrap().arrival_minute;
        world.transport.advance(arrival);
        assert!(world.settle_background_migrations(arrival).is_err());
        assert_eq!(world.population.resident_pool(SOURCE), people);
        close(world.macro_economy.local[&destination].household_cash, before_destination);
        assert!(world.migration.pending.contains_key(SOURCE));
    }
}

/// Keep the established weekly hunger rule independent of the ordinary review,
/// without bypassing the ticket, free-seat, person or household-cash checks.
fn valid_community_pressure(dimension: &str, label: &str, bp: u16) -> bool {
    matches!(dimension, "culture" | "religion") && !label.is_empty() && label.len() <= 160
        && label.trim() == label && label.to_lowercase() == label
        && !label.chars().any(char::is_control) && bp <= 10_000
}

fn displacement_review(nutrition: f64) -> bool {
    nutrition < 0.8
}

#[test]
fn p75_hunger_threshold_is_strict() {
    assert!(displacement_review(0.7999));
    assert!(!displacement_review(0.8));
    assert!(!displacement_review(0.95));
}
