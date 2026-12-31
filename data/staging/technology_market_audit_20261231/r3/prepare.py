#!/usr/bin/env python3
import argparse, hashlib, json, shutil
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('repo',type=Path);p.add_argument('scratch',type=Path);args=p.parse_args();repo=args.repo.resolve();root=args.scratch.resolve();here=Path(__file__).resolve().parent
if root.exists() or root==repo or repo in root.parents:raise SystemExit('Use new scratch outside repository')
base=repo/'rust/strategic-host/src';src=root/'rust/strategic-host/src';src.mkdir(parents=True)
for name in ['data','tools']:(root/name).symlink_to(repo/name,target_is_directory=True)
for name in ['formal_ledger','tech_pm']:shutil.copytree(base/name,src/name)
for name in ['formal_clock.rs','calendar.rs','formal_ledger.rs','formal_enterprise/production_subsidy.rs','tech_v2/catalog_audit.rs']:
 dst=src/name;dst.parent.mkdir(exist_ok=True);shutil.copyfile(base/name,dst)
def subset(name,left,right):
 s=(base/name).read_text();return s[s.index(left):s.index(right)]
(src/'formal_save.rs').write_text('use serde::Serialize; use serde_json::{Value,json}; use std::io;\n'+subset('formal_save.rs','pub(crate) fn tagged','pub(crate) fn number')+next(l for l in (base/'formal_save.rs').read_text().splitlines() if l.startswith('pub(crate) fn invalid(message'))+'\n')
dst=src/'formal_bootstrap/market_party.rs';dst.parent.mkdir();dst.write_text('use crate::formal_save::invalid; use serde::{Deserialize, Serialize}; use std::io;\n'+subset('formal_bootstrap/market_party.rs','#[derive(Clone, Debug, Eq, Hash','/// The registered organization')+subset('formal_bootstrap/market_party.rs','/// The five resident class wallets','pub(crate) enum FreightOwner'))
review=next(l for l in (base/'formal_ai.rs').read_text().splitlines() if l.startswith('pub(crate) const REVIEW_DAYS:'));(src/'formal_bootstrap/mod.rs').write_text('pub mod market_party; pub mod ai { '+review+' }\n')
(src/'formal_macro.rs').write_text(subset('formal_macro.rs','pub(crate) struct Redeemable','pub struct Market'))
dst=src/'formal_population/workforce.rs';dst.parent.mkdir();dst.write_text('use serde::{Deserialize, Serialize}; use std::sync::OnceLock;\n'+subset('formal_population/workforce.rs','#[derive(Clone, Deserialize, Serialize)]','#[derive(Serialize)]')+subset('formal_population/workforce.rs','#[derive(Deserialize)]\nstruct ProductionCatalogue','/// Opening processing bills'))
(src/'formal_population/mod.rs').write_text('pub mod workforce;\n');(src/'tech_v2/mod.rs').write_text('pub mod catalog_audit;\n')
dst=src/'tech_pm/economics.rs';s=dst.read_text().replace('use crate::formal_bootstrap::InitialWorld;\n','');dst.write_text(s[:s.index('    pub fn evaluate_market')]+s[s.index('    /// Keeping the installed line'):])
for name in ['Cargo.toml','Cargo.lock']:shutil.copyfile(here/name,src.parent/name)
shutil.copyfile(here/'harness.rs',src/'main.rs')
def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()
manifest={}
for dst in sorted(src.rglob('*.rs')):
 rel=dst.relative_to(src);source=base/rel;manifest[str(rel)]={'fixture_sha256':sha(dst),'repository_sha256':sha(source) if source.is_file() else None,'byte_identical':source.is_file() and sha(dst)==sha(source)}
(root/'source_manifest.json').write_text(json.dumps(manifest,indent=2)+'\n');print(src.parent)
