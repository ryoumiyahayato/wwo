"""Generate no-dependency Rust harness using Git object bodies, not reimplemented equations."""
from pathlib import Path
from subprocess import check_output
import hashlib,json,re,sys
repo,rev,dest=sys.argv[1:]
root="rust/strategic-host/src/"
def source(p):
    return check_output(["git","-C",repo,"show",f"{rev}:{root}{p}"],text=True)
def block(s, marker):
    i=s.index(marker); k=s.index("{",i); n=1; j=k+1
    while n:
        n+=(s[j]=="{")-(s[j]=="}");j+=1
    return s[i:j]
def lines(s, markers):
    return "\n".join(block(s,m) for m in markers)
def strip_attributes(s):
    # This test compiles without serde; enum & structs otherwise verbatim.
    return re.sub(r"(?m)^\s*#\[serde\([^\n]*\)\]\n","\n",s)
def track(name,s):
    print(f"{rev} {name} {hashlib.sha256(s.encode()).hexdigest()}")
    return s
local=source("formal_macro/local.rs")
mp=source("formal_enterprise/market_production.rs")
macro=source("formal_macro.rs")
oil=source("formal_macro/local/shanghai_oil.rs")
settle=source("formal_macro/settlement.rs")
catalog=json.loads(check_output(["git","-C",repo,"show",rev+":data/alpha/commodity_market_1900.json"],text=True))
recipe=next(r for r in next(v for v in catalog.values() if isinstance(v,list) and any(isinstance(x,dict) and x.get("recipe_id")=="soap_works" and "inputs" in x for x in v)) if r.get("recipe_id")=="soap_works")
goods={x["commodity_id"]:x for x in catalog["commodities"]}
keys=[x["commodity_id"] for x in recipe["inputs"]+recipe["outputs"]]+["sugar","machinery","freight_service"]
RUSTFLOAT=lambda f: str(float(f))
gencat=",".join(f'Commodity{{ commodity_id: "{g}".into(), target_stock_days: {RUSTFLOAT(goods[g]["target_stock_days"])} }}' for g in keys)
gen=lambda seq:",".join(f'({keys.index(q["commodity_id"])},{RUSTFLOAT(q["units"])})' for q in seq)
genrecipe=f'Process{{recipe:Some("soap_works"),inputs:vec![{gen(recipe["inputs"])}],outputs:vec![{gen(recipe["outputs"])}],hours:{RUSTFLOAT(recipe["workers_per_batch"]*8)}}}'
has_credit="struct ShiftShelfReceipt" in local
has_alloc="fn funded_export_turnover(" in local
receipt=""
if has_credit:
    receipt="#[derive(Clone,Copy)]\n"+block(local,"struct ShiftShelfReceipt")+"\n"+lines(local,["impl From<ShiftShelfReceipt>","impl TryFrom<[f64; 4]> for ShiftShelfReceipt"])
    track("receipt",receipt)
