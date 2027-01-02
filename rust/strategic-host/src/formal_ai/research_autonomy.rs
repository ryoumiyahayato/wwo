//! Staggered institutional choice. The research book, not the scheduler,
//! owns paid attempts, completion, discovery, and explicit stops.
use super::*;
use crate::formal_bootstrap::market_party::OrgId;
use crate::formal_bootstrap::organization_registration::lifecycle::CivicState;

fn surplus_cap(available: i64, arrears: u64, operating_reserve: i64) -> i64 {
    let net = i128::from(available) - i128::from(arrears) - i128::from(operating_reserve.max(0));
    (net.max(0) / 2) as i64
}

impl InitialWorld {
    fn vacant_unpaused_research(&self, id: &str) -> bool {
        !self.autonomous_research_paused(id) && self.research_progress(id).is_none()
    }

    pub(super) fn review_government_research(&mut self, owner: &str, unit: &str) -> io::Result<()> {
        // The institution may outlive a vacancy (taxes, debt and contracts do),
        // but a new discretionary study cannot start without its live mandate.
        if !self.diplomatic_mandate(owner) || !self.vacant_unpaused_research(owner)
            || self.fiscal_standing(owner).is_some_and(|s|s.under_pressure)
            || self.discretionary_cash(owner)<=0 { return Ok(()); }
        self.evaluate_research(owner,unit)
    }

    /// Actual fund account and its local payee. No account is created, dues
    /// collected, relief reservation released or officer invented on this path.
    pub(in crate::formal_bootstrap) fn autonomous_civic_research_funds(&self, id:&str)
        -> Option<(String,String,i64)> {
        self.civic_research_limit(id,1)?;
        let (account,market,net)=self.civic_research_surplus(id)?;
        let cap=self.civic_research_limit(id,net)?;
        (cap>0).then_some((account,market,cap))
    }

    // A proposal may inspect the residual fund but cannot spend it.
    pub(in crate::formal_bootstrap) fn civic_research_surplus(&self,id:&str)
        -> Option<(String,String,i64)> {
        let org=self.organization(id)?;
        if !org.kind.accepts_members() || self.civic_retired(id) || !self.organization_operating(id)
            || self.civic_state(id).is_some_and(|s|s!=CivicState::Active)
            || self.labor_union(id).is_some_and(|u|u.dissolved()) { return None; }
        self.require_coordinator(id,self.active_coordinator(id)?).ok()?;
        let fund=self.organization_fund(id)?;
        let senior=self.civic_research_senior_cost(id,self.clock.current_day())?;
        let net=surplus_cap(fund.available,self.wages.unpaid_for(fund.account_id),senior);
        let cap = net.saturating_sub(self.disputed_civic_budget(id)).max(0);
        let market=&self.macro_economy.markets().get(&org.unit)?.id;
        Some((fund.account_id.to_owned(),market.clone(),cap))
    }

    pub(in crate::formal_bootstrap) fn workshop_license_budget(&self,id:&str)->Option<i64> {
        let day=self.clock.current_day();
        let arrears=self.wages.unpaid_by_account().into_iter().map(|(id,v)|(id.to_owned(),v)).collect();
        self.enterprise_research_cap(id,&arrears,&self.private_credit().unavailable_industrial_operators(day),
            &self.dynamic_crises.industry_effects(day))
    }
    fn enterprise_research_cap(&self,id:&str, arrears:&BTreeMap<String,u64>,
        credit_busy:&BTreeSet<String>,crisis:&crate::formal_bootstrap::dynamic_crises::IndustryEffects)->Option<i64> {
        let org=self.organization(id)?;
        let firm=org.firm.as_deref()?;
        let account=self.ledger.default_account(firm)?;
        if org.kind!=OrganizationKind::Enterprise || org.account.as_deref()!=Some(account.account_id)
            || !self.organization_operating(id) || self.enterprises.stopped.contains(firm)
            || self.org_registry.allocation.stopped(id,"production")
            || self.enterprises.industry_restart_limits.contains_key(firm)
            || credit_busy.contains(id) || account.available<=0 {return None;}
        let key=OrgId::new(id).ok()?;
        let actor=self.org_registry.office_person(&key).or_else(||org.principal()).unwrap_or(id);
        if !self.enterprise_consent(id,actor) || actor!=id && !self.personal_signature_available(actor) {return None;}
        let reserve=if let Some(plant)=self.funded_site_base(firm) {
            let (operator,payer,account_id)=self.industrial_principal(plant)?;
            if operator!=id || payer!=firm || account_id!=account.account_id {return None;}
            let signal=self.industrial_opportunity(plant,crisis)?;
            if signal.margin<=0. || self.supply_mandate(plant,id,&signal.center).is_some() {return None;}
            signal.working_reserve
        } else {
            // No verified payroll basis is not evidence of zero operating costs.
            if self.ledger.operating_result(account.account_id,(self.clock.current_day()-REVIEW_DAYS+1).max(0))<0 {return None;}
            let payroll=|positions:usize,hours:i64,rate:i64| i64::try_from(positions).ok()?
                .checked_mul(hours)?.checked_mul(rate);
            let daily=if let Some(terms)=org.terms {
                payroll(terms.positions,terms.hours,terms.wage_per_hour)?
            } else {
                if org.jobs.is_empty() {return None;}
                org.jobs.iter().try_fold(0_i64,|n,key| {
                    let job=self.work_opening.job(key)?;
                    (job.employer==firm && job.place==org.place)
                        .then_some(())?;
                    n.checked_add(payroll(job.positions,job.hours,job.wage_per_hour)?)
                })?
            };
            daily.checked_mul(REVIEW_DAYS)?
        };
        let cap=surplus_cap(account.available,arrears.get(account.account_id).copied().unwrap_or(0),reserve);
        (cap>0).then_some(cap)
    }

