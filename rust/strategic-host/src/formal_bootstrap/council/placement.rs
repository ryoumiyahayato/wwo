//! A mutual association may invest real surplus in a local concern. Each
//! chamber decides one undertaking. Only the two matching votes settle.
use super::*;
use super::super::organization_registration::{lifecycle::CivicState, OrganizationCapitalTrade};

impl InitialWorld {
    fn investment_limit(&self, subscriber: &OrgId, issuer: &OrgId) -> io::Result<i64> {
        let fund = subscriber.as_str();
        let firm = issuer.as_str();
        let company = self.meeting_body(issuer)?;
        if self.meeting_body(subscriber)?.kind() != Kind::Guild || company.kind() != Kind::Enterprise
            || self.public_proprietor(company) || self.civic_retired(fund)
            || self.civic_chapter(fund).is_some_and(|c| c.state != CivicState::Active)
            || self.organization_fund(fund).is_none() || !self.organization_operating(firm)
            || self.private_credit().cases.contains_key(firm)
            || self.organization(firm).is_none_or(|o| o.is_merchant())
            || self.constituency(issuer, Power::Capital).is_empty() {
            return Err(invalid("认购方、实缴登记或发行条件不符"));
        }
        let original = self.original_par(firm).ok_or_else(|| invalid("缺少发行方的原始实缴股本"))?;
        // One placement is capped at a quarter of the founding issue.
        // A changing bank balance never rewrites a signed quantity.
        Ok((original / 4) as i64)
    }

    pub(super) fn check_placement(&self, id: &OrgId, measure: &Measure) -> io::Result<()> {
        let (buyer, seller, units) = match measure {
            Measure::Invest { issuer, units } => (id.clone(), OrgId::new(issuer)?, *units),
            Measure::Issue { subscriber, authorization, units } => {
                let buyer = OrgId::new(subscriber)?;
                let request = self.motion(&buyer, *authorization)?;
                if !request.stage.binding() || request.deadline < self.clock.current_day()
                    || !matches!(&request.measure, Measure::Invest { issuer, units: n }
                        if issuer == id.as_str() && n == units) {
                    return Err(invalid("认购方的授权已结束或份额不符"));
                }
                (buyer, id.clone(), *units)
            }
            _ => return Err(invalid("不是出资事项")),
        };
        if !(1..=self.investment_limit(&buyer, &seller)?).contains(&units) {
            return Err(invalid("增发超出单次可认购份额"));
        }
        Ok(())
    }

    pub(super) fn investment_preference(&self, row: &Org, issuer: &str, units: i64) -> i32 {
        let Some(fund) = self.organization_fund(row.id().as_str()) else { return -50; };
        let Some(account) = self.organization(issuer).and_then(|o| o.account.as_deref()) else { return -50; };
        if units <= 0 || units > fund.available / 2 { return -38; }
        let result = self.ledger.operating_result(account, (self.clock.current_day() - 27).max(0));
        if result < 0 || self.wages.unpaid_for(account) > 0 { -22 }
        else if result > 0 { 30 } else if units <= fund.available / 10 { 12 } else { -6 }
    }

