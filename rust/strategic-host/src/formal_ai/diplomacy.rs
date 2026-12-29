use super::super::{
    organization_diplomacy::{BilateralRelation, DiplomaticAction, DiplomaticOrder, TreatyKind},
    organization_registration::{PoliticalOrganization, PoliticalOrganizationKind},
    tech::Modifier,
};
use super::*;
use crate::formal_character::decisions::DecisionProfile;
use crate::negotiation_balance::{ChipKind, ChipSensitivity};

#[path = "borders.rs"]
mod borders;
pub(super) use borders::Borders;

#[cfg(test)]
#[path = "diplomacy_tests.rs"]
mod diplomacy_ii;

#[derive(Clone, Copy, Default)]
struct MilitaryCapacity {
    mobilization: f64,
    deployed: Option<u64>,
}

struct Government {
    character: DecisionProfile,
    forces: MilitaryCapacity,
    fiscal_pressure: bool,
    exhausted: bool,
    unsecured: bool,
    warlord: bool,
    exposed: bool,
}

impl Government {
    fn sensitivity(&self, outmatched: bool) -> ChipSensitivity {
        // Simulation preferences, expressed as percentages of nominal bargaining value.
        let claimant = self.unsecured || self.warlord;
        self.character.sensitivity(ChipSensitivity {
            material: if self.exhausted { 220 } else if self.fiscal_pressure { 175 } else { 100 },
            power_promissory: if claimant {
                165
            } else if outmatched {
                140
            } else {
                100
            },
            ideology_resonance: if self.unsecured {
                170
            } else if self.warlord {
                80
            } else if outmatched {
                120
            } else {
                100
            },
            leverage_threat: if self.exposed || outmatched { 175 } else { 85 },
        })
    }
}

struct Encounter<'a> {
    issuer: &'a str,
    relation: &'a BilateralRelation,
    neighbor: bool,
    stronger: bool,
    weaker: bool,
    pressure: bool,
    exhausted: bool,
    losses: bool,
    recipient: ChipSensitivity,
    day: i64,
}

