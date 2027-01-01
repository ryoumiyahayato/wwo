//! Four-week authorizations for historical societies. The opening roll limits
//! participation. It is neither a deposit nor a set of newly named people.
use super::*;
use crate::{
    formal_bootstrap::{
        ai::REVIEW_DAYS as PERIOD,
        organization_registration::{CivicLegality, OrganizationKind},
        MINUTES_PER_DAY,
    },
    formal_ledger::{PaymentLeg, Retention, MAX_AMOUNT},
    formal_population::ethos::regional_review_slot,
};

pub(super) const RATES: [u16; 4] = [0, 25, 50, 100];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rule {
    rate: u16,
    pub(super) adopted: i64,
    last: Option<Collection>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Collection {
    minute: i64,
    center: String,
    rate: u16,
    gap: i64,
    members: [u64; 4],
    debits: [i64; 4],
    #[serde(default,skip_serializing_if="Option::is_none")]
    research:Option<ResearchShare>,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct ResearchShare {
    motion:u64,
    amount:i64,
}

pub(in crate::formal_bootstrap) struct Roll {
    center: String,
    population: [u64; 4],
    members: [u64; 4],
    rate: u16,
}

fn batch(id: &str, day: i64) -> String {
    format!("member-dues:{id}:{day}")
}

// The first review opens the window. A late delivery never resets the
// regional calendar or shortens the interval from the preceding debit.
fn latest_review(raw: &str, day: i64) -> i64 {
    day - (day - 1 - i64::from(regional_review_slot(raw))).rem_euclid(PERIOD)
}

fn window_open(raw:&str, day:i64, adopted:i64, last:Option<i64>) -> bool {
    latest_review(raw,day) >= adopted.max(1) && last.is_none_or(|paid| day-paid >= PERIOD)
}

fn first_review(raw:&str, adopted:i64)->i64 {
    latest_review(raw,adopted.max(1)-1)+PERIOD
}

impl Rule {
    fn collectible(&self, raw: &str, day: i64) -> bool {
        self.rate > 0 && window_open(raw,day,self.adopted,self.last.as_ref().map(|p|p.minute/MINUTES_PER_DAY))
    }
}

#[test]
fn subscription_waits_for_first_review_and_spaces_late_debits() {
    let id="organization:civic_fr_anarchist_temps";
    let first=i64::from(regional_review_slot(id))+1;
    let adopted=first+1;
    let due=first+PERIOD;
    assert_eq!(first_review(id,0),first);
    assert_eq!(first_review(id,first),first);
    assert_eq!(first_review(id,adopted),due);
    assert!(!window_open(id,due-1,adopted,None));
    assert!(window_open(id,due,adopted,None));
    let delivery=due+PERIOD-1;
    assert!(window_open(id,delivery,adopted,None));
    for day in delivery..delivery+PERIOD {
        assert!(!window_open(id,day,adopted,Some(delivery)));
        assert!(!window_open(id,day,delivery+1,Some(delivery)));
    }
    assert!(window_open(id,delivery+PERIOD,delivery+1,Some(delivery)));
}

fn share(value: u64, part: u64, total: u64) -> u64 {
    if total == 0 { 0 } else { (u128::from(value) * u128::from(part.min(total)) / u128::from(total)) as u64 }
}

// Use cumulative shares so a small local roll is not lost to four roundings.
fn apportion(n: u64, weights: [u64; 4]) -> [u64; 4] {
    let total = weights.iter().sum();
    let (mut before, mut sum) = (0, 0);
    weights.map(|weight| {
        sum += weight;
        let after = share(n, sum, total);
        let part = after - before;
        before = after;
        part
    })
}

impl InitialWorld {
    fn historical_roll(&self, raw: &str) -> Option<(u64, [bool; 4])> {
        let civic = self.civic_organization(raw)?;
        if civic.initial_members_estimate == 0 || civic.district_id.is_none()
            || civic.legality != CivicLegality::Legal { return None; }
        let classes = match civic.organization_kind {
            OrganizationKind::LaborUnion => [true, false, true, false],
            OrganizationKind::Conglomerate | OrganizationKind::Syndicate => [false, false, false, true],
            OrganizationKind::PoliticalParty | OrganizationKind::ParliamentaryFaction => [true; 4],
            _ => return None,
        };
        Some((civic.initial_members_estimate, classes))
    }

    fn subscription(&self, id: &OrgId) -> Option<&Rule> {
        self.org_registry.councils.sessions.get(id)?.subscriptions.as_ref()
    }

    pub(super) fn check_subscription_rule(&self, id: &OrgId, bp: u16) -> io::Result<()> {
        let raw = id.as_str();
        if !RATES.contains(&bp) || self.subscription(id).map_or(0, |r| r.rate) == bp
            || self.historical_roll(raw).is_none() || self.organization_fund(raw).is_none()
            || !self.organization_operating(raw) {
            return Err(invalid("本会尚无可用的登记会员、独立账户或新费率"));
        }
        Ok(())
    }

    pub(super) fn needs_subscription_rule(&self, row: &Org) -> bool {
        let id = row.id();
        matches!(row.kind(), Kind::Guild | Kind::Party)
            && self.subscription(id).is_none()
            && self.check_subscription_rule(id, 50).is_ok()
            && self.paper_budget_gap(id.as_str(), self.clock.current_day()) > 0
    }

    pub(super) fn subscription_preference(&self, row: &Org, bp: u16, grassroots: bool) -> i32 {
        let short = self.paper_budget_gap(row.id().as_str(), self.clock.current_day()) > 0;
        match (bp, short, grassroots) {
            (0, true, _) => -24,
            (0, false, _) => 35,
            (_, false, _) => -30,
            (100, _, true) => -32,
            (100, _, false) => 12,
            (50, _, true) if row.charter().openness.get() < 25 => -18,
            (50, _, true) => 22,
            _ => 36,
        }
    }

    pub(super) fn adopt_subscription_rule(&mut self, id: &OrgId, bp: u16) {
        let adopted = self.clock.current_day();
        let slot = &mut self.chamber_mut(id).subscriptions;
        let last = slot.take().and_then(|r| r.last);
        *slot = Some(Rule { rate: bp, adopted, last });
    }

    // Distinct schedules share one resident denominator. If several societies
    // claim more members than a class contains, reduce every claim pro rata.
    // No resident wallet can be assessed for the same population twice.
    pub(in crate::formal_bootstrap) fn association_subscribers(&self, day: i64) -> BTreeMap<String, Roll> {
        self.subscription_rolls(day, true)
    }

    fn subscription_rolls(&self, day: i64, due_only: bool) -> BTreeMap<String, Roll> {
        let mut due = BTreeMap::new();
        if day < 1 { return due; }
        let sessions = &self.org_registry.councils.sessions;
        if !sessions.iter().any(|(_, s)| s.subscriptions.as_ref().is_some_and(|r| r.rate > 0)) { return due; }
        let Some(book) = self.administrative_market_book() else { return due; };
        let mut demand = BTreeMap::<&str, [u64; 4]>::new();
        for (id, session) in sessions {
            let Some(rule) = session.subscriptions.as_ref().filter(|r| r.rate > 0 && r.adopted <= day) else { continue; };
            let raw = id.as_str();
            let Some((estimate, eligible)) = self.historical_roll(raw) else { continue; };
            let Some(district) = self.civic_organization(raw).and_then(|c| c.district_id) else { continue; };
            if !self.organization_operating(raw) || self.administration().get(district).is_none_or(|a| a.contested) {
                continue;
            }
            let Some(center) = book.districts.get(&district).map(|(c, _)| c)
                .or_else(|| book.resource_centers.get(&district)) else { continue; };
            let Some(node) = book.nodes.get(center) else { continue; };
            if self.organization(raw).is_none_or(|org| org.unit != node.unit) { continue; }
            let pop = &node.population;
            let population = std::array::from_fn(|i| share(pop.classes[i], pop.background, pop.residents));
            let weights = std::array::from_fn(|i| if eligible[i] { population[i] } else { 0 });
            let members = apportion(estimate.min(weights.iter().sum()), weights);
            let total = demand.entry(center).or_default();
            for i in 0..4 { total[i] = total[i].saturating_add(members[i]); }
            // Keep the full denominator above, including societies already
            // charged. Forecasts can request replenishment before a delivery.
            if due_only {
                if latest_review(raw,day)<rule.adopted.max(1) || !self.macro_economy.local.get(center)
                    .and_then(|n|n.goods.get("paper")).is_some_and(|s|s.inventory>=0.001) {continue;}
                // A partial delivery can leave spendable cash. It cannot
                // authorize another debit before the rolling window reopens.
                if !rule.collectible(raw,day) && self.organization_fund(raw).is_none_or(|f|f.available<=0) {continue;}
            } else if rule.last.as_ref().is_some_and(|p| day - p.minute / MINUTES_PER_DAY < PERIOD) {
                continue;
            }
            due.insert(raw.to_owned(), Roll { center: center.clone(), population, members, rate: rule.rate });
        }
        for roll in due.values_mut() {
            let enrolled = demand[roll.center.as_str()];
            for (i, n) in roll.members.iter_mut().enumerate() {
                *n = share(*n, roll.population[i], enrolled[i].max(roll.population[i]));
            }
        }
        due
    }

    fn subscription_surplus(&self, center: &str) -> io::Result<[u64; 4]> {
        let Some(accounts) = self.macro_economy.local.get(center).and_then(|n| n.class_accounts) else {
            return Ok([0; 4]);
        };
        let wallets = self.ledger.household_wallets(center, self.clock.snapshot().total_minutes)?;
        let reserved = self.reserved_migration_cash(center);
        Ok(std::array::from_fn(|i| {
            let Some(basic) = accounts[i].basic_cost_centimes.filter(|cost| *cost > 0) else { return 0; };
            let cash = wallets[i].available.min(accounts[i].cash as i64).max(0) as u64;
            cash.saturating_sub(reserved[i].ceil() as u64)
                .saturating_sub(basic.saturating_mul(PERIOD as u64))
        }))
    }

    fn subscription_limits(roll: &Roll, spare: [u64; 4]) -> [u64; 4] {
        std::array::from_fn(|i| {
            share(share(spare[i], roll.members[i], roll.population[i]), u64::from(roll.rate), 10_000)
        })
    }

    // A ceiling on the next purchase, never a credit to the warehouse or fund.
    pub(in crate::formal_bootstrap) fn prospective_dues(&self, day: i64) -> io::Result<BTreeMap<String, i64>> {
        let mut surplus = BTreeMap::new();
        let mut limits = BTreeMap::new();
        for (id, roll) in self.subscription_rolls(day, false) {
            let spare = match surplus.get(&roll.center) {
                Some(&s) => s,
                None => {
                    let s = self.subscription_surplus(&roll.center)?;
                    surplus.insert(roll.center.clone(), s);
                    s
                }
            };
            limits.insert(id, Self::subscription_limits(&roll, spare).iter().sum::<u64>().min(MAX_AMOUNT as u64) as i64);
        }
        Ok(limits)
    }

    pub(in crate::formal_bootstrap) fn historical_subscription_body(&self,raw:&str)->bool {
        self.historical_roll(raw).is_some()
    }

    // The previous assessment is accepted through the day its replacement
    // falls due. No authority is inferred from voluntary named donations.
    pub(in crate::formal_bootstrap) fn member_research_eligible(&self,raw:&str)->bool {
        let Ok(id)=OrgId::new(raw) else{return false};
        let Some(rule)=self.subscription(&id) else{return false};
        let Some(p)=rule.last.as_ref() else{return false};
        let paid=p.minute/MINUTES_PER_DAY;
        let day=self.clock.current_day();
        if rule.rate==0 || rule.rate!=p.rate || paid<rule.adopted || !(0..=PERIOD).contains(&(day-paid))
            || !self.historical_subscription_body(raw) || self.civic_legality(raw)!=Some(CivicLegality::Legal)
            || !self.audit_research_site(raw) || self.civic_research_surplus(raw).is_none()
            || self.organization_fund(raw).is_none_or(|f|f.available!=f.cash || self.wages.unpaid_for(f.account_id)>0)
        {return false;}
        let key=batch(raw,paid);
        if !self.ledger.has_payment_batch(&key) || !p.debits.iter().any(|&v|v>0)
            || p.debits.iter().enumerate().any(|(i,&v)|v>0 && self.ledger.disputed(&format!("{key}:{i}")))
        {return false;}
        let mut printed=false;
        for r in self.ledger.org_fund_receipts(&id) {
            if self.ledger.disputed(r.id) {return false;}
            if r.incoming || r.kind!="purchase" || r.minute<p.minute {continue;}
            let Some((order,_))=r.reference.strip_prefix("organization_goods:").and_then(|s|s.split_once(':')) else{continue};
            printed|=["office","activity"].into_iter().any(|purpose|
                self.printed_invoice(raw,purpose,order).is_some_and(|(at,ticket)|at==r.minute && ticket==r.id));
        }
        printed
    }

    fn research_vote(&self,id:&OrgId)->Option<&Motion> {
        self.organization_motions(id).iter().filter(|m|m.stage==Stage::Completed && m.basis==Power::Members
            && matches!(&m.measure,Measure::Allocate(AllocationChange::Target(k,_)) if k=="research_dues"))
            .max_by_key(|m|(m.closed,m.number))
    }

    pub(in crate::formal_bootstrap) fn valid_research_dues_policy(&self,raw:&str,target:Option<Satisfaction>)->bool {
        let Ok(id)=OrgId::new(raw) else{return false};
        self.historical_subscription_body(raw) && self.research_vote(&id).map_or(target.is_none(),|m|
            matches!(&m.measure,Measure::Allocate(AllocationChange::Target(_,goal)) if *goal==target))
    }

    fn research_share(&self,id:&OrgId,day:i64,paper:i64,room:i64)->Option<ResearchShare> {
        let raw=id.as_str();
        let ceiling=self.approved_member_target(raw,"research_dues")?;
        let budget=self.approved_member_target(raw,"civic_research_budget")?;
        let vote=self.research_vote(id)?;
        let review=latest_review(raw,day);
        if ["office","activity"].iter().any(|key|self.org_registry.allocation.stopped(raw,key)) {return None;}
        if room<=0 || !self.valid_research_dues_policy(raw,Some(ceiling)) || vote.closed?>=review
            || self.organization_motions(id).iter().any(|m|m.stage==Stage::Completed && m.closed.is_some_and(|d|d>=review)
                && matches!(&m.measure,Measure::Allocate(c) if matches!(c.item(),"research_dues"|"civic_research_budget")))
            || !self.member_research_eligible(raw) {return None;}
        let cost=self.proposed_civic_research_cost(raw)?;
        let senior=self.civic_research_senior_cost(raw,day)?;
        let after_paper=self.organization_fund(raw)?.available.saturating_add(paper).checked_sub(senior)?;
        if after_paper<0 {return None;}
        // Invert the existing limit: only half of net cash may be budgeted.
        let pct=i64::from(budget.percent());
        let required=2*((100*cost+pct-1)/pct);
        let amount=(required-after_paper).min(ceiling.limit(room));
        (amount>0).then_some(ResearchShare{motion:vote.number,amount})
    }

    pub(in crate::formal_bootstrap) fn collect_association_subscription(
        &mut self, raw: &str, day: i64, roll: &Roll,
    ) -> io::Result<()> {
        let id = OrgId::new(raw)?;
        if day != self.clock.current_day()
            || self.subscription(&id).is_none_or(|r| r.rate != roll.rate || !r.collectible(raw,day)) { return Ok(()); }
        let minute = self.clock.snapshot().total_minutes;
        let center = roll.center.as_str();
        let (gap, claims) = self.association_invoice_claims(raw, day);
        if gap<=0 && self.approved_member_target(raw,"research_dues").is_none() {return Ok(());}
        let Some(fund) = self.organization_fund(raw) else { return Ok(()); };
        let limits = Self::subscription_limits(roll, self.subscription_surplus(center)?);
        let room=limits.iter().sum::<u64>().min((MAX_AMOUNT-fund.cash).max(0) as u64) as i64;
        let paper=gap.min(room);
        if paper>0 {
            let grants = self.org_registry.allocation.split(raw,fund.available+paper,&claims);
            if !self.quote_organization_goods(raw,"paper",1)
                .is_ok_and(|q|grants.iter().any(|&grant|grant>=q.amount_centimes)) {return Ok(());}
        }
        let research=self.research_share(&id,day,paper,room-paper);
        let extra=research.as_ref().map_or(0,|s|s.amount);
        let gross=(paper+extra) as u64;
        if gross==0 {return Ok(());}
        let gap=gap+extra;
        let debits = apportion(gross, limits).map(|v| v as i64);
        let account = fund.account_id.to_owned();
        let key = batch(raw, day);
        let sources = (0..4).filter(|&i| debits[i] > 0).map(|i| {
            Ok((format!("{key}:{i}"), self.ledger.opening_class_account(center, i)?, debits[i]))
        }).collect::<io::Result<Vec<_>>>()?;
        let legs = sources.iter().map(|(payment, from, amount)| PaymentLeg {
            id: payment, from, to: &account, amount: *amount, kind: "service_fee", reference: raw,
        }).collect::<Vec<_>>();
        self.ledger.batch_payment(&key, &legs, minute, &BTreeMap::new())?;
        // The macro account mirrors the very same purse. This transfer is
        // neither a second retail sale nor producer income at the next close.
        let local = self.macro_economy.local.get_mut(center).expect("verified market");
        let accounts = local.class_accounts.as_mut().expect("verified class accounts");
        for (a, debit) in accounts.iter_mut().zip(debits) { a.cash -= debit as f64; }
        local.household_cash = accounts.iter().map(|a| a.cash).sum();
        self.chamber_mut(&id).subscriptions.as_mut().expect("verified subscription").last = Some(Collection {
            minute, center: roll.center.clone(), rate: roll.rate, gap, members: roll.members, debits, research,
        });
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn retain_subscription_payments(&self, live: &mut Retention) {
        for (id, session) in &self.org_registry.councils.sessions {
            let Some(p) = session.subscriptions.as_ref().and_then(|r| r.last.as_ref()) else { continue; };
            let key = batch(id.as_str(), p.minute / MINUTES_PER_DAY);
            for (i, value) in p.debits.iter().enumerate() {
                if *value > 0 { live.ids.insert(format!("{key}:{i}")); }
            }
            live.ids.insert(key);
        }
    }

    pub(super) fn validate_subscription_rule(&self, id: &OrgId, rule: &Rule, today: i64) -> io::Result<()> {
        let raw = id.as_str();
        let bad = || invalid("社团会费决议、会员分户或实际缴费凭据不一致");
        let (size, eligible) = self.historical_roll(raw).ok_or_else(bad)?;
        let account = self.organization_fund(raw).ok_or_else(bad)?;
        if !RATES.contains(&rule.rate) || !(0..=today).contains(&rule.adopted)
            || !self.organization_motions(id).iter().any(|m| m.stage == Stage::Completed
                && m.closed == Some(rule.adopted) && m.basis == Power::Members
                && m.measure == Measure::Subscriptions(rule.rate)) { return Err(bad()); }
        let Some(p) = &rule.last else { return Ok(()); };
        let day = p.minute / MINUTES_PER_DAY;
        let key = batch(raw, day);
        let total = p.debits.iter().map(|&v| i128::from(v)).sum::<i128>();
        if !(1..=self.clock.snapshot().total_minutes).contains(&p.minute) || day == 0
            || latest_review(raw,day) < 1
            || day > rule.adopted && latest_review(raw,day) < rule.adopted
            || !RATES.contains(&p.rate) || p.rate == 0 || day > rule.adopted && p.rate != rule.rate
            || p.members.iter().map(|&n| u128::from(n)).sum::<u128>() > u128::from(size)
            || !(1..=MAX_AMOUNT).contains(&p.gap) || !(1..=i128::from(p.gap)).contains(&total)
            || !self.ledger.has_payment_batch(&key) { return Err(bad()); }
        if let Some(s)=&p.research {
            if s.amount<=0 || i128::from(s.amount)>total || !self.organization_motions(id).iter().any(|m|
                m.number==s.motion && m.basis==Power::Members && m.stage==Stage::Completed
                && m.closed.is_some_and(|d|d<latest_review(raw,day))
                && matches!(&m.measure,Measure::Allocate(AllocationChange::Target(k,Some(_))) if k=="research_dues"))
            {return Err(bad());}
        }
        for (i, &value) in p.debits.iter().enumerate() {
            let leg = format!("{key}:{i}");
            if value < 0 || p.members[i] > 0 && !eligible[i] || value > 0 && p.members[i] == 0
                || self.ledger.payment_minute(&leg) != (value > 0).then_some(p.minute)
                || value > 0 && !self.ledger.has_payment(&leg, &self.ledger.opening_class_account(&p.center, i)?,
                    account.account_id, value, "service_fee", raw) { return Err(bad()); }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn subscription_windows(&self,day:i64)->io::Result<(usize,usize,usize,usize)> {
        let limits=self.prospective_dues(day)?;
        let (mut open,mut spare,mut quoted,mut late)=(0,0,0,0);
        for (id,body) in &self.org_registry.councils.sessions {
            let Some(rule)=body.subscriptions.as_ref() else {continue};
            let raw=id.as_str();
            if rule.last.as_ref().is_some_and(|p| {
                let paid=p.minute/MINUTES_PER_DAY;
                day-paid<PERIOD && latest_review(raw,paid)!=paid
            }) {late+=1;}
            let Some(&limit)=limits.get(raw) else {continue};
            if !rule.collectible(raw,day) || self.paper_budget_gap(raw,day)<=0 {continue;}
            open+=1;
            if limit<=0 {continue;}
            spare+=1;
            if self.association_invoice_gap(raw,day)>0 {quoted+=1;}
        }
        Ok((open,spare,quoted,late))
    }

    #[cfg(test)]
    pub(super) fn subscription_pipeline(&self,day:i64)->(usize,usize,usize,usize) {
        let mut counts=(0,0,0,0);
        for row in self.org_registry.iter().filter(|row|matches!(row.kind(),Kind::Guild|Kind::Party)) {
            let id=row.id().as_str();
            if self.historical_roll(id).is_none() || !self.organization_operating(id) {continue;}
            counts.0+=1;
            if self.organization_fund(id).is_none() {continue;}
            counts.1+=1;
            if self.paper_budget_gap(id,day)>0 {
                counts.2+=1;
                if self.association_invoice_gap(id,day)>0 {counts.3+=1;}
            }
        }
        counts
    }

    #[cfg(test)]
    pub(super) fn recent_subscription_activity(&self, day: i64) -> (usize, usize, i128, i128, i128) {
        let (mut registered, mut paid, mut debits, mut paper, mut remaining) = (0, 0, 0, 0, 0);
        for (id, body) in &self.org_registry.councils.sessions {
            let Some(rule) = body.subscriptions.as_ref() else { continue; };
            registered += 1;
            let Some(p) = rule.last.as_ref().filter(|p| day - p.minute / MINUTES_PER_DAY < PERIOD) else { continue; };
            paid += 1;
            debits += p.debits.iter().map(|&v| i128::from(v)).sum::<i128>();
            paper += self.organization_procurements(id.as_str()).filter(|(_, r)|
                r.minute >= p.minute && r.quote.commodity == "paper")
                .map(|(_, r)| i128::from(r.quote.quantity_milli)).sum::<i128>();
            remaining += self.organization_fund(id.as_str()).map_or(0, |a| i128::from(a.cash));
        }
        (registered, paid, debits, paper, remaining)
    }

    // Read the same roll, shared household reserves and executable invoices
    // as collection. This is a present quote, not a record of a past refusal.
    fn subscription_status(&self,raw:&str,day:i64)->String {
        let Some(fund)=self.organization_fund(raw) else {return "尚未开立会费账户".into()};
        if !self.organization_operating(raw) {return "本会暂停运作".into();}
        let Some(district)=self.civic_organization(raw).and_then(|c|c.district_id)
            else {return "无登记辖区".into()};
        if self.administration().get(district).is_none_or(|a|a.contested) {
            return "辖区待定，无法核定会员名册".into();
        }
        let Some(roll)=self.subscription_rolls(day,false).remove(raw)
            else {return "登记辖区与本会市场未能对应".into()};
        if roll.members==[0;4] {return "分摊后无符合条件的居民会员".into();}
        let Some(node)=self.macro_economy.local.get(&roll.center) else {return "登记地无可用市场".into()};
        let book=&self.org_registry.allocation;
        if let (Ok(id),Ok(spare))=(OrgId::new(raw),self.subscription_surplus(&roll.center)) {
            let cap=Self::subscription_limits(&roll,spare).iter().sum::<u64>().min((MAX_AMOUNT-fund.cash) as u64) as i64;
            let paper=self.association_invoice_claims(raw,day).0.min(cap);
            if let Some(extra)=self.research_share(&id,day,paper,cap-paper) {
                return format!("用纸优先 {}，研究筹资至多 {}，合并一次复核",self.organization_currency(raw).amount(paper),
                    self.organization_currency(raw).amount(extra.amount));
            }
        }
        let items=["office","activity"];
        if items.iter().all(|key|book.stopped(raw,key)) {return "办公和活动用纸均已停办".into();}
        if !items.iter().any(|key|{
            let (target,issued,today)=self.association_paper_need(raw,key,day);
            !book.stopped(raw,key) && target>issued && !today
        }) {return "本期无可追加的整批用纸缺口".into();}
        if node.goods.get("paper").is_none_or(|s|s.inventory<0.001) {
            return "驻地纸张不足最低采购量，等到货后复核".into();
        }
        let Ok(quote)=self.quote_organization_goods(raw,"paper",1) else {
            return "驻地有纸，但市场尚不能开出最低采购单".into();
        };
        let (gap,claims)=self.association_invoice_claims(raw,day);
        let affordable=|budget|book.split(raw,budget,&claims).iter().any(|&n|n>=quote.amount_centimes);
        if gap==0 {
            return if claims.is_empty() {"当前无合资格的办公或活动采购".into()}
                else if !affordable(fund.cash) {"现货按项目分配后未满最低采购量".into()}
                else if !affordable(fund.available) {"基金含冻结款，可用款不足，不能重复收取".into()}
                else {"基金已能覆盖可购用纸，无需收取".into()};
        }
        let Ok(spare)=self.subscription_surplus(&roll.center) else {return "居民账户暂不能核对".into()};
        if !(0..4).any(|i|roll.members[i]>0 && spare[i]>0) {
            return "会员分户留足28日生活费和迁移款后，无可核定结余".into();
        }
        let limit=Self::subscription_limits(&roll,spare).iter().sum::<u64>();
        let gross=limit.min(gap.min(MAX_AMOUNT-fund.cash).max(0) as u64) as i64;
        if gross==0 {return "会员分摊后未达最小收款额或会库已满".into();}
        if !affordable(fund.available+gross) {
            return if fund.reserved>0 && affordable(fund.cash+gross) {"冻结款使分配后可用款不足最低纸款".into()}
                else {"加上可收会费，分配后仍不足最低纸款".into()};
        }
        format!("现可收至多 {}，结算时复核",self.organization_currency(raw).amount(gross))
    }

    pub(super) fn subscription_detail(&self, id: &OrgId) -> Vec<String> {
        let raw=id.as_str();
        if self.historical_roll(raw).is_none() {return Vec::new();}
        let day=self.clock.current_day();
        let display = self.organization_currency(raw);
        let rate=|bp:u16|format!("{}.{:02}%",bp/100,bp%100);
        let mut lines=Vec::new();
        let motions=self.organization_motions(id);
        for m in motions.iter().filter(|m|m.stage.binding()) {
            if let Measure::Subscriptions(bp)=&m.measure {
                lines.push(format!("第 {} 号已通过，{} 起可实施 {}，尚未落实",m.number,meeting_date(m.implementation_day()),rate(*bp)));
            }
        }
        let Some(r)=self.subscription(id) else {
            lines.push(if self.organization_fund(raw).is_none() {"居民会员尚未立规，须先开立会费账户".into()}
                else {"居民会员尚未立规，未按比例收取".into()});
            return lines;
        };
        if r.rate==0 {
            lines.push(format!("居民会员会费自 {} 起暂停",meeting_date(r.adopted)));
        } else {
            lines.push(format!("现行会费上限为居民会员结余的 {}，{} 生效，每28日最多收一次",rate(r.rate),meeting_date(r.adopted)));
            let first=first_review(raw,r.adopted);
            let next=r.last.as_ref().map_or(first,|p|first.max(p.minute/MINUTES_PER_DAY+PERIOD));
            if day<first {lines.push(format!("本规程首次评议 {}，尚未到期",meeting_date(first)));}
            if day<next && next>first {lines.push(format!("距上次实收未满28日，最早 {} 再收",meeting_date(next)));}
            if day>=next {lines.push(format!("首次评议 {} · 现况  {}",meeting_date(first),self.subscription_status(raw,day)));}
        }
        if let Some((date,bp))=motions.iter().filter_map(|m|match &m.measure {
            Measure::Subscriptions(bp) if m.stage==Stage::Completed =>
                m.closed.filter(|d|*d<r.adopted).map(|d|(d,*bp)),
            _=>None,
        }).max_by_key(|(date,_)|*date) {
            lines.push(format!("前次规程 {} 生效，费率 {}",meeting_date(date),rate(bp)));
        }
        if let Some(p) = &r.last {
            lines.push(format!("上次会库实收 {}  按 {} 收 {} / 缺口 {}", meeting_date(p.minute / MINUTES_PER_DAY),
                rate(p.rate),display.amount(p.debits.iter().sum()), display.amount(p.gap)));
            if let Some(s)=&p.research {
                lines.push(format!("其中研究筹资 {}，会员第 {} 号决议",display.amount(s.amount),s.motion));
            }
            for (i, class) in ["工人", "农户", "职员", "业主"].iter().enumerate() {
                if p.debits[i] > 0 {
                    lines.push(format!("{class}  估计 {} 人    分户实扣 {}", p.members[i], display.amount(p.debits[i])));
                }
            }
        } else {
            lines.push("尚无居民会员实缴记录".into());
        }
        lines
    }
}
