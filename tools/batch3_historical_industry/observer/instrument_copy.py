"""Run only on a detached, disposable copy of the candidate's strategic-host/src.
No file in the candidate's source tree, game save, original observer or base tree is touched.
"""
import sys
from pathlib import Path
if len(sys.argv)!=2: raise SystemExit("usage: instrument_copy.py /copy/src")
p=Path(sys.argv[1]).resolve()
if p.name!="src" or not (p/"formal_bootstrap.rs").is_file() or (p.parent.name in ("strategic-host","character-core")):
    raise SystemExit("not an isolated observer crate")
def replace(path,old,new):
    original=path.read_text()
    if original.count(old)!=1: raise SystemExit(f"wrong target count: {path} / {old[:50]}")
    # Write/rename, never mutate a hardlinked authoritative source blob.
    m=path.with_suffix(".b3tmp");m.write_text(original.replace(old,new));m.replace(path)
module=p/"formal_bootstrap.rs"
replace(module,"pub struct WorldBootstrap {",Path(__file__).with_name("append-readonly.rs").read_text()+"\npub struct WorldBootstrap {")
c=p/"formal_enterprise"/"market_production.rs"
match="let amount = (withdrawal - delivered) as f64 / 1000.;"
replace(c,match,match+'''
            if plant.recipe == "oil_refinery" || plant.is_historical_operation_only() ||
                matches!(good.as_str(),"machinery"|"railway_equipment") ||
                (good == "electricity_service" && center == "market:center:place:paris") {
                eprintln!("B3FLOW {}",serde_json::json!({"minute":minute,"event":"actual_input_withdrawal",
                    "firm":plant.firm(),"site":plant.site(),"center":center,"good":good,"batches":batches,
                    "used_milli":batches*per_batch,"from_prepaid_reserve_milli":batches*per_batch-withdrawal,
                    "direct_milli":delivered,"from_local_shelf_milli":withdrawal-delivered,
                    "source_grid":null,"stamp":"posted after settlement, before matching local stock decrement"}));
            }''')
match="let quantity=batches*per_batch;"
replace(c,match,match+'''
            if plant.recipe=="oil_refinery" || plant.is_historical_operation_only() {
                eprintln!("B3FLOW {}",serde_json::json!({"minute":minute,"event":"actual_output",
                    "firm":plant.firm(),"site":plant.site(),"center":center,"good":good,"milli":quantity,
                    "batches":batches,"plant_hours":plant_hours,"paid_as_owner_advance":own_funded,
                    "household_recipient":null,"street_grid":null}));
            }''')