impl Encounter<'_> {
    fn proposal(&self, may_consent: bool) -> Option<(u8, DiplomaticAction)> {
        use ChipKind::*;
        use DiplomaticAction::*;
        use TreatyKind::*;
        let pair = self.relation;
        let has = |kind| pair.treaty_index(kind, self.issuer).is_some();
        let treaty = |priority, kind| Some((priority, Conclude { treaty: kind, until_day: None }));
        let accepts = |terms: &[(ChipKind, f64)], threshold| {
            may_consent && self.recipient.accepts(terms.iter().copied(), threshold)
        };
        let age = self.day - pair.conflict_changed_day.unwrap_or(0);
        let score = f64::from(pair.score);
        match pair.conflict {
            Conflict::War => {
                // Fatigue accumulates only in this war. Financial strain, inferior forces
                // and losses in the current engagement each bring talks forward by one review.
                let strain = i64::from(self.pressure) + i64::from(self.weaker) + i64::from(self.losses);
                let weary = self.exhausted || age >= (3 - strain).max(1) * REVIEW_DAYS;
                let relief = (if self.exhausted { 50. } else { 0. } + age as f64 / REVIEW_DAYS as f64 * 16.).min(64.);
                if weary && accepts(&[(Material, relief), (LeverageThreat, if self.stronger { 18. } else { 0. })], 42.)
                {
                    let until_day = u32::try_from(self.day + 3 * REVIEW_DAYS).ok();
                    return Some((9, Armistice { until_day }));
                }
                if !has(Embargo) {
                    // Diplomatic pressure may impose an embargo, never create
                    // physical sea control without commanding an actual fleet.
                    return treaty(if self.stronger { 6 } else { 5 }, Embargo);
                }
            }
            Conflict::Armistice { .. } => {
                // A full review without fighting makes a negotiated peace possible.
                if age >= REVIEW_DAYS && accepts(&[(Material, 32.), (PowerPromissory, 16.)], 44.) {
                    return Some((10, MakePeace { cede: BTreeSet::new() }));
                }
            }
            Conflict::Peace => {
                let cooling = pair.conflict_changed_day.is_some() && age < 6 * REVIEW_DAYS;
                let protected = has(Alliance) || has(NonAggression) || pair.suzerain.is_some();
                if !self.exhausted && !self.pressure && !cooling && !protected && self.neighbor && self.stronger && score <= -75. {
                    if let Some(crisis) = pair.crisis {
                        if self.day - crisis.opened_day >= REVIEW_DAYS {
                            return Some((8, DeclareWar));
                        }
                        return None;
                    }
                    if let Ok(until_day) = u32::try_from(self.day + 3 * REVIEW_DAYS) {
                        return Some((8, OpenCrisis { until_day }));
                    }
                }
                if pair.crisis.is_some() && (score > -35. || self.exhausted) {
                    return Some((7, ResolveCrisis));
                }
                let commercial_basis = !cooling && !has(Alliance) && score <= -35.;
                // An armistice only suspends hostilities. Following a signed peace the
                // issuer reviews its own war measure; a presently justified commercial
                // restriction stays in force without a terminate/reissue cycle.
                // Reparations are separate signed obligations, not an implicit trade clause.
                if pair.wartime_embargo(self.issuer) && !commercial_basis {
                    return Some((9, Terminate { treaty: Embargo }));
                }
                if commercial_basis && !has(Embargo) {
                    return treaty(5, Embargo);
                }
                if pair.treaties.iter().any(|t| t.kind == Embargo) {
                    return None;
                }
                let trust = score.max(0.) / 2.;
                let affinity = (IdeologyResonance, trust);
                if !has(Alliance)
                    && (score >= 50. || score >= 25. && has(NonAggression))
                    && accepts(&[affinity, (PowerPromissory, 20. + if self.neighbor { 8. } else { 0. })], 55.)
                {
                    return treaty(7, Alliance);
                }
                if !has(NonAggression)
                    && !has(Alliance)
                    && score >= 0.
                    && (self.neighbor || has(TradeAgreement) && score >= 20.)
                    && accepts(
                        &[affinity, (PowerPromissory, 16.), (LeverageThreat, if self.stronger { 12. } else { 0. })],
                        30.,
                    )
                {
                    return treaty(4, NonAggression);
                }
                if !has(TradeAgreement)
                    && (self.neighbor && score >= 0. || score >= 20.)
                    && accepts(&[affinity, (Material, if self.neighbor { 20. } else { 15. })], 26.)
                {
                    return treaty(3, TradeAgreement);
                }
            }
        }
        None
    }
}

impl InitialWorld {
    fn diplomatic_forces(&self) -> BTreeMap<String, MilitaryCapacity> {
        let mut forces = BTreeMap::<String, MilitaryCapacity>::new();
        for (unit, population) in self.population.totals() {
            let shares = self.customs_shares(unit, None);
            let total: i64 = shares.values().sum();
            for (owner, count) in shares {
                if let Some(owner) = owner {
                    forces.entry(owner).or_default().mobilization += *population as f64 * count as f64 / total as f64;
                }
            }
        }
        for army in self.armies().values().filter(|army| self.home_commands_army(army)) {
            let deployed = &mut forces.entry(army.government.clone()).or_default().deployed;
            *deployed.get_or_insert(0) += army.strength;
        }
        forces
    }

