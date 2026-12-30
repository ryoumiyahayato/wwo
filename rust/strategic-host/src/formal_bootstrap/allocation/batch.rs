use super::*;

/// A net requirement in the same resource as the batch budget. The caller
/// removes fulfilled, reserved and inbound quantities before pricing a bid.
#[derive(Clone,Copy)]
pub(in crate::formal_bootstrap) struct Claim<'a> {
    pub item: &'a str,
    pub gap: i64,
    max_invoice:i64,
    pub priority: Priority,
}

impl<'a> Claim<'a> {
    pub(in crate::formal_bootstrap) fn new(item: &'a str, gap: i64) -> Self {
        Self { item, gap, max_invoice:gap, priority: Priority::Normal }
    }

    // A short shelf limits today's delivery, not the unmet requirement's
    // share of a scarce budget. Release the excess to the same tier first.
    pub(in crate::formal_bootstrap) fn offered(mut self, amount:i64)->Self {
        self.max_invoice=amount.min(self.gap).max(0);
        self
    }
}

impl AllocationBook {
    // Two statutory authorizations can draw on the same cash. Within each
    // ceiling, compute what each line could receive if the other budget
    // spent nothing. Then ration the shared balance using the original gaps
    // and those ceilings. An appropriation never becomes a cash deposit.
    pub(in crate::formal_bootstrap) fn split_appropriations(&self, org:&str, cash:i64,
        first:(&[Claim<'_>],i64), second:(&[Claim<'_>],i64))->Vec<i64> {
        let all=[first.0,second.0].concat();
        let grants=self.split_using(org,first.1,first.0,&all).into_iter()
            .chain(self.split_using(org,second.1,second.0,&all));
        let capped=all.iter().zip(grants).map(|(&claim,cap)|claim.offered(cap)).collect::<Vec<_>>();
        self.split_using(org,cash,&capped,&all)
    }

