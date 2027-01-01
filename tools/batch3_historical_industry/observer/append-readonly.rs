impl InitialWorld {
    pub fn b3_industry_readonly(&self) -> std::io::Result<serde_json::Value> {
        use serde_json::json;
        let mut rows = Vec::new(); let mut equipment_owners=Vec::new();
        let debug = self.market_debug_snapshot(None)?;
        let day = self.clock.current_day();
        let paris_key = "market:center:place:paris";
        for (p,total) in self.industrial_plants() {
            let firm=p.firm(); let site=p.site(); let org=p.organization();
            let national=&self.macro_economy.markets()[&p.polity].id;
            let center=self.administrative_market_book().and_then(|b|b.plant_market(p,national));
            let reserves:[(&str,i64);2]=["machinery","railway_equipment"].map(|g|(g,self.enterprises.opening_balance(p,g)));
            let selected:std::collections::BTreeMap<_,_>=reserves.into_iter().filter(|(g,_)|p.inputs.contains_key(*g)).collect();
            if !selected.is_empty(){equipment_owners.push(json!({"site":site,"center":center,"recipe":p.recipe,"reserve_milli":selected}));}
            if !matches!(p.recipe.as_str(),"oil_refinery"|"thermal_power"|"machine_works"|"railway_works") &&
               !(center==Some(paris_key) && p.inputs.contains_key("electricity_service")) {continue;}
            let operator=self.industrial_shift_principal(p);
            let method=p.method.as_ref();
            let installed=method.is_some_and(|m|self.installed_industrial_operation(&firm,&site,&m.id));
            let paid_reserve=p.inputs.keys().map(|g|(g.clone(),self.enterprises.opening_balance(p,g)))
                .collect::<std::collections::BTreeMap<_,_>>();
            let active=self.enterprises.industry_daily_batches.get(&firm).copied().unwrap_or(0);
            rows.push(json!({"site":site,"firm":firm,"identity":org,"operating_principal":operator,
                "center":center,"polity":p.polity,"recipe":p.recipe,"method":method.map(|m|&m.id),"installed":installed,
                "input_bill_milli":p.inputs,"output_bill_milli":p.outputs,"reserve_milli":paid_reserve,
                "daily_batches":active,"lifetime_batches":total,"workers_per_lot":p.workers_per_batch,"hours_per_shift":p.shift_hours(),
                "cash":self.ledger.default_account(&firm).map(|a|a.available),
                "owns_generator_knowledge":self.technology_known_by(&org,"electric_generators",day),
                "owns_cracking_knowledge":self.technology_known_by(&org,"refinery_cracking",day),
                "stop":self.stopped_plant_attributions().get(&firm)}));
        }
        let mut france=Vec::new();
        if let Some(book)=self.administrative_market_book() {for (id,market) in &self.macro_economy.local {
            if !book.nodes.get(id).is_some_and(|node|node.unit=="country_fra"){continue;}
            let g=&market.goods["electricity_service"];
            france.push(json!({"center":id,"inventory":g.inventory,"produced":g.produced,
                    "consumed":g.consumed,"unmet":g.unmet,"price_centimes":g.price_centimes}));
        }}
        let base=crate::tech_pm::catalog().method("oil_refinery")?;
        let advanced=crate::tech_pm::catalog().method("oil_refinery.cracking")?;
        let now=crate::formal_clock::GameClock::default();let mut future=now;
        future.advance_minutes(14*366*1440)?;
        let assumptions=json!({"now_all_knowledge_base":base.unlocked(now,|_|true),
            "now_all_knowledge_cracking":advanced.unlocked(now,|_|true),
            "later_only_distillation_cracking":advanced.unlocked(future,|id|id=="petroleum_distillation"),
            "later_all_knowledge_cracking":advanced.unlocked(future,|_|true),
            "eligibility_only_never_an_installation":true});
        let mut equipment=Vec::new();
        for (polity,m) in self.macro_economy.markets() { for good in ["machinery","railway_equipment"] {
            let g=&m.commodities[good];
            equipment.push(json!({"polity":polity,"good":good,"inventory":g.inventory,"produced":g.produced,
                "consumed":g.consumed,"imports":g.imports,"exports":g.exports,"price_centimes":g.price_centimes}));
        }}
        let arrivals=self.macro_economy.last_arrivals().iter().filter(|s|matches!(s.commodity.as_str(),"machinery"|"railway_equipment"))
            .map(|s|json!({"origin":s.origin,"destination":s.destination,"good":s.commodity,"units":s.units}))
            .collect::<Vec<_>>();
        Ok(json!({"day":day,"equipment_input_owners":equipment_owners,"equipment_markets":equipment,"latest_equipment_arrivals":arrivals,"basis":self.economic_opening,"registered_count":self.industrial_plants().count(),
            "cash_difference_centimes":self.ledger.cash_difference_centimes(),
            "credit_difference_centimes":debug.credit_reconciliation_difference,
            "firms":rows,"france_local_power":france,"refinery_gate_controls":assumptions,
            "street_subscriber_reading":null,"street_delivery_note":"No sector/consumer meter in this revision. Center use is not a named subscriber receipt."}))
    }
}
