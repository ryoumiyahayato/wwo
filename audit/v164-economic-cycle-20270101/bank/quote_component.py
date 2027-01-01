"""Generate (do not run) source-extracted cases for pre/post working-credit lot pricing.
Only the working-capital candidate selection and price/invoice math are production code.
Inputs model one center, one eligible input, approved limit; no underwriting or game run."""
from pathlib import Path
from subprocess import check_output
import sys,hashlib
repo,rev,dest=sys.argv[1:]
def src(file): return check_output(['git','-C',repo,'show',rev+':rust/strategic-host/src/'+file],text=True)
def body(s,marker):
 start=s.index(marker); i=s.index('{',start); n=1;j=i+1
 while n:
  n+=(s[j]=='{')-(s[j]=='}'); j+=1
 return s[start:j]
m=src('formal_macro.rs');q=src('formal_enterprise/credit_market.rs');d=src('formal_household/demand.rs')
wg=q.split('// Replenish up to one week of actual throughput.',1)[1].split('    fn credit_stock(',1)[0]
wg=wg[wg.index('if working_limit'):wg.rfind('    }')].strip()
pre=chr(10).join(body(m,k) for k in ['pub(crate) fn price_ticks(self)', 'pub(crate) fn price_ticks_at(self','pub(crate) fn ask_ticks_at(self','fn ask_ticks(self)','fn quote(self, quantity_milli','fn quote_at(self, quantity_milli'])
inv=body(d,'pub(crate) fn precise_expense(')+'\n'+body(d,'fn invoice(')
t='''use std::{io,collections::BTreeMap};
mod formal_macro {pub const PRICE_SCALE:i64=1000000;}
use formal_macro::PRICE_SCALE;
mod formal_ledger {pub const MAX_AMOUNT:i64=9_007_199_254_740_991;}
fn invalid(s:&str)->io::Error{io::Error::other(s)}
mod formal_household {pub mod demand {INVOICE}}
#[derive(Copy,Clone)]struct CommodityState {precise_price:Option<i64>,price_centimes:i64,ask_cap_centimes:Option<i64>, inventory:f64}
impl CommodityState {PRICES}
#[derive(Debug,PartialEq)]enum LoanPurpose {WorkingCapital}
struct Local{goods:BTreeMap<String,CommodityState>}
struct Plant{inputs:BTreeMap<String,i64>,paid:i64,polity:String}
impl Plant{fn paid_charges(&self,_:&str)->i64{self.paid}fn charges_per_milli(&self,_:&str)->i64{1}}
struct Economy{local:Local}
impl Economy{
 QUOTESTOCK
 fn credit_spot_quote(&self,_:&str,_:&str,good:&str,n:i64)->io::Result<(i64,i64)>{Self::credit_stock_quote(&self.local.goods[good],n)}
 fn proposal(&self,plant:&Plant,shift:i64,working_limit:i64,contribution:i64)->Option<(LoanPurpose,String,i64,i64)>{
 let center="center";let local=&self.local;let lots=|_:&str,n:i64|n; WORKING
 }}
fn main(){
 let f=|cap,limit,paid|{let stock=CommodityState{price_centimes:2000,precise_price:None,ask_cap_centimes:cap,inventory:1.};
 let m=Economy{local:Local{goods:BTreeMap::from([("coal".into(),stock)])}};
 let plant=Plant{inputs:BTreeMap::from([("coal".into(),1000)]),paid,polity:"unit".into()};
 m.proposal(&plant,1,limit,0)};
 assert_eq!(f(None,1000,0),None,"uncapped asks exceed credit");
 assert_eq!(f(Some(1000),999,0),None,"one centime short");
 assert_eq!(f(Some(1000),1000,7000),None,"all seven shifts prepaid");
 let result=f(Some(1000),1000,0);
 println!("capped candidate: {:?}",result);
 assert_eq!(result,Some((LoanPurpose::WorkingCapital,"coal".into(),1000,1000)),"one fully affordable batch");
}'''
quote=body(q,'fn credit_stock_limit(')+'\n'+body(q,'fn credit_stock_quote(')
Path(dest).write_text(t.replace('PRICES',pre).replace('WORKING',wg).replace('INVOICE',inv).replace('QUOTESTOCK',quote))
print(rev,'production-selection-sha256',hashlib.sha256(wg.encode()).hexdigest())