    /// Caps bind before redistribution. Integer leftovers follow largest
    /// remainder. Break equal residues by oldest paid date, then stable ID.
    pub(in crate::formal_bootstrap) fn split(&self, org: &str, budget: i64, claims: &[Claim<'_>]) -> Vec<i64> {
        self.split_using(org,budget,claims,claims)
    }

    fn split_using(&self, org:&str, budget:i64,claims:&[Claim<'_>],batch:&[Claim<'_>])->Vec<i64> {
        self.split_rows(budget, claims, batch, |_| org)
    }

    // A treasury or store can supply multiple units. Each request keeps
    // the policy of the unit that submitted it, including its last issue.
    pub(in crate::formal_bootstrap) fn split_shared(&self, budget:i64, rows:&[(&str,Claim<'_>)])->Vec<i64> {
        let claims=rows.iter().map(|(_,c)|*c).collect::<Vec<_>>();
        self.split_rows(budget,&claims,&claims,|i| rows[i].0)
    }

    fn split_rows<'a>(&self, budget:i64, claims:&[Claim<'_>], batch:&[Claim<'_>],
        org:impl Fn(usize)->&'a str)->Vec<i64> {
        let mut grants = vec![0; claims.len()];
        let mut free = budget.max(0);
        for tier in [Priority::First, Priority::Normal, Priority::Secondary] {
            if free == 0 { break; }
            let mut rows: Vec<_> = claims.iter().enumerate().filter_map(|(i, c)| {
                let p = self.policy(org(i), c.item);
                (c.max_invoice > 0 && !p.is_some_and(|p| p.stopped)
                    && p.and_then(|p| p.priority).unwrap_or(c.priority) == tier)
                    .then_some((i, p.and_then(|p| p.share)))
            }).collect();
            let charter = batch.iter().enumerate().any(|(i,c)| c.max_invoice>0 && self.policy(org(i),c.item)
                .is_some_and(|p|!p.stopped && p.priority.unwrap_or(c.priority)==tier && p.share.is_some()));
            while !rows.is_empty() && free > 0 {
                let weight = |i: usize, w: Option<u16>| if charter {
                    i128::from(w.unwrap_or(1))
                } else {
                    i128::from(claims[i].gap)
                };
                let total = rows.iter().map(|&(i, w)| weight(i,w)).sum::<i128>();
                let opening = free;
                let mut remainders = Vec::with_capacity(rows.len());
                for &(i, w) in &rows {
                    let n = i128::from(opening) * weight(i,w);
                    let amount = ((n / total) as i64).min(claims[i].max_invoice - grants[i]);
                    grants[i] += amount;
                    free -= amount;
                    if grants[i] < claims[i].max_invoice {
                        let served=self.policy(org(i),claims[i].item).and_then(|p| p.served_on);
                        remainders.push((std::cmp::Reverse(n % total), served, claims[i].item, org(i), i));
                    }
                }
                if remainders.len() == rows.len() {
                    remainders.sort_unstable();
                    for (_, _, _, _, i) in remainders {
                        if free == 0 { break; }
                        grants[i] += 1;
                        free -= 1;
                    }
                    break;
                }
                rows.retain(|&(i, _)| grants[i] < claims[i].max_invoice);
            }
        }
        grants
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allocation_fraction_follows_worked_shifts_and_survives_reload() {
        let mut b = AllocationBook::default();
        b.entry("p", "consumables").player_target = Some(Satisfaction::Low);
        let mut steel = 0;
        for day in 1..=16 {
            let people = Satisfaction::Low.scheduled(1, day) * 45;
            let [s, m] = b.shop_lots("p", people);
            steel += s;
            assert_eq!((steel, m), (day / 16, 0));
            if day == 9 { b = serde_json::from_value(serde_json::to_value(&b).unwrap()).unwrap(); }
        }
        // Parts and steel have separate fractions. A stopped line accrues none.
        assert_eq!(b.shop_lots("p", 360), [2, 0]);
        b.entry("p", "consumables").stopped = true;
        assert_eq!(b.shop_lots("p", 960), [0, 0]);
        b.entry("p", "consumables").stopped = false;
        assert_eq!(b.shop_lots("p", 360), [2, 0]);
        assert_eq!(b.shop_lots("p", 360), [2, 0]);
        assert_eq!(b.shop_lots("p", 360), [3, 1]);
    }

    #[test]
    fn allocation_resume_accepts_future_orders_without_a_synthetic_loan() -> io::Result<()> {
        let data = crate::formal_bootstrap::WorldBootstrap::load()?;
        let mut w = data.create("british_isles_1900")?;
        let bank = w.private_credit().banks().next().unwrap().organization.clone();
        let raw = bank.as_str();
        let cash = w.ledger.cash_conservation();
        let active = w.allocation_view(raw)?.active;
        let key = "working_credit".to_owned();
        w.apply_player_allocation(raw, AllocationChange::Target(key.clone(), Some(Satisfaction::Medium)))?;
        w.apply_player_allocation(raw, AllocationChange::Stop(key.clone()))?;
        let mut w = data.restore_native(serde_json::from_value(w.snapshot())?)?;
        assert!(w.org_registry.allocation.stopped(raw,&key));
        assert!(w.apply_player_allocation(raw, AllocationChange::Start(key.clone())).is_err());
        w.apply_player_allocation(raw, AllocationChange::Resume(key.clone()))?;
        assert!(!w.org_registry.allocation.stopped(raw,&key));
        assert!(w.apply_player_allocation(raw, AllocationChange::Resume(key.clone())).is_err());
        assert_eq!(w.org_registry.allocation.target(raw,&key), Satisfaction::Medium);
        assert_eq!(w.allocation_view(raw)?.active, active);
        assert_eq!(w.allocation_serial(raw,&key), None);
        assert_eq!(w.ledger.cash_conservation(), cash);
        Ok(())
    }
    #[test]
    fn allocation_shared_treasury_competes_after_statutory_limits() {
        let mut b=AllocationBook::default();
        let civic=[Claim::new("housing",90),Claim::new("services",30)];
        let stores=[Claim::new("ammunition",60)];
        assert_eq!(b.split_appropriations("o",60,(&civic,100),(&stores,70)),[30,10,20]);
        b.entry("o","ammunition").share=Some(3);
        assert_eq!(b.split_appropriations("o",50,(&civic,20),(&stores,70)),[10,10,30]);
        b.entry("o","services").priority=Some(Priority::First);
        assert_eq!(b.split_appropriations("o",50,(&civic,20),(&stores,70)),[0,20,30]);
        b.entry("o","services").stopped=true;
        assert_eq!(b.split_appropriations("o",100,(&civic,20),(&stores,10)),[20,0,10]);
    }
    #[test]
    fn allocation_net_gaps_charter_caps_and_recovery() {
        let mut b = AllocationBook::default();
        let c = [Claim::new("a", 90), Claim::new("b", 30), Claim::new("c", 70), Claim::new("d", 20)];
        b.entry("o", "c").priority = Some(Priority::First);
        b.entry("o", "d").priority = Some(Priority::Secondary);
        assert_eq!(b.split("o", 110, &c), [30, 10, 70, 0]);
        assert_eq!(b.split("o",20,&[Claim::new("a",1000).offered(10),Claim::new("b",100)]),[10,10]);
        b.entry("o", "b").share = Some(3);
        assert_eq!(b.split("o", 90, &c), [5, 15, 70, 0]);
        assert_eq!(b.split("o", 134, &c), [34, 30, 70, 0]);
        assert_eq!(b.split("o", 200, &c), [90, 30, 70, 10]);
        b.entry("o", "a").player_target = Some(Satisfaction::Low);
        b.entry("o", "a").charter_target = Some(Satisfaction::High);
        assert_eq!(b.target("o", "a").limit(100), 25);
        b.observe("o","a",2,25,4,"分");
        assert_eq!(b.target("o", "a").limit(100), 25);
        assert_eq!(b.split("o", 500, &[Claim::new("a", 25)]), [25]);
    }
    #[test]
    fn allocation_wait_requires_unfilled_reviews_and_preserves_cargo() {
        let mut b=AllocationBook::default();
        let key="trade:coal";
        b.serial=1;
        b.entry("o",key).serial=1;
        b.results.insert(1,ResultRow {org:"o".into(),item:key.into(),day:1,phase:AllocationPhase::Active,
            lot:None,note:None,remaining:None,unanswered:None});
        b.reviewed_shop("o",1);
        assert!(!b.results[&1].unsuccessful_reviews(70));
        b.reviewed_shop("o",56);
        assert!(!b.results[&1].unsuccessful_reviews(56));
        b.reviewed_shop("o",57);
        assert!(b.results[&1].unsuccessful_reviews(57));
        b.bind_cargo("o","coal",7);
        b.reviewed_shop("o",70);
        assert!(!b.results[&1].unsuccessful_reviews(57));
        assert_eq!(b.results[&1].phase,AllocationPhase::Waiting);
    }

    #[test]
    fn allocation_priority_rounding_and_no_phantom_budget() {
        let mut b = AllocationBook::default();
        let c = [Claim::new("b", i64::MAX), Claim::new("a", i64::MAX)];
        assert_eq!(b.split("o", 1, &c), [0,1]);
        b.observe("o","a",2,i64::MAX,1,"分");
        b.observe("o","a",3,i64::MAX,0,"分");
        assert_eq!(b.split("o", 1, &c), [1,0]);
        b.observe("o","b",4,i64::MAX,1,"分");
        assert_eq!(b.split("o", 1, &c), [0,1]);
        assert_eq!(b.split("o", -1, &c), [0,0]);
        assert_eq!(b.split("o", i64::MAX, &c).iter().sum::<i64>(), i64::MAX);
    }
}