structs=strip_attributes(lines(macro,["struct MaterialOrder","pub struct CommodityState"]))+"\n"+block(local,"pub(super) struct Process")
structs=structs.replace("pub(super) ","").replace("pub(crate) ","")
# Preserve actual fields; restore only serde-independent derives.
structs=structs.replace("struct MaterialOrder","#[derive(Default)]\nstruct MaterialOrder").replace("pub struct CommodityState","#[derive(Copy, Clone, Debug, Default)]\npub struct CommodityState")
enum="#[derive(Default)]\n"+strip_attributes(block(settle,"pub enum SettlementMode"))
local_methods=lines(local,["fn visible_paid_rate(","pub(crate) fn paid_order_rate(","pub(crate) fn funded_household_orders(","pub(super) fn workshop_exports(","pub(crate) fn funded_daily_orders(","fn reserve_upstream_orders("]+(["pub(super) fn funded_export_turnover("] if has_alloc else [])+(["pub(super) fn shift_shelf_credit("] if has_credit else []))
local_methods+=lines(oil,["pub(crate) fn opening_oil_tonnes(","pub(crate) fn bulk_inventory("])
economy_methods=lines(mp, ["pub(crate) fn commissioned_orders(","pub(crate) fn commodity_orders(","pub(crate) fn domestic_supply_shortfall(","pub(crate) fn committed_output(","pub(crate) fn commissioning_shortfall(","pub(crate) fn lots_for_shortfall("])
economy_methods+=lines(macro,["pub(crate) fn target_stock_days(","fn release_stock("])
# paid_carriage_units is irrelevant to tested goods; its real first branch returns 0.
test_paid=block(mp,"fn paid_carriage_units(")
assert "if good != CARRIAGE { return 0.; }" in test_paid
economy_methods+='fn paid_carriage_units(&self,_:&str,good:&str)->f64{ assert_ne!(good,CARRIAGE); 0. }'
produce=block(local,"fn produce(")
i=produce.index("        let goods = &catalog.commodities;")
# Exact prefix through requirements.collect() from actual produce body.
q=produce.index("            .collect();",i)+len("            .collect();")
prefix=produce[i:q]
# country not used by this prefix; preserve lookup with dummy country field.
local_methods+="fn produce_requirements(&mut self,catalog:&MarketInputs,household:&[f64],rows:&mut [CommodityState])->Vec<f64>{\n"+prefix+"\nrequirements\n}"
track("local-methods-and-produce-prefix",local_methods)
track("economy-methods",economy_methods)
for f in ["public","payer"]: pass
# Actual price implementation, not copied math.
prices=lines(macro,["pub(crate) fn unit_price(","pub(crate) fn price_ticks(","pub(crate) fn input_price(","pub(crate) fn set_price("])
track("prices",prices)
common='''#![allow(dead_code,unused_variables,unused_mut)]
use std::{collections::{BTreeMap,BTreeSet},borrow::Cow};
const PRICE_SCALE:i64=1000000;
const QUANTITY_EPSILON:f64=1e-9;
const CARRIAGE:&str="freight_service";
const MINUTES_PER_DAY:i64=1440;
const SUGAR_REFINERY:&str="sugar_refinery";
const SUGAR_CROP_TONNES:f64=1.;
STRUCTS
RECEIPT
impl CommodityState {PRICES}
#[derive(Clone)] struct Commodity {commodity_id:String,target_stock_days:f64}
struct MarketInputs {commodities:Vec<Commodity>,indexes:BTreeMap<String,usize>,separate_power_circuits:bool,industry_ore_origin:bool,countries:BTreeMap<String,()>}
#[derive(Default)] struct Room {planned:Option<(f64,f64,Vec<(usize,f64)>)>}
struct Runs {room:Option<Box<Room>>}
mod resources {pub(super) struct ResourceDay;impl ResourceDay{pub(super) fn sugar_crop_capacity(&self,_:f64)->f64{unreachable!("sugar not in component recipe")}}}
#[derive(Default)]struct OilLot;
impl OilLot {fn kg(&self)->f64{unreachable!("oil not in fixture")}fn dispatch(&mut self,_:f64)->f64{unreachable!("oil not in fixture")}}
mod susu {pub(super) fn dedicated(_:Option<&()>)->bool{unreachable!("dedicated oil not in fixture")}}
#[derive(Default)]struct Ore;
impl Ore {fn ore_issue(&mut self,_:i64,_:f64,_:f64)->Option<()>{unreachable!("ore not in fixture")}fn ore_draw(&mut self,_:f64){unreachable!("ore not in fixture")}}
#[derive(Default)]struct LocalMarket{
 unit:String,
 goods:BTreeMap<String,CommodityState>,
 input_orders:BTreeMap<String,f64>,material_turnover:BTreeMap<String,f64>,
 export_bids:BTreeMap<String,f64>,net_restock:BTreeSet<String>,
 paid_orders:BTreeMap<String,[f64;2]>,funded_household:BTreeMap<String,[f64;2]>,
 producer_cash:f64,workshop_hourly_wages:BTreeMap<String,f64>,workshop_runs:Option<Runs>,
 shanghai_oil:Option<OilLot>,susu:Option<OilLot>,short_legs:Ore,private_exports:BTreeMap<String,f64>,
 EXTRA_FIELDS
}
impl OilLot{fn issue(&mut self,_:f64)->f64{unreachable!("susu not in fixture")}}
impl LocalMarket{LOCAL}
pub struct ReliefContract {payer:String}
struct Party {account:String}
pub struct Agreement{buyer:Party}
ENUM
struct Ledger;
impl Ledger{fn market_account_id(s:&str)->String{s.into()}}
impl SettlementMode{SETTLE}
struct TradeCarriage{settlement:SettlementMode,stock_markets:Option<()>,centers:Option<()>,kryvyi:Option<Box<()>>}
struct Shipment{units:f64,commodity:String,origin:String,carriage:Option<TradeCarriage>}
impl Shipment{SHIPMODE}
#[derive(Default)]struct Market{commodities:BTreeMap<String,CommodityState>}
struct MacroEconomy {
 local:BTreeMap<String,LocalMarket>,inputs:MarketInputs,
 industrial_orders:BTreeMap<String,BTreeMap<String,MaterialOrder>>,
 industrial_output_milli:BTreeMap<String,BTreeMap<String,i64>>,
 markets:BTreeMap<String,Market>,shipments:BTreeMap<u64,Shipment>,next_shipment:u64,stock_revision:u64,
}
impl MacroEconomy {
 fn insert_shipment(&mut self,k:u64,s:Shipment){assert!(self.shipments.insert(k,s).is_none());}
 ECONOMY
}
BUFFER
fn economy()->(MacroEconomy,Process){
 let commodities=vec![CATA];
 let indexes=commodities.iter().enumerate().map(|(i,g)|(g.commodity_id.clone(),i)).collect();
 let inputs=MarketInputs{commodities,indexes,separate_power_circuits:false,industry_ore_origin:false,countries:BTreeMap::from([("unit".into(),())])};
 let mut l=LocalMarket{unit:"unit".into(), ..Default::default()};
 for g in &inputs.commodities {let mut s=CommodityState::default();s.set_price(10.);l.goods.insert(g.commodity_id.clone(),s);}
 let market=Market{commodities:l.goods.clone()};
 (MacroEconomy{local:BTreeMap::from([("x".into(),l)]),inputs,industrial_orders:Default::default(),industrial_output_milli:Default::default(),markets:BTreeMap::from([("unit".into(),market)]),shipments:Default::default(),next_shipment:0,stock_revision:0},RECIPE)
}
fn close(name:&str,actual:f64,expected:f64,errors:&mut Vec<String>){
 let ok=(actual-expected).abs()<1.e-8;
 println!("{}\t{}\t{}\t{}",if ok{"PASS"}else{"FAIL"},name,actual,expected);
 if !ok{errors.push(name.into());}
}
fn main(){
 let mut errors=vec![];
 let chem="industrial_chemicals";
 for (tag,shelf,hrs,cash,old,committed,expected,visible) in [
 ("empty",0.,1.,1e6,0.,0,10.,10.),
 ("partial",6.,1.,1e6,0.,0,4.,4.),
 ("commit4",6.,1.,1e6,0.,4000,0.,4.),
 ("covered10",10.,1.,1e6,0.,0,0.,0.),
 ("covered12",12.,1.,1e6,0.,0,0.,0.),
 ("no-hours",6.,0.,1e6,0.,0,0.,0.),
 ("no-money",6.,1.,0.,0.,0,0.,0.),
 ("existing8",6.,1.,1e6,8.,0,4.,8.),
 ("existing12",6.,1.,1e6,12.,0,6.,12.),
 ]{
 let (mut e,recipe)=economy();
 let n=e.local.get_mut("x").unwrap();
 n.funded_household.insert("soap".into(),[0.,recipe.outputs[0].1*20.]);
 n.producer_cash=cash;
 if old>0.{n.input_orders.insert(chem.into(),old);}
 n.goods.get_mut("soap").unwrap().set_price(1000.);
 n.goods.get_mut(chem).unwrap().inventory=shelf;
 let rows=e.inputs.commodities.iter().map(|g|n.goods[&g.commodity_id]).collect::<Vec<_>>();
 n.reserve_upstream_orders(&e.inputs,std::slice::from_ref(&recipe),&BTreeMap::new(),&rows,&resources::ResourceDay,20.*recipe.hours*hrs);
 close(&format!("{}: visible",tag),n.funded_daily_orders(chem),visible,&mut errors);
 close(&format!("{}: shelf",tag),n.goods[chem].inventory,shelf,&mut errors);
 close(&format!("{}: cash",tag),n.producer_cash,cash,&mut errors);
 e.industrial_output_milli.entry("x".into()).or_default().insert(chem.into(),committed);
 close(&format!("{}: commission",tag),e.commissioning_shortfall("x",chem),expected,&mut errors);
 close(&format!("{}: domestic",tag),e.domestic_supply_shortfall("x",chem),expected,&mut errors);
 if tag=="partial" {
   // Buy/receive four elsewhere: this test updates the actual modeled shelf,
   // not an invoice or transport operation.
   e.local.get_mut("x").unwrap().goods.get_mut(chem).unwrap().inventory+=4.;
   close("arrived-four: commission",e.commissioning_shortfall("x",chem),0.,&mut errors);
 }
 }
 RECEIPT_TEST
 let (mut e,_)=economy();
 let g="sugar";
 let n=e.local.get_mut("x").unwrap();n.goods.get_mut(g).unwrap().inventory=12.;
 e.markets.get_mut("unit").unwrap().commodities.get_mut(g).unwrap().inventory=12.;
 for (tag,units,mode,expect) in [
 ("direct",2.5,SettlementMode::DirectAllocation,0.),
 ("reference",1.25,SettlementMode::InternalReference(Box::new(Agreement{buyer:Party{account:"buyer".into()}})),1.25),
 ("relief",2.,SettlementMode::Relief(Box::new(ReliefContract{payer:"treasury".into()})),3.25),
 ("public",0.75,SettlementMode::OpenMarket,4.),
 ]{
 close(&format!("{}: payer present",tag),mode.payer("destination").is_some() as u8 as f64,if tag=="direct"{0.}else{1.},&mut errors);
 e.release_stock("x",Shipment{units,commodity:g.into(),origin:"unit".into(),carriage:Some(TradeCarriage{settlement:mode,stock_markets:None,centers:None,kryvyi:None})},1);
 close(&format!("{}: funded",tag),e.commodity_orders("x",g).0,expect,&mut errors);
 }
 close("physical exports",e.local["x"].goods[g].exports,6.5,&mut errors);
 close("physical shelf",e.local["x"].goods[g].inventory,5.5,&mut errors);
 close("country shelf",e.markets["unit"].commodities[g].inventory,5.5,&mut errors);
 close("cargo count",e.shipments.len() as f64,4.,&mut errors);
 let n=e.local.get_mut("x").unwrap();
 let mut rows=e.inputs.commodities.iter().map(|g| n.goods[&g.commodity_id]).collect::<Vec<_>>();
 let household=vec![0.;rows.len()];
 let req=n.produce_requirements(&e.inputs,&household,&mut rows);
 let s=e.inputs.indexes[g];
 close("workshop paid requirements",req[s],4.,&mut errors);
 close("physical export turnover reset in working rows",rows[s].exports,0.,&mut errors);
 ALLOC_TEST
 println!("FAILURES {:?}",errors);
 if !errors.is_empty(){std::process::exit(1);}
}
'''
extra_fields=("upstream_shelf_credit:BTreeMap<String,ShiftShelfReceipt>," if has_credit else "")+("allocated_exports:BTreeMap<String,f64>," if has_alloc else "")
receipt_test="""let receipt=ShiftShelfReceipt::try_from([10.,6.,4.,6.]).unwrap();
 close("receipt credit",receipt.credit,6.,&mut errors);
 close("altered receipt rejected",ShiftShelfReceipt::try_from([10.,6.,4.,600000.]).is_err() as u8 as f64,1.,&mut errors);""" if has_credit else 'println!("N/A: baseline has no shelf receipt");'
alloc_test='close("private allocations reset",n.allocated_exports.len() as f64,0.,&mut errors);' if has_alloc else ''
settle_methods=lines(settle,["pub(super) fn public(","pub(crate) fn payer("])
shipmode=block(settle,"pub fn settlement(")
buffer=lines(mp,["pub(super) fn weekly_restock(","pub(super) fn industrial_buffer("])
parts=dict(STRUCTS=structs,RECEIPT=receipt,PRICES=prices,LOCAL=local_methods,ECONOMY=economy_methods,BUFFER=buffer,ENUM=enum,SETTLE=settle_methods,SHIPMODE=shipmode,CATA=gencat,RECIPE=genrecipe,EXTRA_FIELDS=extra_fields,RECEIPT_TEST=receipt_test,ALLOC_TEST=alloc_test)
common=re.sub(r"\b("+"|".join(parts)+r")\b",lambda m: parts[m[0]].replace("pub(super) ",""),common)
common=common.replace("    let country = &catalog.countries[&self.unit];","    let country = &catalog.countries[&self.unit];").replace("1.e-8","1.0e-8")
Path(dest).write_text(common)
