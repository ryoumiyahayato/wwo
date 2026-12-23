//! Technology v2: retained knowledge and individually owned paper copies.
//!
//! This module owns neither migration policy nor transaction settlement. The host
//! records a completed move / sale / seizure here; none of those events creates
//! money, labour, equipment, or capacity. Production checks are read-only.

use serde::{Deserialize, Serialize};
use std::borrow::Borrow;
use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};

pub const BLUEPRINT_SCHEMA_VERSION: u16 = 1;

/// World IDs are stable external IDs, not translated display names or indices.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct KnowledgeRecord {
    pub technology_id: String,
}

impl Borrow<str> for KnowledgeRecord {
    fn borrow(&self) -> &str {
        &self.technology_id
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HolderKind {
    Person,
    OrganizationWarehouse,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Holder {
    kind: HolderKind,
    country_id: String,
    // A person's memory or this organization's archive, never its inventory.
    knowledge: BTreeSet<KnowledgeRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Custody {
    Held { holder_id: String },
    Lost { country_id: String },
    Impounded { warehouse_id: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaperCondition {
    Legible,
    Unreadable,
}

/// The containing map key is the unique physical item ID. Custody is stored
/// once; a person's carried items move with the person without rewriting them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintItem {
    pub technology_id: String,
    pub condition: PaperCondition,
    pub custody: Custody,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transfer {
    Delivery,
    SettledSale,
    Theft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlueprintError {
    InvalidId,
    DuplicateId,
    UnknownHolder,
    UnknownItem,
    WrongHolderKind,
    WrongCustody,
    DifferentCountry,
    SameHolder,
    NotKnown,
    Unreadable,
    UnsupportedVersion(u16),
}

impl std::fmt::Display for BlueprintError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for BlueprintError {}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u16,
    holders: BTreeMap<String, Holder>,
    items: BTreeMap<String, BlueprintItem>,
}

/// A versioned section for later host save integration, not a new save service.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BlueprintRegistry(#[serde(deserialize_with = "deserialize_checked")] Snapshot);

fn deserialize_checked<'de, D>(d: D) -> Result<Snapshot, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let snapshot = Snapshot::deserialize(d)?;
    validate_snapshot(&snapshot).map_err(serde::de::Error::custom)?;
    Ok(snapshot)
}

fn valid_id(id: &str) -> Result<(), BlueprintError> {
    if id.is_empty() || id.trim() != id {
        Err(BlueprintError::InvalidId)
    } else {
        Ok(())
    }
}

fn validate_snapshot(s: &Snapshot) -> Result<(), BlueprintError> {
    if s.version != BLUEPRINT_SCHEMA_VERSION {
        return Err(BlueprintError::UnsupportedVersion(s.version));
    }
    for (id, h) in &s.holders {
        valid_id(id)?;
        valid_id(&h.country_id)?;
        for k in &h.knowledge {
            valid_id(&k.technology_id)?;
        }
    }
    for (id, item) in &s.items {
        valid_id(id)?;
        valid_id(&item.technology_id)?;
        match &item.custody {
            Custody::Held { holder_id } => {
                s.holders
                    .get(holder_id)
                    .ok_or(BlueprintError::UnknownHolder)?;
            }
            Custody::Lost { country_id } => valid_id(country_id)?,
            Custody::Impounded { warehouse_id } => {
                let h = s
                    .holders
                    .get(warehouse_id)
                    .ok_or(BlueprintError::UnknownHolder)?;
                if h.kind != HolderKind::OrganizationWarehouse {
                    return Err(BlueprintError::WrongHolderKind);
                }
            }
        }
    }
    Ok(())
}

impl Default for BlueprintRegistry {
    fn default() -> Self {
        Self(Snapshot {
            version: BLUEPRINT_SCHEMA_VERSION,
            holders: BTreeMap::new(),
            items: BTreeMap::new(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeEligibility {
    pub retained_knowledge: bool,
    pub legible_copies: BTreeSet<String>,
}

impl KnowledgeEligibility {
    pub fn may_adopt(&self) -> bool {
        self.retained_knowledge || !self.legible_copies.is_empty()
    }
}

/// A *recipe-specific*, local snapshot provided by the authoritative host.
/// Each flag means the full requirement is met, not just a nonzero balance.
pub struct ProductionReadiness<'a> {
    pub holder_id: &'a str,
    pub country_id: &'a str,
    pub technology_id: &'a str,
    pub suitable_site: bool,
    pub required_equipment: bool,
    pub qualified_labor: bool,
    pub first_batch_inputs: bool,
    pub available_funds: bool,
}

impl BlueprintRegistry {
    fn holder(&self, id: &str) -> Result<&Holder, BlueprintError> {
        self.0.holders.get(id).ok_or(BlueprintError::UnknownHolder)
    }

    /// Only retained shop knowledge; do not backdate a transferable paper.
    pub(crate) fn remembers_at(&self, holder: &str, country: &str, tech: &str) -> bool {
        self.0.holders.get(holder).is_some_and(|h| h.country_id == country && Self::knows(h, tech))
    }

    pub(super) fn kind(&self, holder: &str) -> Result<HolderKind, BlueprintError> {
        Ok(self.holder(holder)?.kind)
    }

    /// Publish both invention outcomes as one transaction without cloning all
    /// world holdings. No state is touched until each fallible check has passed.
    pub(super) fn publish_invention(
        &mut self, inventor: &str, technology: &str, paper: &str,
    ) -> Result<(), BlueprintError> {
        valid_id(technology)?;
        valid_id(paper)?;
        let h = self.0.holders.get_mut(inventor).ok_or(BlueprintError::UnknownHolder)?;
        let Entry::Vacant(slot) = self.0.items.entry(paper.into()) else {
            return Err(BlueprintError::DuplicateId);
        };
        h.knowledge.insert(KnowledgeRecord { technology_id: technology.into() });
        slot.insert(BlueprintItem {
            technology_id: technology.into(),
            condition: PaperCondition::Legible,
            custody: Custody::Held { holder_id: inventor.into() },
        });
        Ok(())
    }

    pub fn item(&self, id: &str) -> Result<&BlueprintItem, BlueprintError> {
        self.0.items.get(id).ok_or(BlueprintError::UnknownItem)
    }

    pub fn register_holder(
        &mut self,
        id: &str,
        kind: HolderKind,
        country: &str,
    ) -> Result<(), BlueprintError> {
        valid_id(id)?;
        valid_id(country)?;
        match self.0.holders.entry(id.into()) {
            Entry::Vacant(v) => {
                v.insert(Holder {
                    kind,
                    country_id: country.into(),
                    knowledge: BTreeSet::new(),
                });
                Ok(())
            }
            Entry::Occupied(_) => Err(BlueprintError::DuplicateId),
        }
    }

    /// Entry point for achieved invention / preexisting knowledge, not a
    /// shortcut used when paper changes hands. Already learned is idempotent.
    pub fn record_knowledge(
        &mut self,
        holder: &str,
        technology: &str,
    ) -> Result<bool, BlueprintError> {
        valid_id(technology)?;
        Ok(self
            .0
            .holders
            .get_mut(holder)
            .ok_or(BlueprintError::UnknownHolder)?
            .knowledge
            .insert(KnowledgeRecord {
                technology_id: technology.into(),
            }))
    }

    fn knows(h: &Holder, technology: &str) -> bool {
        h.knowledge.contains(technology)
    }

    fn colocated(&self, from: &str, to: &str) -> Result<(), BlueprintError> {
        let source = self.holder(from)?;
        let target = self.holder(to)?;
        if from == to {
            return Err(BlueprintError::SameHolder);
        }
        if source.country_id != target.country_id {
            return Err(BlueprintError::DifferentCountry);
        }
        Ok(())
    }

    /// Call after an actual lesson/training event. Country equality is only
    /// a consistency check; it never starts instruction automatically.
    pub fn teach(
        &mut self,
        teacher: &str,
        student: &str,
        technology: &str,
    ) -> Result<bool, BlueprintError> {
        self.colocated(teacher, student)?;
        if !Self::knows(self.holder(teacher)?, technology) {
            return Err(BlueprintError::NotKnown);
        }
        self.record_knowledge(student, technology)
    }

    pub fn transcribe(
        &mut self,
        holder: &str,
        technology: &str,
        new_item: &str,
    ) -> Result<(), BlueprintError> {
        valid_id(new_item)?;
        if !Self::knows(self.holder(holder)?, technology) {
            return Err(BlueprintError::NotKnown);
        }
        match self.0.items.entry(new_item.into()) {
            Entry::Vacant(v) => {
                v.insert(BlueprintItem {
                    technology_id: technology.into(),
                    condition: PaperCondition::Legible,
                    custody: Custody::Held {
                        holder_id: holder.into(),
                    },
                });
                Ok(())
            }
            Entry::Occupied(_) => Err(BlueprintError::DuplicateId),
        }
    }

    fn held_mut(&mut self, item: &str, holder: &str) -> Result<&mut BlueprintItem, BlueprintError> {
        let i = self
            .0
            .items
            .get_mut(item)
            .ok_or(BlueprintError::UnknownItem)?;
        if !matches!(&i.custody, Custody::Held { holder_id } if holder_id == holder) {
            return Err(BlueprintError::WrongCustody);
        }
        Ok(i)
    }

    /// A gift, a paid sale, and a theft differ in their upstream event, not
    /// in how many physical copies (one) move. Never copies retained knowledge.
    pub fn transfer(
        &mut self,
        item: &str,
        from: &str,
        to: &str,
        _event: Transfer,
    ) -> Result<(), BlueprintError> {
        self.colocated(from, to)?;
        self.held_mut(item, from)?.custody = Custody::Held {
            holder_id: to.into(),
        };
        Ok(())
    }

    /// Deliberately studying a legible copy is distinct from possessing it.
    pub fn learn_from_copy(&mut self, holder: &str, item: &str) -> Result<bool, BlueprintError> {
        let i = self.held_mut(item, holder)?;
        if i.condition == PaperCondition::Unreadable {
            return Err(BlueprintError::Unreadable);
        }
        let technology = i.technology_id.clone();
        self.record_knowledge(holder, &technology)
    }

    pub fn damage(&mut self, item: &str, holder: &str) -> Result<(), BlueprintError> {
        self.held_mut(item, holder)?.condition = PaperCondition::Unreadable;
        Ok(())
    }

    pub fn lose(&mut self, item: &str, holder: &str) -> Result<(), BlueprintError> {
        let country_id = self.holder(holder)?.country_id.clone();
        self.held_mut(item, holder)?.custody = Custody::Lost { country_id };
        Ok(())
    }

    pub fn impound(
        &mut self,
        item: &str,
        from: &str,
        warehouse: &str,
    ) -> Result<(), BlueprintError> {
        self.colocated(from, warehouse)?;
        if self.holder(warehouse)?.kind != HolderKind::OrganizationWarehouse {
            return Err(BlueprintError::WrongHolderKind);
        }
        self.held_mut(item, from)?.custody = Custody::Impounded {
            warehouse_id: warehouse.into(),
        };
        Ok(())
    }

    pub fn move_person(&mut self, person: &str, to_country: &str) -> Result<(), BlueprintError> {
        valid_id(to_country)?;
        let h = self
            .0
            .holders
            .get_mut(person)
            .ok_or(BlueprintError::UnknownHolder)?;
        if h.kind != HolderKind::Person {
            return Err(BlueprintError::WrongHolderKind);
        }
        h.country_id = to_country.into();
        Ok(())
    }

    /// A fresh view for this actor, country and process. A previous result is
    /// not a permit: departure, loss, sale, damage or seizure takes effect now.
    pub fn knowledge_eligibility(
        &self,
        holder: &str,
        country: &str,
        technology: &str,
    ) -> Result<KnowledgeEligibility, BlueprintError> {
        let h = self.holder(holder)?;
        let mut e = KnowledgeEligibility {
            retained_knowledge: false,
            legible_copies: BTreeSet::new(),
        };
        if h.country_id == country {
            e.retained_knowledge = Self::knows(h, technology);
            e.legible_copies.extend(self.0.items.iter().filter(|(_, i)| {
                i.technology_id == technology && i.condition == PaperCondition::Legible &&
                matches!(&i.custody, Custody::Held { holder_id } if holder_id == holder)
            }).map(|(id, _)| id.clone()));
        }
        Ok(e)
    }

    pub fn can_start_production(
        &self,
        local: &ProductionReadiness<'_>,
    ) -> Result<bool, BlueprintError> {
        Ok(self
            .knowledge_eligibility(local.holder_id, local.country_id, local.technology_id)?
            .may_adopt()
            && local.suitable_site
            && local.required_equipment
            && local.qualified_labor
            && local.first_batch_inputs
            && local.available_funds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TECH: &str = "loom";
    const INVENTOR: &str = "engineer";
    const COURIER: &str = "traveller";
    const ARCHIVE: &str = "firm";

    fn setup() -> BlueprintRegistry {
        let mut r = BlueprintRegistry::default();
        r.register_holder(INVENTOR, HolderKind::Person, "GBR")
            .unwrap();
        r.register_holder(COURIER, HolderKind::Person, "GBR")
            .unwrap();
        r.register_holder(ARCHIVE, HolderKind::OrganizationWarehouse, "GBR")
            .unwrap();
        r.register_holder("customs", HolderKind::OrganizationWarehouse, "JPN")
            .unwrap();
        assert!(r.record_knowledge(INVENTOR, TECH).unwrap());
        r
    }

    fn eligible(r: &BlueprintRegistry, who: &str, where_: &str) -> bool {
        r.knowledge_eligibility(who, where_, TECH)
            .unwrap()
            .may_adopt()
    }

    fn ready<'a>(who: &'a str, country: &'a str) -> ProductionReadiness<'a> {
        ProductionReadiness {
            holder_id: who,
            country_id: country,
            technology_id: TECH,
            suitable_site: true,
            required_equipment: true,
            qualified_labor: true,
            first_batch_inputs: true,
            available_funds: true,
        }
    }

    #[test]
    fn copies_and_a_settled_sale_do_not_consume_memory_or_duplicate_items() {
        let mut r = setup();
        r.transcribe(INVENTOR, TECH, "p1").unwrap();
        r.transcribe(INVENTOR, TECH, "p2").unwrap();
        r.transfer("p1", INVENTOR, ARCHIVE, Transfer::SettledSale)
            .unwrap();
        let original = r.knowledge_eligibility(INVENTOR, "GBR", TECH).unwrap();
        assert!(original.retained_knowledge);
        assert_eq!(original.legible_copies, ["p2".into()].into());
        let buyer = r.knowledge_eligibility(ARCHIVE, "GBR", TECH).unwrap();
        assert!(!buyer.retained_knowledge);
        assert_eq!(buyer.legible_copies, ["p1".into()].into());
        assert_eq!(
            r.transcribe(ARCHIVE, TECH, "p3"),
            Err(BlueprintError::NotKnown)
        );
        assert_eq!(
            r.transcribe(INVENTOR, TECH, "p1"),
            Err(BlueprintError::DuplicateId)
        );
        assert_eq!(
            r.transfer("p1", INVENTOR, COURIER, Transfer::SettledSale),
            Err(BlueprintError::WrongCustody)
        );
    }

    #[test]
    fn theft_then_impound_moves_the_one_paper_not_the_inventors_knowledge() {
        let mut r = setup();
        r.transcribe(INVENTOR, TECH, "p").unwrap();
        r.transfer("p", INVENTOR, COURIER, Transfer::Theft).unwrap();
        r.move_person(COURIER, "JPN").unwrap();
        assert!(eligible(&r, COURIER, "JPN"));
        assert_eq!(
            r.impound("p", COURIER, ARCHIVE),
            Err(BlueprintError::DifferentCountry)
        );
        r.impound("p", COURIER, "customs").unwrap();
        assert!(!eligible(&r, COURIER, "JPN"));
        assert!(!eligible(&r, "customs", "JPN")); // sealed evidence, not their process
        assert_eq!(
            r.item("p").unwrap().custody,
            Custody::Impounded {
                warehouse_id: "customs".into()
            }
        );
        assert_eq!(
            r.learn_from_copy(COURIER, "p"),
            Err(BlueprintError::WrongCustody)
        );
        assert!(
            r.knowledge_eligibility(INVENTOR, "GBR", TECH)
                .unwrap()
                .retained_knowledge
        );
    }

    #[test]
    fn migration_moves_access_not_resources_and_every_requirement_blocks_individually() {
        let mut r = setup();
        r.transcribe(INVENTOR, TECH, "p").unwrap();
        r.transfer("p", INVENTOR, COURIER, Transfer::Delivery)
            .unwrap();
        for destination in ["JPN", "BRA", "EGY"] {
            r.move_person(COURIER, destination).unwrap();
            assert!(!eligible(&r, COURIER, "GBR"));
            assert!(eligible(&r, COURIER, destination));
            let local = ready(COURIER, destination);
            assert!(r.can_start_production(&local).unwrap());
            for missing in [
                ProductionReadiness {
                    suitable_site: false,
                    ..local
                },
                ProductionReadiness {
                    required_equipment: false,
                    ..local
                },
                ProductionReadiness {
                    qualified_labor: false,
                    ..local
                },
                ProductionReadiness {
                    first_batch_inputs: false,
                    ..local
                },
                ProductionReadiness {
                    available_funds: false,
                    ..local
                },
                ProductionReadiness {
                    country_id: "GBR",
                    ..local
                },
                ProductionReadiness {
                    technology_id: "other",
                    ..local
                },
                ProductionReadiness {
                    required_equipment: false,
                    first_batch_inputs: false,
                    ..local
                },
            ] {
                assert!(!r.can_start_production(&missing).unwrap());
            }
        }
        r.move_person(INVENTOR, "JPN").unwrap();
        assert!(eligible(&r, INVENTOR, "JPN")); // no paper required
        assert!(!eligible(&r, INVENTOR, "GBR"));
        assert!(!r.can_start_production(&ready("customs", "JPN")).unwrap());
        assert_eq!(
            r.move_person("customs", "BRA"),
            Err(BlueprintError::WrongHolderKind)
        );
    }

    #[test]
    fn instruction_is_non_rival_and_archives_can_transcribe_and_teach() {
        let mut r = setup();
        assert!(r.teach(INVENTOR, ARCHIVE, TECH).unwrap());
        assert!(!r.teach(INVENTOR, ARCHIVE, TECH).unwrap());
        r.transcribe(ARCHIVE, TECH, "archival-copy").unwrap();
        assert!(r.teach(ARCHIVE, COURIER, TECH).unwrap());
        assert!(
            r.knowledge_eligibility(ARCHIVE, "GBR", TECH)
                .unwrap()
                .retained_knowledge
        );
        r.move_person(COURIER, "BRA").unwrap();
        assert!(eligible(&r, COURIER, "BRA"));
        assert_eq!(
            r.teach(INVENTOR, COURIER, TECH),
            Err(BlueprintError::DifferentCountry)
        );
    }

    #[test]
    fn loss_damage_and_learning_are_separate_transitions() {
        let mut r = setup();
        r.transcribe(INVENTOR, TECH, "legible").unwrap();
        r.transfer("legible", INVENTOR, COURIER, Transfer::Delivery)
            .unwrap();
        r.damage("legible", COURIER).unwrap();
        assert!(!eligible(&r, COURIER, "GBR"));
        assert_eq!(
            r.learn_from_copy(COURIER, "legible"),
            Err(BlueprintError::Unreadable)
        );
        r.transcribe(INVENTOR, TECH, "fresh").unwrap();
        r.transfer("fresh", INVENTOR, COURIER, Transfer::Delivery)
            .unwrap();
        assert!(r.learn_from_copy(COURIER, "fresh").unwrap());
        r.lose("fresh", COURIER).unwrap();
        r.move_person(COURIER, "JPN").unwrap();
        let view = r.knowledge_eligibility(COURIER, "JPN", TECH).unwrap();
        assert!(view.retained_knowledge && view.legible_copies.is_empty());
        assert_eq!(
            r.item("fresh").unwrap().custody,
            Custody::Lost {
                country_id: "GBR".into()
            }
        );
        assert!(eligible(&r, INVENTOR, "GBR"));
    }

    #[test]
    fn snapshot_order_is_independent_of_insertion_and_round_trips_byte_for_byte() {
        let make = |reversed: bool| {
            let mut r = BlueprintRegistry::default();
            let mut ids = ["one", "two", "three"];
            if reversed {
                ids.reverse();
            }
            for id in ids {
                r.register_holder(id, HolderKind::Person, "BRA").unwrap();
                for tech in ids {
                    r.record_knowledge(id, tech).unwrap();
                    r.transcribe(id, tech, &format!("{id}:{tech}")).unwrap();
                }
            }
            r.damage("two:one", "two").unwrap();
            r.transfer("one:three", "one", "three", Transfer::Delivery)
                .unwrap();
            r.lose("three:three", "three").unwrap();
            serde_json::to_vec(&r).unwrap()
        };
        let bytes = make(false);
        assert_eq!(bytes, make(true));
        let restored: BlueprintRegistry = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(bytes, serde_json::to_vec(&restored).unwrap());
        assert_eq!(
            restored.item("one:three").unwrap().custody,
            Custody::Held {
                holder_id: "three".into()
            }
        );
        assert_eq!(
            restored.item("two:one").unwrap().condition,
            PaperCondition::Unreadable
        );
    }

    #[test]
    fn invalid_save_cannot_fabricate_owners_or_skip_schema_version() {
        let mut r = setup();
        r.transcribe(INVENTOR, TECH, "p").unwrap();
        let original = serde_json::to_value(&r).unwrap();
        let mut wrong_version = original.clone();
        wrong_version["version"] = 999.into();
        assert!(serde_json::from_value::<BlueprintRegistry>(wrong_version).is_err());
        let mut missing_version = original.clone();
        missing_version.as_object_mut().unwrap().remove("version");
        assert!(serde_json::from_value::<BlueprintRegistry>(missing_version).is_err());
        let mut orphan = original.clone();
        orphan["items"]["p"]["custody"]["Held"]["holder_id"] = "unknown".into();
        assert!(serde_json::from_value::<BlueprintRegistry>(orphan).is_err());
        let mut bad_seizure = original;
        bad_seizure["items"]["p"]["custody"] =
            serde_json::json!({"Impounded":{"warehouse_id": INVENTOR}});
        assert!(serde_json::from_value::<BlueprintRegistry>(bad_seizure).is_err());
    }
}
