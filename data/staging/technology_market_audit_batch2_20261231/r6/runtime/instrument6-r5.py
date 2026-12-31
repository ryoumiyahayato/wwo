from pathlib import Path
root=Path(__file__).resolve().parent
obs=root/'candidate-r6/rust/r4observer'
p=obs/'src/formal_bootstrap/opening.rs'
s=p.read_text()
def once(a,b):
 global s
 assert s.count(a)==1,(s.count(a),a)
 s=s.replace(a,b)
once('        world.refresh_transport_technology();\n        world.refresh_administrative_markets();\n        self.open_market_industry(&mut world, saved_ledger)?;', '''        r5stage(&world,"01_initialize")?;
        world.refresh_transport_technology();
        world.refresh_administrative_markets();
        r5stage(&world,"02_open_local")?;
        self.open_market_industry(&mut world, saved_ledger)?;
        r5stage(&world,"03_market_subscription")?;''')
once('            world.macro_economy.open_workshop_stocks(&local, &subscriptions, economic_opening.gates_opening_workshops());\n            world.refresh_administrative_markets();', '''            r5stage(&world,"04_before_workshop")?;
            world.macro_economy.open_workshop_stocks(&local, &subscriptions, economic_opening.gates_opening_workshops());
            r5stage(&world,"05_workshop_revalue")?;
            world.refresh_administrative_markets();''')
once('        self.macro_economy.open_previous_harvest(&inputs, &committed, self.economic_opening.gates_opening_workshops());','''        r5stage(self,"06_before_previous_harvest")?;
        self.macro_economy.open_previous_harvest(&inputs, &committed, self.economic_opening.gates_opening_workshops());
        r5stage(self,"07_previous_harvest")?;''')
once('        self.macro_economy.open_carried_retail_orders(&inputs, &mut self.ledger)?;\n        self.refresh_administrative_markets();','''        r5stage(self,"08_before_carried_orders")?;
        self.macro_economy.open_carried_retail_orders(&inputs, &mut self.ledger)?;
        self.refresh_administrative_markets();
        r5stage(self,"09_carried_orders")?;''')
s+='''
fn r5stage(world:&InitialWorld,tag:&str)->io::Result<()>{
    use serde_json::json;
    let Some(root)=std::env::var_os("WWO_R5_OPENING") else {return Ok(())};
    let root=std::path::PathBuf::from(root);std::fs::create_dir_all(&root)?;
    let macro_rows=world.macro_economy.markets().iter().map(|(u,m)|(u,&m.commodities)).collect::<BTreeMap<_,_>>();
    let local_rows=world.macro_economy.local.iter().map(|(id,n)|(id,json!({"unit":n.unit,"residents":n.residents_served,"goods":n.goods,"producer_cash":n.producer_cash,"household_cash":n.household_cash}))).collect::<BTreeMap<_,_>>();
    let plants=world.industrial_plants().map(|(p,_)|json!({"firm":p.firm(),"site":p.site(),"polity":p.polity,"recipe":p.recipe,"opening":p.initial_materials(),"balance":p.inputs.keys().map(|g|(g,world.enterprises.opening_balance(p,g))).collect::<BTreeMap<_,_>>()})).collect::<Vec<_>>();
    std::fs::write(root.join(format!("{tag}.json")),serde_json::to_vec(&json!({"macro":macro_rows,"local":local_rows,"plants":plants}))?)?;
    if tag=="03_market_subscription" || tag=="09_carried_orders"{
        std::fs::write(root.join(format!("{tag}-ledger.json")),serde_json::to_vec(&world.ledger.snapshot())?)?;
    }
    Ok(())
}
'''
p.write_text(s)
p=obs/'src/formal_macro/local.rs'
s=p.read_text()
once('                for &(input, quantity) in &process.inputs { daily[input] += batches * quantity; }','''                if std::env::var_os("WWO_R5_OPENING").is_some() && batches>0. {r4_event(serde_json::json!({"k":"opening_need","c":center,"u":node.unit,"r":process.recipe,"b":batches,"inputs":process.inputs.iter().map(|(i,q)|(&catalog.commodities[*i].commodity_id,batches*q)).collect::<Vec<_>>(),"outputs":process.outputs.iter().map(|(i,q)|(&catalog.commodities[*i].commodity_id,batches*q)).collect::<Vec<_>>() }));}
                for &(input, quantity) in &process.inputs { daily[input] += batches * quantity; }''')
once('                stock.inventory = rate * days;','''                if std::env::var_os("WWO_R5_OPENING").is_some() {r4_event(serde_json::json!({"k":"opening_revalue","c":center,"u":node.unit,"g":id,"old":stock.inventory,"rate":rate,"days":days,"factor":country.production_factor(good),"new":rate*days}));}
                stock.inventory = rate * days;''')
p.write_text(s)
