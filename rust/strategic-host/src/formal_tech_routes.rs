//! Local comparisons are advisory. Paid projects, manual orders and the
//! conversion dispatcher do not consume these projections.
use super::{BTreeMap, InitialWorld};
use crate::formal_enterprise::IndustrialPlant;
use crate::{formal_bootstrap::dynamic_crises::IndustryEffects, tech_pm::{catalog, LocalTerms, ProductionMethod}};

// Same three-year comparison window as retrofit_propensity. Existing work
// continues during research. The old line is idle only during installation.
fn net_gain(current:i128, target:i128, study:i128, down:u16, capital:i128) -> i128 {
    let days=(3*365-study).max(0);
    let stopped=days.min(i128::from(down));
    let baseline=current.max(0);
    (days-stopped)*(target-baseline)-stopped*baseline-capital-study*1000
}

// The installed method describes one line. The site option supplies the
// catalogue crew for added batches only. A proposed conversion replaces both.
fn research_margin(method:&ProductionMethod, terms:&LocalTerms<'_>,
    installed:Option<(&IndustrialPlant,i64)>, sale:impl Fn(&str,i64)->Option<f64>,
    cost:impl Fn(&str,f64)->Option<f64>) -> Option<i128> {
    let batches=i64::from(method.batches_per_day);
    let mut revenue=0.;
    let mut inputs=0.;
    let payroll=if let Some((line,cement_offset))=installed {
        let actual=line.method.as_deref()?;
        if actual.id!=method.id || line.shift_capacity()!=batches {return None;}
        for (good,&qty) in &line.outputs {
            let total=line.output_lots(good,qty).total(batches);
            if total>0 {revenue+=sale(good,total)?;}
        }
        for (good,&qty) in &line.inputs {
            let runs=if good=="cement" {(batches-cement_offset).max(0)} else {batches};
            let total=qty.checked_mul(runs)?;
            if good=="electricity_service" && u64::try_from(total).ok()? > terms.available_electricity_milli {
                return None;
            }
            if total>0 {inputs+=cost(good,line.charge_milli(good,total))?;}
        }
        if line.salin_original_staff() {
            line.salin_payroll_milli(method,terms)?
        } else {
            actual.daily_account(terms).ok()?.payroll_milli*i128::from(line.daily_capacity)
        }
    } else {
        let daily=method.daily_account(terms).ok()?;
        for (good,&qty) in &method.outputs_milli {
            revenue+=sale(good,i64::from(qty)*batches)?;
        }
        for (good,&qty) in &method.inputs_milli {
            inputs+=cost(good,f64::from(qty)*batches as f64)?;
        }
        daily.payroll_milli
    };
    // A priced output with no buyers earns zero. Inputs and labor still cost money.
    Some(revenue.round() as i128-inputs.round() as i128-payroll)
}

