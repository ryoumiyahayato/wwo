#!/usr/bin/env python3
import collections,hashlib,json,pathlib,sys
P=pathlib.Path(__file__).resolve().parent
def pairs(items):
 d={}
 for k,v in items:
  assert k not in d, ('duplicate JSON key',k)
  d[k]=v
 return d
def load(f):return json.loads(f.read_text(),object_pairs_hook=pairs)
def sha(p): return hashlib.sha256(p.read_bytes()).hexdigest()
def jsha(o):return hashlib.sha256(json.dumps(o,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode()).hexdigest()
D=load(P/'technology_economy_candidate.json'); I=P/'inputs'; T=load(I/'data_world_map_historical_tech_tree_1900.json'); R=load(I/'data_staging_technology_1900_1950_research.json'); S=load(I/'data_staging_technology_1900_1950_society.json'); old=load(I/'static_matrix.json'); proposal=load(P/'sku_proposals.json')
tech=D['research']; pm=D['production_methods']; goods=D['commodity_relationships']; bs=D['base_recipes']
assert D['read_only_data_candidate'] and proposal['status']=='independent_data_design_only_not_loaded'
for k,n in [('research',300),('directions',49),('opening_governments',55),('commodity_relationships',67),('base_recipes',48),('production_methods',88),('social_topics',16),('cultural_practices',19)]:assert len(D[k])==n,(k,len(D[k]))
assert set(T['technologies'])==set(R['existing']);assert not set(T['technologies'])&set(R['additions'])
assert set(tech)==set(T['technologies'])|set(R['additions'])
assert set(goods)==set(old['catalog_goods']) and set(pm)==set(old['production_methods']) and set(bs)==set(old['recipes'])
assert D['opening_governments']==T['opening'];assert D['social_topics']==S['topics'];assert D['cultural_practices']==S['practices'];assert D['directions']==R['directions']
for k,v in {'formal_technologies':T['technologies'],'opening':T['opening'],'staging_additions':R['additions'],'staging_existing':R['existing'],'topics':S['topics'],'practices':S['practices']}.items():assert jsha(v)==D['canonical_preserved_sha256'][k]
for k,h in D['source_sha256'].items():assert sha(I/k)==h,k
required={'id','name','direction','prerequisites','available_from','organizations','links','production_classification','requirements','implementation_boundary','sku_risks','opening_conflict_review','evidence'}
for k,v in tech.items():
 assert required <= set(v) and v['id']==k and v['direction'] in D['directions']
 assert set(v['prerequisites'])<=set(tech)
 assert v['original']==(T['technologies'].get(k) or R['additions'][k])
 assert v['staging_extension']==(R['existing'].get(k) or R['additions'][k])
 assert v['name']==v['original']['name'] and v['prerequisites']==v['original']['prerequisites'] and v['available_from']==v['original']['available_from']
 assert set(v['sku_risks'])<=set(proposal['proposals'])
 assert set(v['links']['related_commodity_ids'])<=set(goods)
 assert set(v['links']['required_by_pm'])=={p for p,m in pm.items() if k in m['effective_tech']}
 assert set(v['requirements'])==set(v['links']['required_by_pm'])
 for method,reqs in v['requirements'].items():
  assert 'energy' not in reqs
  assert reqs['material_inputs_milli']==pm[method]['raw']['inputs_milli']
  assert reqs['energy_carrier_inputs_unallocated_milli']=={g:n for g,n in reqs['material_inputs_milli'].items() if g in {'coal','coke','crude_petroleum','kerosene','electricity_service'}}
  assert 'not a claim of fuel consumption' in reqs['energy_role_boundary']
 assert v['production_classification']['first_manufacture']=='unknown_not_inferred_from_year_or_catalogue'
 if k in R['additions']:
  assert v['source_status']=='staging_candidate_not_loaded' and not v['links']['required_by_pm'] and not v['organizations']['opening_government_grants'] and not v['organizations']['typed_v2_holder_evidence'] and v['implementation_boundary']=='none_authorized_candidate_only'
# Regression: these carrier inputs include process feedstock, not established fuel.
for target,carrier,n in [('oil_refinery','crude_petroleum',10000),('coke_works','coal',10000)]:
 for t in pm[target]['effective_tech']:
  reqs=tech[t]['requirements'][target]
  assert reqs['material_inputs_milli'][carrier]==n
  assert reqs['energy_carrier_inputs_unallocated_milli'][carrier]==n
  assert 'energy' not in reqs
for k,v in pm.items():
 assert v['raw']==old['production_methods'][k]['raw']
 assert v['gate_year']==max(tech[t]['available_from'] for t in v['effective_tech'])
 assert v['raw']['recipe'] in bs
 for field in ('inputs_milli','outputs_milli','equipment_milli'): assert set(v['raw'].get(field,{}))<=set(goods)
catalog=load(I/'data_alpha_commodity_market_1900.json')
for k,v in goods.items():
 pointer=v['historical_supply_review']['evidence'].split('#',1)[1]
 assert pointer.startswith('/commodities/')
 row=catalog['commodities'][int(pointer.split('/')[-1])]
 assert row['commodity_id']==k and row==v['raw']
 assert v['raw']==old['catalog_goods'][k]['raw'] and set(v['base_producers']+v['base_consumers'])<=set(bs)
 assert set(v['method_outputs'])|set(v['method_inputs'])|set(v['method_equipment'])<=set(pm)
for k,v in bs.items():
 assert v['raw']==old['recipes'][k]['raw'] and set(v['alternative_methods'])<=set(pm)
 for side in ('inputs','outputs'): assert set(v['opening_'+side+'_units'])<=set(goods)
for group in [D['social_topics'],D['cultural_practices']]:
 for k,v in group.items():
  assert set(v.get('related_research',[]))<=set(tech)
  assert set(v.get('related_practices',[]))<=set(D['cultural_practices'])
  assert set(v.get('related_topics',[]))<=set(D['social_topics'])
for gov,v in D['opening_governments'].items():
 assert set(v['unlocked']+v['agenda'])<=set(T['technologies'])
 assert all(tech[t]['available_from']<=1900 and set(tech[t]['prerequisites'])<=set(v['unlocked']) for t in v['unlocked'])
for k,v in proposal['proposals'].items():
 assert set(v['goods'])<=set(goods)
 for method in v.get('related_pm_ids',[]):
  assert method in pm and k in pm[method]['sku_risks']
  assert pm[method]['specialized_contract_boundary']['risk_id']==k
  for t in pm[method]['effective_tech']: assert k in tech[t]['sku_risks']
assert pm['arms_factory.field_sets']['specialized_contract_boundary']['ordinary_catalog_sku']=='machinery'
assert 'MIL-01' in pm['arms_factory.field_sets']['sku_risks']
assert 'arms_factory.field_sets' in proposal['proposals']['MIL-01']['related_pm_ids']
# Acyclic research prerequisites (not imposing historical re-dating)
seen=set();active=set()
def walk(k):
 assert k not in active,('cycle',k)
 if k in seen:return
 active.add(k)
 for p in tech[k]['prerequisites']:walk(p)
 active.remove(k);seen.add(k)
for k in tech:walk(k)
rows=load(I/'r1-625-factory-source-classification.json')['all']
assert len(rows)==625==sum(v['runtime_opening_observation']['opening_installed_sites'] for v in pm.values())
assert 234==sum(bool(r['missing_all_checked_owner_routes']) and any(r['positive_incremental_batches_by_day']) for r in rows)
assert 496==sum(len(r['runtime_legacy_no_same_org_v2']) for r in rows)
assert 175==sum(len(r['runtime_legacy_no_same_org_v2']) for r in rows if r['type']=='named_historical')
print('PASS 300/109+191; 55 governments; 67 goods; 48 recipes; 88 PM; 16/19; source hashes; unique keys; links; acyclic; original records; no loaded candidate; 625/234/496/175 runtime distinction')
