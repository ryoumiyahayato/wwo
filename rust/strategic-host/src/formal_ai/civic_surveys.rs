//! Comparable local checkouts and previous municipal inspections only.
//! The survey is a scheduling input. It creates no money, slots or housing.
use super::*;
#[path="income_accounts.rs"]
mod income_accounts;

pub(in crate::formal_bootstrap) type Sample = (String, u64, Vec<(AdminId,u64)>);

fn transfer(a: u128, b: u128, low: u64, high: u64) -> u128 {
    // At most one fifth of the smaller offer changes priority. Keep the
    // combined weight of each matched pair, including all rounding residues.
    a.min(b) * u128::from(high.saturating_sub(low).min(10_000)) / 50_000
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn survey_sample<'a>(&'a self, center: &str, day: i64) -> Option<(&'a str, u8, Sample)> {
        let node = self.administrative_market_book()?.nodes.get(center)?;
        let pop = &node.population;
        let local = self.macro_economy.local.get(center)?;
        if pop.residents == 0 || node.unit != local.unit || pop.urban_residents > pop.residents
            || pop.district_residents.values().sum::<u64>() != pop.residents { return None; }
        let owner = self.fiscal_district_owner(*pop.district_residents.keys().next()?)?;
        if pop.district_residents.keys().any(|&d| self.fiscal_district_owner(d) != Some(owner)
            || self.administration().get(d).is_none_or(|a| a.contested))
            || !local.civic_upkeep.get(owner).is_some_and(|r| (0..=REVIEW_DAYS).contains(&(day - r.day))
                && r.paid_centimes > 0 && r.delivered_lots().any(|(kind,_,_)| kind == "housing"))
        { return None; }
        let receipts = local.class_checkout.as_ref()?;
        let mut basic = 0_u128;
        let mut cash = 0_u128;
        for (i, a) in local.class_accounts?.iter().enumerate() {
            // Exclude stockpiling, relief rations, pantry draws and own grain.
            if pop.classes[i] == 0 || a.spending < 1. || !receipts.values().any(|r|
                r.food_sources.as_ref().is_some_and(|f| f.paid_milli[i] > 0)) { continue; }
            let Some(cost) = a.basic_cost_centimes.filter(|&v| v > 0) else { continue };
            basic += u128::from(cost);
            cash += (a.cash + a.spending - a.closing_income.unwrap_or(0) as f64)
                .floor().clamp(0.,crate::formal_ledger::MAX_AMOUNT as f64) as u128;
        }
        if basic == 0 || cash == 0 { return None; }
        // Same pre-checkout balance as household_demand_scales. Higher scores
        // mean a larger fraction of cash is needed for the survival basket.
        let burden = (10_000 * basic / (basic + cash)) as u64;
        let band = (4 * u128::from(pop.urban_residents) / u128::from(pop.residents)).min(3) as u8;
        let crowding = pop.district_urban_residents.iter().filter_map(|(&d,&urban)| {
            if urban < 500 || !pop.district_residents.contains_key(&d) { return None; }
            let h = local.housing.as_ref()?.districts.get(&d)?;
            let age = day - h.last_review?;
            if !(0..=REVIEW_DAYS).contains(&age) { return None; }
            Some((d, (u128::from(h.crowded_residents().min(urban))*10_000/u128::from(urban)) as u64))
        }).collect();
        Some((owner, band, (center.to_owned(), burden, crowding)))
    }

    pub(in crate::formal_bootstrap) fn survey_research_sites(&self, owner: &str) -> [bool;3] {
        let day = self.clock.current_day();
        let allocation = &self.org_registry.allocation;
        if self.clock.current_date().year < 1910 || self.political_organization(owner).is_none()
            || allocation.stopped(owner,"housing") { return [false;3]; }
        let Some(book) = self.administrative_market_book() else { return [false;3] };
        let mut groups = BTreeMap::new();
        for (center,node) in &book.nodes {
            if !self.macro_economy.local.get(center).is_some_and(|m| m.civic_upkeep.contains_key(owner)) { continue; }
            let Some((payer,band,(_,_,crowd))) = self.survey_sample(center,day) else { continue };
            if payer != owner { continue; }
            let group = groups.entry((&node.unit,band)).or_insert((0,0,false,0));
            if self.clock.current_date().year>=1941 && self.income_return(owner,center,false).is_some(){group.3+=1;}
            group.0 += 1;
            if !crowd.is_empty() { group.1 += 1; }
            group.2 |= crowd.iter().any(|&(_,n)| n > 0);
        }
        [groups.values().any(|g| g.0 >= 2), groups.values().any(|g| g.1 >= 2 && g.2),groups.values().any(|g|g.3>=2)]
    }

    pub(super) fn compare_local_prices(&self, owner: &str,
        loads: &mut [(String,[i64;5],[i64;4],u128)]) {
        let day = self.clock.current_day();
        if !self.technology_known_by(owner,"cost_of_living_surveys",day-1) { return; }
        let income=self.technology_known_by(owner,income_accounts::TOPIC,day-1);
        let mut returns=BTreeMap::<u8,Vec<(i128,usize)>>::new();
        let mut groups = BTreeMap::<u8, Vec<(u64,usize)>>::new();
        for (i,(center,_,_,weight)) in loads.iter().enumerate() {
            if *weight == 0 { continue; }
            if let Some((payer,band,(_,burden,_))) = self.survey_sample(center,day) {
                if payer!=owner {continue;}
                groups.entry(band).or_default().push((burden,i));
                if income {if let Some(a)=self.income_return(owner,center,false){returns.entry(band).or_default().push((a.priority(),i));}}
            }
        }
        for rows in groups.values_mut() {
            rows.sort_unstable();
            for (&(low,i),&(high,j)) in rows.iter().zip(rows.iter().rev()).take(rows.len()/2) {
                let n = transfer(loads[i].3, loads[j].3, low, high);
                loads[i].3 -= n;
                loads[j].3 += n;
            }
        }
        if income {self.rank_income_returns(&mut returns,loads);}
    }

    // Called before this review overwrites the prior inspection. Group only
    // same-authority catchments of comparable urban share and economic unit.
    pub(super) fn surveyed_crowding(&self, day:i64, due:&[String]) -> BTreeMap<AdminId,u64> {
        let mut result = BTreeMap::new();
        if self.clock.current_date().year < 1920 { return result; }
        let Some(book) = self.administrative_market_book() else { return result };
        let mut groups = BTreeMap::<_,Vec<_>>::new();
        for (center,node) in &book.nodes {
            if !due.contains(&node.unit) { continue; }
            let Some((owner,band,(_,_,crowd))) = self.survey_sample(center,day) else {continue};
            if crowd.is_empty() || !self.technology_known_by(owner,"housing_surveys",day-1) { continue; }
            groups.entry((owner,&node.unit,band)).or_default().push(crowd);
        }
        for rows in groups.into_values().filter(|r| r.len() >= 2) {
            result.extend(rows.into_iter().flatten());
        }
        result
    }
}

#[cfg(test)]
#[test]
fn tech_survey_bounded_comparison_respects_missing_stock() {
    assert_eq!(transfer(1_000, 0, 0, 10_000), 0);
    assert_eq!(transfer(1_000, 500, 0, 10_000), 100);
    assert_eq!(transfer(1_000, 500, 2_500, 2_500), 0);
}