fn conversion_return(estimate:Option<i128>, target:&ProductionMethod, study:i128,
    sale:impl Fn(&str,i64)->Option<f64>) -> Option<i128> {
    estimate.or_else(|| {
        // Even if the kit is unavailable, the study fee alone bounds the
        // return when every output has a known, empty order book.
        target.outputs_milli.iter().all(|(good,&qty)| sale(good,i64::from(qty))==Some(0.))
            .then_some(-study*1000)
    })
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
        let base=catalog().method(&plant.recipe).ok()?;
        // Both shift substitutions and local wages read the original basket.
        if base.inputs_milli.keys().chain(base.outputs_milli.keys()).any(|g|!node.goods.contains_key(g)) {
            return None;
        }
        let (market,line)=self.industrial_offer_line(plant)?;
        let lines=line.daily_capacity;
        if market!=center || !(1..=1000).contains(&lines) {return None;}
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

        let shelf=|good:&str| node.goods.get(good).map_or(0,|g|i128::from((g.inventory*1000.).floor() as i64));
        let sale=|good:&str,qty:i64| {
            let value=price(good,false)?;
            let (sold,open)=self.macro_economy.commissioned_orders(&center,good);
            let orders=sold+open;
            if !orders.is_finite() || orders<0. {return None;}
            // Before the first clearing, an empty book has no sales history.
            // A separate circuit or one-off order also precludes a zero-sales
            // conclusion, without projecting a one-off sale over three years.
            if orders==0. && (self.macro_economy.last_settlement_hour()==0
                || self.macro_economy.circuit_orders(Some(&line),&center,good)
                    .map_or_else(||self.macro_economy.commissioning_shortfall(&center,good),
                        |(gross,_)|gross)>0.) {return None;}
            Some(value*(qty as f64).min(orders*1000.))
        };
        let cost=|good:&str,qty:f64| {
            let public=price(good,true)?;
            let saving=if good=="crude_petroleum" {
                line.balakhany_cost.map_or(0.,|q|q.saving_milli(qty as i64,public))
            } else {0.};
            Some(public*qty-saving)
        };
        let offset=self.macro_economy.clichy_cement_offset(&line,&center);
        let baseline=research_margin(active,&terms,Some((&line,offset)),sale,cost);
        let mut returns=BTreeMap::new();
        for target in options.methods().filter(|m| self.research_conversion(plant,current,m)) {
            let path=self.missing_research(owner,target.required_technologies());
            if path.is_empty() {continue;}
            let study=path.iter().map(|&id|i128::from(self.technologies()[id].research_days)).sum();
            // Scarcity is provisional. Leave the structural prerequisite route
            // available without claiming any profit from absent prices or stock.
            let estimate=||->Option<i128> {
                let baseline=baseline?;
                let future=research_margin(target,&terms,None,sale,cost)?;
                let mut capital=i128::from(target.retrofit_centimes)*1000;
                // A new kit needs its own purchase. The installed line's net
                // material balance can cover operating inputs only.
                for (good,&qty) in &target.equipment_milli {
                    capital+=(price(good,true)?*f64::from(qty)).ceil() as i128;
                    if shelf(good)<i128::from(qty) {return None;}
                }
                if target.inputs_milli.iter().any(|(g,&qty)|g!="electricity_service"
                    && shelf(g)+i128::from(line.remaining_material_milli(g))<i128::from(qty)*i128::from(target.batches_per_day)
                        +i128::from(target.equipment_milli.get(g).copied().unwrap_or(0))) {return None;}
                Some(net_gain(baseline,future,study,target.retrofit_days,capital))
            };
            // Keep each estimate with the method whose missing studies it priced.
            if let Some(gain)=conversion_return(estimate(),target,study,sale) {
                returns.insert(target.id.clone(),gain);
            }
        }
        Some(returns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tech_route_installed_and_added_stills_keep_separate_yields_and_crews() {
        let mut base:IndustrialPlant=serde_json::from_value(serde_json::json!({
            "key":"test","name":"","site_name":"","polity":"","district":"","district_id":1,
            "labor_pool":"","recipe":"oil_refinery","source":"","daily_capacity":1,
            "workers_per_batch":0,"crew_from_unclassified":0,"inputs":{},"outputs":{},"opening_stock_milli":{}
        })).unwrap();
        base.branobel_original=true;
        base.black_town_crew=true;
        let state=crate::tech_pm::FacilityPmState::from_legacy(catalog(),&base.site(),&base.recipe).unwrap();
        let mut line=crate::formal_enterprise::Line::project(&base,&state).unwrap();
        let terms=LocalTerms {unit_centimes:&|_|Some(1),hourly_wage_milli:&|_,_|Some(1),
            available_electricity_milli:0};
        let sale=|_:&str,n:i64|Some(10.*n as f64);
        let cost=|_:&str,n:f64|Some(n);
        let first=3175_i128*10-10500-34*8;
        let added=(5200_i128+500)*10-10500-900*8;
        let active=catalog().method(&base.recipe).unwrap();
        assert_eq!(research_margin(active,&terms,Some((&line,0)),sale,cost),Some(first));
        line.daily_capacity=2;
        line.outputs=active.outputs_milli.iter().map(|(g,&q)|(g.clone(),i64::from(q))).collect();
        let options=catalog().site_options(&base.recipe,2,1);
        let full=options.method(&base.recipe).unwrap();
        assert_eq!(research_margin(full,&terms,Some((&line,0)),sale,cost),Some(first+added));
        assert_eq!(research_margin(full,&terms,None,sale,cost),Some(2*added));
        assert_eq!(research_margin(full,&terms,None,sale,|_,_|None),None);
    }

    #[test]
    fn tech_route_zero_orders_are_distinct_from_missing_quotes_and_stock() {
        let target=catalog().method("oil_refinery").unwrap();
        let terms=LocalTerms {unit_centimes:&|_|Some(1),hourly_wage_milli:&|_,_|Some(1),
            available_electricity_milli:0};
        let cost=|_:&str,n:f64|Some(n);
        let empty=|_:&str,_:i64|Some(0.);
        let unknown=|_:&str,_:i64|None;
        let joint=|good:&str,n:i64|Some(if good=="kerosene" {0.} else {100.*n as f64});
        // At zero sales the old margin was None, neutralizing the entire loss.
        let margin=research_margin(target,&terms,None,empty,cost);
        assert_eq!(margin,Some(-10500-900*8));
        assert_eq!(research_margin(target,&terms,None,unknown,cost),None);
        assert_eq!(research_margin(target,&terms,None,joint,cost),Some(500*100-10500-900*8));
        let loss=net_gain(0,margin.unwrap(),30,0,0);
        assert!(loss<0);
        assert_eq!(conversion_return(Some(loss),target,30,empty),Some(loss));
        assert_eq!(conversion_return(None,target,30,empty),Some(-30_000));
        assert_eq!(conversion_return(None,target,30,unknown),None);
        assert_eq!(conversion_return(None,target,30,joint),None);
        assert_eq!(conversion_return(Some(100),target,30,joint),Some(100));
    }

    #[test]
    fn tech_route_installed_half_batch_uses_its_own_inputs_and_payroll() {
        let data:serde_json::Value=serde_json::from_str(include_str!(
            "../../../data/world_map/historical/industrial_assam_v34.json")).unwrap();
        let mut site=data["sites"][0].clone();
        site["district_id"]=4429.into();
        site["workers_per_batch"]=0.into();
        site["crew_from_unclassified"]=0.into();
        site["inputs"]=serde_json::json!({});
        site["outputs"]=serde_json::json!({});
        let base:IndustrialPlant=serde_json::from_value(site).unwrap();
        let state=crate::tech_pm::FacilityPmState::from_legacy(catalog(),&base.site(),&base.recipe).unwrap();
        let line=crate::formal_enterprise::Line::project(&base,&state).unwrap();
        let active=catalog().method(&base.recipe).unwrap();
        let terms=LocalTerms {unit_centimes:&|_|Some(1),hourly_wage_milli:&|_,_|Some(1),
            available_electricity_milli:0};
        let lamp=5000_i128*45*80/(100*92);
        assert_eq!(research_margin(active,&terms,Some((&line,0)),
            |good,n|(good=="kerosene").then_some(10.*n as f64),|_,n|Some(n)),
            Some(lamp*10-5000-250-450*8));
    }

    #[test]
    fn tech_route_net_includes_study_and_lost_shifts() {
        let reference=net_gain(1000,3000,100,10,25000);
        assert_eq!(reference,985*2000-10000-25000-100000);
        assert!(net_gain(1000,3000,150,10,25000)<reference);
        assert!(net_gain(1000,3000,100,30,25000)<reference);
        assert!(net_gain(1000,1000,100,0,0)<0);
    }
}
