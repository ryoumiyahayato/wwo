//! Local comparisons are advisory. Paid projects, manual orders and the
//! conversion dispatcher do not consume these projections.
use super::{BTreeMap, InitialWorld};
use crate::{formal_bootstrap::dynamic_crises::IndustryEffects, tech_pm::{catalog, LocalTerms, ProductionMethod}};

// Same three-year comparison window as retrofit_propensity. Existing work
// continues during research. The old line is idle only during installation.
fn net_gain(current:i128, target:i128, study:i128, down:u16, capital:i128) -> i128 {
    let days=(3*365-study).max(0);
    let stopped=days.min(i128::from(down));
    let baseline=current.max(0);
    (days-stopped)*(target-baseline)-stopped*baseline-capital-study*1000
}

impl InitialWorld {
    // Research needs a local outlet and demonstrated input sources for one
    // production shift. A new installation must be serviceable for one day
    // across the financed capacity. Signed conversions never use this check.
    pub(in crate::formal_bootstrap) fn extension_market_ready(&self,
        plant:&crate::formal_enterprise::IndustrialPlant, target:&ProductionMethod, installing:bool) -> bool {
        let industrial = match target.id.as_str() {
            "steelworks.continuous" => true,
            "steelworks.regulated" => {
                let day=self.clock.current_day();
                let Some(operator)=self.retrofit_signer(plant) else {return false};
                if !self.rolling_pair_for_operator(&operator,plant,day)
                    || !self.technology_known_by(&operator,"continuous_rolling",day-2) {return false;}
                true
            }
            "cotton_mill.blended" => false,
            _ => return true,
        };
        let Ok(center)=self.credit_center(plant) else {return false};
        let Some(node)=self.macro_economy.local.get(&center) else {return false};
        let output=&target.primary_output;
        if !node.goods.contains_key(output) {return false;}
        let (sold,open)=self.macro_economy.commissioned_orders(&center,output);
        // Steel requires actual industrial input demand. Retail/export bids
        // alone cannot establish use of rolled material by another works.
        let orders=if industrial {
            (sold+open).min(node.input_orders.get(output).copied().unwrap_or(0.))
        } else {sold+open};
        let Ok(full)=catalog().method(&target.id) else {return false};
        let scale=plant.batch_scale();
        let financed=self.private_credit().sites.get(&plant.organization());
        let lines=financed.map_or(plant.daily_capacity,|s|s.daily_capacity);
        if !(1..=1000).contains(&lines) {return false;}
        let shifts=if installing {lines*i64::from(full.batches_per_day)} else {1};
        if orders*1000. < f64::from(full.outputs_milli[output]/scale)*shifts as f64 {return false;}
        full.inputs_milli.iter().all(|(good,&qty)| {
            let Some(row)=node.goods.get(good) else {return false};
            let need=i128::from(qty.div_ceil(scale))*i128::from(shifts);
            let local=if installing && good!="electricity_service" {row.inventory}
                else {row.inventory.max(row.produced)};
            let held=if good=="electricity_service" {0} else {
                let prepaid=financed.and_then(|s|s.prepaid_materials_milli.get(good)).copied().unwrap_or(0);
                let spent=financed.and_then(|s|s.disposed_materials_milli.get(good)).copied().unwrap_or(0);
                (i128::from(self.enterprises.opening_balance(plant,good))
                    +i128::from(prepaid)-i128::from(spent)).max(0)
            };
            row.input_price().is_finite() && row.input_price()>0.
                && held+(local.max(0.)*1000.).floor() as i128>=need
        })
    }
    pub(in crate::formal_bootstrap) fn local_research_returns(&self, owner:&str, crisis:&IndustryEffects)
        -> Option<BTreeMap<String,i128>> {
        let (plant,current)=self.research_line(owner)?;
        let center=self.credit_center(plant).ok()?;
        let node=self.macro_economy.local.get(&center)?;
        let financed=self.private_credit().sites.get(owner);
        let lines=financed.map_or(plant.daily_capacity,|s|s.daily_capacity);
        if !(1..=1000).contains(&lines) {return None;}
        let base=catalog().method(&plant.recipe).ok()?;
        // The local wage calculation itself reads the original piecework basket.
        if base.inputs_milli.keys().chain(base.outputs_milli.keys()).any(|g|!node.goods.contains_key(g)) {
            return None;
        }
        let options=catalog().site_options(&plant.recipe,lines as u32,plant.batch_scale());
        let active=options.method(current).ok()?;
        let wages=self.macro_economy.pm_wages(&center,&plant.recipe,crisis.wage_bp(plant.district_id));
        let terms=LocalTerms {
            unit_centimes:&|id|node.goods.get(id).map(|g|g.price_centimes),
            hourly_wage_milli:&wages,
            available_electricity_milli:node.goods.get("electricity_service")
                .map_or(0,|g|(g.produced.max(g.inventory)*1000.).floor() as u64),
        };
        let price=|good:&str,buy:bool| {
            let row=node.goods.get(good)?;
            let p=if buy {row.input_price()} else {row.unit_price()};
            (p.is_finite() && p>0.).then_some(p)
        };

        let available=|good:&str| {
            let n=self.enterprises.opening_balance(plant,good);
            let prepaid=financed.and_then(|s|s.prepaid_materials_milli.get(good)).copied().unwrap_or(0);
            let spent=financed.and_then(|s|s.disposed_materials_milli.get(good)).copied().unwrap_or(0);
            let shelf=node.goods.get(good).map_or(0,|g|(g.inventory*1000.).floor() as i64);
            (i128::from(n)+i128::from(prepaid)-i128::from(spent)).max(0)+i128::from(shelf)
        };
        let margin=|m:&ProductionMethod| -> Option<i128> {
            let daily=m.daily_account(&terms).ok()?;
            let batches=f64::from(m.batches_per_day);
            let mut revenue=0.;
            for (good,&qty) in &m.outputs_milli {
                let value=price(good,false)?;
                let (sold,open)=self.macro_economy.commissioned_orders(&center,good);
                // No realized price for production beyond the funded order book.
                revenue+=value*(f64::from(qty)*batches).min((sold+open).max(0.)*1000.);
            }
            if revenue<=0. {return None;}
            let mut inputs=0.;
            for (good,&qty) in &m.inputs_milli {
                inputs+=price(good,true)?*f64::from(qty)*batches;
            }
            Some(revenue.round() as i128-inputs.round() as i128-daily.payroll_milli)
        };
        let baseline=margin(active)?;
        let mut returns=BTreeMap::new();
        for target in options.methods().filter(|m| self.research_conversion(plant,current,m)) {
            let path=self.missing_research(owner,target.required_technologies());
            if path.is_empty() {continue;}
            let study=path.iter().map(|&id|i128::from(self.technologies()[id].research_days)).sum();
            // Scarcity is provisional. Leave the structural prerequisite route
            // available without claiming any profit from absent prices or stock.
            let estimate=||->Option<i128> {
                let future=margin(target)?;
                let mut capital=i128::from(target.retrofit_centimes)*1000;
                for (good,&qty) in &target.equipment_milli {
                    capital+=(price(good,true)?*f64::from(qty)).ceil() as i128;
                    if available(good)<i128::from(qty) {return None;}
                }
                if target.inputs_milli.iter().any(|(g,&qty)|g!="electricity_service"
                    && available(g)<i128::from(qty)*i128::from(target.batches_per_day)
                        +i128::from(target.equipment_milli.get(g).copied().unwrap_or(0))) {return None;}
                Some(net_gain(baseline,future,study,target.retrofit_days,capital))
            };
            // Neutral rank for a missing quote. A shared prerequisite is
            // excluded only when every route has a known negative return.
            let gain=estimate().unwrap_or(0);
            for id in path {
                let best=returns.entry(id.to_owned()).or_insert(gain);
                *best=(*best).max(gain);
            }
        }
        Some(returns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tech_route_net_includes_study_and_lost_shifts() {
        let reference=net_gain(1000,3000,100,10,25000);
        assert_eq!(reference,985*2000-10000-25000-100000);
        assert!(net_gain(1000,3000,150,10,25000)<reference);
        assert!(net_gain(1000,3000,100,30,25000)<reference);
        assert!(net_gain(1000,1000,100,0,0)<0);
    }
}
