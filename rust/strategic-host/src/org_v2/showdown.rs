//! All rates use basis points, asset/treasury quantities use the host's smallest units.
//! This is an isolated transition kernel, not a second live ledger. For host wiring,
//! project only this owner's *available* quantities and apply the accepted transition
//! once, in the same transaction as its receipt. Never re-add retained balances.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const FULL: u16 = 10_000;
pub type Result<T> = std::result::Result<T, &'static str>;
type Id = String;
/// Caller-supplied balances by real organization and asset ID. Distinguish currencies,
/// inventory lots, and other assets with namespaces. Excludes third-party/frozen assets.
pub type Portfolio = BTreeMap<String, u64>;
pub type Holdings = BTreeMap<String, Portfolio>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DemandKind {
    Treatment,
    Power,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Demand {
    pub kind: DemandKind,
    pub progress_bp: u16,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Camp {
    LocalAutonomy,
    RivalCenter,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FactionStatus {
    Active,
    Suppressed,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Faction {
    control_bp: u16,
    camp: Camp,
    demand: Option<Demand>,
    status: FactionStatus,
}
impl Faction {
    pub fn new(control_bp: u16, camp: Camp) -> Result<Self> {
        if control_bp > FULL {
            return Err("invalid control");
        }
        Ok(Self {
            control_bp,
            camp,
            demand: None,
            status: FactionStatus::Active,
        })
    }
    pub fn control_bp(&self) -> u16 {
        self.control_bp
    }
    pub fn status(&self) -> FactionStatus {
        self.status
    }
    pub fn demand(&self) -> Option<Demand> {
        self.demand
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Owner {
    Independent,
    Parent { org: Id, control_bp: u16 },
}
#[derive(Deserialize)]
struct RosterWire {
    owner: Owner,
    factions: BTreeMap<Id, Faction>,
}
impl TryFrom<RosterWire> for Organization {
    type Error = &'static str;
    fn try_from(raw: RosterWire) -> Result<Self> {
        Self::new(raw.owner, raw.factions)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RosterWire")]
pub struct Organization {
    owner: Owner,
    factions: BTreeMap<Id, Faction>,
}
impl Organization {
    pub fn new(owner: Owner, factions: BTreeMap<Id, Faction>) -> Result<Self> {
        let row = Self { owner, factions };
        row.validate()?;
        Ok(row)
    }
    fn validate(&self) -> Result<()> {
        if matches!(&self.owner, Owner::Parent{org,control_bp} if org.trim().is_empty() || *control_bp>FULL)
        {
            return Err("invalid parent");
        }
        if self
            .factions
            .values()
            .map(|f| u64::from(f.control_bp))
            .sum::<u64>()
            != u64::from(FULL)
            || self.factions.iter().any(|(id, f)| {
                id.trim().is_empty()
                    || f.control_bp > FULL
                    || f.demand
                        .is_some_and(|d| d.progress_bp > FULL || f.status != FactionStatus::Active)
            })
        {
            return Err("invalid faction roster");
        }
        Ok(())
    }
    pub fn owner(&self) -> &Owner {
        &self.owner
    }
    pub fn factions(&self) -> &BTreeMap<Id, Faction> {
        &self.factions
    }
    /// Neither kind of organization nor the label on the stoppage changes the formula.
    pub fn efficiency_bp(&self) -> u16 {
        let lost: u16 = self
            .factions
            .values()
            .filter(|f| {
                f.demand
                    == Some(Demand {
                        kind: DemandKind::Treatment,
                        progress_bp: FULL,
                    })
            })
            .map(|f| f.control_bp)
            .sum();
        FULL - lost
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Wire {
    orgs: BTreeMap<Id, Organization>,
    settled: BTreeSet<Id>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Kernel(#[serde(deserialize_with = "load_checked")] Wire);
fn load_checked<'de, D: serde::Deserializer<'de>>(de: D) -> std::result::Result<Wire, D::Error> {
    let w = Wire::deserialize(de)?;
    if w.settled.iter().any(|id| id.trim().is_empty()) {
        return Err(serde::de::Error::custom("empty receipt"));
    }
    // Check each hierarchy once; bad external saves cannot introduce cycles or ghost parents.
    let mut complete = BTreeSet::new();
    for (id, org) in &w.orgs {
        if id.trim().is_empty() {
            return Err(serde::de::Error::custom("empty id"));
        }
        org.validate().map_err(serde::de::Error::custom)?;
        let mut path = BTreeSet::new();
        let mut here = id;
        while !complete.contains(here) {
            if !path.insert(here) {
                return Err(serde::de::Error::custom("parent cycle"));
            }
            match &w
                .orgs
                .get(here)
                .ok_or_else(|| serde::de::Error::custom("missing parent"))?
                .owner
            {
                Owner::Independent => break,
                Owner::Parent { org, .. } => here = org,
            }
        }
        complete.extend(path);
    }
    Ok(w)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Strength {
    pub armed: u64,
    pub economic_supply: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contest {
    pub challenger: Strength,
    pub incumbent: Strength,
}
impl Contest {
    /// Compare the challenger's shares in the two independently normalized domains.
    /// Equal weight is an explicit game rule. An empty domain is neutral, ties hold.
    pub fn challenger_wins(&self) -> bool {
        let c = self.challenger;
        let i = self.incumbent;
        // For two populated domains, a/(a+b)+s/(s+t)>1 iff a*s>b*t;
        // comparing products in u128 is exact even for u64::MAX.
        match (
            c.armed == 0 && i.armed == 0,
            c.economic_supply == 0 && i.economic_supply == 0,
        ) {
            (true, _) => c.economic_supply > i.economic_supply,
            (_, true) => c.armed > i.armed,
            _ => {
                u128::from(c.armed) * u128::from(c.economic_supply)
                    > u128::from(i.armed) * u128::from(i.economic_supply)
            }
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetClaim {
    /// Observed local control of this asset class by the claimed faction (not a national flag).
    pub control_bp: u16,
    /// Replayable game draw in 9,000..=11,000, relative to the control share.
    pub realization_bp: u16,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Split {
    pub new_center: Id,
    pub by_asset: BTreeMap<Id, AssetClaim>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Suppressed,
    Independent,
    Breakaway {
        new_center: Id,
        transferred: Portfolio,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remittance {
    pub due: u64,
    pub paid: u64,
    pub retained: u64,
}

fn allot(units: u64, c: AssetClaim) -> Result<u64> {
    if c.control_bp > FULL || !(9_000..=11_000).contains(&c.realization_bp) {
        return Err("invalid asset observation");
    }
    // A whole-unit balance must lie in the true, unrounded band. If no such integer
    // exists, fail the entire operation; require a real finer denomination or
    // item-specific custody observation rather than inventing/splitting a unique item.
    let nominal = u128::from(units) * u128::from(c.control_bp);
    let den = 100_000_000u128;
    let min = (nominal * 9_000).div_ceil(den);
    let max = (nominal * 11_000 / den).min(u128::from(units));
    if min > max {
        return Err("no whole-unit split in control band");
    }
    Ok(((nominal * u128::from(c.realization_bp) + den / 2) / den).clamp(min, max) as u64)
}
impl Kernel {
    pub fn get(&self, id: &str) -> Option<&Organization> {
        self.0.orgs.get(id)
    }
    pub fn insert(&mut self, id: &str, org: Organization) -> Result<()> {
        if id.trim().is_empty() || self.0.orgs.contains_key(id) {
            return Err("invalid or duplicate organization");
        }
        org.validate()?;
        if matches!(&org.owner,Owner::Parent{org,..} if !self.0.orgs.contains_key(org)) {
            return Err("unregistered parent");
        }
        self.0.orgs.insert(id.to_owned(), org);
        Ok(())
    }
    fn fresh(&self, receipt: &str) -> Result<()> {
        if receipt.trim().is_empty() || self.0.settled.contains(receipt) {
            Err("missing or replayed settlement")
        } else {
            Ok(())
        }
    }
    fn faction(&mut self, org: &str, id: &str) -> Result<&mut Faction> {
        self.0
            .orgs
            .get_mut(org)
            .and_then(|o| o.factions.get_mut(id))
            .ok_or("unknown faction")
    }
    /// Replace an entire existing roster distribution atomically, never silently normalize caller errors.
    pub fn set_control(&mut self, org: &str, shares: &BTreeMap<Id, u16>) -> Result<()> {
        let o = self.0.orgs.get_mut(org).ok_or("unknown organization")?;
        if !o.factions.keys().eq(shares.keys())
            || shares.values().any(|&v| v > FULL)
            || shares.values().map(|&v| u64::from(v)).sum::<u64>() != u64::from(FULL)
        {
            return Err("invalid control distribution");
        }
        for (id, f) in &mut o.factions {
            f.control_bp = shares[id];
        }
        Ok(())
    }
    /// The existing ownership link, not a payer-supplied quote, determines remittance.
    pub fn set_parent_control(&mut self, child: &str, next: u16) -> Result<()> {
        if next > FULL {
            return Err("invalid parent control");
        }
        match &mut self.0.orgs.get_mut(child).ok_or("unknown child")?.owner {
            Owner::Parent { control_bp, .. } => {
                *control_bp = next;
                Ok(())
            }
            Owner::Independent => Err("no parent"),
        }
    }
    pub fn advance(
        &mut self,
        org: &str,
        id: &str,
        kind: DemandKind,
        delta_bp: u16,
    ) -> Result<Demand> {
        if delta_bp > FULL {
            return Err("invalid increment");
        }
        let f = self.faction(org, id)?;
        if f.status != FactionStatus::Active || f.demand.is_some_and(|d| d.kind != kind) {
            return Err("inactive or conflicting claimant");
        }
        let d = Demand {
            kind,
            progress_bp: (f.demand.map_or(0, |d| d.progress_bp) + delta_bp).min(FULL),
        };
        f.demand = Some(d);
        Ok(d)
    }
    pub fn resolve_demand(&mut self, org: &str, id: &str) -> Result<()> {
        let f = self.faction(org, id)?;
        match f.demand {
            Some(Demand {
                kind: DemandKind::Power,
                progress_bp: FULL,
            }) => Err("showdown required"),
            Some(_) => {
                f.demand = None;
                Ok(())
            }
            None => Err("no demand"),
        }
    }
    /// Floor only once. The retained remainder never leaves the debtor's actual balance.
    /// 'due' must be fully backed, not just its payable portion. Replayed zero-paid dues are rejected too.
    pub fn remit(
        &mut self,
        receipt: &str,
        child: &str,
        currency: &str,
        due: u64,
        books: &mut Holdings,
    ) -> Result<Remittance> {
        self.fresh(receipt)?;
        if due == 0
            || !currency
                .strip_prefix("cash:")
                .is_some_and(|id| !id.trim().is_empty())
        {
            return Err("expected positive funded monetary assessment");
        }
        let Owner::Parent {
            org: parent,
            control_bp,
        } = &self.get(child).ok_or("unknown child")?.owner
        else {
            return Err("independent organization has no superior");
        };
        let src = books
            .get(child)
            .and_then(|p| p.get(currency))
            .copied()
            .ok_or("missing source account")?;
        if src < due {
            return Err("unfunded assessment");
        }
        let dst = books
            .get(parent)
            .and_then(|p| p.get(currency))
            .copied()
            .ok_or("missing destination account")?;
        let paid = (u128::from(due) * u128::from(*control_bp) / u128::from(FULL)) as u64;
        let next = dst.checked_add(paid).ok_or("destination overflow")?;
        *books.get_mut(child).unwrap().get_mut(currency).unwrap() = src - paid;
        *books.get_mut(parent).unwrap().get_mut(currency).unwrap() = next;
        self.0.settled.insert(receipt.to_owned());
        Ok(Remittance {
            due,
            paid,
            retained: due - paid,
        })
    }

    pub fn showdown(
        &mut self,
        receipt: &str,
        org: &str,
        claimant: &str,
        contest: Contest,
        split: Option<&Split>,
        books: &mut Holdings,
    ) -> Result<Outcome> {
        self.fresh(receipt)?;
        let row = self.get(org).ok_or("unknown organization")?;
        let f = row.factions.get(claimant).ok_or("unknown claimant")?;
        if f.status != FactionStatus::Active
            || f.demand
                != Some(Demand {
                    kind: DemandKind::Power,
                    progress_bp: FULL,
                })
        {
            return Err("power demand not ready");
        }
        let outcome = if !contest.challenger_wins() {
            let f = self.faction(org, claimant)?;
            f.status = FactionStatus::Suppressed;
            f.demand = None;
            Outcome::Suppressed
        } else {
            match f.camp {
                Camp::LocalAutonomy => {
                    if !matches!(row.owner, Owner::Parent { .. }) || split.is_some() {
                        return Err("local detachment requires a parent and no split");
                    }
                    let o = self.0.orgs.get_mut(org).unwrap();
                    o.owner = Owner::Independent;
                    o.factions.get_mut(claimant).unwrap().demand = None;
                    Outcome::Independent
                }
                Camp::RivalCenter => {
                    let split = split.ok_or("missing breakaway plan")?;
                    if split.new_center.trim().is_empty()
                        || self.0.orgs.contains_key(&split.new_center)
                        || books.contains_key(&split.new_center)
                    {
                        return Err("new center identity collision");
                    }
                    let existing = books.get(org).ok_or("missing source portfolio")?;
                    if !split.by_asset.keys().eq(existing.keys())
                        || existing.keys().any(|a| a.trim().is_empty())
                    {
                        return Err("asset roster mismatch");
                    }
                    let moved: Portfolio = existing
                        .iter()
                        .map(|(a, n)| Ok((a.clone(), allot(*n, split.by_asset[a])?)))
                        .collect::<Result<_>>()?;
                    let mut remaining = row.factions.clone();
                    let mut rebel = remaining.remove(claimant).unwrap();
                    let left = FULL - rebel.control_bp;
                    if left == 0 {
                        return Err("no incumbent roster for a two-center split");
                    }
                    // Largest remainder apportionment, ties broken by canonical faction ID.
                    let mut ranked = Vec::new();
                    let mut assigned = 0u16;
                    for (id, f) in &mut remaining {
                        let n = u32::from(f.control_bp) * u32::from(FULL);
                        f.control_bp = (n / u32::from(left)) as u16;
                        assigned += f.control_bp;
                        ranked.push((std::cmp::Reverse(n % u32::from(left)), id.clone()));
                    }
                    ranked.sort_unstable();
                    for (_, id) in ranked.into_iter().take(usize::from(FULL - assigned)) {
                        remaining.get_mut(&id).unwrap().control_bp += 1;
                    }
                    rebel.control_bp = FULL;
                    rebel.demand = None;
                    let new = Organization::new(
                        Owner::Independent,
                        BTreeMap::from([(claimant.to_owned(), rebel)]),
                    )?;
                    // All validation and overflow checks precede publication of either side.
                    let src = books.get_mut(org).unwrap();
                    for (a, &n) in &moved {
                        *src.get_mut(a).unwrap() -= n;
                    }
                    books.insert(split.new_center.clone(), moved.clone());
                    self.0.orgs.get_mut(org).unwrap().factions = remaining;
                    self.0.orgs.insert(split.new_center.clone(), new);
                    Outcome::Breakaway {
                        new_center: split.new_center.clone(),
                        transferred: moved,
                    }
                }
            }
        };
        self.0.settled.insert(receipt.to_owned());
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_slice, json, to_vec};
    fn factions(camp: Camp) -> BTreeMap<Id, Faction> {
        [
            ("a", 4000, camp),
            ("b", 3000, Camp::RivalCenter),
            ("c", 2000, Camp::RivalCenter),
            ("d", 1000, Camp::LocalAutonomy),
        ]
        .into_iter()
        .map(|(k, n, c)| (k.to_owned(), Faction::new(n, c).unwrap()))
        .collect()
    }
    fn setup(control: u16, camp: Camp) -> (Kernel, Holdings) {
        let mut s = Kernel::default();
        for (id, owner) in [
            ("parent", Owner::Independent),
            (
                "child",
                Owner::Parent {
                    org: "parent".into(),
                    control_bp: control,
                },
            ),
        ] {
            s.insert(id, Organization::new(owner, factions(camp)).unwrap())
                .unwrap()
        }
        let p = |n| {
            Portfolio::from([
                ("cash:gold".into(), n),
                ("cash:notes".into(), 101),
                ("lot:coal".into(), 100),
                ("asset:building".into(), 1),
            ])
        };
        (
            s,
            BTreeMap::from([("parent".into(), p(200)), ("child".into(), p(1000))]),
        )
    }
    fn wins() -> Contest {
        Contest {
            challenger: Strength {
                armed: 70,
                economic_supply: 60,
            },
            incumbent: Strength {
                armed: 30,
                economic_supply: 40,
            },
        }
    }
    fn ready(s: &mut Kernel) {
        s.advance("child", "a", DemandKind::Power, FULL).unwrap();
    }
    fn plan() -> Split {
        let line = |control_bp, realization_bp| AssetClaim {
            control_bp,
            realization_bp,
        };
        Split {
            new_center: "rival".into(),
            by_asset: BTreeMap::from([
                ("asset:building".into(), line(FULL, FULL)),
                ("lot:coal".into(), line(2000, 11_000)),
                ("cash:gold".into(), line(4000, 9000)),
                ("cash:notes".into(), line(5000, FULL)),
            ]),
        }
    }
    fn serial(s: &Kernel, h: &Holdings) -> Vec<u8> {
        to_vec(&(s, h)).unwrap()
    }
    #[test]
    fn rejects_invalid_totals_and_empty_rosters() {
        let mut f = factions(Camp::RivalCenter);
        f.get_mut("a").unwrap().control_bp -= 1;
        assert!(Organization::new(Owner::Independent, f).is_err());
        assert!(Organization::new(Owner::Independent, BTreeMap::new()).is_err());
        assert!(Faction::new(10_001, Camp::RivalCenter).is_err());
    }
    #[test]
    fn changing_control_is_atomic_and_changes_existing_demand_weight() {
        let (mut s, _) = setup(3000, Camp::LocalAutonomy);
        s.advance("child", "b", DemandKind::Treatment, FULL)
            .unwrap();
        let shares = |a| {
            BTreeMap::from([
                ("a".into(), a),
                ("b".into(), 1000),
                ("c".into(), 2000),
                ("d".into(), 1000),
            ])
        };
        let before = s.clone();
        assert!(s.set_control("child", &shares(5999)).is_err());
        assert_eq!(s, before);
        s.set_control("child", &shares(6000)).unwrap();
        assert_eq!(s.get("child").unwrap().efficiency_bp(), 9000);
    }
    #[test]
    fn factory_tax_office_and_army_use_identical_treatment_rule() {
        let mut s = Kernel::default();
        for id in ["mill", "tax_office", "formation"] {
            s.insert(
                id,
                Organization::new(Owner::Independent, factions(Camp::LocalAutonomy)).unwrap(),
            )
            .unwrap();
            s.advance(id, "a", DemandKind::Treatment, 9999).unwrap();
            assert_eq!(s.get(id).unwrap().efficiency_bp(), FULL);
            s.advance(id, "a", DemandKind::Treatment, 1).unwrap();
            s.advance(id, "a", DemandKind::Treatment, FULL).unwrap();
            s.advance(id, "c", DemandKind::Treatment, FULL).unwrap();
            assert_eq!(s.get(id).unwrap().efficiency_bp(), 4000);
            s.resolve_demand(id, "a").unwrap();
            assert_eq!(s.get(id).unwrap().efficiency_bp(), 8000);
        }
    }
    #[test]
    fn one_meter_no_replacement_or_early_power_resolution() {
        let (mut s, mut h) = setup(100, Camp::RivalCenter);
        s.advance("child", "a", DemandKind::Power, 9999).unwrap();
        assert!(s.advance("child", "a", DemandKind::Treatment, 1).is_err());
        assert!(s
            .showdown("vote", "child", "a", wins(), Some(&plan()), &mut h)
            .is_err());
        s.advance("child", "a", DemandKind::Power, 1).unwrap();
        assert!(s.resolve_demand("child", "a").is_err());
        assert_eq!(s.get("child").unwrap().efficiency_bp(), FULL);
    }
    #[test]
    fn remittance_handles_odd_units_and_preserves_each_currency() {
        let (mut s, mut h) = setup(7123, Camp::RivalCenter);
        let old = h.clone();
        let r = s.remit("levy", "child", "cash:gold", 101, &mut h).unwrap();
        assert_eq!(
            r,
            Remittance {
                due: 101,
                paid: 71,
                retained: 30
            }
        );
        assert_eq!(h["child"]["cash:gold"], old["child"]["cash:gold"] - 71);
        assert_eq!(h["parent"]["cash:gold"], old["parent"]["cash:gold"] + 71);
        for owner in ["child", "parent"] {
            assert_eq!(h[owner]["cash:notes"], old[owner]["cash:notes"]);
        }
    }
    #[test]
    fn zero_and_full_superior_control_never_duplicate_even_zero_receipts() {
        for p in [0, FULL] {
            let (mut s, mut h) = setup(p, Camp::LocalAutonomy);
            let r = s
                .remit("tax #1", "child", "cash:notes", 101, &mut h)
                .unwrap();
            assert_eq!(r.paid, if p == 0 { 0 } else { 101 });
            assert_eq!(r.paid + r.retained, 101);
            let before = serial(&s, &h);
            assert!(s
                .remit("tax #1", "child", "cash:notes", 101, &mut h)
                .is_err());
            assert_eq!(serial(&s, &h), before);
        }
    }
    #[test]
    fn remit_rejects_unfunded_due_destination_overflow_and_non_cash_without_writes() {
        let (mut s, mut h) = setup(1000, Camp::LocalAutonomy);
        h.get_mut("parent")
            .unwrap()
            .insert("cash:gold".into(), u64::MAX);
        let before = serial(&s, &h);
        for (key, n) in [
            ("cash:gold", 1001),
            ("cash:gold", 10),
            ("lot:coal", 10),
            ("cash:missing", 10),
        ] {
            assert!(s.remit("m", "child", key, n, &mut h).is_err());
            assert_eq!(serial(&s, &h), before);
        }
        assert!(s.remit("m", "parent", "cash:gold", 1, &mut h).is_err());
    }
    #[test]
    fn relative_force_and_supply_each_change_result_with_no_overflow() {
        let c = |a, s, b, t| {
            Contest {
                challenger: Strength {
                    armed: a,
                    economic_supply: s,
                },
                incumbent: Strength {
                    armed: b,
                    economic_supply: t,
                },
            }
            .challenger_wins()
        };
        assert!(!c(3, 2, 2, 4));
        assert!(c(3, 3, 2, 4));
        assert!(c(5, 2, 2, 4));
        assert!(!c(0, 0, 0, 0));
        assert!(c(0, 2, 0, 1));
        assert!(c(2, 0, 1, 0));
        assert!(!c(4, 1, 1, 4));
        assert!(c(u64::MAX, u64::MAX, u64::MAX - 1, u64::MAX));
        assert!(!c(u64::MAX, 0, 0, 1));
    }
    #[test]
    fn lost_challenge_suppresses_claimant_once_without_asset_loss() {
        let (mut s, mut h) = setup(6000, Camp::RivalCenter);
        ready(&mut s);
        let holdings = h.clone();
        let loss = Contest {
            challenger: wins().incumbent,
            incumbent: wins().challenger,
        };
        assert_eq!(
            s.showdown("j", "child", "a", loss, None, &mut h).unwrap(),
            Outcome::Suppressed
        );
        assert_eq!(
            s.get("child").unwrap().factions()["a"].status(),
            FactionStatus::Suppressed
        );
        assert!(s.advance("child", "a", DemandKind::Power, FULL).is_err());
        assert!(s.showdown("j", "child", "a", loss, None, &mut h).is_err());
        assert_eq!(h, holdings);
        assert!(s.get("rival").is_none());
    }
    #[test]
    fn local_victory_detaches_actual_owner_and_ends_remittance() {
        let (mut s, mut h) = setup(6000, Camp::LocalAutonomy);
        let old = h.clone();
        ready(&mut s);
        assert_eq!(
            s.showdown("j", "child", "a", wins(), None, &mut h).unwrap(),
            Outcome::Independent
        );
        assert_eq!(s.get("child").unwrap().owner(), &Owner::Independent);
        assert_eq!(h, old);
        assert!(s.remit("levy", "child", "cash:gold", 10, &mut h).is_err());
    }
    #[test]
    fn breakaway_conserves_every_asset_and_both_control_rosters() {
        let (mut s, mut h) = setup(6000, Camp::RivalCenter);
        ready(&mut s);
        let old = h.clone();
        let result = s
            .showdown("j", "child", "a", wins(), Some(&plan()), &mut h)
            .unwrap();
        assert!(matches!(result, Outcome::Breakaway { .. }));
        assert_eq!(h["rival"]["cash:gold"], 360);
        assert_eq!(h["rival"]["cash:notes"], 51);
        assert_eq!(h["rival"]["lot:coal"], 22);
        assert_eq!(h["rival"]["asset:building"], 1);
        for (id, &units) in &old["child"] {
            assert_eq!(h["child"][id] + h["rival"][id], units);
        }
        assert_eq!(h["parent"], old["parent"]);
        assert!(!s.get("child").unwrap().factions().contains_key("a"));
        let remaining = s.get("child").unwrap().factions();
        assert_eq!(
            [
                remaining["b"].control_bp(),
                remaining["c"].control_bp(),
                remaining["d"].control_bp()
            ],
            [5000, 3333, 1667]
        );
        assert_eq!(s.get("rival").unwrap().factions()["a"].control_bp(), FULL);
        assert!(s
            .showdown("j", "child", "a", wins(), Some(&plan()), &mut h)
            .is_err());
    }
    #[test]
    fn restored_breakaway_preserves_silver_and_single_unit_custody() {
        let (mut s, mut h) = setup(6000, Camp::RivalCenter);
        let child = h.get_mut("child").unwrap();
        child.insert("cash:silver".into(), u64::MAX);
        child.insert("asset:child_crane".into(), 1);
        let mut split = plan();
        split.by_asset.insert(
            "cash:silver".into(),
            AssetClaim { control_bp: 4000, realization_bp: 11_000 },
        );
        split.by_asset.insert(
            "asset:child_crane".into(),
            AssetClaim { control_bp: 0, realization_bp: FULL },
        );
        let initial = h.clone();
        ready(&mut s);
        s.showdown("split:1", "child", "a", wins(), Some(&split), &mut h).unwrap();
        for (asset, initial_units) in &initial["child"] {
            assert_eq!(
                u128::from(h["child"][asset]) + u128::from(h["rival"][asset]),
                u128::from(*initial_units),
                "{asset}"
            );
        }
        assert_eq!(h["child"]["asset:child_crane"], 1);
        assert_eq!(h["rival"]["asset:child_crane"], 0);
        assert_eq!(h["rival"]["asset:building"], 1);
        assert_eq!(h["parent"], initial["parent"]);
        let saved = serial(&s, &h);
        let (mut s, mut h): (Kernel, Holdings) = from_slice(&saved).unwrap();
        assert!(s.remit("split:1", "child", "cash:gold", 10, &mut h).is_err());
        assert_eq!(saved, serial(&s, &h));
    }

    #[test]
    fn invalid_asset_control_and_incomplete_plans_cannot_partially_commit() {
        let (mut s, mut h) = setup(7000, Camp::RivalCenter);
        ready(&mut s);
        let before = serial(&s, &h);
        for mode in 0..6 {
            let mut p = plan();
            match mode {
                0 => {
                    p.by_asset.remove("lot:coal");
                }
                1 => {
                    p.by_asset.get_mut("lot:coal").unwrap().realization_bp = 11_001;
                }
                2 => {
                    p.by_asset.get_mut("cash:notes").unwrap().control_bp = 10_001;
                }
                3 => {
                    p.by_asset.get_mut("asset:building").unwrap().control_bp = 5000;
                }
                4 => {
                    p.new_center = "parent".into();
                }
                _ => {
                    p.by_asset.insert(
                        "not_a_real_asset".into(),
                        AssetClaim {
                            control_bp: 0,
                            realization_bp: FULL,
                        },
                    );
                }
            }
            assert!(s
                .showdown("same", "child", "a", wins(), Some(&p), &mut h)
                .is_err());
            assert_eq!(serial(&s, &h), before);
        }
        assert!(s
            .showdown("same", "child", "a", wins(), Some(&plan()), &mut h)
            .is_ok());
    }
    #[test]
    fn integer_band_is_strict_on_maximum_balance_and_full_control() {
        assert_eq!(
            allot(
                u64::MAX,
                AssetClaim {
                    control_bp: FULL,
                    realization_bp: 11_000
                }
            )
            .unwrap(),
            u64::MAX
        );
        assert_eq!(
            allot(
                u64::MAX,
                AssetClaim {
                    control_bp: 0,
                    realization_bp: 9000
                }
            )
            .unwrap(),
            0
        );
        assert_eq!(
            allot(
                19,
                AssetClaim {
                    control_bp: 5000,
                    realization_bp: 9000
                }
            )
            .unwrap(),
            9
        );
        assert!(allot(
            1,
            AssetClaim {
                control_bp: 5000,
                realization_bp: 11_000
            }
        )
        .is_err());
    }
    #[test]
    fn restored_pending_showdown_and_receipt_are_deterministic() {
        let (mut s, mut h) = setup(6000, Camp::RivalCenter);
        s.remit("levy", "child", "cash:notes", 10, &mut h).unwrap();
        ready(&mut s);
        let wire = serial(&s, &h);
        let (mut ss, mut hh): (Kernel, Holdings) = from_slice(&wire).unwrap();
        assert_eq!(wire, serial(&ss, &hh));
        assert!(ss
            .remit("levy", "child", "cash:notes", 10, &mut hh)
            .is_err());
        for (book, money) in [(&mut s, &mut h), (&mut ss, &mut hh)] {
            book.showdown("j", "child", "a", wins(), Some(&plan()), money)
                .unwrap();
        }
        assert_eq!(serial(&s, &h), serial(&ss, &hh));
        assert_eq!(serial(&ss, &hh), {
            let (s, h) = from_slice(&serial(&ss, &hh)).unwrap();
            serial(&s, &h)
        });
    }
    #[test]
    fn invalid_restored_control_or_parent_graph_fails_closed() {
        let (s, _) = setup(6000, Camp::RivalCenter);
        let original = serde_json::to_value(s).unwrap();
        for n in 0..4 {
            let mut v = original.clone();
            match n {
                0 => v["orgs"]["child"]["factions"]["a"]["control_bp"] = json!(3999),
                1 => v["orgs"]["child"]["owner"]["Parent"]["org"] = json!("ghost"),
                2 => {
                    v["orgs"]["parent"]["owner"] =
                        json!({"Parent":{"org":"child","control_bp":7500}})
                }
                _ => {
                    v["orgs"]["child"]["factions"]["a"]["demand"] =
                        json!({"kind":"Treatment","progress_bp":11000})
                }
            };
            assert!(serde_json::from_value::<Kernel>(v).is_err());
        }
    }
    #[test]
    fn direct_roster_read_validates_totals_and_zero_control_has_no_tax_or_efficiency_weight() {
        let (mut s, mut h) = setup(7000, Camp::LocalAutonomy);
        let shares = [("a", 0), ("b", 5000), ("c", 3000), ("d", 2000)]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        s.set_control("child", &shares).unwrap();
        s.advance("child", "a", DemandKind::Treatment, FULL)
            .unwrap();
        assert_eq!(s.get("child").unwrap().efficiency_bp(), FULL);
        let mut v = serde_json::to_value(s.get("child").unwrap()).unwrap();
        v["factions"]["a"]["control_bp"] = json!(2);
        assert!(serde_json::from_value::<Organization>(v).is_err());
        s.set_parent_control("child", 0).unwrap();
        assert_eq!(
            s.remit("levy", "child", "cash:gold", 10, &mut h)
                .unwrap()
                .paid,
            0
        );
        assert!(s.set_parent_control("parent", 1000).is_err());
    }
}
