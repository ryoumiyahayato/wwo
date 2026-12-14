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
pub(super) struct Seats([Option<Leader>; 4]);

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

    pub fn leave(&mut self, id: &OrgId) -> io::Result<()> {
        self.live(id)?;
        self.row(id).seats = None;
        Ok(())
    }
}