    pub(super) fn investment_choices(&self, row: &Org, automatic: bool) -> Vec<Measure> {
        if row.kind() != Kind::Guild { return Vec::new(); }
        let id = row.id();
        let Some(fund) = self.organization_fund(id.as_str()) else { return Vec::new(); };
        let budget = fund.available / 10;
        if budget < 1 { return Vec::new(); }
        let Some(buyer) = self.organization(id.as_str()) else { return Vec::new(); };
        // Only functional local concerns with identifiable paid-in capital
        // enter the opportunity list. No random counterparty is manufactured.
        let mut choices = Vec::new();
        for org in self.organizations().filter(|o| o.place == buyer.place && !o.is_merchant() && o.firm.is_some()) {
            let Some(par) = self.original_par(&org.id) else { continue; };
            let Ok(issuer) = OrgId::new(&org.id) else { continue; };
            if self.investment_limit(id, &issuer).is_err() { continue; }
            let units = (par as i64 / 10).min(budget);
            if units <= 0 { continue; }
            if automatic {
                let Some(cash) = org.firm.as_deref().and_then(|f| self.ledger.default_account(f)) else { continue; };
                if self.investment_preference(row, &org.id, units) < 20 || cash.available >= par as i64
                    || self.organization_capital(id.as_str(), &org.id) > 0 { continue; }
            }
            choices.push(Measure::Invest { issuer: org.id.clone(), units });
            if !automatic && units > 1 { choices.push(Measure::Invest { issuer: org.id.clone(), units: units / 2 }); }
        }
        choices
    }

    fn await_placement(&mut self, id: &OrgId, n: u64, note: &str) -> io::Result<()> {
        if self.motion(id, n)?.deadline <= self.clock.current_day() {
            return self.close_motion(id, n, Stage::Failed, &format!("认购期限届满 · {note}"));
        }
        let m = self.chamber_mut(id).motions.iter_mut().find(|m| m.number == n).unwrap();
        m.stage = Stage::Executing;
        m.note = note.into();
        Ok(())
    }

