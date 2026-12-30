//! Titles come from the opening register and enacted transitions. Delegating
//! a signature alone changes neither the head of state nor the ministry.
use super::*;
use crate::org_core::{Principal, Status};

#[derive(Debug, Eq, PartialEq)]
pub struct GovernmentMandate<'a> {
    pub head_of_state: Option<&'a str>,
    /// The opening may register two regional ministries, or no separate one.
    pub cabinet_chiefs: Vec<&'a str>,
    /// Only an effective personal signature. A collective caretaker has none.
    pub signatory: Option<&'a str>,
    pub acting: bool,
    pub control: u8,
}

#[derive(Default)]
struct Titles<'a> {
    head: Option<&'a str>,
    chiefs: Vec<&'a str>,
    departed: Option<&'a str>,
}

impl<'a> Titles<'a> {
    fn release(&mut self, person: &str) {
        if self.head == Some(person) { self.departed = self.head.take(); }
        self.chiefs.retain(|p| *p != person);
    }

    fn retain(&mut self, cabinet: &Cabinet) {
        self.head = self.head.filter(|p| cabinet.contains(p));
        self.chiefs.retain(|p| cabinet.contains(p));
    }
}

impl InitialWorld {
    fn recorded_titles<'a>(&self, id: &str, gov: &'a Government, count: usize) -> Titles<'a> {
        let polity = self.political_organization(id).and_then(|org| org.opening_polity_id.as_deref())
            .and_then(|p| p.strip_prefix("state:"));
        let mut roles = Titles::default();
        // Only registered appointments. Neither list order, residence,
        // an envoy nor a spouse is evidence of a constitutional title.
        if let (Some(polity), Ok(rows)) = (polity, historical_offices()) {
            for row in rows.iter().filter(|r| r.polity == polity && gov.founding_cabinet.contains(r.person)) {
                match row.title {
                    "美国总统" | "共和国总统" | "国家总统" | "联邦主席" | "天皇" | "英国女王"
                    | "荷兰女王" | "比利时人之王" | "卢森堡大公" | "黑山亲王" | "保加利亚亲王"
                    | "波斯沙阿" | "阿富汗埃米尔" => roles.head = Some(row.person),
                    t if t.ends_with("皇帝") || t.ends_with("国王") || t.ends_with("苏丹") =>
                        roles.head = Some(row.person),
                    "内阁总理大臣" | "帝国宰相" | "首席大臣" | "内阁首席大臣兼财政大臣"
                    | "大臣会议主席" | "大臣会议主席兼财政大臣" | "部长会议主席兼内政部长"
                    | "政府首脑" | "国务委员会主席" | "大维齐尔" => roles.chiefs.push(row.person),
                    t if t.ends_with("首相") => roles.chiefs.push(row.person),
                    _ => (),
                }
            }
        }
        let mut clauses = gov.founding_clauses;
        let mut cabinet = &gov.founding_cabinet;
        for record in &gov.records[..count] {
            match &record.action {
                GovernmentAction::Ratified { motion, resulting_clauses, .. } => {
                    if clauses.head != resulting_clauses.head {
                        roles.head = None;
                        roles.departed = None;
                    }
                    clauses = *resulting_clauses;
                    if let GovernmentProposal::Transfer { path, incoming } = &motion.proposal {
                        roles.retain(incoming);
                        let nominee = incoming.leader.as_deref();
                        if *path == PowerTransfer::Election || *path == PowerTransfer::CommitteeSelection
                            && clauses.head == HeadOfState::CommitteeNominee {
                            roles.head = nominee;
                            roles.departed = None;
                            roles.chiefs.retain(|p| Some(*p) != nominee);
                        } else if incoming.leader != cabinet.leader
                            || *path == PowerTransfer::CommitteeSelection && incoming == cabinet {
                            // A confidence vote may charge an existing
                            // officer with the ministry. The vote confers
                            // that office only, even if the titles overlap.
                            roles.chiefs.clear();
                            roles.chiefs.extend(nominee);
                        }
                        cabinet = incoming;
                    }
                }
                GovernmentAction::Vacated { deceased, remaining } => {
                    roles.release(deceased);
                    cabinet = remaining;
                }
                GovernmentAction::Defection { remaining, .. } => {
                    roles.retain(remaining);
                    cabinet = remaining;
                }
                GovernmentAction::HeadSuccession { remaining, relinquished } => {
                    if let Some(former) = relinquished {
                        roles.release(former);
                    } else if remaining.leader.is_none() {
                        if let Some(previous) = cabinet.leader.as_deref() { roles.release(previous); }
                    } else if clauses.hereditary_executive() {
                        if let (Some(parent), Some(child)) = (roles.departed, remaining.leader.as_deref()) {
                            if self.registered_child(parent, child) {
                                roles.head = Some(child);
                                roles.departed = None;
                            }
                        }
                    }
                    cabinet = remaining;
                }
            }
        }
        roles
    }

    /// The last executive may have been a regent, an appointed minister
    /// or an envoy. Their relatives have no independent hereditary claim.
    pub(in crate::formal_bootstrap) fn hereditary_predecessor(&self, id: &str) -> Option<&str> {
        let gov = self.regime_government(id)?;
        if !gov.clauses().hereditary_executive() { return None; }
        let roles = self.recorded_titles(id, gov, gov.records.len());
        roles.head.or(roles.departed)
    }

    pub(in crate::formal_bootstrap) fn vacant_crown_heir(&self, id: &str) -> Option<&str> {
        let parent = self.hereditary_predecessor(id)?;
        let child = self.first_child(parent, |p| self.population.unit_for_person(p).is_some())?;
        let gov = self.regime_government(id)?;
        if gov.regency.is_some() || self.reigning_holder(id, gov).is_some() { return None; }
        Some(child)
    }

    pub(super) fn inherits_vacant_crown(&self, id: &str, gov: &Government, index: usize, person: &str) -> bool {
        let roles = self.recorded_titles(id, gov, index);
        roles.departed.is_some_and(|parent| self.registered_child(parent, person))
    }

    pub(super) fn reigning_holder<'a>(&self, id: &str, gov: &'a Government) -> Option<&'a str> {
        self.recorded_titles(id, gov, gov.records.len()).head
    }

    /// A surviving ministry may fill a vacant signature. It cannot displace
    /// a reigning sovereign or prevent a registered child from succeeding.
    pub(super) fn vacant_royal_ministry(&self, id: &str, gov: &Government) -> bool {
        if !gov.clauses().hereditary_executive() || gov.regency.is_some()
            || gov.cabinet().leader.is_some() || gov.cabinet().ministers.is_empty() {
            return false;
        }
        let titles = self.recorded_titles(id, gov, gov.records.len());
        titles.head.is_none() && !titles.departed.is_some_and(|parent|
            self.first_child(parent, |p| self.population.unit_for_person(p).is_some()).is_some())
    }

    /// Royal appointment temporarily separated the ministry and the crown.
    /// A surviving sovereign can resume signing after the ministry falls.
    /// This creates no new monarch and never displaces a personal delegate.
    pub(in crate::formal_bootstrap) fn resume_royal_signature(
        &self, row: &crate::org_core::Org, office: &crate::org_core::Office, previous: &str,
    ) -> Option<Principal> {
        use crate::formal_bootstrap::regime::GovernmentRivalry;
        let id = row.id().as_str();
        let gov = self.regime_government(id)?;
        if !gov.clauses().hereditary_executive() || gov.regency.is_some() || gov.motion.is_some()
            || !self.diplomatic_actor(id) || gov.cabinet().leader.is_some() || office.incumbent.is_some()
            || matches!(office.acting, Some(Principal::Person(_) | Principal::Organization(_)))
            || office.acting.is_some() && self.org_registry.office_control(row.id()) == 0 {
            return None;
        }
        let holder = self.reigning_holder(id, gov)?;
        if holder == previous || !self.serves_government(id, holder) || !self.cabinet_age_qualified(id, holder)
            || !crate::org_core::Organizations::government_can_seat(row, holder)
            || gov.records.iter().any(|r| matches!(&r.action, GovernmentAction::Defection { to, .. }
                if self.diplomatic_actor(to)))
            || self.regime_challenges().any(|event| event.order.incumbent == id && event.order.rival.is_some()
                && (event.settlement.is_none() || self.government_rivalry(&event.order.id)
                    .is_some_and(|result| result != GovernmentRivalry::Settled))) {
            return None;
        }
        Some(Principal::Person(holder.into()))
    }

    pub fn government_mandate(&self, id: &str) -> Option<GovernmentMandate<'_>> {
        let key = self.government_key(id)?;
        if !self.diplomatic_actor(key) { return None; }
        let gov = self.regime.governance.0.get(key)?;
        let row = self.org_registry.reporting_row(key)?;
        let office = self.org_registry.office(row.id())?;
        let mut roles = self.recorded_titles(key, gov, gov.records.len());
        // Old saves predate recorded resignations under a continuing proxy.
        if office.incumbent.is_none() {
            if let Some(Principal::Person(former)) = &office.predecessor { roles.release(former); }
        }
        let serves = |p: &str| gov.cabinet().contains(p) && self.population.unit_for_person(p).is_some();
        roles.chiefs.retain(|p| serves(p));
        Some(GovernmentMandate {
            head_of_state: roles.head.filter(|p| serves(p)),
            cabinet_chiefs: roles.chiefs,
            signatory: gov.cabinet().leader.as_deref().filter(|p| self.government_signatory(key, p)),
            acting: office.is_acting(),
            control: if row.status() == Status::Active { self.org_registry.office_control(row.id()) } else { 0 },
        })
    }
}
