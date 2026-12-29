use super::*;

/// Signed modifiers in percentage points. Keep only the active multiplier
/// on a faction. Leader-specific effects disappear with the seat.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Traits {
    pub greed: Percent,
    pub zeal: Percent,
    pub gratitude: Percent,
}

impl Default for Percent {
    fn default() -> Self {
        Self(0)
    }
}

impl Traits {
    fn net(self) -> i32 {
        i32::from(self.zeal.0) + i32::from(self.gratitude.0) - i32::from(self.greed.0)
    }
    fn distance(self, other: Self) -> u16 {
        u16::from(self.greed.0.abs_diff(other.greed.0))
            + u16::from(self.zeal.0.abs_diff(other.zeal.0))
            + u16::from(self.gratitude.0.abs_diff(other.gratitude.0))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Leader {
    Temporary { serial: u64, traits: Traits },
    Historical { person: String, traits: Traits },
    Player,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Seats(pub(super) [Option<Leader>; 4]);

pub struct HistoricalCandidate<'a> {
    pub person: &'a str,
    pub ideology: Percent,
    pub traits: Traits,
}

#[derive(Clone, Copy)]
pub enum Engagement {
    Enter,
    Negotiate,
}

impl Org {
    pub fn leader(&self, slot: usize) -> Option<&Leader> {
        self.seats.as_ref()?.0.get(slot)?.as_ref()
    }

    /// The public view has only one executive, even during negotiations.
    pub fn executive(&self) -> Option<&Leader> {
        self.leader(self.ruling)
    }

    /// 10000 = normal efficiency. Satisfaction reverses at 50% discontent.
    /// Greed weakens support and magnifies backlash. Zeal and gratitude
    /// increase support. Each faction contributes in proportion to control.
    pub(super) fn support_bp(&self) -> i32 {
        self.factions
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let tint = match self.leader(i) {
                    Some(Leader::Historical { traits, .. } | Leader::Temporary { traits, .. }) => {
                        traits.net()
                    }
                    _ => 0,
                };
                let mood = 100 - 2 * i32::from(f.discontent.0);
                let modifier = f.traits.net() + tint;
                let strength = (100 + if mood >= 0 { modifier } else { -modifier }).clamp(0, 300);
                i32::from(f.control.0) * mood * strength / 1000
            })
            .sum()
    }
}

