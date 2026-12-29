//! An office is a mandate. A transfer changes neither the shareholder ledger
//! nor the identity, party leadership or reporting line of the organization.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OfficeCommand {
    Resign,
    Dismiss,
    Appoint(Principal),
    Designate(Principal),
    Delegate(Principal),
    Resume,
}

impl OfficeCommand {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Resign => "辞去职务",
            Self::Dismiss => "免去负责人",
            Self::Appoint(_) => "任命负责人",
            Self::Designate(_) => "指定继任者",
            Self::Delegate(_) => "委托代理",
            Self::Resume => "收回代理权",
        }
    }

    pub fn target(&self) -> Option<&Principal> {
        match self {
            Self::Appoint(p) | Self::Designate(p) | Self::Delegate(p) => Some(p),
            _ => None,
        }
    }
}

/// One effective signature even when the titular incumbent remains in office.
/// `since_day` dates the current term or vacancy, never a proxy's term.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Office {
    pub incumbent: Option<Principal>,
    pub acting: Option<Principal>,
    pub designated: Option<Principal>,
    pub predecessor: Option<Principal>,
    pub since_day: i64,
    pub(crate) overridden: bool,
    // Derived exclusively from the service roster. A returning prisoner
    // cannot displace a subsequently elected head or a registered deputy.
    #[serde(skip)]
    pub(crate) custody: Option<Box<Custody>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Custody {
    pub(crate) persons: Vec<String>,
    pub(crate) caretaker: Principal,
}

impl Office {
    pub(crate) fn initial(holder: Option<Principal>, day: i64) -> Self {
        Self {
            incumbent: holder,
            acting: None,
            designated: None,
            predecessor: None,
            since_day: day,
            overridden: false,
            custody: None,
        }
    }

    pub(crate) fn mandate(&self) -> Option<&Principal> {
        self.acting.as_ref().or(self.incumbent.as_ref())
    }

    pub fn effective(&self) -> Option<&Principal> {
        let holder = self.mandate()?;
        if let (Principal::Person(p), Some(custody)) = (holder, &self.custody) {
            if custody.persons.contains(p) { return Some(&custody.caretaker); }
        }
        Some(holder)
    }

    pub fn is_acting(&self) -> bool {
        self.acting.is_some() || self.custody.is_some() && self.effective() != self.incumbent.as_ref()
    }

    pub(crate) fn vacate(&mut self, day: i64) {
        if let Some(previous) = self.incumbent.take() {
            self.predecessor = Some(previous);
            self.since_day = day;
            self.overridden = true;
        }
    }

    pub(crate) fn install(&mut self, holder: Principal, day: i64) {
        self.vacate(day);
        self.incumbent = Some(holder);
        self.since_day = day;
        self.acting = None;
        self.designated = None;
        self.custody = None;
        self.overridden = true;
    }