    fn diplomatic_government(
        &self,
        org: &PoliticalOrganization,
        forces: &BTreeMap<String, MilitaryCapacity>,
    ) -> Government {
        let id = &org.identity.id;
        let fiscal = self.fiscal_standing(id).expect("registered government");
        let cash = self.ledger.default_account(id);
        let opening =
            org.opening_polity_id.as_deref().and_then(|p| self.sources.polities().get(p.strip_prefix("state:")?));
        let belligerent = opening.is_some_and(|p| p.relationship == "belligerent_state");
        let protection = self.technology_modifier_basis_points(id, Modifier::MilitaryProtection).unwrap_or(0);
        let communications = self.technology_modifier_basis_points(id, Modifier::MilitaryCommunications).unwrap_or(0);
        // Strategic estimate in the absence of a deployed force report. Use mobilization
        // base and military technology; these are relative capabilities, not recorded troop counts.
        let mut forces = forces.get(id).copied().unwrap_or_default();
        forces.mobilization *= 1. + (protection + communications) as f64 / 10_000.;
        Government {
            character: self.government_decision_profile(id).unwrap_or_default(),
            forces,
            exhausted: self.war_exhaustion(id).is_some_and(|s| s.war_exhaustion >= 6000) || fiscal.under_pressure,
            fiscal_pressure: fiscal.under_pressure || cash.is_some_and(|a| a.reserved > 0 && a.available <= a.reserved),
            unsecured: org.predecessor.is_some() || belligerent,
            warlord: org.identity.kind == PoliticalOrganizationKind::Warlord,
            exposed: fiscal.credit_bp < 10_000 || self.public_scandal(id),
        }
    }

    fn force_balance(&self, a: &str, b: &str, own: &Government, other: &Government) -> (bool, bool, bool) {
        if let Some(battle) = self.land_battle_record() {
            if let Some((attacker, defender, team, ..)) = battle.active_parties() {
                if (a == attacker && b == defender) || (b == attacker && a == defender) {
                    let opposing = match team {
                        LandTeam::Friendly => LandTeam::Opposing,
                        LandTeam::Opposing => LandTeam::Friendly,
                    };
                    let (left, right) = if a == attacker { (team, opposing) } else { (opposing, team) };
                    let (ours, theirs) = (battle.battle.report(left), battle.battle.report(right));
                    return (
                        ours.operational > theirs.operational,
                        ours.operational < theirs.operational,
                        if self.armies.contact_battle_id() == Some(battle.id) {
                            self.battle_army(left).is_some_and(|unit| unit.government == a)
                                && self.battle_army(right).is_some_and(|unit| unit.government == b)
                                && battle.has_settled_loss(left)
                        } else {
                            ours.destroyed > 0
                        },
                    );
                }
            }
        }
        // Compare like with like. An empty army register does not establish that a country's
        // military strength is zero. A recorded formation with no survivors does.
        let (ours, theirs) = match (own.forces.deployed, other.forces.deployed) {
            (Some(a), Some(b)) => (a as f64, b as f64),
            _ if own.forces.mobilization > 0. && other.forces.mobilization > 0. => {
                (own.forces.mobilization, other.forces.mobilization)
            }
            _ => return (false, false, false),
        };
        (ours > 0. && ours >= 1.5 * theirs, theirs > 0. && theirs >= 1.5 * ours, false)
    }

    /// Recipient's valuation of terms offered by the other active government.
    pub fn negotiation_sensitivity(&self, recipient: &str, proposer: &str) -> Option<ChipSensitivity> {
        self.bilateral_relation(recipient, proposer)?;
        let forces = self.diplomatic_forces();
        let receiver = self.diplomatic_government(self.political_organization(recipient)?, &forces);
        let sender = self.diplomatic_government(self.political_organization(proposer)?, &forces);
        let (_, weaker, _) = self.force_balance(recipient, proposer, &receiver, &sender);
        Some(receiver.sensitivity(weaker))
    }

