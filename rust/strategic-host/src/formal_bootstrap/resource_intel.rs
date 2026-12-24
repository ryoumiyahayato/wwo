//! Resource knowledge comes from observed outcrops, backed surveys and exact
//! site evidence. A display query never discovers or finances an asset.
#[path = "military_reports.rs"]
mod military_reports;

use super::{character_actions::LeverageSource, dynamic_crises::Scope, invalid, InitialWorld, MINUTES_PER_DAY};
use crate::{
    formal_bootstrap::market_party::OrgId,
    resource_layers::{
        contract::{ResourceObserver, ViewerScope},
        hoards_treasures::Evidence,
    },
    transport::map_data::distance_km,
};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeSet, VecDeque}, io};

const RETENTION: i64 = 60 * MINUTES_PER_DAY;
const CAPACITY: usize = 256;
const WALKING_SURVEY_KM: f64 = 1.0;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Holder { Person(String), Organization(OrgId) }

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Subject { Outcrop(String), Survey(String), Cache(u64) }

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Clue { holder: Holder, subject: Subject, minute: i64 }

#[derive(Default, Serialize, Deserialize)]
#[serde(from = "SavedClues")]
pub(super) struct ResourceClues {
    clues: VecDeque<Clue>,
    #[serde(default, skip_serializing_if = "military_reports::Posts::is_empty")]
    posts: military_reports::Posts,
}

/// Pre-L saves contain the bare resource-clue sequence.
#[derive(Deserialize)]
#[serde(untagged)]
enum SavedClues { Legacy(VecDeque<Clue>), Current(CurrentClues) }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CurrentClues {
    #[serde(default)] clues: VecDeque<Clue>,
    #[serde(default)] posts: military_reports::Posts,
}
impl From<SavedClues> for ResourceClues {
    fn from(s: SavedClues) -> Self {
        match s {
            SavedClues::Legacy(clues) => Self { clues, posts: Default::default() },
            SavedClues::Current(CurrentClues { clues, posts }) => Self { clues, posts },
        }
    }
}

impl ResourceClues {
    pub(super) fn finish_post_restore(&mut self) { self.posts.finish_restore(); }

    pub(super) fn is_empty(&self) -> bool { self.clues.is_empty() && self.posts.is_empty() }

    fn retain_fact(&mut self, holder: Holder, subject: Subject, minute: i64) -> bool {
        self.clues.retain(|clue| minute.saturating_sub(clue.minute) < RETENTION);
        if let Some(index) = self.clues.iter().position(|clue| clue.holder == holder && clue.subject == subject) {
            if self.clues[index].minute == minute { return false; }
            // Renew the single observation after a real revisit; do not
            // append another row for the same site and holder.
            self.clues.remove(index);
        }
        if self.clues.len() == CAPACITY { self.clues.pop_front(); }
        self.clues.push_back(Clue { holder, subject, minute });
        true
    }

    pub(super) fn validate(&self, world: &InitialWorld, minute: i64) -> io::Result<()> {
        self.posts.validate(world, minute)?;
        let mut last = 0;
        let mut keys = BTreeSet::new();
        let ids = (!self.clues.is_empty()).then(|| world.minerals().iter().map(|(_, _, m)| m.id()).collect::<BTreeSet<_>>());
        if self.clues.len() > CAPACITY { return Err(invalid("resource clue capacity exceeded")); }
        for clue in &self.clues {
            let source = match &clue.subject {
                Subject::Outcrop(id) | Subject::Survey(id) => ids.as_ref().is_some_and(|ids| ids.contains(id.as_str())),
                Subject::Cache(id) => *id > 0 && *id <= world.resource_hoards().last_issued_site(),
            };
            let holder = match &clue.holder {
                Holder::Person(person) => world.identities.contains_key(person),
                Holder::Organization(org) => world.organization(org.as_str()).is_some(),
            };
            if !source || !holder || !(last..=minute).contains(&clue.minute)
                || !keys.insert((&clue.holder, &clue.subject))
            {
                return Err(invalid("invalid saved resource clue"));
            }
            last = clue.minute;
        }
        Ok(())
    }
}

impl InitialWorld {
    fn can_view_org_resources(&self, actor: &str, org: &str) -> bool {
        self.organization(org).is_some()
            && (self.civic_leader(org) == Some(actor) || self.org_can_operate(org, actor))
    }

    /// Authorized representative view. A caller cannot supply another actor
    /// or a fabricated organization membership.
    pub fn resource_viewer_for_organization(&self, organization: &str) -> Option<ViewerScope> {
        let org = self.market_org_id(organization).ok()?;
        if !self.player_alive() || !self.can_view_org_resources(&self.player, org.as_str()) { return None; }
        Some(ViewerScope::Observer(self.resource_observer_for_player(Some(org))))
    }

    pub(super) fn valid_resource_observer(&self, observer: &ResourceObserver) -> bool {
        observer.actor() == Some(self.player.as_str()) && self.player_alive()
            && observer.now_minute() == self.clock.snapshot().total_minutes
            && observer.acting_for().is_none_or(|id| self.can_view_org_resources(&self.player, id.as_str()))
    }

