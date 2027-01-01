from pathlib import Path
import shutil,os,argparse,subprocess
p=argparse.ArgumentParser()
p.add_argument('--base', type=Path, required=True, help='Checkout at ffbab151e')
p.add_argument('--candidate', type=Path, required=True, help='Checkout with wage-cycle repair')
p.add_argument('--output', type=Path, required=True, help='Fresh output directory outside the source checkouts')
a=p.parse_args()
base=a.base.resolve(); candidate=a.candidate.resolve(); h=a.output.resolve()
assert not h.exists(), 'Use a fresh output directory'
assert subprocess.check_output(['git','-C',str(base),'rev-parse','HEAD'],text=True).strip()=='ffbab151ee1a8bba598d98e2179426fe0956c435', 'Wrong baseline'
for r in (base,candidate):
 assert subprocess.run(['git','-C',str(r),'diff','--quiet','HEAD','--','rust/strategic-host','data/alpha']).returncode==0, 'Dirty source/data'
b=base/'rust/strategic-host/src'; c=candidate/'rust/strategic-host/src'
h.mkdir(parents=True)

o=h/'rust/strategic-host/src'; bline=lambda p,lo,hi: ''.join((b/p).read_text().splitlines(True)[lo-1:hi])
# Full formal ledger and all submodules, with exactly the two revised candidate files.
for p in ['formal_ledger.rs','formal_enterprise/production_subsidy.rs']:
 t=o/p;t.parent.mkdir(exist_ok=True,parents=True);shutil.copyfile(b/p,t)
shutil.copytree(b/'formal_ledger',o/'formal_ledger',dirs_exist_ok=True)
for p in ['formal_ledger/producer_clearing.rs','formal_ledger/producer_clearing/households.rs']:shutil.copyfile(c/p,o/p)
(o/'formal_save.rs').write_text('use serde_json::{Value,json};use serde::Serialize;use std::io;\n'+bline('formal_save.rs',781,815)+bline('formal_save.rs',829,829))
(o/'formal_clock.rs').write_text(bline('formal_clock.rs',5,6))
(o/'market_party.rs').write_text('use crate::formal_save::invalid;use std::io;use serde::{Serialize,Deserialize};\n'+bline('formal_bootstrap/market_party.rs',6,22)+bline('formal_bootstrap/market_party.rs',45,48))
m=(c/'formal_macro/local.rs').read_text()
def section(s,before,after):return s[s.index(before):s.index(after,s.index(before))]
mkt='use crate::{formal_save::invalid,formal_ledger::{Ledger,MAX_AMOUNT}};use std::{collections::BTreeMap,io};use serde::{Serialize,Deserialize};\n'
mkt+="pub(crate) const PRICE_SCALE:i64=1_000_000;\n"+bline('formal_macro.rs',462,473)
living=(b/'formal_macro/local/living.rs').read_text()
mkt+='mod living{use serde::{Serialize,Deserialize};\n'+section(living,'#[derive','impl Living')+'}\n'
mkt+=section(m,'#[derive(Clone, Copy, Default, Deserialize, Serialize)]\n#[serde(deny_unknown_fields)]\npub(crate) struct ClassAccount','impl ClassAccount')
mkt+='#[derive(Default,Deserialize,Serialize)] pub struct LocalMarket{pub class_accounts:Option<[ClassAccount;5]>,pub income:f64,pub household_cash:f64}\n pub struct MacroEconomy{pub local:BTreeMap<String,LocalMarket>}\n'
mkt+='mod late_payroll;\n'
mkt+='pub fn next(a:&mut ClassAccount, book:&Ledger,center:&str,minute:i64,c:usize,reserved:[f64;5],accrued:f64){let w=book.household_wallets(center,minute).unwrap();\n'
mkt+=section(m,'                let due = a.unpaid_income.unwrap_or(a.income);','            } else {\n                if a.unpaid_income.is_some()')+'}\n'
(o/'formal_macro.rs').write_text(mkt)
(o/'formal_macro').mkdir(exist_ok=True);shutil.copyfile(c/'formal_macro/local/late_payroll.rs',o/'formal_macro/late_payroll.rs')

# The unchanged production consumer modules and official data.
shutil.copytree(b/'formal_household', o/'formal_household')
for name in ('household_demand_1900.json','commodity_market_1900.json'):
 t=h/'data/alpha'/name;t.parent.mkdir(parents=True,exist_ok=True);shutil.copyfile(base/'data/alpha'/name,t)
fixture=Path(__file__).resolve().parent
shutil.copyfile(fixture/'main.rs',o/'main.rs')
shutil.copyfile(fixture/'Cargo.toml',h/'Cargo.toml')
print('Ready for a separate, lightweight cargo run -j1:',h)