    #[cfg(test)]
    fn choose_institutional_subject(&self,id:&str,cap:i64)->Option<String> {
        self.choose_funded_research(id,cap,&self.dynamic_crises.industry_effects(self.clock.current_day())).map(|(id,_)|id)
    }

    fn choose_funded_research(&self,id:&str,cap:i64,crisis:&crate::formal_bootstrap::dynamic_crises::IndustryEffects)
        ->Option<(String,bool)> {
        let routes=self.local_research_returns(id,crisis).unwrap_or_default();
        self.ranked_research(id,Some(&routes))
            // Rank once per institutional review. Manual orders use the full graph.
            .filter(|(key,t,_)| self.study_cost(id,key,t.research_days)<=cap && !self.defer_automatic_study(id,key))
            .min_by_key(|(tech,t,rank)| rank.selection_key(t.research_days,*tech))
            .map(|(tech,_,rank)|(tech.to_owned(),rank.distance==usize::MAX))
    }

    pub(super) fn review_institutional_research(&mut self,batch:&Batch,day:i64)->io::Result<()> {
        let mut due:BTreeSet<_>=batch.enterprises.iter().chain(&batch.plants)
            .chain(&batch.civic_publishers).chain(&batch.mutual_aid_research).cloned().collect();
        due.extend(self.runtime_organizations.values().filter(|o|
            i64::from(crate::formal_population::ethos::regional_review_slot(&o.id))==(day-1)%REVIEW_DAYS
            && (o.kind==OrganizationKind::Enterprise || o.kind.accepts_members())).map(|o|o.id.clone()));
        let arrears=self.wages.unpaid_by_account().into_iter().map(|(id,v)|(id.to_owned(),v)).collect();
        let busy=self.private_credit().unavailable_industrial_operators(day);
        let crisis=self.dynamic_crises.industry_effects(day);
        // Only the case itself may use a short review window. A failed
        // budget or consent check never falls through to a different study.
        let mut windows=self.labor_study_windows(day);
        // Preserve an existing short labour case ahead of a publication.
        for (id,topics) in self.publication_windows(day){
            windows.entry(id).or_insert(topics);
        }
        for (id,topics) in windows {
            if due.contains(&id) || !self.vacant_unpaused_research(&id)
                || self.patent_request(&id).is_some() || !self.research_slot_available(&id,false){continue;}
            let Some((_,_,cap))=self.autonomous_civic_research_funds(&id) else{continue};
            let choice=self.ranked_research(&id,None).filter(|(key,t,_)|topics.contains(*key)
                && i64::from(t.research_days)<=cap && !self.defer_automatic_study(&id,key))
                .min_by_key(|(key,t,rank)|(*rank,t.research_days,*key)).map(|(key,_,_)|key.to_owned());
            if let Some(key)=choice{self.start_research(&id,&key)?;}
        }
        let mut schools=BTreeMap::new();
        for id in due {
            self.review_patent_listing(&id);
            if self.review_workshop_wait(&id,day) {continue;}
            if !self.vacant_unpaused_research(&id) || self.patent_request(&id).is_some() {continue;}
            let firm=self.organization(&id).is_some_and(|o|o.kind==OrganizationKind::Enterprise);
            if firm {
                self.close_due_apprenticeship(&id,day);
                self.review_tariff_learning(&id,day);
            }
            let cap=if firm {self.enterprise_research_cap(&id,&arrears,&busy,&crisis)}
                else {self.autonomous_civic_research_funds(&id).map(|(_,_,n)|n)};
            let Some(cap)=cap else {continue};
            if !self.research_slot_available(&id,false) {continue;}
            let selection=self.choose_funded_research(&id,cap,&crisis);
            let subject=selection.as_ref().map(|(id,_)|id.as_str());
            let general=selection.as_ref().is_none_or(|(_,general)|*general);
            if firm && self.finance.private_credit.active_operator(&id)==Some(id.as_str()) {
                if self.review_industrial_proposal(&id,subject,general,cap) {continue;}
                // A genuine skill gap can precede a generic study. Never displace
                // a specific conversion, a protected agenda or an existing order.
                if general
                    && self.offer_local_apprenticeship(&id,cap,&mut schools)? {continue;}
            }
            if let Some(subject)=subject {
                self.start_research(&id,subject)?;
                if firm {self.mark_automatic_workshop(&id,subject);}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{
        allocation::{AllocationChange, Satisfaction}, organization_registration::FundPayment,
        WorldBootstrap,
    };
    use crate::formal_clock::MINUTES_PER_DAY;

    // Transfer from an existing opening account; no artificial endowment or
    // researcher. These are controlled ability-to-pay fixtures, not economic observations.
    fn budget(w:&mut InitialWorld,payer:&str,n:i64) -> io::Result<()> {
        let source=w.ledger.cash_accounts().filter(|(id,role,cash)|
            *role=="r1_cohort" && *id!=payer && *cash>=n)
            .max_by_key(|(_,_,cash)|*cash).expect("real opening source").0.to_owned();
        w.ledger.transfer("fixture:research:existing-capital",&source,payer,n,
            w.clock.snapshot().total_minutes,"service_fee","bounded-research-check")
    }

    #[test]
    fn research_autonomy_budget_does_not_reuse_reserved_or_senior_cash() {
        assert_eq!(surplus_cap(1_001,201,600),100);
        assert_eq!(surplus_cap(5,6,0),0);
        assert_eq!(surplus_cap(i64::MAX,u64::MAX,i64::MAX),0);
    }

    impl InitialWorld {
        pub(in crate::formal_bootstrap) fn record_test_expansion_gaps(&mut self) {
            self.record_expansion_gaps();
        }

        // Research only. Use the fiscal owners of the scheduled jurisdictions
        // without remitting tax or running the other economic reviews again.
        pub(in crate::formal_bootstrap) fn review_native_research_calendar(
            &mut self, renew: &[String], seek_first: bool, seek_firm: bool,
        ) -> io::Result<Vec<String>> {
            let day = self.clock.current_day();
            let calendar = Arc::clone(&self.ai_calendar);
            let batch = &calendar.days[((day - 1) % REVIEW_DAYS) as usize];
            let mut reviewed = Vec::<String>::new();
            for unit in &batch.taxes {
                for owner in self.jurisdiction_shares(unit, None, true).into_keys().flatten() {
                    if (!seek_first && !renew.contains(&owner)) || !self.diplomatic_actor(&owner)
                        || reviewed.contains(&owner) { continue; }
                    self.review_government_research(&owner, unit)?;
                    reviewed.push(owner);
                }
            }
            let due = batch.enterprises.iter().chain(&batch.plants)
                .chain(&batch.civic_publishers).chain(&batch.mutual_aid_research);
            if seek_firm || due.clone().any(|id| renew.contains(id)) {
                self.review_institutional_research(batch, day)?;
                reviewed.extend(due.cloned());
            }
            Ok(reviewed)
        }
    }

    #[test]
    fn tech_route_machine_prerequisites_and_dated_refinery_priority() -> io::Result<()> {
        let mut w = WorldBootstrap::load()?.create("german_empire")?;
        // Mawei starts with machine tools. Its grinding method also needs
        // abrasive wheels, which cannot be studied before electric generators.
        let shop = "organization:foochoo_arsenal";
        let ranks: BTreeMap<_, _> = w.eligible_research(shop)
            .map(|(id, _, rank)| (id.to_owned(), rank)).collect();
        assert!(!ranks.contains_key("steam_railway")); // no delivered rail post
        assert!(ranks["electric_generators"] < usize::MAX);
        assert!(ranks["metric_standards"] <= ranks["electric_generators"]);
        assert!(!ranks.contains_key("abrasive_wheels"));
        assert!(!ranks.contains_key("machine_tools"));
        // The same conversion is quoted twice. Its loss leaves the independent
        // steel-input use of standards, and its profit ranks all three gaps together.
        let quoted = |gain| {
            let returns = BTreeMap::from([("machine_works.ground".to_owned(), gain)]);
            w.ranked_research(shop, Some(&returns))
                .map(|(id, _, rank)| (id.to_owned(), rank)).collect::<BTreeMap<_, _>>()
        };
        let profitable = quoted(100);
        let losing = quoted(-1);
        assert_eq!(profitable["metric_standards"], profitable["electric_generators"]);
        assert_eq!(profitable["metric_standards"].distance, 3);
        assert!(profitable["metric_standards"] < losing["metric_standards"]);
        assert!(w.eligible_research(shop).any(|(id, _, _)| id == "electric_generators"));
        assert_eq!(w.choose_institutional_subject(shop, i64::MAX).as_deref(), Some("metric_standards"));
        let refinery = "organization:standard_oil_nj";
        assert!(!w.eligible_research(refinery).any(|(id, _, _)| id == "refinery_cracking"));
        let days = crate::calendar::year_start_day(1913) - crate::calendar::year_start_day(1900);
        w.clock.advance_minutes(days * MINUTES_PER_DAY)?;
        let fee = i64::from(w.technologies()["refinery_cracking"].research_days);
        assert_eq!(w.choose_institutional_subject(refinery, fee).as_deref(), Some("refinery_cracking"));
        assert_ne!(w.choose_institutional_subject(refinery, fee - 1).as_deref(), Some("refinery_cracking"));
        assert_ne!(w.choose_institutional_subject(shop, fee).as_deref(), Some("refinery_cracking"));
        Ok(())
    }

    // All three owner scenarios share the same verified opening/catalog load.
    // No whole-world days are advanced to exercise a complete research span.
    #[test]
    fn research_autonomy_real_owners_and_full_research_cycle()->io::Result<()> {
        let b=WorldBootstrap::load()?;
        directed_government_keeps_existing_order_and_settles_once(&b)?;
        civic_needs_enacted_purpose_and_never_drains_relief(&b)?;
        player_enterprise_completes_reselects_and_honors_saved_cancel(&b)
    }

    fn player_enterprise_completes_reselects_and_honors_saved_cancel(b:&WorldBootstrap)->io::Result<()> {
        let mut w=b.create("british_isles_1900")?;
        let org="organization:opening_london_merchant";
        let firm=w.organization(org).unwrap().firm.clone().unwrap();
        let account=w.ledger.default_account(&firm).unwrap().account_id.to_owned();
        let original_player=w.player.clone();
        w.player=w.organization(org).unwrap().principal().unwrap().to_owned();
        assert!(w.player_directs(org), "requires a genuinely player-managed firm");
        let conserved=w.ledger.cash_conservation();
        budget(&mut w,&account,1_000_000)?;
        let batch=Batch{enterprises:vec![org.into(),org.into()],..Default::default()};
        let initial=w.ledger.default_account(&firm).unwrap().available;
        w.ledger.reserve("fixture:research:senior",&account,initial)?;
        w.review_institutional_research(&batch,1)?;
        assert!(w.research_progress(org).is_none(),"fully reserved balance cannot be charged");
        w.ledger.release("fixture:research:senior",initial)?;
        w.review_institutional_research(&batch,1)?;
        let active=w.research_progress(org).expect("real paid autonomous project");
        let (subject,start,fee)=(active.technology.to_owned(),active.start_day,i64::from(active.required_days));
        let once=w.ledger.default_account(&firm).unwrap().available;
        assert_eq!(initial-once,fee);
        eprintln!("ORG_RESEARCH enterprise={org} payer={account} start_day={start} project={subject} before={initial} after={once} fee={fee} reserved_control=blocked");
        w.review_institutional_research(&batch,1)?;
        assert_eq!(once,w.ledger.default_account(&firm).unwrap().available);
        assert!(w.ledger.personal_receipts(&firm).any(|r|!r.incoming && r.kind=="research" && r.reference==subject && r.amount==fee));
        // Stop persists through actual native restore. The original avatar is
        // reinstated before snapshot; player control is not a persisted decision flag.
        w.cancel_research(org)?;
        w.player=original_player;
        let mut w=b.restore_native(serde_json::from_value(w.snapshot())?)?;
        assert!(w.autonomous_research_paused(org));
        w.review_institutional_research(&batch,1)?;
        assert_eq!(once,w.ledger.default_account(&firm).unwrap().available);
        w.player=w.organization(org).unwrap().principal().unwrap().to_owned();
        w.switch_research(org,&subject)?;
        assert!(!w.autonomous_research_paused(org));
        let restarted=w.ledger.default_account(&firm).unwrap().available;
        assert_eq!(once-restarted,fee);
        let due=start+fee;
        w.clock.advance_minutes((due-1-w.clock.current_day())*MINUTES_PER_DAY)?;
        w.settle_research_day(w.clock);
        assert!(w.research_progress(org).is_some());
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.settle_research_day(w.clock);
        assert!(w.technology_known_by(org,&subject,due));
        assert!(w.research_progress(org).is_none());
        assert_eq!(restarted,w.ledger.default_account(&firm).unwrap().available);
        let next=1+(due/REVIEW_DAYS+1)*REVIEW_DAYS;
        w.clock.advance_minutes((next-w.clock.current_day())*MINUTES_PER_DAY)?;
        w.review_institutional_research(&batch,next)?;
        let continuation=w.research_progress(org).expect("unattended next paid project");
        assert_ne!(continuation.technology,subject);
        assert_eq!(restarted-w.ledger.default_account(&firm).unwrap().available,i64::from(continuation.required_days));
        assert_eq!(w.ledger.cash_conservation(),conserved);
        eprintln!("ORG_RESEARCH enterprise={org} saved_cancel=preserved restarted_fee={fee} completed_day={due} next_day={next} next={} next_fee={} balance={} cash_delta={}",
            continuation.technology,continuation.required_days,w.ledger.default_account(&firm).unwrap().available,conserved.0-conserved.1);
        Ok(())
    }

    fn directed_government_keeps_existing_order_and_settles_once(b:&WorldBootstrap)->io::Result<()> {
        use crate::org_core::Percent;
        let mut w=b.create_sovereign("british_isles_1900")?;
        let owner="organization:gov_british_isles_1900";
        assert!(w.player_directs(owner));
        let payer=w.ledger.default_account(owner).unwrap().account_id.to_owned();
        budget(&mut w,&payer,10_000_000)?;
        let before=w.ledger.default_account(owner).unwrap().available;
        let key=OrgId::new(owner)?;
        let n=w.org_registry.live(&key)?.factions().len();
        for i in 0..n {w.org_registry.set_discontent(&key,i,Percent::new(100)?)?;}
        assert!(!w.diplomatic_mandate(owner));
        w.review_government_research(owner,"british_isles_1900")?;
        assert!(w.research_progress(owner).is_none());
        assert_eq!(w.ledger.default_account(owner).unwrap().available,before);
        for i in 0..n {w.org_registry.set_discontent(&key,i,Percent::new(0)?)?;}
        assert!(w.diplomatic_mandate(owner));
        w.review_government_research(owner,"british_isles_1900")?;
        let order=w.research_progress(owner).expect("autonomous despite player control");
        let (id,cost)=(order.technology.to_owned(),i64::from(order.required_days));
        w.review_government_research(owner,"british_isles_1900")?;
        assert_eq!(w.research_progress(owner).unwrap().technology,id);
        assert_eq!(before-w.ledger.default_account(owner).unwrap().available,cost);
        let at=w.research_progress(owner).unwrap().start_day+cost;
        w.clock.advance_minutes((at-w.clock.current_day())*MINUTES_PER_DAY)?;
        w.settle_research_day(w.clock);
        assert!(w.technology_known_by(owner,&id,at));
        // UK has only census_tabulation available in 1900; no imaginary
        // 1914/1924 administrative path is allowed to consume the remaining cash.
        w.review_government_research(owner,"british_isles_1900")?;
        assert!(w.research_progress(owner).is_none());
        assert_eq!(before-w.ledger.default_account(owner).unwrap().available,cost);
        eprintln!("ORG_RESEARCH government={owner} no_mandate=blocked payer={payer} project={id} before={before} fee={cost} completed_day={at} after={} next_1900=none",
            w.ledger.default_account(owner).unwrap().available);
        Ok(())
    }

    fn civic_needs_enacted_purpose_and_never_drains_relief(b:&WorldBootstrap)->io::Result<()> {
        use crate::formal_bootstrap::organization_registration::OrganizationGoodsUse;
        let mut w=b.create("british_isles_1900")?;
        let id="organization:opening_london_association";
        let actor=w.appointed_coordinator(id).or_else(||w.civic_leader(id)).unwrap().to_owned();
        let avatar=w.player.clone();
        w.open_organization_fund(id,&actor)?;
        w.join_local_association(id)?;
        w.post_organization_payment("autonomy_dues",id,&avatar,30,FundPayment::Dues)?;
        assert!(w.autonomous_civic_research_funds(id).is_none(),"dues are not a research appropriation");
        let key="civic_research_budget".to_owned();
        assert!(w.apply_allocation(id,AllocationChange::Start(key.clone())).is_err());
        assert!(w.apply_allocation(id,AllocationChange::Share(key.clone(),Some(1))).is_err());
        w.apply_allocation(id,AllocationChange::Target(key.clone(),Some(Satisfaction::Full)))?;
        assert_eq!(w.civic_research_limit(id,30),Some(30));
        w.post_organization_payment("autonomy_relief",id,&actor,30,FundPayment::Reserve)?;
        assert!(w.autonomous_civic_research_funds(id).is_none());
        let fund=w.organization_fund(id).unwrap();
        assert_eq!((fund.cash,fund.available,fund.reserved),(30,0,30));
        // Dues and a budget alone do not establish a use for member audits.
        let existing=w.balance().unwrap().account_id.to_owned();
        let total=w.ledger.cash_conservation();
        let paper=w.quote_organization_goods(id,"paper",1)?;
        let contribution=1_000_000+paper.amount_centimes;
        budget(&mut w,&existing,contribution)?;
        w.post_organization_payment("research_contribution",id,&avatar,contribution,FundPayment::Dues)?;
        let batch=Batch{mutual_aid_research:vec![id.into()],..Default::default()};
        assert!(w.autonomous_civic_research_funds(id).is_some());
        assert!(!w.audit_research_site(id));
        w.review_institutional_research(&batch,1)?;
        assert!(w.research_progress(id).is_none());
        assert_eq!(w.organization_fund(id).unwrap().available,contribution);

        // Settle and issue actual office forms. Even with a use, a suspended
        // appropriation must leave both the residual cash and relief untouched.
        w.apply_allocation(id,AllocationChange::Stop(key.clone()))?;
        w.settle_allocated_goods(paper,OrganizationGoodsUse::Office)?;
        w.post_printed_issue(id,"office",w.clock.current_day());
        assert!(w.audit_research_site(id));
        assert!(w.autonomous_civic_research_funds(id).is_none());
        w.review_institutional_research(&batch,1)?;
        assert!(w.research_progress(id).is_none());
        let fund=w.organization_fund(id).unwrap();
        assert_eq!((fund.available,fund.reserved),(1_000_000,30));
        w.apply_allocation(id,AllocationChange::Resume(key.clone()))?;
        let minute=w.clock.snapshot().total_minutes;
        let (payer,market,cap)=w.autonomous_civic_research_funds(id).expect("authorized residual budget");
        assert!(cap<=500_000);
        w.review_institutional_research(&batch,1)?;
        let project=w.research_progress(id).expect("authorized civic spending");
        let fee=i64::from(project.required_days);
        let subject=project.technology;
        assert_eq!(subject,"professional_civil_service","first prerequisite of budget_audit for member_audits");
        assert!(fee<=cap);
        assert!(w.ledger.has_payment(&format!("research:{id}:{subject}:{minute}:0"),&payer,
            &format!("account:market_receipts:{market}"),fee,"research",subject));
        assert_eq!(w.organization_fund(id).unwrap().reserved,30);
        assert_eq!(w.organization_fund(id).unwrap().available,1_000_000-fee);
        assert_eq!(w.ledger.cash_conservation(),total);
        eprintln!("ORG_RESEARCH civic={id} prior_purpose=none prior_relief=30 payer={payer} payee=account:market_receipts:{market} approved_cap={cap} project={subject} fee={fee} final_available={} final_reserved=30 cash_delta={}",
            w.organization_fund(id).unwrap().available,total.0-total.1);
        w.apply_allocation(id,AllocationChange::Stop(key))?;
        assert_eq!(w.civic_research_limit(id,30),None);
        Ok(())
    }
}
