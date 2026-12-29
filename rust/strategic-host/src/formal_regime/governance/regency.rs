//! A reigning minor keeps the title. The regent alone holds the signature.
//! No common-law age, household relationship or private will confers a crown.
use super::*;
use crate::{
    formal_bootstrap::market_party::OrgId,
    formal_population::CohortSex,
    org_core::{Office, Principal},
};

struct OpeningRegency {
    government: &'static str,
    holder: &'static str,
    parent: &'static str,
    birthday: (u32, u32),
    majority_age: u16,
}

// Both people and their appointments are in government_offices_1900.json.
// Congress records the relationship and oath. The 1876 Constitution
// sets royal majority at sixteen (66), permits parental regency (67)
// and keeps the Council of Ministers in temporary charge during a
// vacancy with no other documented legal regent (70).
// https://www.congreso.es/es/cem/reyalfonsoxiii
// https://constitucion.congreso.es/estaticos/pdf/historicas/cons_1876.pdf#page=10
const OPENING: &[OpeningRegency] = &[OpeningRegency {
    government: "organization:gov_kingdom_of_spain",
    holder: "person:historical_alfonso_xiii",
    parent: "person:historical_maria_cristina",
    birthday: (5, 17),
    majority_age: 16,
}];

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Regency {
    pub(super) holder: String,
    pub(super) parent: String,
    pub(super) majority: (i64, u32, u32),
}

impl OpeningRegency {
    fn record(&self, world: &InitialWorld) -> io::Result<(Regency, CohortSex)> {
        let members = historical_offices()?;
        let lookup = |id: &str| members.iter().find(|o| o.organization == self.government && o.person == id);
        let holder = lookup(self.holder).ok_or_else(|| invalid("未找到在位君主的开局登记"))?;
        let parent = lookup(self.parent).ok_or_else(|| invalid("未找到摄政人的开局登记"))?;
        if !world.identities.contains_key(holder.person) || !world.identities.contains_key(parent.person) {
            return Err(invalid("摄政关系不能产生新人物"));
        }
        Ok((Regency {
            holder: holder.person.into(), parent: parent.person.into(),
            majority: (i64::from(holder.birth_year) + i64::from(self.majority_age), self.birthday.0, self.birthday.1),
        }, holder.sex))
    }
}

impl InitialWorld {
    /// Only fresh openings receive historical filiation. Restoring a save
    /// uses its own recorded family, articles and offices.
    pub(in crate::formal_bootstrap) fn initialize_opening_regencies(&mut self) -> io::Result<()> {
        for source in OPENING {
            let (term, sex) = source.record(self)?;
            let id = OrgId::new(source.government)?;
            let gov = self.regime_government(source.government).ok_or_else(|| invalid("缺少摄政政府"))?;
            if gov.clauses().head != HeadOfState::Hereditary
                || gov.cabinet().leader.as_ref() != Some(&term.parent)
                || !gov.cabinet().ministers.contains(&term.holder)
                || !self.org_registry.office_held_by(&id, &term.parent) {
                return Err(invalid("开局摄政人与在位君主登记不符"));
            }
            self.register_estate_child(&term.parent, &term.holder, sex)?;
            let mut office = Office::initial(Some(Principal::Person(term.holder.clone())), self.clock.current_day());
            office.acting = Some(Principal::Person(term.parent.clone()));
            self.commit_office(&id, office)?;
            self.regime.governance.0.get_mut(source.government).unwrap().regency = Some(term);
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn under_regency(&self, id: &str, person: &str) -> bool {
        self.regime_government(id).and_then(|g| g.regency.as_ref()).is_some_and(|r| r.holder == person)
    }

    /// Dissolving a regency or replacing the ministry does not make a minor
    /// an adult. The lower age applies solely to the reigning officeholder.
    pub(super) fn cabinet_age_qualified(&self, id: &str, person: &str) -> bool {
        if self.under_regency(id, person) { return false; }
        let Some(holder) = self.person(person) else { return false };
        let now = self.clock.current_date();
        if now.year > i64::from(holder.birth_year) + 18 { return true; }
        if self.person_age_years(person).is_ok_and(|age| age >= 18) { return true; }
        let Some(source) = OPENING.iter().find(|s| s.government == id && s.holder == person) else {
            return false;
        };
        let Some(gov) = self.regime_government(id) else { return false };
        let majority = (i64::from(holder.birth_year) + i64::from(source.majority_age),
            source.birthday.0, source.birthday.1);
        (now.year, now.month, now.day) >= majority
            && self.registered_child(source.parent, person)
            && gov.clauses().head == HeadOfState::Hereditary
            && self.reigning_holder(id, gov) == Some(person)
    }

    pub(in crate::formal_bootstrap) fn caretaker_for_regency(&self, id: &OrgId) -> Option<Principal> {
        self.regime_government(id.as_str())?.regency.as_ref()?;
        Some(Principal::Faction(self.org_registry.live(id).ok()?.ruling_faction()))
    }

    pub(in crate::formal_bootstrap) fn advance_regencies(&mut self) -> io::Result<()> {
        let today = self.clock.current_date();
        for source in OPENING {
            let raw = source.government;
            let Some(gov) = self.regime_government(raw) else { continue };
            let Some(term) = &gov.regency else { continue };
            if self.political_successor(raw).is_some() || (today.year, today.month, today.day) < term.majority {
                continue;
            }
            let id = OrgId::new(raw)?;
            let Some(mut office) = self.org_registry.office(&id).cloned() else { continue };
            if gov.clauses().head != HeadOfState::Hereditary
                || !self.registered_child(&term.parent, &term.holder)
                || !self.serves_government(raw, &term.holder)
                || !matches!(&office.incumbent, Some(Principal::Person(p)) if p == &term.holder) {
                continue;
            }
            // Coming of age ends only this statutory agency. It never
            // appoints a new sovereign or reopens an ended regency.
            office.acting = None;
            self.commit_office(&id, office)?;
            self.regime.governance.0.get_mut(raw).unwrap().regency = None;
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn validate_regencies(&self) -> io::Result<()> {
        for (raw, gov) in &self.regime.governance.0 {
            let Some(term) = &gov.regency else { continue };
            // Merged governments retain their historical records but no live
            // office. Their regency cannot attach to the acquiring polity.
            if self.political_successor(raw).is_some() { continue; }
            let source = OPENING.iter().find(|s| s.government == raw).ok_or_else(|| invalid("无法核对摄政登记"))?;
            let id = OrgId::new(raw)?;
            let office = self.org_registry.office(&id).ok_or_else(|| invalid("缺少摄政职务"))?;
            if source.record(self)?.0 != *term || gov.clauses().head != HeadOfState::Hereditary
                || !self.registered_child(&term.parent, &term.holder)
                || !gov.cabinet().ministers.contains(&term.holder)
                || !matches!(&office.incumbent, Some(Principal::Person(p)) if p == &term.holder)
                || !match &office.acting {
                    Some(Principal::Person(p)) => p == &term.parent && gov.cabinet().leader.as_ref() == Some(p),
                    Some(Principal::Faction(_)) => gov.cabinet().leader.is_none(),
                    _ => false,
                } {
                return Err(invalid("摄政资格与权属、内阁或亲子登记不符"));
            }
        }
        Ok(())
    }
}
