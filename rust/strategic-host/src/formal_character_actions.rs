//! Named, timed actions. Balance parameters are gameplay assumptions, not historical measurements.
//! Money is posted by Ledger; members, factories and leadership have one authoritative owner.
use super::{ideology::{Ideology, IdeologyCatalog, IDEOLOGIES}, InitialWorld};
use crate::{administrative::AdminId, formal_clock::MINUTES_PER_DAY, formal_save::invalid};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io, sync::OnceLock};

#[path = "formal_character_actions/execution.rs"]
mod execution;
#[path = "formal_character_actions/restore.rs"]
mod restore;
#[path = "formal_character_actions/intrigue.rs"]
mod intrigue;
pub use intrigue::{LeverageDossier, LeverageSource, LeverageUse, SubversionTarget};
pub(super) use intrigue::LEVERAGE_LIFETIME;
#[cfg(test)]
#[path = "formal_character_actions/tests.rs"]
mod tests;

const BP: u16 = 10_000;
const SERVICE: &str = "firm:character_action_services";
const SERVICE_ACCOUNT: &str = "account:character_action_services";
const ISSUE_INTERVAL: i64 = 7 * MINUTES_PER_DAY;
fn default_print_run() -> i64 { 100 }
fn publication_shift(paper_milli: i64) -> u16 { (paper_milli * 3 / 5).clamp(1, 600) as u16 }
fn publication_shift_with_mods(paper_milli: i64, press_shift_mul_bps: u16) -> u16 {
    let base = i64::from(publication_shift(paper_milli));
    (base * i64::from(press_shift_mul_bps) / 10_000).clamp(1, 1500) as u16
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum CharacterTrait { Orator, UndergroundCourier, MilitaryContacts, FinancialBroker, ClandestineEditor, LaborOrganizer }
pub const TRAITS: [CharacterTrait; 6] = [CharacterTrait::Orator, CharacterTrait::UndergroundCourier,
    CharacterTrait::MilitaryContacts, CharacterTrait::FinancialBroker, CharacterTrait::ClandestineEditor, CharacterTrait::LaborOrganizer];

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind { Business, Infiltration, Campaign, Press, Organize, Lobby, Train }

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TraitEffect {
    pub success_bonus_bps: u16,
    pub time_reduction_bps: u16,
    pub cost_reduction_bps: u16,
    pub exposure_reduction_bps: u16,
}
impl CharacterTrait {
    pub fn catalog_id(self) -> &'static str {
        match self {
            Self::Orator => "orator",
            Self::UndergroundCourier => "underground_courier",
            Self::MilitaryContacts => "military_contacts",
            Self::FinancialBroker => "financial_broker",
            Self::ClandestineEditor => "clandestine_editor",
            Self::LaborOrganizer => "labor_organizer",
        }
    }

    pub fn effect(self, action: ActionKind) -> TraitEffect {
        use ActionKind::*;
        let (success, time, cost, cover) = match (self, action) {
            (Self::Orator, Campaign | Lobby) => (1600, 2000, 1500, 1000),
            (Self::UndergroundCourier, Infiltration | Press) => (900, 2500, 1000, 4500),
            (Self::MilitaryContacts, Infiltration | Campaign) => (1000, 1500, 1000, 2500),
            (Self::FinancialBroker, Business) => (1800, 2500, 3000, 1000),
            (Self::ClandestineEditor, Press) => (1800, 3000, 2500, 5000),
            (Self::LaborOrganizer, Organize | Infiltration | Lobby) => (1400, 2500, 2000, 2000),
            _ => (0, 0, 0, 0),
        };
        TraitEffect { success_bonus_bps: success, time_reduction_bps: time, cost_reduction_bps: cost, exposure_reduction_bps: cover }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CharacterResources {
    #[serde(default)] pub traits: BTreeSet<CharacterTrait>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub catalog_traits: BTreeSet<String>,
    #[serde(default)] pub reputation: u16,
    #[serde(default)] pub influence: BTreeMap<String, u16>,
    #[serde(default = "initial_contacts")] pub contacts: u16,
    #[serde(default)] pub exposure: u16,
}
fn initial_contacts() -> u16 { 1000 }
impl Default for CharacterResources {
    fn default() -> Self {
        Self {
            traits: BTreeSet::new(),
            catalog_traits: BTreeSet::new(),
            reputation: 0,
            influence: BTreeMap::new(),
            contacts: initial_contacts(),
            exposure: 0,
        }
    }
}
impl CharacterResources { pub fn concealment(&self) -> u16 { BP - self.exposure } }

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum CharacterAction {
    Join { organization: String, covert: bool },
    Organize { organization: String },
    Campaign { organization: String },
    Lobby { organization: String, ideology: Ideology },
    FoundPress { organization: String, district: AdminId, ideology: Ideology, underground: bool,
        #[serde(default = "default_print_run")] paper_milli: i64 },
    FoundWorkshop { name: String, recipe: String, capital: i64 },
    Invest { offer: u64 },
    GatherLeverage { government: String },
    SubvertTroops { army: String, government: String, funds: i64 },
    Train { trait_id: CharacterTrait },
    TrainCatalogTrait { trait_id: String },
}
impl CharacterAction {
    pub fn kind(&self) -> ActionKind {
        match self { Self::Join { .. } | Self::GatherLeverage { .. } | Self::SubvertTroops { .. } => ActionKind::Infiltration, Self::Organize { .. } => ActionKind::Organize,
            Self::Campaign { .. } => ActionKind::Campaign, Self::Lobby { .. } => ActionKind::Lobby,
            Self::FoundPress { .. } => ActionKind::Press, Self::FoundWorkshop { .. } | Self::Invest { .. } => ActionKind::Business,
            Self::Train { .. } | Self::TrainCatalogTrait { .. } => ActionKind::Train }
    }
    pub fn kind_key(&self) -> &'static str {
        match self.kind() {
            ActionKind::Business => "business",
            ActionKind::Infiltration => "infiltration",
            ActionKind::Campaign => "campaign",
            ActionKind::Press => "press",
            ActionKind::Organize => "organize",
            ActionKind::Lobby => "lobby",
            ActionKind::Train => "train",
        }
    }
    pub fn organization(&self) -> Option<&str> {
        match self { Self::Join { organization, .. } | Self::Organize { organization } | Self::Campaign { organization }
            | Self::Lobby { organization, .. } | Self::FoundPress { organization, .. } => Some(organization), _ => None }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActionQuote {
    pub duration_minutes: i64,
    pub fee: i64,
    pub capital: i64,
    pub contacts: u16,
    pub exposure: u16,
    pub success_bps: u16,
}
impl ActionQuote {
    pub fn for_traits(action: &CharacterAction, resources: &CharacterResources) -> Self {
        Self::for_traits_with_core(action, resources, &BTreeSet::new())
    }

    pub fn for_traits_with_core(
        action: &CharacterAction,
        resources: &CharacterResources,
        core_traits: &BTreeSet<String>,
    ) -> Self {
        let (days, fee, contacts, exposure, success) = match action {
            CharacterAction::Join { covert: false, .. } => (2, 8, 0, 80, 8500),
            CharacterAction::Join { covert: true, .. } => (7, 20, 100, 800, 5500),
            CharacterAction::Organize { .. } => (4, 5, 0, 120, 8500),
            CharacterAction::Campaign { .. } => (14, 35, 250, 300, 6000),
            CharacterAction::Lobby { .. } => (5, 15, 100, 150, 7000),
            CharacterAction::FoundPress { underground, .. } => (7, 25, 100, if *underground { 700 } else { 150 }, 7000),
            CharacterAction::FoundWorkshop { .. } => (14, 50, 0, 100, 7500),
            CharacterAction::Invest { .. } => (3, 10, 0, 80, 8500),
            CharacterAction::GatherLeverage { .. } => (5, 20, 100, 600, 6500),
            CharacterAction::SubvertTroops { .. } => (7, 30, 250, 1500, 4500),
            CharacterAction::Train { .. } => (5, 10, 0, 0, 9000),
            CharacterAction::TrainCatalogTrait { trait_id } => {
                match wwo_character_core::trait_def(trait_id).map(|d| d.tier) {
                    Some(wwo_character_core::TraitTier::Minor) => (4, 8, 0, 0, 9200),
                    Some(wwo_character_core::TraitTier::Standard) => (6, 15, 0, 0, 8800),
                    Some(wwo_character_core::TraitTier::Notable) => (10, 30, 0, 0, 8400),
                    _ => (5, 10, 0, 0, 9000),
                }
            }
        };
        let mut combined: BTreeSet<&str> = resources.traits.iter().map(|t| t.catalog_id()).collect();
        combined.extend(resources.catalog_traits.iter().map(String::as_str));
        combined.extend(core_traits.iter().map(String::as_str));
        let mods = wwo_character_core::action_modifiers_for_ids(&combined, action.kind_key());
        let reduced = |n: i64, reduction: i32| {
            let clamped = reduction.clamp(-5000, 7500);
            (n * i64::from(i32::from(BP) - clamped) + 9999) / 10000
        };
        let influence = action.organization().and_then(|o| resources.influence.get(o)).copied().unwrap_or(0);
        Self {
            duration_minutes: reduced(days * MINUTES_PER_DAY, mods.time_reduction_bps),
            fee: reduced(fee, mods.cost_reduction_bps),
            capital: 0,
            contacts,
            exposure: reduced(exposure, mods.exposure_reduction_bps).clamp(0, i64::from(BP)) as u16,
            success_bps: (success + mods.success_bonus_bps + i32::from(influence / 10)
                + i32::from(resources.reputation / 20) - i32::from(resources.exposure / 5)).clamp(500, 9800) as u16,
        }
    }
}

fn action_mods_for_record(r: &CharacterActionRecord) -> wwo_character_core::ActionTraitModifiers {
    let mut combined: BTreeSet<&str> = r.resources_before.traits.iter().map(|t| t.catalog_id()).collect();
    combined.extend(r.resources_before.catalog_traits.iter().map(String::as_str));
    combined.extend(r.core_traits.iter().map(String::as_str));
    wwo_character_core::action_modifiers_for_ids(&combined, r.order.kind_key())
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActionOutcome { Pending, Succeeded, Failed, Cancelled }
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CharacterActionRecord {
    pub id: u64,
    pub actor: String,
    pub order: CharacterAction,
    pub place: String,
    pub start_minute: i64,
    pub end_minute: i64,
    pub completed_minute: Option<i64>,
    pub quote: ActionQuote,
    pub resources_before: CharacterResources,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub core_traits: BTreeSet<String>,
    pub roll_bps: u16,
    pub outcome: ActionOutcome,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    intrigue: Option<intrigue::IntrigueContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    settled: Option<(i64, i64)>,
}
impl CharacterActionRecord {
    fn reference(&self) -> String { format!("character-action:{}", self.id) }
    fn hold(&self) -> String { format!("character-action-capital:{}", self.id) }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    pub action_id: u64,
    pub editor: String,
    pub organization: String,
    pub place: String,
    pub district: AdminId,
    pub ideology: Ideology,
    pub underground: bool,
    #[serde(default = "default_print_run")] pub paper_milli: i64,
    pub founded_minute: i64,
    pub next_issue_minute: i64,
    pub closed: bool,
    pub issues: Vec<PublicationIssue>,
    #[serde(default)]
    settled_through: i64,
    #[serde(default)]
    archived: i64,
    #[serde(default)]
    printed: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PublicationIssue {
    pub minute: i64,
    pub paper_milli: i64,
    pub paid: i64,
    pub exposure: u16,
    pub shift_bps: u16,
    pub reason: String,
    pub before: [u16; 5],
    pub after: [u16; 5],
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CivicLeadership { pub leader: String, pub action_id: u64 }
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EquityOffer { pub id: u64, pub organization: String, pub seller: String, pub investor: String,
    pub amount: i64, pub shares_bps: u16, pub minute: i64, pub accepted_action: Option<u64> }

impl Publication {
    pub fn issue_count(&self) -> i64 { self.archived + self.issues.len() as i64 }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ActionBase {
    cutoff: i64,
    last_day: i64,
    people: BTreeMap<String, CharacterResources>,
    districts: BTreeMap<AdminId, [u16; 5]>,
    policies: BTreeMap<String, [u16; 5]>,
    leaders: BTreeMap<String, CivicLeadership>,
    covert: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct CharacterActions {
    #[serde(skip_serializing_if = "Option::is_none")]
    base: Option<ActionBase>,
    pub(super) people: BTreeMap<String, CharacterResources>,
    pub(super) records: BTreeMap<u64, CharacterActionRecord>,
    pub(super) publications: BTreeMap<u64, Publication>,
    pub(super) leaders: BTreeMap<String, CivicLeadership>,
    pub(super) policies: BTreeMap<String, [u16; 5]>,
    pub(super) district_ideology: BTreeMap<AdminId, [u16; 5]>,
    pub(super) covert_members: BTreeMap<String, BTreeSet<String>>,
    pub(super) offers: BTreeMap<u64, EquityOffer>,
    #[serde(default)] pub(super) leverage: BTreeMap<u64, LeverageDossier>,
    #[serde(default)] pub(super) sequence: u64,
}

/// Proportional integer transfer, with largest remainders and stable ideology-order ties.
/// No floating-point normalization and no creation/removal of ideological weight.
pub fn shift_ideology(mut bps: [u16; 5], target: Ideology, requested: u16) -> io::Result<[u16; 5]> {
    if bps.iter().map(|&n| u32::from(n)).sum::<u32>() != 10_000 { return Err(invalid("ideologies must sum to 10000 bps")); }
    let index = IDEOLOGIES.iter().position(|&i| i == target).unwrap();
    let available = BP - bps[index];
    let moved = requested.min(available);
    if moved == 0 { return Ok(bps); }
    let mut remainders = Vec::new();
    let mut paid = 0;
    for (i, value) in bps.iter_mut().enumerate() {
        if i == index { continue; }
        let product = u32::from(*value) * u32::from(moved);
        let loss = (product / u32::from(available)) as u16;
        remainders.push((std::cmp::Reverse(product % u32::from(available)), i));
        *value -= loss; paid += loss;
    }
    remainders.sort_unstable();
    for (_, i) in remainders.into_iter().take(usize::from(moved - paid)) { bps[i] -= 1; }
    bps[index] += moved;
    Ok(bps)
}

fn catalog() -> io::Result<&'static IdeologyCatalog> {
    static CATALOG: OnceLock<io::Result<IdeologyCatalog>> = OnceLock::new();
    CATALOG.get_or_init(IdeologyCatalog::load).as_ref().map_err(|e| invalid(e.to_string()))
}
fn draw(actor: &str, id: u64, minute: i64) -> u16 {
    // Stable simulation PRNG; consumes the persisted global sequence, not user-chosen request IDs.
    let mut seed = id.wrapping_mul(0x9e3779b97f4a7c15) ^ minute as u64;
    for b in actor.bytes() { seed = (seed ^ u64::from(b)).wrapping_mul(0x100000001b3); }
    seed ^= seed >> 30; seed = seed.wrapping_mul(0xbf58476d1ce4e5b9);
    seed ^= seed >> 27; seed = seed.wrapping_mul(0x94d049bb133111eb);
    ((seed ^ (seed >> 31)) % 10000) as u16
}

impl InitialWorld {
    pub(super) fn close_action_payments(&mut self, cutoff: i64, live: &mut crate::formal_ledger::Retention) {
        for r in self.character_actions.records.values_mut() {
            if r.settled.is_some() { continue; }
            let fee = r.reference();
            let principal = if matches!(r.order, CharacterAction::SubvertTroops { .. }) {
                format!("character-subversion:{}", r.id)
            } else { format!("character-equity:{}", r.id) };
            if r.completed_minute.is_none_or(|m| m >= cutoff)
                || self.ledger.disputed(&fee) || self.ledger.disputed(&principal) {
                live.ids.extend([fee, principal]);
                continue;
            }
            let capital = self.ledger.payment(&principal).map_or(0, |p| p.amount);
            r.settled = self.ledger.payment(&fee).map(|p| (p.amount, capital));
        }
        for p in self.character_actions.publications.values_mut() {
            p.settled_through = cutoff;
        }
    }

    pub fn character_resources(&self, actor: &str) -> Option<CharacterResources> {
        self.identities.contains_key(actor).then(|| self.character_actions.people.get(actor).cloned().unwrap_or_default())
    }
    pub fn character_action_records(&self) -> impl Iterator<Item = &CharacterActionRecord> { self.character_actions.records.values() }
    pub fn publications(&self) -> impl Iterator<Item = &Publication> { self.character_actions.publications.values() }
    pub fn character_action(&self, id: u64) -> Option<&CharacterActionRecord> { self.character_actions.records.get(&id) }
    pub(crate) fn character_action_busy(&self, actor: &str) -> bool {
        self.character_actions.records.values().any(|r| r.actor == actor && r.outcome == ActionOutcome::Pending)
    }
    pub fn civic_leader(&self, organization: &str) -> Option<&str> {
        if self.civic_retired(organization) { return None; }
        if let Some(chapter) = self.civic_chapter(organization) {
            return self.population.unit_for_person(&chapter.coordinator).map(|_| chapter.coordinator.as_str());
        }
        self.character_actions.leaders.get(organization).map(|r| r.leader.as_str())
            .or_else(|| self.civic_organization(organization)?.leader_person_id.as_deref())
            .filter(|person| self.population.unit_for_person(person).is_some())
    }
    pub fn organization_control_bps(&self, organization: &str, actor: &str) -> u16 {
        if self.population.unit_for_person(actor).is_none() || !self.character_is_member(organization, actor) { return 0; }
        let own = self.character_actions.people.get(actor).and_then(|p| p.influence.get(organization)).copied().unwrap_or(0) as u64;
        let total: u64 = self.character_actions.people.iter().filter(|(person, _)|
            self.population.unit_for_person(person).is_some() && self.character_is_member(organization, person))
            .map(|(_, p)| u64::from(p.influence.get(organization).copied().unwrap_or(0))).sum();
        let incumbent = self.civic_leader(organization);
        ((own + if incumbent == Some(actor) { 2500 } else { 0 }) * 10000 / (total + 2500)) as u16
    }
    pub fn can_propose_faction_policy(&self, organization: &str, actor: &str) -> bool {
        self.population.unit_for_person(actor).is_some() && self.character_is_member(organization, actor)
            && self.character_actions.people.get(actor).and_then(|p| p.influence.get(organization)).is_some_and(|&n| n >= 2000)
    }
    pub fn organization_policy_bps(&self, organization: &str) -> Option<[u16; 5]> {
        let civic = self.civic_organization(organization)?;
        self.character_actions.policies.get(organization).copied()
            .or_else(|| catalog().ok()?.query(&civic.polity, &civic.district).map(|p| p.distribution.basis_points()))
    }
    // Ideology priors belong to the opening population; annexation cannot reset them.
    pub(super) fn district_identity(&self, district: AdminId) -> io::Result<(String, String)> {
        if let Some(region) = self.administrative_opening.region_id(district) {
            if let Some(polity) = self.administrative_opening.initial.get(district).and_then(|s| s.legal_polity_id.as_deref()) {
                return Ok((polity.trim_start_matches("state:").into(), region.into()));
            }
        }
        // Static civic identities also resolve their registered districts in source-only checkouts.
        let civic = self.organizations().find_map(|o| self.civic_organization(&o.id).filter(|c| c.district_id == Some(district)))
            .ok_or_else(|| invalid("district has no known political identity"))?;
        Ok((civic.polity.clone(), civic.district.clone()))
    }
    pub fn district_ideology_bps(&self, district: AdminId) -> io::Result<[u16; 5]> {
        self.district_ideology_with_crises(district, || self.crisis_ideology_shift(district))
    }

    pub(super) fn district_ideology_with_crises(&self, district: AdminId, crisis_shift: impl FnOnce() -> u16) -> io::Result<[u16; 5]> {
        let mut values = self.district_civic_ideology_bps(district)?;
        if let Some(effects) = self.district_war_effects(district) {
            // Antiwar sentiment weakens militarism; radicalization amplifies the
            // locally stronger socialist/nationalist pole, not a universal ideology.
            let moved = values[4].min(effects.antiwar_bp);
            values[4] -= moved; values[1] += moved;
            let target = if values[3] >= values[2] { Ideology::Socialist } else { Ideology::Nationalist };
            values = shift_ideology(values, target, effects.radicalization_bp)?;
        }
        let shift = crisis_shift().saturating_add(self.district_backlash(district));
        if shift > 0 { values = shift_ideology(values, Ideology::Socialist, shift)?; }
        Ok(values)
    }
    pub(super) fn prepare_crisis_baselines(&mut self) {
        use rayon::prelude::*;
        let Some(book) = &self.administrative_market_book else { return };
        let ids = book.districts.keys().filter(|id| !self.intraday.civic.contains_key(*id)
            && !self.character_actions.district_ideology.contains_key(*id)
            && self.administrative_opening.region_id(**id).is_some()
            && self.administrative_opening.initial.get(**id).and_then(|s| s.legal_polity_id.as_ref()).is_some())
            .copied().collect::<Vec<_>>();
        let added = ids.into_par_iter().filter_map(|id| {
            self.district_civic_ideology_bps(id).ok().map(|v| (id, v))
        }).collect::<Vec<_>>();
        self.intraday.civic.extend(added);
    }

    pub(super) fn district_civic_ideology_bps(&self, district: AdminId) -> io::Result<[u16; 5]> {
        if let Some(bps) = self.character_actions.district_ideology.get(&district) { return Ok(*bps); }
        if let Some(bps) = self.intraday.civic.get(&district) { return Ok(*bps); }
        let (polity, region) = self.district_identity(district)?;
        catalog()?.query(&polity, &region).map(|p| p.distribution.basis_points()).ok_or_else(|| invalid("district lacks ideology baseline"))
    }
    fn character_is_member(&self, organization: &str, actor: &str) -> bool {
        self.organization_has_member(organization, actor)
            || self.character_actions.covert_members.get(organization).is_some_and(|m| m.contains(actor))
    }
}
