#![allow(dead_code)]
use serde_json::{Value,json}; use std::{io,collections::BTreeMap};
mod legacy_variant; mod formal_save{use super::*;include!("helpers.inc");}
use formal_save::{invalid,number,typed_int,integer};
const CURRENCY:&str="denomination:formal_simulation_minor_v1";
#[path="formal_save_binary.rs"] mod binary;
fn field<'a>(map:&'a Value,key:&str)->io::Result<&'a Value>{map.get(1).and_then(Value::as_array).and_then(|rows|rows.iter().find(|row|row[0].as_str()==Some(key))).map(|row|&row[1]).ok_or_else(||invalid(format!("missing {key}")))}
fn main()->io::Result<()>{let path=std::env::args().nth(1).ok_or_else(||invalid("provide synthetic native WWOB path"))?;let raw=std::fs::read(path)?;let payload=raw.splitn(2,|b|*b==10).nth(1).ok_or_else(||invalid("no header"))?;let v=binary::decode(payload,1024*1024*1024)?;
 let l=&v[3]["ledger"];let tx=&l["transactions"];let transactions=tx.get(1).or_else(||tx.get("1")).or_else(||tx.get("replace").and_then(|r|r.get(1))).and_then(Value::as_array).ok_or_else(||invalid("transactions not full replacement delta"))?;
 let selected:BTreeMap<String,String>=["tata_empress_mills","standard_oil_nj","basf","bayer","branobel"].into_iter().map(|s|(format!("account:{s}"),format!("firm:{s}"))).collect();
 let mut rows=vec![];for r in transactions {let from=field(r,"from_account_id")?.as_str().unwrap();let to=field(r,"to_account_id")?.as_str().unwrap();if selected.contains_key(from)||selected.contains_key(to){rows.push(json!({"id":field(r,"transaction_id")?,"from":from,"to":to,"amount_centimes":integer(field(r,"amount")?)?,"minute":integer(field(r,"effective_minute")?)?,"kind":field(r,"kind")?,"reference":field(r,"reference_id")?,"denomination":field(r,"denomination")?}));}}
 println!("{}",serde_json::to_string_pretty(&json!({"observed_accounts":selected,"all_posting_count":transactions.len(),"selected_postings":rows}))?);Ok(())}
