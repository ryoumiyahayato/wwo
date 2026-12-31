use serde_json::{Value,json};
use std::io;
#[path="../../strategic-host/src/legacy_variant.rs"] mod legacy_variant;
mod formal_save {use super::*;include!("helpers.inc");}
use formal_save::{invalid,number,typed_int};
const CURRENCY:&str="denomination:formal_simulation_minor_v1";
#[path="../../strategic-host/src/formal_save_binary.rs"]mod binary;

fn main()->io::Result<()>{
 let args:Vec<_>=std::env::args().collect();
 let data=std::fs::read(&args[1])?;
 let raw=data.splitn(2,|b|*b==10).nth(1).ok_or_else(||invalid("no header"))?;
 let v=binary::decode(raw,1024*1024*1024)?;
 let d=&v[3];
 let ks=d.as_object().map(|m|m.keys().collect::<Vec<_>>());
 eprintln!("{:?}",ks);
 let mut out=serde_json::Map::new();
 for k in ["ledger","local_markets","markets","last_arrivals","settled_cargo","enterprises","population"] {
 if let Some(x)=d.get(k){out.insert(k.into(),x.clone());}
 }
 std::fs::write(&args[2],serde_json::to_vec(&out)?)?;
 Ok(())
}
