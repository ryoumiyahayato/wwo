use super::*;
use super::super::organization_registration::FundPayment;
use crate::negotiation_balance::{Balance, Chip, ChipKind, ChipSensitivity, Pan};

/// The reservation weight is part of the acceptance price on both screens.
pub const AGREEMENT_MARGIN: f64 = 1.;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Request {
    Representation,
    Sponsorship(Measure),
    Endorsement(u64),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Negotiation {
    pub counterpart: Principal,
    pub faction: usize,
    pub request: Request,
    /// A currently authorized vote on another matter in the same chamber.
    pub return_vote: Option<(u64, Principal)>,
    /// Additional, non-overlapping days of commitment to this faction.
    pub days: u16,
    /// Paid to the association's own ledger, never to a fictional delegate.
    pub dues: i64,
}

impl Negotiation {
    pub(in crate::formal_bootstrap) fn support_credit(&self, start: i64, limit: Option<i64>) -> u16 {
        limit.map_or(self.days, |end| end.saturating_sub(start).clamp(0, i64::from(self.days)) as u16)
    }
}

pub struct Assessment {
    pub scale: Balance,
    pub accepted: bool,
    pub offered: f64,
    /// Includes the reservation weight used by the displayed balance.
    pub asked: f64,
    pub expires: i64,
    pub support_limit: Option<i64>,
    pub credited_days: u16,
    pub reasons: Vec<String>,
}

impl InitialWorld {
    // A second, independent mandate survives the first expiry. Never assume
    // re-election, future paid attendance or renewal of a temporary post.
    fn support_limit(&self, row: &Org) -> Option<i64> {
        let id = row.id();
        let raw = id.as_str();
        let person = self.player.as_str();
        let shift = self.my_factory_employer().filter(|(org, _)| *org == raw)
            .map(|(_, end)| end / crate::formal_clock::MINUTES_PER_DAY);
        let office = if self.org_registry.office_held_by(id, person) {
            Some(self.regular_office_deadline(row, self.org_registry.office(id)?)?)
        } else { None };
        let limit = shift.max(office)?;
        if self.organization(raw).and_then(|org| self.registered_role_basis(org, person, false)).is_some()
            || self.domiciled_elector(id, person) || self.serves_government(raw, person)
            || self.service.serving_in(raw) == Some(person) || self.is_clandestine_member(raw, person)
            || self.private_credit().banks.contains_key(raw) && self.bank_capital_votes(raw)
                .is_some_and(|votes| votes.iter().any(|(p, _)| matches!(p, Principal::Person(s) if s == person))) {
            return None;
        }
        Some(limit)
    }

    pub fn council_partners(&self, id: &OrgId, slot: usize, request: &Request) -> Vec<Principal> {
        let Ok(row) = self.meeting_body(id) else { return vec![] };
        if row.factions().get(slot).is_none() || !self.council_member(id, &self.player) { return vec![]; }
        match request {
            Request::Representation => vec![Principal::Faction(slot)],
            Request::Sponsorship(_) => {
                let mut partners = vec![Principal::Faction(slot)];
                if self.org_registry.office_control(id) > 0 && !self.org_registry.office_held_by(id, &self.player) {
                    partners.push(Principal::Organization(id.clone()));
                }
                if let Some(chair) = self.faction_chair(id, slot)
                    .filter(|p| *p != self.player && self.personal_signature_available(p)) {
                    partners.push(Principal::Person(chair.to_owned()));
                }
                if let Some(head) = self.org_registry.office_person(id).filter(|p|
                    *p != self.player && self.personal_signature_available(p) && self.org_registry.office_control(id) > 0) {
                    let head = Principal::Person(head.to_owned());
                    if !partners.contains(&head) { partners.push(head); }
                }
                partners
            }
            Request::Endorsement(n) => {
                let Ok(m) = self.motion(id, *n) else { return vec![] };
                if m.secret.is_some() {return vec![];}
                self.measure_voters(id, m.basis, &m.measure).into_iter().map(|(p, _)| p)
                    .filter(|p| !self.speaks_on_motion(id, m, p, &self.player))
                    // The unnamed capital pool cannot enter a private pact
                    // through a political representative sharing its index.
                    .filter(|p| !matches!(p, Principal::Faction(i) if *i != slot || m.basis == Power::Capital))
                    .filter(|p| !self.standing_instruction(id, m, p).is_some_and(|s| s.ballot == Ballot::Support))
                    .filter(|p| self.check_stance(id, *n, p, Ballot::Support).is_ok())
                    .collect()
            }
        }
    }

    /// Support and service have value to the particular faction that
    /// receives them. An unrelated shareholder cannot redeem that promise.
    pub fn accepts_faction_terms(&self, id: &OrgId, terms: &Negotiation) -> bool {
        if !matches!(terms.request, Request::Endorsement(_)) { return true; }
        match &terms.counterpart {
            Principal::Faction(i) => *i == terms.faction,
            Principal::Person(actor) => self.faction_chair(id, terms.faction) == Some(actor.as_str())
                || self.participation(id, actor).joined == Some(terms.faction),
            Principal::Organization(org) => self.org_registry.office_person(org).is_some_and(|p|
                self.represents_faction(id, terms.faction, p)),
        }
    }

    pub fn accepts_council_dues(&self, id: &OrgId, terms: &Negotiation) -> bool {
        self.organization_fund(id.as_str()).is_some()
            && (self.accepts_faction_terms(id, terms)
                || match &terms.counterpart {
                    Principal::Person(actor) => self.org_registry.office_held_by(id, actor),
                    Principal::Organization(org) => org == id,
                    _ => false,
                })
    }

    /// This is used only on request. No pairwise search is run at day end.
    pub fn reciprocal_choices(&self, id: &OrgId, terms: &Negotiation) -> Vec<(u64, Principal)> {
        let Request::Endorsement(number) = terms.request else { return vec![]; };
        let Ok(wanted) = self.motion(id, number) else { return vec![]; };
        let mut choices = Vec::new();
        for other in self.organization_motions(id).iter().filter(|m| m.stage == Stage::Review
            && m.measure.subject() != wanted.measure.subject() && self.may_read_ballots(id, m.basis)) {
            for (voice, _) in self.motion_voices(id, other) {
                if self.return_vote_value(id, terms, other.number, &voice).is_ok() {
                    choices.push((other.number, voice));
                }
            }
        }
        choices
    }

    fn return_vote_value(&self, id: &OrgId, terms: &Negotiation, n: u64, voice: &Principal) -> io::Result<f64> {
        let Request::Endorsement(number) = terms.request else { return Err(invalid("只可在审议中交换支持票")); };
        let wanted = self.motion(id, number)?;
        let other = self.motion(id, n)?;
        if wanted.secret.is_some() || other.secret.is_some() || wanted.stage != Stage::Review || wanted.measure.subject() == other.measure.subject()
            || voice == &terms.counterpart || !self.may_read_ballots(id, other.basis)
            || !self.may_cast_ballot(id, n, voice, Ballot::Support)
            || self.standing_instruction(id, other, voice).is_some_and(|s| s.ballot == Ballot::Support) {
            return Err(invalid("只能承诺另一事项上本人有权行使、尚未支持的票"));
        }
        let row = self.meeting_body(id)?;
        let register = self.measure_voters(id, other.basis, &other.measure);
        let weight = register.iter().find(|(p, _)| p == voice).map_or(0, |(_, n)| *n);
        if weight == 0 { return Err(invalid("承诺票已无有效份额")); }
        let total = register.iter().map(|(_, n)| u128::from(*n)).sum::<u128>();
        let interest = self.issue_preference(row, &terms.counterpart, &other.measure);
        if interest < 5 && !(other.basis == Power::Members && terms.counterpart == Principal::Faction(other.sponsor)) {
            return Err(invalid("对方没有争取这项表决的意愿"));
        }
        // The recipient values the offered share on its own docket only.
        // Never add the two matters' capital, command or membership weights.
        let share = weight as f64 / total as f64;
        Ok(share.sqrt() * (44. + f64::from(interest.clamp(0, 40)) / 2.))
    }

    pub fn assess_council_offer(&self, id: &OrgId, terms: &Negotiation) -> io::Result<Assessment> {
        if !self.personal_signature_available(&self.player) { return Err(invalid("本人当前无法出席谈判")); }
        let row = self.meeting_body(id)?;
        let now = self.clock.current_day();
        let slot = terms.faction;
        let subject = row.factions().get(slot).ok_or_else(|| invalid("派系已不存在"))?;
        if !self.council_partners(id, slot, &terms.request).contains(&terms.counterpart) {
            return Err(invalid("交涉对象没有对应资格，或本人不在籍"));
        }
        let p = self.participation(id, &self.player);
        if !matches!(terms.days, 0 | 14 | 28 | 56 | 90) || !matches!(terms.dues, 0 | 5 | 15 | 30 | 60) {
            return Err(invalid("谈判条款超出范围"));
        }
        if terms.days == 0 && terms.dues == 0 && terms.return_vote.is_none() {
            return Err(invalid("尚未提出交换条件"));
        }
        let linked = self.accepts_faction_terms(id, terms);
        if terms.days > 0 && !linked { return Err(invalid("对方无权代表该派接受支持承诺")); }
        let pledge = terms.return_vote.as_ref()
            .map(|(n, p)| self.return_vote_value(id, terms, *n, p)).transpose()?;
        // A move or loss of office ends the old mandate. It does not make
        // already exchanged days available as new consideration.
        let start = p.pledged_until.max(now);
        if terms.days > 0 && self.active_pledge(id, &self.player)
            .is_some_and(|(faction, until)| faction != slot || until > start) {
            return Err(invalid("支持承诺未满，只能向原派系追加期限"));
        }
        let expires = start + i64::from(terms.days);
        let support_limit = self.support_limit(row);
        let credited_days = terms.support_credit(start, support_limit);
        if terms.days != 0 && (p.support != Some(slot) || expires > now + 365) {
            return Err(invalid("须支持该派，且累计承诺不能超过一年"));
        }
        if terms.dues > 0 && (!self.accepts_council_dues(id, terms)
            || self.balance().is_none_or(|a| a.available < terms.dues)) {
            return Err(invalid("会费账户不可用、对方无受益关系或本人可用资金不足"));
        }
        let service = p.joined_day.filter(|_| linked && p.joined == Some(slot)).map_or(0, |d| now - d);
        let influence = self.organization_control_bps(id.as_str(), &self.player);
        let (cost, demand, preference) = match &terms.request {
            Request::Representation => {
                if p.joined != Some(slot) || self.represents_faction(id, slot, &self.player) {
                    return Err(invalid("须先入派，且不能重复取得代表席"));
                }
                if service < 7 && influence < 2000 { return Err(invalid("入派未满七日且组织影响力不足两成")); }
                if self.org_registry.councils.sessions.get(id).is_some_and(|c| c.participation.iter().any(|(actor, other)|
                    other.joined == Some(slot) && other.representative_until > now && self.council_member(id, actor))) {
                    return Err(invalid("该派代表席已有有效授权"));
                }
                (42., "授予九十日代表权", 0)
            }
            Request::Sponsorship(measure) => {
                self.draft_date(id, slot, measure)?;
                let faction_interest = self.issue_preference(row, &Principal::Faction(slot), measure);
                if faction_interest <= -25 { return Err(invalid("与该派核心利益冲突，拒绝代提")); }
                // An intermediary can introduce a motion, but cannot commit a
                // faction against its own interests. Use the weaker consent.
                let interest = match &terms.counterpart {
                    Principal::Faction(_) => faction_interest,
                    Principal::Person(person) if self.faction_chair(id, slot) == Some(person) => faction_interest,
                    other => {
                        let interest = self.issue_preference(row, other, measure);
                        if interest <= -25 { return Err(invalid("出面方自身利益受损，拒绝引介")); }
                        let mandate = i32::from(self.org_registry.office_control(id));
                        let support = self.faction_trust(id, slot, row.ruling_faction());
                        let margin = interest + i32::from(support) / 2 - (100 - mandate) / 4;
                        if margin < -15 { return Err(invalid("出面方缺少足够的实际影响力或派际信任")); }
                        faction_interest.min(margin)
                    }
                };
                (if self.requires_supermajority(id, measure) { 40. } else { 29. }, "派系提出议案", interest)
            }
            Request::Endorsement(n) => {
                let proposal = self.motion(id, *n)?;
                let attitude = self.preference(row, &terms.counterpart, proposal);
                if attitude <= -25 { return Err(invalid("交涉对象拒绝放弃其立场")); }
                (if self.requires_supermajority(id, &proposal.measure) { 50. } else { 34. }, "承诺本案支持票", attitude)
            }
        };
        let mut scale = Balance::new();
        let mut reasons = Vec::new();
        let sensitivity = match &terms.counterpart {
            Principal::Person(_) => ChipSensitivity { material: 65, power_promissory: 90,
                ideology_resonance: 135, leverage_threat: 0 },
            Principal::Organization(_) => ChipSensitivity { material: 135, power_promissory: 80,
                ideology_resonance: 100, leverage_threat: 0 },
            Principal::Faction(_) => ChipSensitivity { material: 80 + u16::from(subject.traits.greed.get()),
                power_promissory: 100 + u16::from(subject.traits.zeal.get()),
                ideology_resonance: 100 + u16::from(subject.traits.gratitude.get()), leverage_threat: 0 },
        };
        let mut put = |pan, kind, weight: f64, label: String| -> io::Result<()> {
            if weight <= 0. { return Ok(()); }
            let effective = weight * sensitivity.multiplier(kind);
            reasons.push(format!("{}  {:.1}", label, effective));
            // The displayed balance must tilt with the values used by the recipient.
            if effective > 0. {
                scale.add(pan, Chip { kind, weight: effective, label }).map_err(io::Error::other)?;
            }
            Ok(())
        };
        put(Pan::Left, ChipKind::PowerPromissory, f64::from(credited_days) * 0.8,
            format!("新增可履约支持 {credited_days} 日"))?;
        if let (Some((n, voice)), Some(value)) = (&terms.return_vote, pledge) {
            put(Pan::Left, ChipKind::PowerPromissory, value,
                format!("{}支持第 {n} 案", self.principal_name(id, voice)))?;
        }
        put(Pan::Left, ChipKind::Material, (terms.dues as f64).sqrt() * 4.,
            format!("会费 {}", self.organization_currency(id.as_str()).amount(terms.dues)))?;
        put(Pan::Left, ChipKind::IdeologyResonance,
            ((service.min(60) / 5) as f64 + f64::from(influence) / 500. + f64::from(p.delivered.min(4) * 2)).min(25.),
            "任期与实绩".into())?;
        put(Pan::Left, ChipKind::IdeologyResonance, f64::from(preference.max(0).min(40)) / 3.,
            "利益一致".into())?;
        let unrest = if linked { f64::from(subject.discontent.get()) / 5. } else { 0. };
        put(Pan::Right, ChipKind::IdeologyResonance, cost + f64::from((-preference).max(0))
            + unrest, demand.into())?;
        let mut values = [0., 0.];
        for (_, pan, chip) in scale.chips() {
            values[pan.index()] += chip.weight;
        }
        let accepted = (credited_days > 0 || terms.dues > 0 || pledge.is_some())
            && scale.accepts_offer(Pan::Left, ChipSensitivity {
                material: 100, power_promissory: 100, ideology_resonance: 100, leverage_threat: 100
            }, AGREEMENT_MARGIN);
        scale.set_reduced_motion(true);
        reasons.push(format!("成交余量  {AGREEMENT_MARGIN:.1}"));
        Ok(Assessment { scale, accepted, offered: values[0], asked: values[1] + AGREEMENT_MARGIN,
            expires, support_limit, credited_days, reasons })
    }

    /// One changed term at a time. Quoting a feasible counteroffer never
    /// pre-commits cash or days, and the final acceptance rechecks standing.
    pub fn counteroffers(&self, id: &OrgId, terms: &Negotiation) -> Vec<Negotiation> {
        let mut replies = Vec::new();
        for days in [14, 28, 56, 90] {
            if days <= terms.days { continue; }
            let next = Negotiation { days, ..terms.clone() };
            if self.assess_council_offer(id, &next).is_ok_and(|q| q.accepted) {
                replies.push(next);
                break;
            }
        }
        if self.accepts_council_dues(id, terms) {
            for dues in [5, 15, 30, 60] {
                if dues <= terms.dues { continue; }
                let next = Negotiation { dues, ..terms.clone() };
                if self.assess_council_offer(id, &next).is_ok_and(|q| q.accepted) {
                    replies.push(next);
                    break;
                }
            }
        }
        replies
    }

    pub fn settle_council_offer(&mut self, id: &OrgId, terms: Negotiation) -> io::Result<String> {
        self.ensure_no_incomplete_day()?;
        let quote = self.assess_council_offer(id, &terms)?;
        if !quote.accepted { return Err(invalid("对方未接受，未扣付资金或登记承诺")); }
        let next = self.council_totals().agreements.checked_add(1).ok_or_else(|| invalid("协商记录已满"))?;
        let actor = self.player.clone();
        let now = self.clock.current_day();
        let docket = if let Request::Sponsorship(measure) = &terms.request {
            Some(self.draft_date(id, terms.faction, measure)?)
        } else { None };
        // All standing, ballot and agenda checks preceded this point. No
        // funding is credited to the recipient outside the native ledger.
        if terms.dues > 0 {
            self.post_organization_payment(&format!("council_{next}"), id.as_str(), &actor,
                terms.dues, FundPayment::Dues)?;
        }
        let outcome = match terms.request.clone() {
            Request::Representation => {
                // A new mandate cannot reactivate instructions from a prior term.
                self.clear_delegate_instructions(id, terms.faction);
                self.chamber_mut(id).participation.entry(actor.clone()).or_default().representative_until =
                    now + REPRESENTATION_DAYS;
                format!("获得代表权，至 {} 届满", super::meeting_date(now + REPRESENTATION_DAYS))
            }
            Request::Sponsorship(measure) => {
                let number = self.commit_motion(id, terms.faction, measure, docket.expect("validated sponsorship"));
                format!("派系已提交第 {number} 号议案")
            }
            Request::Endorsement(n) => {
                if let Some((other, voice)) = &terms.return_vote {
                    self.record_stance(id, *other, Stance { principal: voice.clone(),
                        ballot: Ballot::Support, author: None, agreement: true });
                }
                self.record_stance(id, n, Stance { principal: terms.counterpart.clone(),
                    ballot: Ballot::Support, author: None, agreement: true });
                if let Some((other, _)) = &terms.return_vote {
                    format!("对方支持第 {n} 案，我方支持第 {other} 案，双方已登记")
                } else { format!("对方已承诺支持第 {n} 号议案") }
            }
        };
        if terms.days != 0 {
            let mut p = self.participation(id, &actor);
            p.pledged_until = quote.expires;
            self.chamber_mut(id).participation.insert(actor, p);
        }
        self.org_registry.councils.totals.agreements = next;
        self.record_council_agreement(id, next, terms, quote.expires);
        Ok(outcome)
    }
}
