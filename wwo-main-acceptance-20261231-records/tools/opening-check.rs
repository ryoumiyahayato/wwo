use std::{error::Error,path::Path};
use serde_json::{json,Value};
use wwo_map_lab::formal_bootstrap::WorldBootstrap;
const FIRM:&str="firm:market_opening_market_center_place_adelaide_oil_press";
fn lookup<'a>(map:&'a Value,key:&str)->Option<&'a Value>{
 map.get(1)?.as_array()?.iter().find(|pair|pair.get(0).and_then(Value::as_str)==Some(key))?.get(1)
}
fn main()->Result<(),Box<dyn Error>>{
 let args=std::env::args_os().collect::<Vec<_>>();
 if args.len()!=2{return Err("Usage: opening-check DATA_ROOT".into())}
 let data=Path::new(&args[1]);
 let boot=WorldBootstrap::load_from(data)?;
 let world=boot.create("british_isles_1900")?;
 let ledger=world.ledger();
 let snapshot=ledger.snapshot();
 let account=ledger.default_account(FIRM).map(|b|b.account_id.to_string());
 let id=format!("market_subscription:{FIRM}");
 let rows=lookup(&snapshot,"transactions").and_then(|v|v.get(1)).and_then(Value::as_array).ok_or("ledger transaction array absent")?;
 let matches=rows.iter().filter(|tx|lookup(tx,"transaction_id").and_then(Value::as_str)==Some(id.as_str()) || lookup(tx,"transaction_id").and_then(Value::as_str).is_some_and(|s|s.starts_with(&format!("market_material:{FIRM}:")))).collect::<Vec<_>>();
 println!("{}",serde_json::to_string_pretty(&json!({"opening":world.opening_source(),"firm":FIRM,"current_opening_default_account":account,
 "current_opening_receipts":matches,"cash_difference_centimes":ledger.cash_difference_centimes().to_string(),
 "old_saved_carried_capital_centimes":3266,"old_saved_carried_coal_purchase_centimes":1787,"method":"Production WorldBootstrap::create, read-only no slot writes"}))?);
 Ok(())
}
