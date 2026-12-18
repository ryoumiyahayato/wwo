//! Immediate military bargains use the general signed offer and agreement
//! journal. They cannot create constitutional appointments or delayed promises.
use super::*;
use crate::{
    formal_bootstrap::{
        army::{ArmyBargain, ArmyMandate},
        ideology::IDEOLOGIES,
    },
    formal_clock::MINUTES_PER_DAY,
    formal_negotiation::{
        evaluate_negotiation, Decision, NegotiationChip as Chip, NegotiationVerdict, Negotiator,
        Permission, PowerPromise,
    },
    negotiation_balance::ChipSensitivity,
};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutedCommand {
    pub unit: String,
    pub employer: String,
    pub mandate: ArmyMandate,
    pub service_days: u64,
    pub arrears_due: Option<i64>,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn military_breach_spent(
        &self,
        person: &str,
        employer: &str,
        due: i64,
    ) -> bool {
        self.negotiations.deals.values().any(|deal| {
            deal.proposer == person
                && deal
                    .command
                    .as_ref()
                    .is_some_and(|m| m.employer == employer && m.arrears_due == Some(due))
        })
    }

    fn prepare_army_offer(
        &self, id: &str, terms: ArmyBargain,
    ) -> io::Result<(SignedOffer, u64, Option<i64>)> {
        let army = &self.armies()[id];
        let peer = self
            .army_signatory(id)
            .ok_or_else(|| invalid("this formation has no authorized signer"))?;
        self.check_negotiator(peer)?;
        let player = &self.player;
        let now = self.clock.snapshot().total_minutes;
        if terms.deal == 0
            || self.negotiation_agreement(terms.deal).is_some()
            || self.negotiation_promise(terms.deal).is_some()
            || player == peer
            || !(0..=MAX_AMOUNT).contains(&terms.cash)
        {
            return Err(invalid("invalid military offer"));
        }
        let mut ideology_valid = true;
        let mut party = |person: &str| -> io::Result<Negotiator> {
            let cash = self
                .ledger
                .default_account(person)
                .ok_or_else(|| invalid("signer has no account"))?
                .available;
            let profile = self
                .character_location(person)
                .and_then(|loc| loc.admin_id)
                .and_then(|district| self.district_ideology_bps(district).ok());
            let ideology = profile
                .map(|weights| {
                    IDEOLOGIES[(0..5)
                        .max_by_key(|&i| (weights[i], std::cmp::Reverse(i)))
                        .unwrap()]
                })
                .unwrap_or_else(|| {
                    ideology_valid = false;
                    IDEOLOGIES[0]
                });
            Ok(Negotiator {
                person: person.into(),
                organization: army.organization.as_str().into(),
                permissions: Default::default(),
                ideology,
                credit: self.negotiation_credit(person),
                available: [(Asset::Cash, cash)].into(),
                dossiers: Default::default(),
                breaches: Default::default(),
            })
        };
        let mut proposer = party(player)?;
        let mut respondent = party(peer)?;
        let mut offered = Vec::new();
        if terms.cash > 0 {
            proposer.permissions.insert(Permission::TransferCash);
            offered.push(Chip::Material {
                asset: Asset::Cash,
                amount: terms.cash,
            });
        }
        if terms.endorse {
            if !ideology_valid {
                return Err(invalid("ideology observations unavailable"));
            }
            proposer.permissions.insert(Permission::Endorse);
            offered.push(Chip::Ideology { endorse: true });
        }
        let mut arrears_due = None;
        if terms.use_arrears {
            let breach = self
                .soldier_wage_breach(id)
                .ok_or_else(|| invalid("no unspent current wage breach"))?;
            arrears_due = Some(breach.collected_minute / MINUTES_PER_DAY);
            proposer.permissions.insert(Permission::UseLeverage);
            offered.push(Chip::Leverage(LeverageRef::PromiseBreach(
                breach.promise_id,
            )));
            proposer.breaches.insert(breach.promise_id, breach);
        }
        let service_days = self
            .player_field_duty()
            .filter(|_| self.service.serving_in(id) == Some(player.as_str()))
            .map_or(0, |d| d.completed_days);
        let mut requested = Vec::new();
        if terms.mandate == ArmyMandate::Appoint {
            respondent
                .permissions
                .insert(Permission::Pledge(Power::Appoint));
            requested.push(Chip::PowerPromise(PowerPromise {
                id: terms.deal,
                power: Power::Appoint,
                subject: id.into(),
                condition: negotiation_reference(terms.deal),
                due_minute: now + 1,
                witnesses: Default::default(),
            }));
        }
        let proposer_mods = self.character.proposer_modifiers(player);
        let respondent_appetite = self.character.negotiation_appetite(peer);
        let military_profile = self.character.military_profile(player);
        let base_threshold = (12 - service_days.min(11) as i64 + military_profile.bargain_threshold_delta).max(1);
        let mut ctx = NegotiationContext {
            minute: now,
            proposer,
            respondent,
            charter_bans: Default::default(),
            offered,
            requested,
            quotes: Default::default(),
            sensitivity: ChipSensitivity::NEUTRAL,
            proposer_weights: ChipSensitivity::NEUTRAL,
            // Credited service eases acceptance; it never mints spendable cash.
            threshold: base_threshold,
            counteroffer_margin: 5,
        };
        ctx.apply_character_profiles(&proposer_mods, &respondent_appetite);
        let signed = self.propose_negotiation(player, terms.deal, ctx)?;
        Ok((signed, service_days, arrears_due))
    }

    pub(in crate::formal_bootstrap) fn army_offer_projection(
        &self, id: &str, terms: ArmyBargain,
    ) -> io::Result<(i64, NegotiationVerdict)> {
        let (signed, _, _) = self.prepare_army_offer(id, terms)?;
        Ok((signed.terms().threshold, evaluate_negotiation(signed.terms())))
    }

    pub(in crate::formal_bootstrap) fn countersign_army_request(
        &mut self, id: &str, terms: ArmyBargain,
    ) -> io::Result<NegotiationVerdict> {
        let (signed, service_days, arrears_due) = self.prepare_army_offer(id, terms)?;
        let employer = &self.armies()[id].government;
        let player = &self.player;
        let peer = self.army_signatory(id).ok_or_else(|| invalid("missing military signer"))?;
        let now = self.clock.snapshot().total_minutes;
        let verdict = evaluate_negotiation(signed.terms());
        if verdict.decision != Decision::Accepted {
            return Ok(verdict);
        }
        // Recheck the exact signed terms before posting. The immutable offer cannot
        // be supplied externally to bypass the commanding seat or its order scope.
        let plan = prepare_settlement(signed.terms())
            .map_err(|_| invalid("military counteroffer required"))?;
        if signed.context.respondent.person != peer
            || self.army_signatory(id) != Some(peer)
            || plan.transfers.iter().any(|t| {
                t.from != *player
                    || t.to != peer
                    || t.asset != Asset::Cash
                    || t.amount != terms.cash
            })
            || plan.promises.len() != usize::from(terms.mandate == ArmyMandate::Appoint)
        {
            return Err(invalid("military signer or terms changed"));
        }
        let agreement = Agreement {
            minute: now,
            proposer: player.to_owned(),
            respondent: peer.to_owned(),
            offered_cash: terms.cash,
            requested_cash: 0,
            obligations: Vec::new(),
            endorsements: plan.endorsements,
            spent_breaches: Vec::new(),
            command: Some(ExecutedCommand {
                unit: id.to_owned(),
                employer: employer.clone(),
                mandate: terms.mandate,
                service_days,
                arrears_due,
            }),
            settled_cash: None,
        };
        agreement.post(&mut self.ledger, signed.id)?;
        self.negotiations.insert(signed.id, agreement);
        Ok(verdict)
    }
}
