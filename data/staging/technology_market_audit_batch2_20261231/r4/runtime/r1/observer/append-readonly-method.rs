
impl InitialWorld {
 pub fn r1_readonly(&self) -> serde_json::Value {
 use serde_json::json;
 let mut rows=Vec::new();
 for(p,total) in self.industrial_plants(){
 let firm=p.firm(); let org=p.organization();
 let op = self.industrial_shift_principal(p).map(|(a,b)| (a,b));
 let days=self.clock.current_day();
 let method=p.method.as_deref();
 let required=method.map(|m|m.required_technologies().map(|t| (t,self.site_pm_known_on(&org,&p.polity,&p.recipe,t,days))).collect::<std::collections::BTreeMap<_,_>>());
 let legacy_all=self.technologies().keys().filter(|id|self.technology_known_by(&org,id,days)).collect::<Vec<_>>();
 let holders=method.map(|m|m.required_technologies().map(|t| (t,serde_json::json!({
 "legacy_org":self.technology_known_by(&org,t,days),"legacy_state":self.technology_known_by(&format!("state:{}",p.polity),t,days),
 "exchange":self.exchange_verified_on(&org,t,days),"local_blueprint":self.live_technology_v2().blueprints().knowledge_eligibility(&org,&p.polity,t).ok()
 }))).collect::<std::collections::BTreeMap<_,_>>());
 let cash=self.ledger.default_account(&firm).map(|a|a.available);
 let materials=p.inputs.keys().map(|g|(g.clone(), self.enterprises.opening_balance(p,g))).collect::<std::collections::BTreeMap<_,_>>();
 let batch=self.enterprises.industry_daily_batches.get(&firm).copied().unwrap_or(0);
 let site_market=self.macro_economy.markets().get(&p.polity);
 let market=p.outputs.keys().filter_map(|g|Some((g.clone(),site_market?.commodities.get(g)?.inventory))).collect::<std::collections::BTreeMap<_,_>>();
 rows.push(json!({"site":p.site(),"site_name":p.site_name,"org":org,"operating_principal":op,"polity":p.polity,"recipe":p.recipe,"method":method.map(|m|m.id.as_str()),"gate":required,"holders":holders,"legacy_all":legacy_all,"year":method.map(|m|m.available_from),"batch_scale":p.batch_scale(),"cum_batches":total,"last_batches":batch,"installed_inputs":p.inputs,"installed_outputs":p.outputs,"input_balance_milli":materials,"polity_stock_units":market,"cash":cash,"stop":self.stopped_plant_attributions().get(&firm)}));
 }
 let macro_rows=self.macro_economy.markets().iter().map(|(id,m)| (id, &m.commodities)).collect::<std::collections::BTreeMap<_,_>>();
 let ships=self.macro_economy.shipments().iter().chain(self.macro_economy.last_arrivals()).map(|r|json!({"origin":r.origin,"destination":r.destination,"good":r.commodity,"units":r.units})).collect::<Vec<_>>();
 json!({"macro":macro_rows,"shipments_and_latest_arrivals":ships,"day":self.clock.current_day(),"date":format!("{:?}",self.clock.current_date()),"rows":rows})
 }
}