    pub(crate) fn remove_person(&mut self, person: &str, day: i64) {
        let held = |p: &Option<Principal>| matches!(p, Some(Principal::Person(id)) if id == person);
        if held(&self.incumbent) { self.vacate(day); }
        if held(&self.acting) { self.acting = None; }
        if held(&self.designated) { self.designated = None; }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OfficeBook(pub(crate) BTreeMap<OrgId, Office>);

impl Organizations {
    pub fn office(&self, id: &OrgId) -> Option<&Office> {
        self.live(id).ok()?;
        self.offices.0.get(id)
    }

    pub fn office_registered(&self, id: &OrgId) -> bool {
        self.offices.0.contains_key(id)
    }

    pub fn office_override(&self, id: &OrgId) -> bool {
        self.office(id).is_some_and(|o| o.overridden || o.is_acting())
    }

    pub fn office_holder(&self, id: &OrgId) -> Option<Principal> {
        self.office(id)?.effective().cloned()
    }

    pub fn office_is_acting(&self, id: &OrgId) -> bool {
        self.office(id).is_some_and(Office::is_acting)
    }

    pub fn office_person(&self, id: &OrgId) -> Option<&str> {
        match self.office(id)?.effective()? {
            Principal::Person(person) => Some(person),
            _ => None,
        }
    }

    pub fn office_held_by(&self, id: &OrgId, person: &str) -> bool {
        !person.is_empty() && self.office_person(id) == Some(person)
    }

    /// Effective cooperation from the constituency, in percent. This is a
    /// capacity limit, not an additional vote or a second ratification.
    pub fn office_control(&self, id: &OrgId) -> u8 {
        let mut current = id;
        let mut cap = 100;
        let mut seen = std::collections::BTreeSet::new();
        loop {
            let Ok(row) = self.live(current) else { return 0 };
            let Some(office) = self.offices.0.get(current) else { return 0 };
            let Some(holder) = office.effective() else { return 0 };
            if !seen.is_empty() && (row.status() != Status::Active || office.is_acting()) {
                return 0;
            }
            cap = cap.min(Self::local_office_control(row, office.is_acting(), holder));
            // Only an independent business actually entrusted to its
            // shareholder follows this chain. An empty signature suspends
            // its authority without cancelling the company's share title.
            if cap == 0 || row.kind() != Kind::Enterprise || row.parent().is_some()
                || row.charter().power != Power::Capital { return cap; }
            let Principal::Organization(owner) = holder else { return cap };
            if !seen.insert(current) { return 0; }
            current = owner;
        }
    }

    fn local_office_control(row: &Org, acting: bool, holder: &Principal) -> u8 {
        if row.paralyzed.is_some() { return 0; }
        let backing = match holder {
            Principal::Faction(slot) => Some(*slot),
            Principal::Person(person) => row.factions.iter().enumerate().find_map(|(slot, _)|
                matches!(row.leader(slot), Some(Leader::Historical { person: id, .. }) if id == person).then_some(slot)),
            _ => None,
        };
        // The office's own bloc follows its mandate. Other blocs cooperate
        // in proportion to their satisfaction. A proxy has no personal bloc.
        let cooperation = row.factions.iter().enumerate().map(|(slot, faction)| {
            let compliance = if backing == Some(slot) && !acting {
                100
            } else {
                100u16.saturating_sub(u16::from(faction.discontent.get()))
            };
            u16::from(faction.control.get()) * compliance
        }).sum::<u16>() / 100;
        let cap = match holder {
            Principal::Organization(parent) if row.parent() == Some(parent) =>
                row.affiliation().map_or(0, |a| a.control.get()),
            _ => 100,
        };
        cooperation.min(u16::from(cap)) as u8
    }

    /// A vacant government has no current signer whose cooperation we can
    /// measure. Use the same local backing as the proposed personal term.
    pub(crate) fn government_can_seat(row: &Org, person: &str) -> bool {
        if !row.kind().is_government() || row.status() != Status::Active { return false; }
        let holder = Principal::Person(person.into());
        Self::local_office_control(row, false, &holder) > 0
    }

    pub(crate) fn withdraw_superior_office(&mut self, id: &OrgId, day: i64) {
        // Chamber offices held by member firms depend on membership, never
        // on their financial or personnel relationship with a superior.
        if id.as_str().starts_with("organization:chamber_") { return; }
        let parent = self.rows.get(id.as_str()).filter(|r| r.can_direct(SuperiorRight::Personnel))
            .and_then(Org::parent);
        let Some(office) = self.offices.0.get_mut(id) else { return };
        let lost = |p: &Option<Principal>| matches!(p, Some(Principal::Organization(o)) if Some(o) != parent);
        if lost(&office.incumbent) { office.vacate(day); }
        if lost(&office.acting) { office.acting = None; }
        if lost(&office.designated) { office.designated = None; }
    }

    pub(crate) fn vacate_acquired_office(&mut self, id: &OrgId, day: i64) {
        let Ok(row) = self.live(id) else {
            self.offices.0.remove(id);
            return;
        };
        // A new proprietor gains only the authority the charter actually
        // confers. A personal purchase cannot override an election.
        let mandate = if row.charter().succession == Succession::Appointment {
            row.parent().filter(|_| row.can_direct(SuperiorRight::Personnel))
                .map(|org| Principal::Organization(org.clone()))
        } else { None };
        let seat = self.offices.0.entry(id.clone()).or_insert_with(|| Office::initial(None, day));
        seat.vacate(day);
        seat.acting = None;
        seat.designated = None;
        seat.overridden = true;
        if let Some(holder) = mandate { seat.install(holder, day); }
    }

    /// Political succession changes the controlled character. An anonymous
    /// player seat must remain attached to the living former officeholder.
    pub(crate) fn bind_departing_player(&mut self, person: &str) {
        for row in self.rows.values_mut() {
            let Some(seats) = &mut row.seats else { continue };
            for seat in &mut seats.0 {
                if matches!(seat, Some(Leader::Player)) {
                    *seat = Some(Leader::Historical { person: person.into(), traits: Traits::default() });
                }
            }
        }
    }

    /// Death ends a named mandate even if the player subsequently changes
    /// character. The player's successor never inherits an anonymous seat.
    pub(crate) fn vacate_person_offices(&mut self, person: &str, player: &str, day: i64) {
        for office in self.offices.0.values_mut() {
            office.remove_person(person, day);
        }
        for row in self.rows.values_mut() {
            let Some(seats) = &mut row.seats else { continue };
            for seat in &mut seats.0 {
                if matches!(seat, Some(Leader::Historical { person: id, .. }) if id == person)
                    || person == player && matches!(seat, Some(Leader::Player))
                {
                    *seat = None;
                }
            }
            if seats.0.iter().all(Option::is_none) { row.seats = None; }
        }
    }
}

/// A tied election cannot be broken by map order. Preserve an incumbent tied
/// for first, otherwise leave the seat open for an acting officer.
pub(crate) fn election_winner(
    votes: impl IntoIterator<Item = (Principal, u64)>,
    incumbent: Option<&Principal>,
) -> Option<Principal> {
    let mut totals = BTreeMap::new();
    for (nominee, weight) in votes {
        if weight != 0 {
            *totals.entry(nominee).or_insert(0u64) += weight;
        }
    }
    let high = totals.values().max()?;
    let mut tied = totals.iter().filter(|(_, n)| *n == high).map(|(p, _)| p);
    let first = tied.next()?;
    if tied.next().is_none() { return Some(first.clone()); }
    incumbent.filter(|p| totals.get(*p) == Some(high)).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn election_uses_one_franchise_and_does_not_award_a_tie_by_id() {
        let a = Principal::Faction(0);
        let b = Principal::Person("person:chair".into());
        let ballots = [(a.clone(), 40), (b.clone(), 20), (b.clone(), 20)];
        assert_eq!(election_winner(ballots.clone(), None), None);
        assert_eq!(election_winner(ballots, Some(&b)), Some(b.clone()));
        assert_eq!(election_winner([(a.clone(), 40), (b.clone(), 41)], Some(&a)), Some(b));
        assert_eq!(election_winner([(a, 0)], None), None);
    }

    #[test]
    fn independent_corporate_signature_caps_control_and_rejects_a_mandate_cycle() {
        let mut orgs = Organizations::default();
        let a = OrgId::new("organization:issuer").unwrap();
        let b = OrgId::new("organization:subscriber").unwrap();
        for key in [&a, &b] {
            orgs.insert(Org::new(Holdings::Organization(key.clone()), Kind::Enterprise,
                Charter { power: Power::Capital, succession: Succession::Appointment,
                    distribution: Distribution::Dividends, openness: Percent(100) },
                opening_factions()).unwrap(), None).unwrap();
        }
        orgs.offices.0.insert(a.clone(), Office::initial(Some(Principal::Organization(b.clone())), 0));
        assert_eq!(orgs.office_control(&a), 0);
        orgs.offices.0.insert(b.clone(), Office::initial(Some(Principal::Faction(0)), 0));
        orgs.set_discontent(&b, 1, Percent(100)).unwrap();
        assert_eq!(orgs.office_control(&a), 50);
        orgs.offices.0.get_mut(&b).unwrap().install(Principal::Organization(a.clone()), 1);
        assert_eq!(orgs.office_control(&a), 0);
        assert_eq!(orgs.office_control(&b), 0);
    }

    #[test]
    fn death_clears_only_the_affected_mandates_and_preserves_the_successor() {
        let holder = Principal::Person("person:chief".into());
        let proxy = Principal::Person("person:proxy".into());
        let designated = Principal::Faction(1);
        let mut seat = Office::initial(Some(holder.clone()), 1);
        seat.acting = Some(proxy.clone());
        seat.designated = Some(designated.clone());
        seat.remove_person("person:chief", 5);
        assert_eq!(seat.predecessor, Some(holder));
        assert_eq!(seat.effective(), Some(&proxy));
        seat.remove_person("person:proxy", 6);
        assert_eq!(seat.effective(), None);
        assert_eq!(seat.designated.as_ref(), Some(&designated));
        seat.install(designated.clone(), 7);
        assert_eq!(seat.effective(), Some(&designated));
        assert!(seat.acting.is_none() && seat.designated.is_none());
        assert_eq!(seat.since_day, 7);
    }
}
