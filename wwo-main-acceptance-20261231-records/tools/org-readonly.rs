use std::{error::Error, path::Path};
use serde_json::{json, Value};
use wwo_map_lab::{formal_bootstrap::{WorldBootstrap, market_party::OrgId}, formal_save::read_native_game_slot};

fn lookup<'a>(map: &'a Value, name: &str) -> Option<&'a Value> {
    map.get(1)?.as_array()?.iter().find(|pair| pair.get(0).and_then(Value::as_str)==Some(name))?.get(1)
}
fn stable_transaction(tx: &Value) -> Value {
    let string = |k: &str| lookup(tx,k).and_then(Value::as_str);
    let int = |k: &str| lookup(tx,k).and_then(|v|v.get(1)).and_then(Value::as_str);
    json!({"id":string("transaction_id"),"from":string("from_account_id"),"to":string("to_account_id"),
        "amount_centimes":int("amount"),"minute":int("effective_minute"),"kind":string("kind"),
        "reference":string("reference_id"),"denomination":string("denomination")})
}
fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len()!=3 { return Err("Usage: audit DATA_DIRECTORY SAVE_COPY".into()); }
    let data=Path::new(&args[1]);
    let slot=Path::new(&args[2]);
    let boot=WorldBootstrap::load_from(data)?;
    let world=read_native_game_slot(slot,&boot)?;
    let id=OrgId::new("organization:opening_london_association")?;
    let actor=&world.player().id;
    let balance=world.balance();
    let fund=world.organization_fund(id.as_str());
    let actor_account=balance.as_ref().map(|x|x.account_id);
    let fund_account=fund.as_ref().map(|x|x.account_id);
    let ledger=world.ledger();
    let ledger_snapshot=ledger.snapshot();
    let mut postings=Vec::new();
    if let Some(rows)=lookup(&ledger_snapshot,"transactions").and_then(|v|v.get(1)).and_then(Value::as_array) {
        for tx in rows {
            let from=lookup(tx,"from_account_id").and_then(Value::as_str);
            let to=lookup(tx,"to_account_id").and_then(Value::as_str);
            let reference=lookup(tx,"reference_id").and_then(Value::as_str).unwrap_or("");
            if fund_account.is_some_and(|id|from==Some(id)||to==Some(id))
                || actor_account.is_some_and(|a|(from==Some(a)||to==Some(a))&&reference.contains(id.as_str())) {
                postings.push(stable_transaction(tx));
            }
        }
    } else { return Err("Production ledger did not expose expected transaction array".into()); }
    let statement=world.council_statement(&id).map(|s|format!("{s:?}")).unwrap_or_else(|e|format!("Denied: {e}"));
    println!("{}",serde_json::to_string_pretty(&json!({
        "data":data, "slot":slot, "clock":world.clock().snapshot(), "player":actor, "organization":id.as_str(),
        "name":world.council_name(&id), "member":world.council_member(&id,actor),
        "participation":world.participation(&id,actor), "role":world.council_role(&id),
        "access":world.council_access(&id), "council_totals":world.council_totals(),
        "motion_82":world.organization_motions(&id).iter().find(|m| m.number==82),
        "motion_412":world.organization_motions(&id).iter().find(|m| m.number==412),
        "agreements":world.my_council_agreements(&id),
        "player_balance":balance,"fund_balance":fund,"fund_statement":statement,
        "actual_ledger_postings":postings,
        "cash_difference_centimes":ledger.cash_difference_centimes().to_string(),
        "read_only":true
    }))?);
    Ok(())
}