    pub(super) fn remember_mineral_report(&mut self, sponsor: &str, mine: String, deep: bool, minute: i64) {
        let holder = if sponsor == self.player {
            Holder::Person(sponsor.to_owned())
        } else if let Ok(org) = self.market_org_id(sponsor) {
            Holder::Organization(org)
        } else {
            return;
        };
        let subject = if deep { Subject::Survey(mine) } else { Subject::Outcrop(mine) };
        self.resource_clues.retain_fact(holder, subject, minute);
    }

    /// Inspect the protagonist's physical surroundings. A preliminary outcrop
    /// grants a map clue, not discovery of reserves, ownership, or extraction.
    /// A cache clue must come from a live site actually present at the scene.
    /// Private household caches also require a current district dossier and
    /// binding of that specific dossier to that specific observed cache.
    pub fn inspect_local_resource_clues(&mut self, organization: Option<&str>) -> io::Result<usize> {
        if !self.player_alive() { return Err(invalid("当前没有能勘看现场的人物。")); }
        let actor = self.player.clone();
        let location = self.character_location(&actor).ok_or_else(|| invalid("人物在途中，不能勘看现场。"))?;
        let point = self.place_coordinates(location.place).ok_or_else(|| invalid("此地没有可用的现场位置。"))?;
        let district = location.admin_id.or_else(|| self.administrative_opening.district_at(point))
            .ok_or_else(|| invalid("现场未归入正式政区。"))?;
        let org = organization.map(|id| self.market_org_id(id)).transpose()?;
        if org.as_ref().is_some_and(|org| !self.can_view_org_resources(&actor, org.as_str())) {
            return Err(invalid("不具备代表该组织查阅勘察资料的权限。"));
        }
        let holder = org.as_ref().map_or_else(|| Holder::Person(actor.clone()), |org| Holder::Organization(org.clone()));
        let minute = self.clock.snapshot().total_minutes;
        let candidates = self.minerals().district(district.index() as u16)
            .filter(|(_, mine)| !mine.discovered() && distance_km(point, mine.anchor()) <= WALKING_SURVEY_KM)
            .map(|(_, mine)| mine.id().to_owned()).collect::<Vec<_>>();
        let mut recorded = 0;
        for id in candidates {
            recorded += usize::from(self.resource_clues.retain_fact(holder.clone(), Subject::Outcrop(id), minute));
        }
        for id in self.resource_hoards.nearby_field_sites(point, WALKING_SURVEY_KM, false) {
            recorded += usize::from(self.resource_clues.retain_fact(holder.clone(), Subject::Cache(id), minute));
        }
        let owned = self.resource_hoards.nearby_field_sites(point, WALKING_SURVEY_KM, true);
        if owned.is_empty() { return Ok(recorded); }
        let dossier_ids = self.character_leverage(&actor).filter(|dossier| {
            let LeverageSource::DynamicCrisis { crisis, .. } = &dossier.source else { return false; };
            self.character_leverage_available(&actor, dossier.id)
                && self.active_dynamic_crises().any(|row| row.id == *crisis && row.signal.scope == Scope::District(district))
        }).map(|dossier| dossier.id).collect::<Vec<_>>();
        for id in owned {
            for &dossier in &dossier_ids {
                let Some(proof) = Evidence::current(self, &actor, dossier, org.as_ref()) else { continue; };
                if self.resource_hoards.bind_discovery(id, &proof).is_ok() {
                    recorded += 1;
                    break;
                }
            }
        }
        Ok(recorded)
    }

    pub(super) fn fill_resource_clues(&self, observer: &mut ResourceObserver) {
        if let Some(actor) = observer.actor() {
            let holder = observer.acting_for().map_or_else(|| Holder::Person(actor.to_owned()), |id| Holder::Organization(id.clone()));
            let now = observer.now_minute();
            for clue in self.resource_clues.clues.iter().filter(|clue| {
                clue.holder == holder && (clue.minute..clue.minute.saturating_add(RETENTION)).contains(&now)
            }) {
                match &clue.subject {
                    Subject::Outcrop(id) => observer.register_geological_survey(&format!("deposit:{id}:survey"), &format!("deposit:{id}:charted")),
                    Subject::Survey(id) => observer.register_geological_survey(&format!("deposit:{id}:survey"), &format!("deposit:{id}:survey")),
                    Subject::Cache(id) => observer.register_field_cache(*id, clue.minute),
                }
            }
        }
    }

    pub(super) fn field_cache_entries(&self, observer: &ResourceObserver) -> Vec<crate::resource_layers::contract::ResourceEntry> {
        let Some(actor) = observer.actor() else { return Vec::new(); };
        if !self.valid_resource_observer(observer) { return Vec::new(); }
        let holder = observer.acting_for().map_or_else(|| Holder::Person(actor.to_owned()), |id| Holder::Organization(id.clone()));
        let now = self.clock.snapshot().total_minutes;
        self.resource_clues.clues.iter()
            .filter(|clue| clue.holder == holder && (clue.minute..clue.minute.saturating_add(RETENTION)).contains(&now))
            .filter_map(|clue| {
                let Subject::Cache(id) = &clue.subject else { return None; };
                self.resource_hoards.observe_field_site(*id, clue.minute, now)
            }).collect()
    }
}