    /// Run once after ordinary business, so a repeal in either chamber
    /// today takes effect before a transfer, independent of registry order.
    pub(super) fn settle_placements(&mut self, day: i64) -> io::Result<()> {
        let pending = self.org_registry.councils.sessions.iter().flat_map(|(id, body)|
            body.motions.iter().filter(move |m| m.stage.binding() && m.implementation_day() <= day
                && matches!(m.measure, Measure::Invest { .. } | Measure::Issue { .. }))
                .map(move |m| (id.clone(), m.number, m.measure.clone()))).collect::<Vec<_>>();
        for (id, number, m) in pending {
            if !self.motion(&id, number)?.stage.binding() { continue; }
            match m {
                Measure::Invest { issuer, units } => {
                    let company = OrgId::new(&issuer)?;
                    let reply = self.organization_motions(&company).iter().find(|m|
                        matches!(&m.measure, Measure::Issue { authorization, .. } if *authorization == number));
                    if let Some(response) = reply {
                        if response.stage.finished() {
                            self.close_motion(&id, number, Stage::Failed, "发行方未通过或已撤回增发")?;
                        } else if response.stage.open() || response.implementation_day() > day {
                            self.await_placement(&id, number, "等待发行方资本表决生效")?;
                        }
                    } else {
                        let offer = Measure::Issue { subscriber: id.as_str().to_owned(), authorization: number, units };
                        if self.motion(&id, number)?.deadline > day + DRAFT_DAYS + REVIEW_DAYS {
                            if let Ok(company_row) = self.meeting_body(&company) {
                                let slot = company_row.ruling_faction();
                                if let Ok(date) = self.draft_date(&company, slot, &offer) {
                                    self.commit_motion(&company, slot, offer, date);
                                }
                            }
                        }
                        self.await_placement(&id, number, "等待发行方受理及资本表决")?;
                    }
                }
                Measure::Issue { subscriber, authorization, units } => {
                    let buyer = OrgId::new(&subscriber)?;
                    if self.motion(&buyer, authorization).is_err() || !self.motion(&buyer, authorization)?.stage.binding() {
                        self.close_motion(&id, number, Stage::Failed, "认购方已终止授权")?;
                        continue;
                    }
                    let trade = OrganizationCapitalTrade { buyer: subscriber.clone(), enterprise: id.as_str().to_owned(),
                        units, unit_price: 1, seller: None };
                    let result = self.check_placement(&id, &Measure::Issue { subscriber, authorization, units })
                        .and_then(|_| self.book_organization_capital(&format!("issue_{number}_{authorization}"), trade));
                    match result {
                        Ok(()) => {
                            self.close_motion(&buyer, authorization, Stage::Completed, "已扣除认购款并登记同额资本")?;
                            self.close_motion(&id, number, Stage::Completed, "实缴款到账，股本登记已更新")?;
                        }
                        Err(_) => {
                            self.await_placement(&buyer, authorization, "实有资金不足或发行条件未满足")?;
                            if self.motion(&buyer, authorization)?.stage.binding() {
                                self.await_placement(&id, number, "等待认购方完成实缴")?;
                            } else {
                                self.close_motion(&id, number, Stage::Failed, "认购方未在期限内完成实缴")?;
                            }
                        }
                    }
                }
                _ => unreachable!(),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{WorldBootstrap, organization_registration::FundPayment};
    use crate::formal_clock::MINUTES_PER_DAY;

    #[test]
    fn both_chambers_must_consent_before_one_real_subscription() -> io::Result<()> {
        let bootstrap = WorldBootstrap::load()?;
        let mut w = bootstrap.create("country_fra")?;
        let buyer = OrgId::new("organization:opening_paris_association")?;
        let issuer = OrgId::new("organization:opening_paris_workshop")?;
        let fund = buyer.as_str();
        let shop = issuer.as_str();
        let officer = w.appointed_coordinator(fund).or_else(|| w.civic_leader(fund)).unwrap().to_owned();
        let person = w.player.clone();
        w.join_local_association(fund)?;
        w.open_organization_fund(fund, &officer)?;
        w.post_organization_payment("opening_lot", fund, &person, 120, FundPayment::Dues)?;
        let offer = Measure::Invest { issuer: shop.into(), units: 12 };
        assert!(w.council_agenda(&buyer).contains(&offer));
        assert!(w.issue_organization_order(&buyer, offer.clone()).is_err());
        // Use the strongest current bloc for both filings. Slot zero holds
        // no guaranteed majority. Neither chamber receives voting instructions.
        let sponsor = |world: &InitialWorld| world.support_weights(&buyer).into_iter()
            .enumerate().max_by_key(|(_, seats)| *seats).unwrap().0;
        // The two blocs can start level. The dues-paying member backs the
        // sponsor, without joining it or issuing a voting instruction.
        let proposer = sponsor(&w);
        w.support_faction(&buyer, Some(proposer))?;
        assert!(!w.represents_faction(&buyer, proposer, &person));
        let n = w.file_motion(&buyer, proposer, offer)?;
        let vote_day = w.motion(&buyer, n)?.decide;
        let bogus = Measure::Issue { subscriber: fund.into(), authorization: n, units: 12 };
        assert!(w.file_motion(&issuer, 0, bogus.clone()).is_err());
        w.advance_migrated_domains(6 * MINUTES_PER_DAY, &BTreeMap::new())?;
        assert_eq!(w.clock.current_day(), vote_day, "未推进到会员表决日");
        let request = w.motion(&buyer, n)?;
        assert_eq!(request.basis, Power::Members);
        assert_eq!(request.stage, Stage::Approved,
            "会员表决 {request:?}，支持权重 {:?}，可用款 {:?}，认购意愿 {:?}，发行资格 {:?}",
            w.support_weights(&buyer), w.organization_fund(fund).map(|b| b.available),
            w.meeting_body(&buyer).map(|row| w.investment_preference(row, shop, 12)),
            w.investment_limit(&buyer, &issuer));
        assert!(request.stances.is_empty() && request.tally.carried(false));
        assert_eq!(w.organization_capital(fund, shop), 0);
        assert!(!w.organization_motions(&issuer).iter().any(|m| m.measure == bogus));
        assert!(w.check_placement(&issuer, &Measure::Issue {
            subscriber: fund.into(), authorization: n, units: 13,
        }).is_err());
        w.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new())?;
        assert_eq!(w.clock.current_day(), vote_day + 2, "未推进到增发受理日后");
        let reply = w.organization_motions(&issuer).iter().find(|m| m.measure == bogus).unwrap_or_else(|| {
            let schedule = w.meeting_body(&issuer).and_then(|row| w.draft_date(&issuer, row.ruling_faction(), &bogus));
            panic!("认购案 {:?}，增发受理 {schedule:?}，发行方议程 {:?}", w.motion(&buyer, n), w.organization_motions(&issuer));
        });
        let r = reply.number;
        let receipt = format!("organization_fund:issue_{r}_{n}");
        assert_eq!(w.motion(&buyer, n)?.stage, Stage::Executing);
        assert_eq!(reply.stage, Stage::Draft);
        assert_eq!(reply.basis, Power::Capital);
        assert!(w.ledger.payment(&receipt).is_none());
        assert_eq!(w.organization_capital(fund, shop), 0);
        let snapshot = w.snapshot();
        drop(w);
        let mut revoked = bootstrap.restore_native(serde_json::from_value(snapshot.clone())?)?;
        let cancel = revoked.file_motion(&buyer, sponsor(&revoked), Measure::Revoke(n))?;
        revoked.advance_migrated_domains(6 * MINUTES_PER_DAY, &BTreeMap::new())?;
        assert_eq!(revoked.motion(&buyer, cancel)?.stage, Stage::Completed, "撤销案 {:?}", revoked.motion(&buyer, cancel)?);
        assert_eq!(revoked.motion(&buyer, n)?.stage, Stage::Revoked);
        assert_eq!(revoked.organization_capital(fund, shop), 0);
        assert_eq!(revoked.motion(&issuer, r)?.stage, Stage::Failed);
        assert!(revoked.ledger.payment(&receipt).is_none());
        drop(revoked);

        let mut live = bootstrap.restore_native(serde_json::from_value(snapshot)?)?;
        live.advance_migrated_domains(5 * MINUTES_PER_DAY, &BTreeMap::new())?;
        let issue = live.motion(&issuer, r)?;
        assert_eq!(issue.stage, Stage::Approved, "增发案 {issue:?}，资本名册 {:?}", live.constituency(&issuer, Power::Capital));
        assert!(issue.stances.is_empty() && issue.tally.carried(false));
        assert_eq!(live.organization_capital(fund, shop), 0);
        assert!(live.ledger.payment(&receipt).is_none());
        live.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
        assert_eq!(live.motion(&buyer, n)?.stage, Stage::Completed,
            "认购执行 {:?}，可用款 {:?}", live.motion(&buyer, n)?, live.organization_fund(fund).map(|b| b.available));
        assert_eq!(live.motion(&issuer, r)?.stage, Stage::Completed, "增发执行 {:?}", live.motion(&issuer, r)?);
        assert_eq!(live.organization_capital(fund, shop), 12);
        assert_eq!(live.ledger.payment(&receipt).unwrap().amount, 12);
        assert_eq!(live.ledger.payment_party(&receipt, true), Some(fund));
        assert_eq!(live.ledger.payment_party(&receipt, false), live.organization(shop).unwrap().firm.as_deref());
        let votes = live.constituency(&issuer, Power::Capital);
        assert!(votes.contains(&(Principal::Organization(buyer.clone()), 12)));
        assert_eq!(votes.iter().map(|(_, n)| n).sum::<u64>(), 1212);
        let state = serde_json::from_value(live.snapshot())?;
        drop(live);
        let mut replay = bootstrap.restore_native(state)?;
        replay.advance_migrated_domains(10 * MINUTES_PER_DAY, &BTreeMap::new())?;
        assert_eq!(replay.organization_capital(fund, shop), 12);
        assert_eq!(replay.constituency(&issuer, Power::Capital), votes);
        let (actual, issued) = replay.ledger.cash_conservation();
        assert_eq!(actual, issued);
        Ok(())
    }
}
