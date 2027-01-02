//! Private inheritance is not the political succession of the player. An
//! automatically recruited deputy (possibly a stranger) or a food-sharing
//! housemate is not kin. Old identity records have no parent IDs. Only
//! registered filiation and express nominations establish private rights.
use super::*;
use crate::{formal_enterprise::EnterpriseEquity, formal_population::CohortSex};

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EstateBook {
    // An adopted domestic duty applies only to future private estates.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    duties_bp: BTreeMap<String,u16>,
    // Single original certificate only. The live company register, or its
    // liquidation, takes precedence. Late earnings follow the same estate title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) certificate: Option<(String,String,u16)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) certificate_day: Option<u32>,
    children: BTreeMap<String, BTreeMap<String, CohortSex>>,
    titles: BTreeMap<String, Title>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Title {
    minute: i64,
    recipient: String,
    // Government IDs only: stock remains in the original sealed lot, not in
    // a second inventory. This preserves historical receipts and liens.
    public: bool,
    nominated: bool,
    // Repeated late receipts (unpaid wages, refunds, bonds, deposits) must
    // not collide with an earlier payout, even within the same minute.
    sequence: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    duty: Option<EstateDuty>,
    // Maximum estate cash still available to service inherited debt. The
    // treasury never guarantees an insolvent resident out of public funds.
    debt_limit: i64,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct EstateDuty {
    government:String, bp:u16, // Frozen statute and net cash assessment at death.
    taxable:i64, paid:i64,
}

impl EstateBook {
    pub(super) fn is_empty(&self) -> bool { self.children.is_empty() && self.titles.is_empty() && self.duties_bp.is_empty() && self.certificate.is_none() && self.certificate_day.is_none() }
    pub(super) fn settled(&self, id: &str) -> bool { self.titles.contains_key(id) }

    fn resolve<'a>(&'a self, mut id: &'a str, stock: bool) -> &'a str {
        // Bounded even while reading untrusted, not yet validated native data.
        for _ in 0..self.titles.len() {
            let Some(title) = self.titles.get(id) else { break };
            if stock && title.public { break; }
            id = &title.recipient;
        }
        id
    }

    pub(super) fn stock_custodian<'a>(&'a self, id: &'a str) -> &'a str {
        self.resolve(id, true)
    }

    // Check the historical payer without rewriting an old freight or credit
    // receipt. At the death minute a payment may precede or follow succession.
    pub(super) fn entitled_at(&self, original: &str, claimant: &str, minute: i64) -> bool {
        let mut owner = original;
        for _ in 0..=self.titles.len() {
            if owner == claimant {
                return self.titles.get(owner).is_none_or(|t| t.minute >= minute);
            }
            let Some(title) = self.titles.get(owner).filter(|t| t.minute <= minute) else { break };
            owner = &title.recipient;
        }
        false
    }

    // Replay time-ordered changes to the share register, not the payments
    // that originally created it. This also covers future issues by an heir.
    pub(super) fn vest_holders(&self, shares: &mut BTreeMap<String, u16>, at: i64) -> io::Result<()> {
        if self.titles.is_empty() { return Ok(()); }
        for _ in 0..self.titles.len() {
            let Some((id, title)) = self.titles.iter()
                .filter(|(id, t)| t.minute <= at && shares.contains_key(*id))
                .min_by_key(|(_, t)| t.minute) else { break };
            let n = shares.remove(id).unwrap();
            let target = shares.entry(title.recipient.clone()).or_default();
            *target = target.checked_add(n).filter(|n| *n <= 10_000)
                .ok_or_else(|| invalid("estate shares exceed registered capital"))?;
        }
        Ok(())
    }

    pub(super) fn vest_shares(&self, row: &mut EnterpriseEquity, at: i64) -> io::Result<()> {
        self.vest_holders(&mut row.shares, at)?;
        // Legacy equity records replay the original managing subscriber's
        // title chain. The actual signature is held in the office book.
        // This field alone cannot install the beneficiary as an officer.
        for _ in 0..self.titles.len() {
            let Some(t) = self.titles.get(&row.manager).filter(|t| t.minute <= at) else { break };
            row.manager = t.recipient.clone();
        }
        Ok(())
    }
}

impl InitialWorld {
    /// No universal tax is inferred from the ordinary domestic or customs rate.
    /// A legislature must actually adopt it; old saves have no statutory duty.
    pub fn propose_estate_duty(&mut self, government:&str,bp:u16)->io::Result<()>{
        self.ensure_no_incomplete_day()?;
        if !self.player_directs(government) || !self.diplomatic_actor(government) || bp>9_999 {
            return Err(invalid("无权议定该项遗产税"));
        }
        let prior=self.estates.duties_bp.get(government).copied().unwrap_or(0);
        if prior==bp{return Ok(())}
        self.review_budget_bill(government,crate::org_core::parliament::Bill::Rates{
            domestic_delta:i32::from(bp)-i32::from(prior),customs_delta:0})?;
        if bp==0 {self.estates.duties_bp.remove(government);}else{self.estates.duties_bp.insert(government.to_owned(),bp);}
        Ok(())
    }

    /// A completed factory parcel remains a single going-concern asset. An
    /// heir receives the predecessor's actual beneficial interest, not a
    /// duplicate physical site, nor a manager's or tenant's house by inference.
    pub fn inherited_industrial_property_bp(&self,project:&str,person:&str)->Option<u16>{
        use super::ConstructionPhase;
        let r=self.construction_records().find(|r|r.project.id==project && r.phase()==ConstructionPhase::Completed)?;
        let commissioned=r.economy.as_ref().map(|e|e.plant.organization());
        let (mut issuer, mut registered)=(r.project.organization.as_str(),false);
        if let Some(site)=commissioned.as_deref(){
            let operator=self.private_credit().active_operator(site)?;
            if operator!=site || self.enterprise_equity(site).is_some(){issuer=operator; registered=true;}
        }
        let owner=if registered{issuer}else{self.private_credit().active_operator(issuer)?};
        let org=self.organization(owner)?;
        if let Some(eq)=self.enterprise_equity(owner){return eq.shares.get(person).copied();}
        let p=org.principal()?;
        (self.registered_site_owner(org,p) && self.estate_owner(p)==person).then_some(10_000)
    }

    /// Scenario / named-birth registration only. The anonymous census and
    /// people sharing a residence supply neither parentage nor assumed sex.
    pub fn register_estate_child(&mut self, parent: &str, child: &str, sex: CohortSex) -> io::Result<()> {
        if [parent, child].into_iter().any(|p| self.population.unit_for_person(p).is_none())
            || !self.valid_estate_child(parent, child, sex)
            || self.estates.children.values().any(|row| row.get(child).is_some_and(|s| *s != sex)) {
            return Err(invalid("invalid estate parent/child registration"));
        }
        self.estates.children.entry(parent.into()).or_default().insert(child.into(), sex);
        Ok(())
    }

    fn valid_estate_child(&self, parent: &str, child: &str, sex: CohortSex) -> bool {
        self.person(parent).zip(self.person(child)).is_some_and(|(p, c)| p.birth_year < c.birth_year)
            && self.population.sex_for_person(child).is_none_or(|s| s == sex)
    }

    /// Economic title including claims with historical payee references. A
    /// historical bond, bank position or dispatch is not a new purchase.
    pub fn estate_owner<'a>(&'a self, original: &'a str) -> &'a str {
        self.estates.resolve(original, false)
    }

    pub(crate) fn inherited_purchase(&self, person: &str, record: &str) -> bool {
        let at = self.population.death_minute(person).unwrap_or(self.clock.snapshot().total_minutes);
        self.ledger.payment_party(&format!("purchase:{record}"), true).is_some_and(|payer|
            self.ledger.has_purchase(payer, record) && self.estates.entitled_at(payer, person, at))
    }

    pub(super) fn first_child(&self, parent: &str, eligible: impl Fn(&str) -> bool) -> Option<&str> {
        self.estates.children.get(parent)?.iter()
            .filter(|(id, _)| eligible(id))
            .min_by_key(|(id, sex)| (**sex != CohortSex::Male,
                self.person(id).map(|p| p.birth_year),
                self.runtime_people.get(*id).and_then(|p| p.born_day), id.as_str()))
            .map(|(id, _)| id.as_str())
    }

    pub(super) fn registered_child(&self, parent: &str, child: &str) -> bool {
        self.estates.children.get(parent).is_some_and(|children| children.contains_key(child))
    }

    fn estate_government(&self, person: &str) -> io::Result<String> {
        let origin = self.person(person).ok_or_else(|| invalid("missing estate domicile"))?;
        let place = self.person_home(person).unwrap_or(&origin.place_id);
        let location = self.character_location_at(place);
        let mut row = location.polity_id.and_then(|id| self.government_scaffold_for_polity(id))
            .or_else(|| self.government_scaffold_for_polity(&origin.polity_id))
            .or_else(|| location.admin_id.and_then(|id| self.district_government_scaffold(id)))
            .or_else(|| self.population_unit_at(place).and_then(|id| self.government_scaffold_for_polity(id)));
        // A dependent territory need not itself have a treasury. Follow the
        // dated sovereign crosswalk rather than a wartime occupying army.
        for _ in 0..self.government_scaffolds().len() {
            let Some(g) = row else { break };
            if self.political_organization(&g.organization).is_some() {
                let mut id = g.organization.as_str();
                while let Some(next) = self.political_successor(id) { id = next; }
                return Ok(id.to_owned());
            }
            row = g.controller.and_then(|id| self.government_scaffold(id));
        }
        Err(invalid(format!("no recognized estate treasury for {person} at {place}")))
    }

    pub(super) fn estate_title(&self, person: &str, minute: i64,
        also_dying: impl Fn(&str) -> bool) -> io::Result<Title> {
        if self.population.unit_for_person(person).is_none() || self.estates.settled(person)
            || self.ledger.default_account(person).is_none() {
            return Err(invalid("unknown or already settled estate"));
        }
        let eligible = |p: &str| p != person && self.population.unit_for_person(p).is_some()
            && !also_dying(p) && self.ledger.default_account(p).is_some();
        let child = self.first_child(person, eligible);
        let named = child.or_else(|| self.designated_heir().filter(|p| person == self.player && eligible(p)));
        let recipient = match named {
            Some(p) => {
                if self.holdings.get(person).is_some_and(|lots| lots.iter().any(|(good, old)|
                    self.holdings.get(p).and_then(|goods| goods.get(good)).is_some_and(|target| !target.can_inherit(old)))) {
                    return Err(invalid("inherited stock would exceed formal bounds"));
                }
                p.to_owned()
            }
            None => self.estate_government(person)?,
        };
        let duty=if named.is_some() && !self.estates.duties_bp.is_empty() {
            self.estate_government(person).ok().and_then(|government|{
                let bp=*self.estates.duties_bp.get(&government)?;
                let unpaid:i128=self.private_credit().loans().filter(|l|l.personal.is_some() && !l.closed && l.order.borrower==person)
                    .map(|l|i128::from(l.remaining_principal)+i128::from(l.accrued_interest)).sum();
                let taxable=(i128::from(self.ledger.default_account(person)?.available)+i128::from(self.estate_savings(person))-unpaid).max(0) as i64;
                let paid=(i128::from(taxable)*i128::from(bp)/10_000) as i64;
                (paid>0).then_some(EstateDuty{government,bp,taxable,paid})
            })
        }else{None};
        Ok(Title { minute, recipient, duty, public: named.is_none(),
            nominated: child.is_none() && named.is_some(), sequence: 0, debt_limit: 0 })
    }

    pub(super) fn settle_estate(&mut self, person: &str, title: Title) -> io::Result<()> {
        let minute = title.minute;
        if title.public {
            self.ledger.treasury_account(&title.recipient)?;
        }
        if let Some(d)=&title.duty { self.ledger.treasury_account(&d.government)?; }
        self.release_estate_savings(person,minute)?;
        self.estates.titles.insert(person.to_owned(), title);
        self.pay_estate(person, minute)?;
        let target = self.estates.stock_custodian(person).to_owned();
        if target != person {
            self.vest_freight(person, &target);
            if let Some(mut old) = self.holdings.remove(person) {
                let goods = self.holdings.entry(target).or_default();
                for (good, holding) in &mut old {
                    goods.entry(good.clone()).or_default().inherit(holding);
                }
                self.holdings.insert(person.to_owned(), old);
            }
        }
        for equity in self.enterprises.equity.values_mut() {
            self.estates.vest_shares(equity, minute)?;
        }
        self.vest_operating_appointments(person);
        if person==self.player {
            self.report_career_change(person,minute as u64,"estate","遗产交割","本地遗产依有效权属移交，账房已结清可付现款。");
        }
        Ok(())
    }

    fn pay_estate(&mut self, person: &str, minute: i64) -> io::Result<()> {
        let old = self.ledger.default_account(person).ok_or_else(|| invalid("estate account missing"))?;
        // A held order first settles or releases its own escrow. Never spend
        // its frozen amount and never replace it with a synthetic credit.
        let amount = old.available;
        if amount == 0 { return Ok(()); }
        let from = old.account_id.to_owned();
        let to = self.ledger.default_account(self.estate_owner(person))
            .ok_or_else(|| invalid("estate recipient account missing"))?.account_id.to_owned();
        let n = self.estates.titles[person].sequence.checked_add(1)
            .ok_or_else(|| invalid("estate voucher sequence exhausted"))?;
        let distribution=format!("inheritance:{person}:{n}");
        let net=if let Some(d)=self.estates.titles[person].duty.as_ref().filter(|_|n==1){
            let treasury=self.ledger.default_account(&d.government).ok_or_else(||invalid("遗产税收款国库缺失"))?.account_id.to_owned();
            let net=amount.checked_sub(d.paid).filter(|x|*x>0).ok_or_else(||invalid("遗产税额超过个人净现款"))?;
            let levy=format!("estate-duty:{person}");
            let legs=[crate::formal_ledger::PaymentLeg{id:&distribution,from:&from,to:&to,amount:net,kind:"inheritance",reference:person},
                crate::formal_ledger::PaymentLeg{id:&levy,from:&from,to:&treasury,amount:d.paid,kind:"market_levy",reference:person}];
            self.ledger.batch_payment(&format!("estate-close:{person}"),&legs,minute,&BTreeMap::new())?;
            net
        }else{self.ledger.transfer(&distribution,&from,&to,amount,minute,"inheritance",person)?;amount};
        let title = self.estates.titles.get_mut(person).unwrap();
        title.sequence = n;
        title.debt_limit = title.debt_limit.saturating_add(net).min(MAX_AMOUNT);
        Ok(())
    }

    /// A bank services loans through the original borrower account and keeps
    /// the contract/receipts unchanged. Route only a coupon actually due to
    /// that clearing account, before servicing it; never transfer a new loan.
    pub(super) fn fund_inherited_coupons(&mut self, day: i64) -> io::Result<()> {
        if self.estates.titles.is_empty() || self.ledger.has_payment_batch(&format!("private_credit:service:{day}")) {
            return Ok(());
        }
        let due: Vec<_> = self.private_credit().loans()
            .filter(|l| !l.closed && l.personal.is_some() && self.estates.settled(&l.order.borrower))
            .map(|l| {
                let mut row = l.clone();
                row.accrue(day.min(row.maturity_day + 3 * i64::from(row.order.period_days)));
                (row.order.borrower.clone(), row.payment_due(day))
            }).collect();
        for (person, bill) in due {
            let old = self.ledger.default_account(&person).ok_or_else(|| invalid("missing estate debtor"))?;
            let payer = self.ledger.default_account(self.estate_owner(&person)).ok_or_else(|| invalid("missing successor"))?;
            let amount = (bill - old.available).min(payer.available).min(self.estates.titles[&person].debt_limit);
            if amount <= 0 { continue; }
            let from = payer.account_id.to_owned();
            let to = old.account_id.to_owned();
            let minute = self.ledger.last_minute().max(day * MINUTES_PER_DAY);
            self.ledger.transfer(&format!("inheritance:coupon:{person}:{day}"), &from, &to, amount, minute, "inheritance", &person)?;
            self.estates.titles.get_mut(&person).unwrap().debt_limit -= amount;
        }
        Ok(())
    }

    pub(super) fn sweep_estate_receipts(&mut self, minute: i64) -> io::Result<()> {
        if self.estates.titles.is_empty() { return Ok(()); }
        let due: Vec<_> = self.estates.titles.keys().filter(|p|
            self.ledger.default_account(p).is_some_and(|a| a.available > 0)).cloned().collect();
        for p in due { self.pay_estate(&p, minute)?; }
        Ok(())
    }

    pub(super) fn escheated_stock(&self, treasury: &str, good: &str) -> i64 {
        self.estates.titles.iter().filter(|(_, t)| t.public && t.recipient == treasury)
            .fold(0i64, |sum, (id, _)| sum.saturating_add(self.person_holding_milli(id, good)))
    }

    // Reconcile the unarchived journal as well as the title. A later death
    // can redirect subsequent credits, never the beneficiary of an old one.
    fn verify_estate_payments(&self, old: &str, t: &Title) -> io::Result<()> {
        let mut remaining = t.sequence;
        let mut net = 0i128;
        for r in self.ledger.personal_receipts(old).filter(|r| r.kind == "inheritance" && r.reference == old && !self.ledger.before_window(r.minute)) {
            if r.minute < t.minute || !self.ledger.payment_party(r.id, r.incoming)
                .is_some_and(|other| self.estates.entitled_at(&t.recipient, other, r.minute)) {
                return Err(invalid("estate payment has no valid underlying title"));
            }
            if r.incoming {
                if r.id != format!("inheritance:coupon:{old}:{}", r.minute / MINUTES_PER_DAY) {
                    return Err(invalid("invalid estate debt payment"));
                }
                net -= i128::from(r.amount);
            } else {
                if remaining == 0 || r.id != format!("inheritance:{old}:{remaining}") {
                    return Err(invalid("invalid estate distribution sequence"));
                }
                remaining -= 1;
                net += i128::from(r.amount);
            }
        }
        if !self.ledger.before_window(t.minute) && (remaining != 0 || net.min(i128::from(MAX_AMOUNT)) != i128::from(t.debt_limit)) {
            return Err(invalid("estate distributions differ from beneficiary receipts"));
        }
        Ok(())
    }

    pub(super) fn validate_estates(&self) -> io::Result<()> {
        if self.estates.duties_bp.iter().any(|(id,bp)| self.political_organization(id).is_none() || !(1..=9999).contains(bp)){
            return Err(invalid("invalid estate duty statute"));
        }
        // The quick opening grants one 5% dividend certificate. It can
        // leave the starter account only at the first character handover.
        // Later transfers of private property follow the owner's title chain.
        if self.estates.certificate.as_ref().is_some_and(|(original,org,shares)|{
            self.will_succession_history().first().is_none_or(|entry| &entry.predecessor != original)
                || self.organization(org).is_none_or(|o| o.kind != organization_registration::OrganizationKind::Enterprise)
                || *shares != 500 || self.character_engine.starter_equity_org.is_some()
                || self.character_engine.starter_equity_share_bps != 0
                || self.character_engine.starter.is_some_and(|s| s != formal_character::StarterItem::Equity)
        }) || self.estates.certificate_day.is_some_and(|d|self.estates.certificate.is_none() || i64::from(d)>self.clock.current_day()){
            return Err(invalid("invalid inherited opening certificate"));
        }
        let mut sexes = BTreeMap::new();
        for (parent, row) in &self.estates.children {
            for (child, &sex) in row {
                if !self.valid_estate_child(parent, child, sex)
                    || sexes.insert(child, sex).is_some_and(|prior| prior != sex) {
                    return Err(invalid("invalid saved filiation"));
                }
            }
        }
        for (old, t) in &self.estates.titles {
            let alive_at = |id: &str| self.population.unit_for_person(id).is_some()
                || self.population.death_minute(id).is_some_and(|m| m > t.minute);
            let child = self.first_child(old, alive_at);
            if self.population.death_minute(old) != Some(t.minute) || !(0..=MAX_AMOUNT).contains(&t.debt_limit)
                || self.ledger.default_account(old).is_none() || self.ledger.default_account(&t.recipient).is_none()
                || t.recipient == *old || t.minute > self.clock.snapshot().total_minutes
                || if t.public {
                    t.nominated || child.is_some() || self.political_organization(&t.recipient).is_none()
                } else {
                    !alive_at(&t.recipient) || if t.nominated {
                        child.is_some() || !self.will_succession_history().iter().any(|r|
                            r.predecessor == *old && r.successor == t.recipient && r.minute == t.minute)
                    } else { child != Some(t.recipient.as_str()) }
                } {
                return Err(invalid("estate title differs from recorded death or successor"));
            }
            if let Some(d)=&t.duty{
                let from=self.ledger.default_account(old);
                let to=self.ledger.default_account(&d.government);
                if t.public || t.sequence==0 || !(1..=9999).contains(&d.bp) || !(1..=MAX_AMOUNT).contains(&d.taxable)
                    || d.paid<=0 || i128::from(d.paid)!=i128::from(d.taxable)*i128::from(d.bp)/10_000
                    || self.political_organization(&d.government).is_none()
                    || from.zip(to).is_none_or(|(a,b)|!self.ledger.before_window(t.minute)
                        && !self.ledger.has_payment(&format!("estate-duty:{old}"),a.account_id,b.account_id,d.paid,"market_levy",old)){
                    return Err(invalid("invalid estate duty receipt"));
                }
            }
            self.verify_estate_payments(old, t)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::character_actions::{CharacterAction, ActionOutcome};
    use crate::formal_save::{read_native_slot, write_native_slot};

    fn cash(w: &InitialWorld, owner: &str) -> i64 {
        w.ledger.default_account(owner).map_or(0, |a| a.cash)
    }

    fn die(w: &mut InitialWorld, id: &str) {
        die_with_outstanding_cash(w, id, 0);
    }

    fn die_with_outstanding_cash(w: &mut InitialWorld, id: &str, pending: i64) {
        let minute = w.clock.snapshot().total_minutes;
        let before = w.ledger.cash_conservation();
        let vouchers = w.ledger.monetary_vouchers().len();
        let character = formal_character::political_death(&w.player, &w.identities, w.character.day,
            &w.character, id, "regression: named casualty").unwrap();
        w.settle_person_death(id, minute).unwrap();
        w.character = character;
        w.settle_will_succession().unwrap();
        assert_eq!(w.ledger.cash_conservation(), before);
        assert_eq!(before.0, before.1);
        assert_eq!(w.ledger.monetary_vouchers().len(), vouchers);
        assert_eq!(cash(w, id), pending);
    }

    fn resume(b: &WorldBootstrap, w: &InitialWorld, case: &str) -> InitialWorld {
        let path = std::env::temp_dir().join(format!("estate-{}-{case}.wwob", std::process::id()));
        write_native_slot(&path, w).unwrap();
        let restored = read_native_slot(&path, b);
        std::fs::remove_file(path).unwrap();
        let restored = restored.unwrap();
        assert!(restored.snapshot() == w.snapshot(), "estate changed on native reload");
        restored
    }

    #[test]
    fn opening_dividend_follows_the_estate_without_creating_an_office_or_extra_votes() {
        use crate::formal_bootstrap::market_party::OrgId;
        use crate::org_core::Power;
        let b = WorldBootstrap::load().unwrap();
        let place = b.opening_sites("german_empire").iter().filter(|s| s.unavailable.is_none())
            .min_by_key(|s| s.id != "place:berlin").unwrap().id.clone();
        let mut w = b.create_at_with_quick_opening(&formal_character::QuickOpeningConfig {
            polity: "german_empire".into(), place, origin_tags: vec![],
            starter: formal_character::StarterItem::Equity, golden_finger: None, remember_last: false,
        }).unwrap();
        let issuer = w.character_engine.starter_equity_org.clone().unwrap();
        let id = OrgId::new(&issuer).unwrap();
        let original = w.player.clone();
        let next = w.will_deputy().unwrap().to_owned();
        let office = w.org_registry.office_holder(&id);
        let votes = w.constituency(&id, Power::Capital);
        w.designate_will_heir(Some(&next)).unwrap();
        die(&mut w, &original);
        assert_eq!(w.estate_owner(&original), next);
        assert_eq!(w.estates.certificate, Some((original.clone(), issuer, 500)));
        assert_eq!(w.org_registry.office_holder(&id), office);
        assert_eq!(w.constituency(&id, Power::Capital), votes);
        w.validate_estates().unwrap();
        let mut w = resume(&b, &w, "opening-certificate");
        w.estates.certificate.as_mut().unwrap().0 = next;
        assert!(w.validate_estates().is_err());
        w.estates.certificate.as_mut().unwrap().0 = original;
        w.estates.certificate.as_mut().unwrap().2 = 10_000;
        assert!(w.validate_estates().is_err());
    }

    #[test]
    fn estate_elder_son_before_nominee_or_younger_son_and_no_second_payment() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = b.create("german_empire").unwrap();
        let original = w.player.clone();
        let nominated = w.will_deputy().unwrap().to_owned();
        w.designate_will_heir(Some(&nominated)).unwrap();
        let first = "person:estate_z_son";
        let second = "person:estate_a_son";
        let daughter = "person:estate_daughter";
        w.register_birth(daughter, "女儿".into(), "place:berlin").unwrap();
        w.register_birth(first, "长子".into(), "place:berlin").unwrap();
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        w.register_birth(second, "次子".into(), "place:berlin").unwrap();
        for (id, sex) in [(second, CohortSex::Male), (daughter, CohortSex::Female), (first, CohortSex::Male)] {
            w.register_estate_child(&original, id, sex).unwrap();
        }
        assert!(w.register_estate_child(first, &original, CohortSex::Male).is_err());
        assert!(w.register_estate_child(first, first, CohortSex::Male).is_err());
        assert_eq!(w.estate_title(&original, MINUTES_PER_DAY, |id| id == first).unwrap().recipient, second);
        assert_eq!(w.estate_title(&original, MINUTES_PER_DAY, |id| id == first || id == second).unwrap().recipient, daughter);
        let estate = cash(&w, &original);
        let prior = cash(&w, first);
        let nominated_cash = cash(&w, &nominated);
        assert!(estate > 0);
        die(&mut w, &original);
        assert_eq!(w.player, nominated, "political succession is separate");
        assert_eq!(w.estate_owner(&original), first);
        assert_eq!(cash(&w, first), prior + estate);
        assert_eq!(cash(&w, &nominated), nominated_cash);
        let mut w = resume(&b, &w, "children");
        let before = w.snapshot();
        w.settle_person_death(&original, MINUTES_PER_DAY).unwrap();
        assert!(before == w.snapshot());
        let mut invalid = before;
        invalid["estates"]["titles"][&original]["recipient"] = second.into();
        assert!(b.restore_native(serde_json::from_value(invalid).unwrap()).is_err());
    }

    #[test]
    fn inherited_majority_shares_do_not_install_a_minor_or_empower_a_minority() {
        use crate::formal_bootstrap::market_party::OrgId;
        use crate::org_core::{Power, Principal};
        let b = WorldBootstrap::load().unwrap();
        let mut w = b.create("german_empire").unwrap();
        let shop = "organization:opening_berlin_merchant";
        let id = OrgId::new(shop).unwrap();
        let former = w.player.clone();
        let founder = w.organization(shop).unwrap().principal().unwrap().to_owned();
        let offer = w.offer_character_equity(&founder, &former, shop, 100, 6_000).unwrap();
        for _ in 0..8 {
            let order = w.start_character_action(&former, CharacterAction::Invest { offer }).unwrap();
            let minutes = w.character_action(order).unwrap().end_minute - w.clock.snapshot().total_minutes;
            w.advance_migrated_domains(minutes, &BTreeMap::new()).unwrap();
            if w.character_action(order).unwrap().outcome == ActionOutcome::Succeeded { break; }
        }
        assert!(w.org_can_operate(shop, &former));
        let heir = "person:estate_minor_shareholder";
        w.register_birth(heir, "未成年股东".into(), "place:berlin").unwrap();
        w.register_estate_child(&former, heir, CohortSex::Male).unwrap();
        die(&mut w, &former);
        assert_eq!(w.enterprise_equity(shop).unwrap().shares[heir], 6_000);
        assert!(w.constituency(&id, Power::Capital).contains(&(Principal::Person(heir.into()), 6_000)));
        assert!(!w.org_can_operate(shop, heir));
        assert!(!w.org_can_operate(shop, &founder));
        let mut w = resume(&b, &w, "minor-shareholder");
        w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        w.advance_offices().unwrap();
        assert!(w.org_registry.office_is_acting(&id));
        assert!(w.org_registry.office(&id).unwrap().incumbent.is_none());
        assert!(!w.org_can_operate(shop, heir));
        assert!(!w.org_can_operate(shop, &founder));
        w.validate_offices().unwrap();
    }

    #[test]
    fn escheated_business_can_appoint_the_treasury_without_personal_or_parental_rights() {
        use crate::formal_bootstrap::market_party::OrgId;
        use crate::org_core::{OfficeCommand, Power, Principal};
        let b = WorldBootstrap::load().unwrap();
        let mut w = b.create_sovereign("german_empire").unwrap();
        let shop = "organization:opening_berlin_merchant";
        let id = OrgId::new(shop).unwrap();
        let founder = w.organization(shop).unwrap().principal().unwrap().to_owned();
        let treasury = OrgId::new("organization:gov_german_empire").unwrap();
        let institution = Principal::Organization(treasury.clone());
        let signer = w.org_registry.office_person(&treasury).unwrap().to_owned();
        assert_eq!(signer, w.player);
        assert!(!w.office_candidates(&id).contains(&institution));
        die(&mut w, &founder);
        assert_eq!(w.estate_owner(&founder), treasury.as_str());
        assert_eq!(w.constituency(&id, Power::Capital), vec![(institution.clone(), 10_000)]);
        assert!(w.office_candidates(&id).contains(&institution));
        let mut w = resume(&b, &w, "institutional-beneficiary");
        let firm = w.organization(shop).unwrap().firm.clone().unwrap();
        let vacant = w.org_registry.office(&id).unwrap().clone();
        assert_eq!(vacant.predecessor, Some(Principal::Person(founder.clone())));
        assert!(vacant.effective().is_none());
        w.appoint_merchant_managers().unwrap();
        assert_eq!(w.work.merchant_manager(&firm), None);
        assert_eq!(w.org_registry.office(&id), Some(&vacant));
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(w.org_registry.office_holder(&id), Some(institution.clone()));
        assert_eq!(w.org_registry.office(&id).unwrap().predecessor, vacant.predecessor);
        assert_eq!(w.work.merchant_manager(&firm), None);
        assert!(w.org_registry.live(&id).unwrap().parent().is_none());
        assert!(!w.org_registry.office_is_acting(&id));
        assert!(w.org_registry.office_control(&id) > 0);
        assert!(!w.org_can_operate(shop, &signer));
        w.issue_office_command(&treasury, OfficeCommand::Resign).unwrap();
        assert_eq!(w.org_registry.office_control(&id), 0);
        let w = resume(&b, &w, "institutional-vacancy");
        assert_eq!(w.constituency(&id, Power::Capital), vec![(institution.clone(), 10_000)]);
        assert_eq!(w.org_registry.office_holder(&id), Some(institution.clone()));
        assert!(!w.office_candidates(&id).contains(&institution));
        assert_eq!(w.org_registry.office_control(&id), 0);
        assert!(!w.org_can_operate(shop, &signer));
        w.validate_offices().unwrap();
    }

    #[test]
    fn estate_nominee_gets_goods_freight_and_partnership_without_forging_purchases() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = b.create("german_empire").unwrap();
        let former = w.player.clone();
        let heir = w.will_deputy().unwrap().to_owned();
        w.designate_will_heir(Some(&heir)).unwrap();
        let shop = "organization:opening_berlin_merchant";
        w.accept_organization_partnership(shop).unwrap();
        // Heir and predecessor bought the same good separately. Give the
        // heir an actual paid lot, not a manufactured opening balance.
        let from = w.ledger.default_account(&former).unwrap().account_id.to_owned();
        let to = w.ledger.default_account(&heir).unwrap().account_id.to_owned();
        w.ledger.transfer("estate-start", &from, &to, 10, 0, "employer_reserve", "estate-start").unwrap();
        let original_lot = format!("personal_life:{}", w.next_living_record);
        let market = w.macro_economy().markets()[w.market_unit_for_person(&heir).unwrap()].id.clone();
        let price = w.quote_person_stock(&heir, "coal", 2).unwrap().unit_centimes;
        w.buy_statistical_stock(&heir, &market, "coal", 2, price, "heir-coal").unwrap();
        let lot = format!("personal_life:{}", w.next_living_record);
        let price = w.quote_stock("coal", 200).unwrap().unit_centimes;
        let market = w.macro_economy().markets()["german_empire"].id.clone();
        w.buy_local_stock(&market, "coal", 1, price, "estate-owned-coal").unwrap();
        let freight = w.buy_freight("coal", 200, price).unwrap();
        assert_eq!(w.person_holding_milli(&heir, "coal"), 2);
        assert_eq!(w.person_holding_milli(&former, "coal"), 1);
        let government = w.government_scaffold_for_polity("german_empire").unwrap().organization.clone();
        w.issue_government_bond(finance::BondOrder {
            id: "estate_coupon".into(), government: government.clone(), investor: former.clone(),
            purpose: finance::BondPurpose::Construction, principal: 100,
            coupon_bp: 100, period_days: 1, periods: 2,
        }).unwrap();
        let amount = cash(&w, &former);
        let prior = cash(&w, &heir);
        die(&mut w, &former);
        assert_eq!(cash(&w, &heir), prior + amount);
        let mut w = resume(&b, &w, "nominee");
        assert_eq!(w.person_holding_milli(&former, "coal"), 0);
        assert_eq!(w.person_holding_milli(&heir, "coal"), 3);
        assert!(w.ledger.has_purchase(&heir, &original_lot));
        assert!(!w.ledger.has_purchase(&former, &original_lot));
        assert!(w.ledger.has_purchase(&former, &lot));
        assert!(!w.ledger.has_purchase(&heir, &lot));
        assert!(w.org_can_operate(shop, &heir));
        assert_eq!(w.freight_lots().find(|l| l.id == freight).unwrap().owner(), heir);
        let source = w.ledger.default_account(&heir).unwrap().account_id.to_owned();
        let target = w.ledger.default_account(&former).unwrap().account_id.to_owned();
        w.ledger.transfer("estate-late-credit", &source, &target, 1, w.clock.snapshot().total_minutes,
            "employer_reserve", "paid-late").unwrap();
        w.sweep_estate_receipts(w.clock.snapshot().total_minutes).unwrap();
        assert_eq!(cash(&w, &former), 0);
        assert_eq!(cash(&w, &heir), prior + amount);
        assert_eq!(w.estates.titles[&former].sequence, 2);
        let mut restored = resume(&b, &w, "late");
        restored.estates.titles.get_mut(&former).unwrap().sequence += 1;
        assert!(restored.validate_estates().is_err());
        // Contract and coupon receipts keep the original investor; money
        // from the real treasury is swept to the heir at the same day close.
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(w.bond_payments("estate_coupon").unwrap().interest, 1);
        assert!(w.government_bonds(&government).any(|b| b.id == "estate_coupon" && b.investor == former));
        assert!(w.ledger.personal_receipts(&former).any(|r| r.kind == "bond_interest"
            && r.reference == "bond:estate_coupon" && r.incoming && r.amount == 1));
        assert_eq!(cash(&w, &former), 0);
        assert!(w.ledger.personal_receipts(&heir).any(|r| r.kind == "inheritance"
            && r.reference == former && r.minute == MINUTES_PER_DAY && r.incoming && r.amount >= 1));
        let mut w = resume(&b, &w, "coupon");
        let snapshot = w.snapshot();
        w.sweep_estate_receipts(MINUTES_PER_DAY).unwrap();
        assert!(snapshot == w.snapshot());
    }

    #[test]
    fn estate_no_heir_returns_to_domicile_not_player_or_political_deputy() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = b.create("country_fra").unwrap();
        let npc = "person:formal_generated_british_isles_1900_0001";
        let id = w.start_character_action(npc, CharacterAction::FoundWorkshop {
            name: "London workshop".into(), recipe: "bakery".into(), capital: 100,
        }).unwrap();
        w.advance_migrated_domains(37, &BTreeMap::new()).unwrap();
        let treasury = w.government_scaffold_for_polity("british_isles_1900").unwrap().organization.clone();
        let before = cash(&w, &treasury);
        let estate = cash(&w, npc);
        let account = w.ledger.default_account(npc).unwrap().account_id.to_owned();
        let counter = |w: &InitialWorld| w.ledger.counter_holds().filter(|(_,p,_)| *p == account.as_str())
            .map(|(k,_,n)| (k.to_owned(), n)).collect::<Vec<_>>();
        let open_orders = counter(&w);
        assert_eq!(open_orders.len(), 1);
        let prior = open_orders[0].1;
        assert!(prior > 0);
        assert_eq!(w.ledger.default_account(npc).unwrap().reserved, 100 + prior);
        let action_hold = format!("character-action-capital:{id}");
        assert!(w.ledger.character_action_holds().any(|(k,p,n)| k == action_hold && p == account && n == 100));
        let player = cash(&w, &w.player);
        die_with_outstanding_cash(&mut w, npc, prior);
        assert_eq!(w.character_action(id).unwrap().outcome, ActionOutcome::Cancelled);
        assert_eq!(cash(&w, &w.player), player);
        assert_eq!(w.estate_owner(npc), treasury);
        assert!(!w.ledger.character_action_holds().any(|(k,_,_)| k == action_hold));
        assert_eq!(counter(&w), open_orders);
        assert_eq!(w.ledger.default_account(npc).unwrap().reserved, prior);
        // The existing counter order cannot be handed to the heir as free cash.
        assert_eq!(cash(&w, npc), prior);
        assert_eq!(cash(&w, &treasury), before + estate - prior);
        resume(&b, &w, "treasury");
    }

    #[test]
    fn estate_equity_combines_same_beneficiary_without_creating_extra_shares() {
        let mut book = EstateBook::default();
        book.titles.insert("former".into(), Title { minute: 8, recipient: "beneficiary".into(),
            public: false, nominated: true, sequence: 0, debt_limit: 0, duty: None });
        let mut e = EnterpriseEquity { manager: "former".into(),
            shares: BTreeMap::from([("former".into(), 6000), ("beneficiary".into(), 4000)]) };
        book.vest_shares(&mut e, 7).unwrap();
        assert_eq!(e.shares.len(), 2);
        book.vest_shares(&mut e, 8).unwrap();
        book.vest_shares(&mut e, 9).unwrap();
        assert_eq!(e.shares, BTreeMap::from([("beneficiary".into(), 10000)]));
        assert_eq!(e.manager, "beneficiary");
    }
}