impl Organizations {
    /// Candidates are supplied by the character domain at entry. Their
    /// ideology is compared with the current faction, never a scenario title.
    pub fn engage(
        &mut self,
        id: &OrgId,
        slot: usize,
        _event: Engagement,
        ideology: Percent,
        candidates: &[HistoricalCandidate<'_>],
        generate: impl FnOnce() -> Traits,
    ) -> io::Result<&Leader> {
        let org = self.live(id)?;
        let faction = org
            .factions
            .get(slot)
            .ok_or_else(|| invalid("unknown seat"))?;
        if org.leader(slot).is_none() {
            let selected = candidates
                .iter()
                .filter(|c| {
                    !c.person.is_empty() && !self.rows.values().filter_map(|o| o.seats.as_ref())
                    .flat_map(|s| s.0.iter().flatten())
                    .any(|l| matches!(l, Leader::Historical { person, .. } if person == c.person))
                })
                .min_by_key(|c| {
                    (
                        u16::from(c.ideology.0.abs_diff(ideology.0)) * 3
                            + c.traits.distance(faction.traits),
                        c.person,
                    )
                });
            let leader = if let Some(c) = selected {
                Leader::Historical {
                    person: c.person.to_owned(),
                    traits: c.traits,
                }
            } else {
                self.serial = self
                    .serial
                    .checked_add(1)
                    .ok_or_else(|| invalid("temporary leader id exhausted"))?;
                Leader::Temporary {
                    serial: self.serial,
                    traits: generate(),
                }
            };
            self.row(id).seats.get_or_insert_with(Default::default).0[slot] = Some(leader);
        }
        Ok(self.get(id)?.leader(slot).unwrap())
    }

    /// The service domain has already verified the appointment and active
    /// soldier. The ruling seat records a commission for army signatures
    /// and save validation. Faction mandates have their own register.
    pub(crate) fn grant_military_command(
        &mut self, id: &OrgId, slot: usize, person: &str, day: i64,
    ) -> io::Result<()> {
        let org = self.live(id)?;
        if person.is_empty() || org.kind != Kind::MilitaryUnit || slot != org.ruling
            || !matches!(org.executive(), None | Some(Leader::Temporary { .. })) {
            return Err(invalid("invalid military appointment"));
        }
        let seats = self.row(id).seats.get_or_insert_with(Default::default);
        for seat in &mut seats.0 {
            if matches!(seat, Some(Leader::Player)) { *seat = None; }
        }
        seats.0[slot] = Some(Leader::Player);
        let office = self.offices.0.entry(id.clone()).or_insert_with(|| Office::initial(None, day));
        office.install(Principal::Person(person.to_owned()), day);
        Ok(())
    }

    pub(crate) fn discharge_commander(&mut self, id: &OrgId, person: &str, day: i64) {
        if self.office(id).is_some_and(|o| matches!(&o.incumbent, Some(Principal::Person(p)) if p == person)) {
            if let Some(office) = self.offices.0.get_mut(id) {
                office.remove_person(person, day);
                office.acting = None;
            }
            if let Some(row) = self.rows.get_mut(id.as_str()) {
                if let Some(seats) = &mut row.seats {
                    for seat in &mut seats.0 {
                        if matches!(seat, Some(Leader::Player))
                            || matches!(seat, Some(Leader::Historical {person: p, ..}) if p == person) {
                            *seat = None;
                        }
                    }
                    if seats.0.iter().all(Option::is_none) { row.seats = None; }
                }
            }
        }
    }

    pub fn replace_with_player(&mut self, id: &OrgId, slot: usize) -> io::Result<()> {
        if !matches!(self.live(id)?.leader(slot), Some(Leader::Temporary { .. })) {
            return Err(invalid("expected a temporary leader"));
        }
        let seats = self.row(id).seats.as_mut().unwrap();
        for seat in &mut seats.0 {
            if matches!(seat, Some(Leader::Player)) {
                *seat = None;
            }
        }
        seats.0[slot] = Some(Leader::Player);
        Ok(())
    }

    /// Death and discharge are not UI dismissal. Only the officer actually
    /// leaving this unit is released; no other executive or pact is touched.
    pub fn vacate_military_player(&mut self, unit: &OrgId) -> Result<(), String> {
        if self.live(unit).map_err(|e| e.to_string())?.kind != Kind::MilitaryUnit {
            return Err("not a military unit".into());
        }
        let org = self.row(unit);
        if let Some(seats) = &mut org.seats {
            for slot in &mut seats.0 {
                if matches!(slot, Some(Leader::Player)) {
                    *slot = None;
                }
            }
            if seats.0.iter().all(Option::is_none) { org.seats = None; }
        }
        Ok(())
    }

    pub fn leave(&mut self, id: &OrgId) -> io::Result<()> {
        self.leave_with_promises(id, 0, &[])
    }

    /// A negotiation supplies the current, signed records, not a boolean
    /// "important person" flag. Expiration is evaluated on the game clock.
    pub fn leave_with_promises(
        &mut self, id: &OrgId, minute: i64,
        promises: &[(usize, &crate::formal_negotiation::PromiseRecord)],
    ) -> io::Result<()> {
        use crate::formal_negotiation::PromiseStatus;
        let org = self.live(id)?;
        let mut keep = [false; 4];
        // Legacy MarketFirm alias seats are views, not separate principals.
        // Keep their ordinary, uncontracted office projections disposable.
        if matches!(org.holdings, Holdings::Organization(_)) {
            keep[org.ruling] = true;
        }
        for &(slot, promise) in promises {
            let Some(occupant) = org.leader(slot) else { return Err(invalid("unoccupied promised seat")); };
            if promise.organization != id.as_str() || promise.issued_minute > minute
                || !promise.terms.valid_at_issue(promise.issued_minute)
                || matches!(occupant, Leader::Historical{person, ..} if person != &promise.promisor)
            {
                return Err(invalid("promise does not bind this seat"));
            }
            keep[slot] |= promise.status == PromiseStatus::Pending && promise.terms.due_minute > minute;
        }
        let row = self.row(id);
        let principal = matches!(row.holdings, Holdings::Organization(_));
        if let Some(seats) = &mut row.seats {
            for (slot, occupant) in seats.0.iter_mut().enumerate() {
                if !keep[slot] && (!principal || matches!(occupant, Some(Leader::Temporary{..}))) {
                    *occupant = None;
                }
            }
            if seats.0.iter().all(Option::is_none) { row.seats = None; }
        }
        Ok(())
    }
}
