from pathlib import Path
import shutil,subprocess,os
from tree_sitter import Language,Parser
import tree_sitter_rust as r
repo=Path(os.environ['WWO_REPO']).resolve()
src=repo/'rust/strategic-host/src'
out=Path(__file__).parent/'rust/strategic-host/src'
out.mkdir(exist_ok=True,parents=True)
parser=Parser(Language(r.language()))
def actual(rev,p):
 return subprocess.check_output(['git','-C',str(repo),'show',rev+':rust/strategic-host/src/'+p])
def methods(rev,p,*names):
 data=actual(rev,p)
 root=parser.parse(data).root_node
 found={}
 def walk(n):
  if n.type=='function_item':
   name=n.child_by_field_name('name').text.decode()
   if name in names:
    assert name not in found,name
    found[name]=n.text.decode()
   return
  for c in n.named_children:walk(c)
 walk(root)
 assert found.keys()==set(names),(found.keys(),names)
 return '\n'.join(found[n] for n in names)
before='ffbab151ee1a8bba598d98e2179426fe0956c435';after='a4c371d1d33707ce3369d949fb3aae5351b59475'
# Original ledger and all its original dependent ledger files, not any other lane's candidate.
for p in [src/'formal_ledger.rs',*(src/'formal_ledger').rglob('*.rs'),src/'formal_enterprise/production_subsidy.rs']:
 rel=p.relative_to(src); target=out/rel;target.parent.mkdir(exist_ok=True,parents=True)
 target.write_bytes(actual(before,str(rel)))
# Exact dependency snippets of the same pinned baseline, with imports only.
def lines(path,lo,hi):
 return "\n".join(actual(before,path).decode().splitlines()[lo-1:hi])+"\n"
(out/'formal_save.rs').write_text('use serde_json::{Value,json};use serde::Serialize;use std::io;\n'+lines('formal_save.rs',781,815)+lines('formal_save.rs',829,829))
(out/'formal_clock.rs').write_text(lines('formal_clock.rs',5,6))
(out/'market_party.rs').write_text('use crate::formal_save::invalid;use std::io;use serde::{Serialize,Deserialize};\n'+lines('formal_bootstrap/market_party.rs',6,22)+lines('formal_bootstrap/market_party.rs',45,48))
(out/'formal_macro.rs').write_text('use crate::{formal_save::invalid,formal_ledger::{Ledger,MAX_AMOUNT}};use std::{collections::BTreeMap,io};use serde::{Serialize,Deserialize};\n'+'pub(crate) const PRICE_SCALE:i64=1_000_000;\n'+lines('formal_macro.rs',462,473))
impl=methods(before,'formal_enterprise/industry.rs','organization','firm','site','account','set_settlement_account','production_payment_reference')
impl+='\n'+methods(before,'formal_enterprise/salin.rs','assigned_posts','settled_trade_posts','training_pairs')
(out/'plant_methods.rs').write_text('impl IndustrialPlant {\n'+impl+'\n}\n')
principal=methods(before,'formal_finance/credit_world.rs','industrial_principal')
principal+='\n'+methods(before,'formal_enterprise/settlement.rs','industrial_shift_principal','settled_industry_posts')
(out/'principal_methods.rs').write_text('impl InitialWorld{\n'+principal+'\n}\n')
for name,rev in [('before',before),('after',after)]:
 ex='formal_technology_exchange.rs'
 free=methods(rev,ex,'shift_present',*(['shift_receipts'] if name=='after' else []))
 impl=methods(rev,ex,'staffed_technology_shift','paid_trade_posts','paid_commercial_shift','paid_commercial_shift_on','commercial_payroll','last_production_close','operating_workshop')
 (out/(name+'.rs')).write_text(free+'\nimpl InitialWorld {\n'+impl+'\n}\n')
