use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DemandKind {
    Treatment,
    Power,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Demand {
    pub kind: DemandKind,
    pub progress: Percent,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    Incumbent,
    Challenger,
    Detached,
}

/// Signed advantages for the challenger relative to the incumbent.
pub struct Alignment<'a> {
    pub child: &'a OrgId,
    pub legitimacy: i8,
    pub ideology: i8,
    pub economic_leverage: i8,
}

impl Alignment<'_> {
    pub fn side(&self) -> Side {
        let net = i16::from(self.legitimacy)
            + i16::from(self.ideology)
            + i16::from(self.economic_leverage);
        match net.cmp(&0) {
            std::cmp::Ordering::Greater => Side::Challenger,
            std::cmp::Ordering::Less => Side::Incumbent,
            std::cmp::Ordering::Equal => Side::Detached,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Outcome {
    Suppression { winner: Side },
    Paralysis,
    CivilWar { breakaway: OrgId },
}

#[derive(Debug)]
pub struct Showdown {
    pub outcome: Outcome,
    pub allegiance: BTreeMap<String, Side>,
    /// Whole units removed from the supplied stock, keyed by existing asset
    /// reference. Ownership of these quantities passes to the breakaway.
    pub seceded: BTreeMap<String, i64>,
}

impl Org {
    pub fn demand(&self, slot: usize) -> Option<Demand> {
        self.demands.get(slot).copied().flatten()
    }

    /// A full treatment demand deducts its control once, until resolved.
    pub fn efficiency_bp(&self) -> u16 {
        if self.status == Status::Closed || self.paralyzed.is_some() {
            return 0;
        }
        let lost: i32 = self
            .factions
            .iter()
            .enumerate()
            .filter_map(|(i, f)| {
                matches!(
                    self.demand(i),
                    Some(Demand {
                        kind: DemandKind::Treatment,
                        progress: Percent(100)
                    })
                )
                .then_some(i32::from(f.control.0) * 100)
            })
            .sum();
        (10_000 + self.support_bp() - lost).max(0) as u16
    }
}

impl Organizations {
    /// One meter per faction. The scheduler supplies the increment, never
    /// elapsed wall time. Changing the demand requires resolving the old one.
    pub fn advance(
        &mut self,
        id: &OrgId,
        slot: usize,
        kind: DemandKind,
        increment: Percent,
    ) -> io::Result<Demand> {
        let org = self.live(id)?;
        if slot >= org.factions.len() || (kind == DemandKind::Power && slot == org.ruling) {
            return Err(invalid("invalid claimant"));
        }
        let demand = self.row(id).demands[slot].get_or_insert(Demand {
            kind,
            progress: Percent(0),
        });
        if demand.kind != kind {
            return Err(invalid("conflicting demand"));
        }
        demand.progress.0 = (demand.progress.0 + increment.0).min(100);
        Ok(*demand)
    }

    pub fn resolve(&mut self, id: &OrgId, slot: usize) -> io::Result<()> {
        let org = self.live(id)?;
        let demand = org
            .demand(slot)
            .ok_or_else(|| invalid("no pending demand"))?;
        if demand.kind == DemandKind::Power
            && demand.progress.0 == 100
            && org.paralyzed != Some(slot)
        {
            return Err(invalid("power showdown required"));
        }
        if org.paralyzed == Some(slot) {
            self.row(id).paralyzed = None;
        }
        self.row(id).demands[slot] = None;
        Ok(())
    }

    pub(super) fn armed(&self, org: &Org) -> bool {
        org.kind == Kind::MilitaryUnit || self.children(org.id()).any(|o| self.armed(o))
    }

    /// Resolve the complete direct-child roster. Each child carries its own
    /// subtree. Callers supply the new registered shell only for civil war,
    /// plus a replayable random draw per stock class (0..100 inclusive).
    pub fn showdown(
        &mut self,
        id: &OrgId,
        slot: usize,
        alignments: &[Alignment<'_>],
        stock: &mut BTreeMap<String, i64>,
        breakaway: Option<Org>,
        mut draw: impl FnMut() -> Percent,
    ) -> io::Result<Showdown> {
        let org = self.live(id)?;
        if org.paralyzed.is_some()
            || org.demand(slot)
                != Some(Demand {
                    kind: DemandKind::Power,
                    progress: Percent(100),
                })
        {
            return Err(invalid("power demand is not ready"));
        }
        let mut allegiance = BTreeMap::new();
        let (mut loyal, mut rebel) = (false, false);
        for a in alignments {
            let child = self.live(a.child)?;
            let side = a.side();
            if child.parent() != Some(id)
                || allegiance
                    .insert(a.child.as_str().to_owned(), side)
                    .is_some()
            {
                return Err(invalid("invalid child alignment"));
            }
            if self.armed(child) {
                loyal |= side == Side::Incumbent;
                rebel |= side == Side::Challenger;
            }
        }
        if allegiance.len() != self.children(id).count() {
            return Err(invalid("incomplete child roster"));
        }
        let mut seceded = BTreeMap::new();
        let outcome = match (loyal, rebel) {
            (false, false) => self.civil_reform_outcome(id, slot).unwrap_or(Outcome::Paralysis),
            (true, false) => Outcome::Suppression {
                winner: Side::Incumbent,
            },
            (false, true) => Outcome::Suppression {
                winner: Side::Challenger,
            },
            (true, true) => {
                let mut shell = breakaway.ok_or_else(|| invalid("missing breakaway shell"))?;
                if shell.kind != org.kind
                    || self.rows.contains_key(shell.id().as_str())
                    || stock
                        .values()
                        .any(|v| !(0..=crate::formal_ledger::MAX_AMOUNT).contains(v))
                {
                    return Err(invalid("invalid civil war split"));
                }
                let control = i64::from(org.factions[slot].control.0);
                let new_id = shell.id().clone();
                // Developer assumption: a 0.90..1.10 relative fluctuation.
                // Complementary remainder stays in place, including rounding.
                for (asset, units) in stock {
                    let bp = (control * (90 + i64::from(draw().0) / 5)).min(10_000);
                    let split = (i128::from(*units) * i128::from(bp) / 10_000) as i64;
                    *units -= split;
                    seceded.insert(asset.clone(), split);
                }
                if !shell.kind.government() {
                    shell.treasury = org.treasury.clone();
                }
                self.rows.insert(new_id.as_str().to_owned(), shell);
                Outcome::CivilWar { breakaway: new_id }
            }
        };
        for a in alignments {
            match (a.side(), &outcome) {
                (Side::Detached, _) => {
                    self.row(a.child).owner = Owner::Independent;
                    // A military command outside the hierarchy can no longer
                    // call the former sovereign's treasury for its own debt.
                    if self.get(a.child)?.kind == Kind::MilitaryUnit {
                        self.change_treasury(a.child, None);
                    }
                }
                (Side::Challenger, Outcome::CivilWar { breakaway }) => {
                    if let Owner::Parent { org, .. } = &mut self.row(a.child).owner {
                        *org = breakaway.clone();
                    }
                    let gov = self.get(breakaway)?.treasury.clone();
                    if !self.get(a.child)?.kind.government() {
                        self.change_treasury(a.child, gov.as_ref());
                    }
                }
                _ => {}
            }
        }
        let row = self.row(id);
        if outcome == Outcome::Paralysis {
            row.paralyzed = Some(slot);
        } else {
            row.demands[slot] = None;
            if matches!(
                outcome,
                Outcome::Suppression {
                    winner: Side::Challenger
                }
            ) {
                row.ruling = slot;
            }
        }
        self.record_reform_showdown(id, slot, &outcome);
        Ok(Showdown {
            outcome,
            allegiance,
            seceded,
        })
    }
}

impl Organizations {
    /// Validate restored organizations before gameplay indexes seats or follows
    /// parent chains. Retain the stronger checks for actual military ownership.
    pub(crate) fn validate_registered_rows(&self) -> io::Result<()> {
        self.validate_reform_snapshot()?;
        for (key, row) in &self.rows {
            if row.status == Status::Closed && row.id().as_str() == key && !key.is_empty()
                && row.owner == Owner::Independent && row.factions.is_empty()
                && row.demands.iter().all(Option::is_none) && row.seats.is_none() {
                continue;
            }
            if row.id().as_str() != key || key.is_empty() || key.starts_with("person:")
                || !(2..=4).contains(&row.factions.len()) || row.ruling >= row.factions.len()
                || row.paralyzed.is_some_and(|slot| slot >= row.factions.len())
                || row.charter.openness.0 > 100
                || row.factions.iter().map(|f| u16::from(f.control.0)).sum::<u16>() != 100
                || row.factions.iter().any(|f| f.discontent.0 > 100 || f.traits.greed.0 > 100
                    || f.traits.zeal.0 > 100 || f.traits.gratitude.0 > 100)
                || row.demands.iter().enumerate().any(|(i, v)| v.is_some_and(|d| i >= row.factions.len()
                    || d.progress.0 > 100))
                || (row.factions.len()..4).any(|slot| row.leader(slot).is_some())
            {
                return Err(invalid("invalid restored military organization"));
            }
            row.charter.validate(row.kind)?;
            match (&row.kind, &row.owner) {
                (Kind::CentralGovernment, Owner::Independent) if row.treasury.as_ref() == Some(row.id()) => (),
                (Kind::MilitaryUnit, Owner::Parent{org,control}) if control.0 <= 100
                    && self.live(org)?.kind == Kind::CentralGovernment && row.treasury.as_ref() == Some(org) => (),
                (Kind::MilitaryUnit, Owner::Independent) if row.treasury.is_none() => (),
                (Kind::CentralGovernment | Kind::MilitaryUnit, _) =>
                    return Err(invalid("invalid restored military parent")),
                (Kind::ProvincialGovernment, Owner::Parent { org, control }) if control.0 <= 100
                    && self.live(org)?.kind == Kind::CentralGovernment && row.treasury.as_ref() == Some(row.id()) => (),
                (Kind::ProvincialGovernment, _) => return Err(invalid("invalid restored province parent")),
                (_, Owner::Parent { control, .. }) if control.0 <= 100 => (),
                (_, Owner::Person(person)) if person.starts_with("person:") && person.len() > "person:".len() => (),
                (_, Owner::Independent) => (),
                _ => return Err(invalid("invalid restored organization owner")),
            }
            self.validate_hierarchy(row.id())?;
        }
        Ok(())
    }
}

impl Organizations {
    pub(crate) fn detach_military(&mut self, child: &OrgId) -> io::Result<()> {
        if self.live(child)?.kind != Kind::MilitaryUnit {
            return Err(invalid("only military units can detach from command"));
        }
        self.row(child).owner = Owner::Independent;
        self.change_treasury(child, None);
        Ok(())
    }
}