    pub(in crate::formal_bootstrap) fn review_diplomacy(&mut self, day: i64) -> io::Result<()> {
        let slot = (day - 1) % REVIEW_DAYS;
        let roster: Vec<_> = self
            .government_roster()
            .enumerate()
            .filter(|(_, g)| self.diplomatic_actor(&g.identity.id))
            .map(|(index, g)| {
                let review = if g.opening_polity_id.is_some() {
                    index as i64
                } else {
                    g.founded_minute / super::super::MINUTES_PER_DAY
                };
                (g.identity.id.clone(), index, review % REVIEW_DAYS == slot
                    && self.diplomatic_mandate(&g.identity.id))
            })
            .collect();
        if !roster.iter().any(|(id, _, due)| *due && !self.player_directs(id)) {
            return Ok(());
        }
        let forces = self.diplomatic_forces();
        let governments: BTreeMap<_, _> = roster
            .iter()
            .map(|(id, ..)| {
                (id.as_str(), self.diplomatic_government(self.political_organization(id).unwrap(), &forces))
            })
            .collect();
        let borders = self.ai_calendar.borders.current(self);
        for (issuer, index, due) in &roster {
            if !due || self.player_directs(issuer) {
                continue;
            }
            if self.reviewed_ai_diplomacy(day, issuer) {
                continue;
            }
            let mut best = None;
            let mut read_receipts = Vec::new();
            let minute = self.clock.snapshot().total_minutes;
            for (other, ..) in &roster {
                let Some(relation) = self.bilateral_relation(issuer, other) else { continue };
                let neighbor = borders.get(issuer).is_some_and(|adjacent| adjacent.contains(other));
                if !neighbor && relation == &BilateralRelation::default() {
                    continue;
                }
                let own = &governments[issuer.as_str()];
                let target = &governments[other.as_str()];
                let (stronger, weaker, live_losses) = self.force_balance(issuer, other, own, target);
                let received = relation.delivered_own_loss(issuer, other, minute);
                if received { read_receipts.push(other.as_str()); }
                let losses = live_losses || received;
                let encounter = Encounter {
                    issuer,
                    relation,
                    neighbor,
                    stronger,
                    weaker,
                    losses,
                    pressure: own.fiscal_pressure,
                    exhausted: own.exhausted || weaker && losses,
                    recipient: target.sensitivity(stronger),
                    day,
                };
                if let Some((priority, action)) = encounter.proposal(!self.player_directs(other)
                    && self.diplomatic_mandate(other)) {
                    if matches!(action, DiplomaticAction::DeclareWar | DiplomaticAction::OpenCrisis { .. })
                        && relation.score > own.character.escalation_relation_ceiling() {
                        continue;
                    }
                    let preference = match &action {
                        DiplomaticAction::Armistice { .. } | DiplomaticAction::MakePeace { .. } =>
                            own.character.bilateral_appetite(true),
                        DiplomaticAction::Conclude { treaty, .. } if *treaty != TreatyKind::Embargo =>
                            own.character.bilateral_appetite(false),
                        _ => 0,
                    };
                    let rank = (i16::from(priority) * 100 + preference, relation.score.unsigned_abs(), neighbor);
                    if best.as_ref().is_none_or(|(highest, _, _)| rank > *highest) {
                        best = Some((rank, other, action));
                    }
                }
            }
            let reviewed = if let Some((_, other, decision)) = best {
                self.apply_ai_diplomatic_order(day, *index, DiplomaticOrder {
                    id: self.next_diplomatic_order_id(),
                    issuer: issuer.clone(),
                    counterparty: other.clone(),
                    decision,
                })
            } else { Ok(()) };
            // A rejected submission which changed nothing may be retried. If a
            // post-commit hook failed, the existing issuer watermark is authoritative.
            if reviewed.is_ok() || self.reviewed_ai_diplomacy(day, issuer) {
                for other in read_receipts {
                    self.diplomacy.acknowledge_own_loss(issuer, other, minute);
                }
            }
            reviewed?;
            // Decide after the diplomatic order, against the actual current
            // conflict. The calls above can just have begun an armistice.
            self.review_first_ai_army(issuer)?;
        }
        Ok(())
    }
}
