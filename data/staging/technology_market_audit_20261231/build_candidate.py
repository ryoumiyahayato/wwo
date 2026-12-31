#!/usr/bin/env python3
"""Offline R2 relationship table: no gameplay changes. Preserve original source JSON."""
import json, pathlib, hashlib, collections, csv, sys, math
P=pathlib.Path(__file__).resolve().parent
I=P/'inputs'
def load(name): return json.loads((I/name).read_text())
def jsha(obj): return hashlib.sha256(json.dumps(obj,ensure_ascii=False,sort_keys=True,separators=(',',':')).encode()).hexdigest()
def digest(p): return hashlib.sha256(p.read_bytes()).hexdigest()
S=load('static_matrix.json'); R=load('data_staging_technology_1900_1950_research.json'); T=load('data_world_map_historical_tech_tree_1900.json'); V=load('data_tech_v2_opening_knowledge_1900.json'); SOC=load('data_staging_technology_1900_1950_society.json')
C=load('r1-625-factory-source-classification.json')['all']; A=load('r1-runtime-audit.json')
G=S['catalog_goods']; M=S['production_methods']; B=S['recipes']; Q=S['tech']
by_pm=collections.defaultdict(list)
for row in C: by_pm[row['method']].append(row)
risk={'industrial_chemicals':'CHEM-01','machinery':'MACH-01','small_arms':'MIL-01','ammunition':'MIL-01','railway_equipment':'MACH-01','kerosene':'CHEM-02','electricity_service':'POWER-01','milk':'COLD-01','wheat':'AGRI-01','maize':'AGRI-01','steel':'METAL-01'}
def pm_refs(id): return [p for p,x in M.items() if id in x['effective_tech']]
commodity_index={v['commodity_id']:i for i,v in enumerate(load('data_alpha_commodity_market_1900.json')['commodities'])}
def pm_risks(method):
 tags={risk[g] for g in all_goods(M[method]) if g in risk}
 if method=='arms_factory.field_sets':tags.add('MIL-01')
 return tags
def all_goods(m): return sorted(set(m['raw']['inputs_milli']) | set(m['raw']['outputs_milli']) | set(m['raw'].get('equipment_milli',{})))
def actual(m):
 rows=by_pm[m]; return {'opening_installed_sites':len(rows),'sites_with_observed_batches':sum(any(r['positive_incremental_batches_by_day']) for r in rows),'sites_knowledge_gap_and_positive':sum(any(r['positive_incremental_batches_by_day']) and bool(r['missing_all_checked_owner_routes']) for r in rows),'site_refs':[r['site'] for r in rows]}
def profile(m):
 r=M[m]; raw=r['raw']; base=M.get(raw['recipe']); baseline=base['raw'] if base else None
 if raw['id']==raw['recipe']: kind='base_existing_process_NOT_historical_first_manufacture'
 elif baseline:
  new=sorted(set(raw['outputs_milli'])-set(baseline['outputs_milli']))
  kind='alternative_process_with_additional_catalog_output_NOT_proof_of_first_manufacture' if new else 'alternative_existing_SKU_NOT_proof_of_first_manufacture'
 else: kind='alternative_process_base_unknown'
 return {'mechanism':kind,'base_method_id':baseline['id'] if baseline else None,
   'quantity_delta_milli':{k:raw['outputs_milli'].get(k,0)-baseline['outputs_milli'].get(k,0) for k in sorted(set(raw['outputs_milli'])|set(baseline['outputs_milli']))} if baseline else None,
   'input_delta_milli':{k:raw['inputs_milli'].get(k,0)-baseline['inputs_milli'].get(k,0) for k in sorted(set(raw['inputs_milli'])|set(baseline['inputs_milli']))} if baseline else None,
   'hours_per_worker':raw.get('hours_per_worker'),'crew':sum(j['workers'] for j in raw['labor']),'losses_milli':raw.get('losses_milli',{}),'quality_effect':'not_inferred_from_bill'}
tech={}
for id in sorted(set(T['technologies'])|set(R['additions'])):
 legacy=id in Q; original=T['technologies'][id] if legacy else R['additions'][id]
 aux=R['existing'][id] if legacy else original
 pm=pm_refs(id) if legacy else []
 bridge=Q[id]['bridge'] if legacy else None
 holdings=Q[id]['typed_holders'] if legacy else []
 known_firm=[{'site':r['site'],'organization':r['org'],'method':r['method'],'legacy_known':id in r['legacy_runtime'],'direct_v2_known':id in r['direct_v2_knowledge'],'missing_checked_routes':id in r['missing_all_checked_owner_routes'],'daily_batches':r['positive_incremental_batches_by_day']} for r in C if id in r['legacy_runtime'] or id in r['direct_v2_knowledge'] or id in r['required']]
 used_goods=sorted({g for m in pm for g in all_goods(M[m])})
 tech[id]={'id':id,'name':original['name'],'direction':aux['direction'],'prerequisites':original['prerequisites'],'available_from':original['available_from'],
 'original':original,'source_status':'formal_existing' if legacy else 'staging_candidate_not_loaded',
 'staging_extension':aux,
 'organizations':{'opening_government_grants':Q[id]['polity_unlocked'] if legacy else [],'government_agenda_not_grant':Q[id]['polity_agenda'] if legacy else [],
  'typed_v2_holder_evidence':holdings,'observed_legacy_existing_installation_evidence':known_firm,
  'active_adoption_scope':'actual registered operator and dated method authority, real installation requirements, not country flag; existing equipment operation separate' if pm else 'pending_explicit_role_scope_no_adoption_entitlement_inferred',
  'candidate_organization_scope':'pending_role_mapping; preserve staging adoption_note, no government-wide grant' if not legacy else 'formal research owner and linked PM scope as observed'},
 'links':{'required_by_pm':pm,'related_commodity_ids':used_goods,'raw_bridge':bridge,'explicit_formal_modifiers':original.get('modifiers',{}),'relationship_status':'required_PM_catalog_binding' if pm else ('formal_catalog_no_verified_economic_PM_link' if legacy else 'unwired_candidate')},
 'production_classification':{'pm_effect_profiles':{m:profile(m) for m in pm},'first_manufacture':'unknown_not_inferred_from_year_or_catalogue','prior_traditional_supply':'check related goods rows; preserve established same SKU / import unless distinct product evidenced','effect_note':aux.get('effect_note'),'adoption_note':aux.get('adoption_note'),'unmapped_actual_effect':'pending_no_implementation_claim' if not pm else 'actual_effect_not_inferred_from_bill'},
 'requirements':{m:{'material_inputs_milli':M[m]['raw']['inputs_milli'],'equipment_milli':M[m]['raw'].get('equipment_milli',{}),'labor':M[m]['raw']['labor'],'site_recipe':M[m]['raw']['recipe'],'energy_carrier_inputs_unallocated_milli':{k:v for k,v in M[m]['raw']['inputs_milli'].items() if k in {'coal','coke','crude_petroleum','kerosene','electricity_service'}},'energy_role_boundary':'input commodity can be feedstock, energy or both; not a claim of fuel consumption or allocated amount; actual use needs bill/provenance evidence'} for m in pm},
 'implementation_boundary':'formal catalog/direct effect mappings only; independent runtime not implied' if legacy else 'none_authorized_candidate_only',
 'sku_risks':sorted(set().union(*(pm_risks(m) for m in pm)) if pm else set()),
 'opening_conflict_review':{'observed_required_kb_gap_sites':[r['site'] for r in known_firm if r['missing_checked_routes']],'legacy_v2_register_difference_sites':[r['site'] for r in known_firm if r['legacy_known'] and not r['direct_v2_known']], 'judgment':'evidence gap not adjudicated historical conflict; no blanket shutdown' if known_firm else 'no firm-level conflict adjudicated; absence of observations is not validation'},
 'evidence':{'definition':'data/world_map/historical/tech_tree_1900.json#/technologies/'+id if legacy else 'data/staging/technology_1900_1950/research.json#/additions/'+id,
 'pm_source_refs':[M[m]['source'] for m in pm],
 'observations':'R1-runtime-evidence.zip / r1-625-factory-source-classification.json; bounded Jan1–3' if known_firm else None}}
market_obs=collections.defaultdict(lambda:collections.defaultdict(list))
with (I/'r1-market-day-evidence.csv').open(encoding='utf-8-sig') as f:
 for row in csv.DictReader(f):market_obs[row['commodity']][row['day']].append(row)
for k,v in G.items():
 v['runtime_market_observation']={d:{'market_rows':len(rows),'inventory_units':math.fsum(float(r['units_inventory']) for r in rows),'produced_units':math.fsum(float(r['produced']) for r in rows),'consumed_units':math.fsum(float(r['consumed']) for r in rows),'demanded_units':math.fsum(float(r['demanded']) for r in rows),'unmet_units':math.fsum(float(r['unmet']) for r in rows)} for d,rows in market_obs[k].items()}
 v['first_product_review']='base_or_resource_production_route_exists_in_1900_catalog; not proof of universal production or history' if v['base_producers'] or v['macro_nonrecipe_route'] else 'pending'

 v['historical_supply_review']={'catalog_calibration_reference':'1900; original historical_note preserved, not proof of all historic local supply','traditional_routes_candidate':v['base_producers']+([v['macro_nonrecipe_route']] if v['macro_nonrecipe_route'] else []),'first_manufacture_date':None,'earliest_method_gate_not_first_product_year':min((M[m]['gate_year'] for m in v['method_outputs']),default=None),'legal_inventory_and_import':'separate factual possession/arrival/use from local manufacture; never block merely because later PM exists','technology_sensitive_use_proposal':risk.get(k),'design_status':'pending_qualification' if k in risk else 'no_new_SKU_proposed','evidence':'data/alpha/commodity_market_1900.json#/commodities/'+str(commodity_index[k])}
for k,v in M.items():
 v['effect_comparison']=profile(k);v['runtime_opening_observation']=actual(k);v['sku_risks']=sorted(pm_risks(k))
 if k=='arms_factory.field_sets':v['specialized_contract_boundary']={'risk_id':'MIL-01','ordinary_catalog_sku':'machinery','purpose':'game abstract authorized order only','eligibility_and_physical_delivery':'actual designated operator, qualifying method, completed batch, eligible net output and receipt/issue; ordinary SKU stock or warehouse arrival alone cannot certify specialized contract','evidence':'rust/strategic-host/src/formal_army/rearm.rs:169-208'}
for k,v in B.items(): v['observed_opening_sites']=[r['site'] for r in C if r['method'] in [k,*v['alternative_methods']]]
D={'schema':'wwo.independent-tech-economy-relations-r2.v1','read_only_data_candidate':True,'baseline':S['baseline'],'candidate_commit':'e2852a07e40ebf0dd4be1ae8e907ffd0f949723f', 'targeted_historical_positive_control':{'site':'site:tata_empress_mills','sources':[{'url':'https://www.tata.com/newsroom/heritage/jamsetji-empress-mills-nagpur','fact':'Nagpur Empress Mills 1877-01-01 with 450 looms and steam engine; equipment renewed from Britain in 1878 (parent verified)'},{'url':'https://www.tatacentralarchives.com/tata-legacy/recollection.html','fact':'1895-04-05 new weaving shed (parent verified)'}],'runtime':'R1 real conventional cotton mill, 1 batch per day/4200 milli per day','boundary':'evidence for existing steam textile facility only; not universal machine_tools research or electric retrofit entitlement; not extrapolated to other 233 sites'},'runtime_market_scope':'Sum of exposed national-market snapshot fields, not firm input ledger; zero consumed in view does not prove no actual material withdrawals; R1 report supplies actual plant-level evidence. Nominal output vs delivered goods separate.','source_sha256':{p.name:digest(p) for p in sorted(I.iterdir()) if p.is_file()},'canonical_preserved_sha256':{'formal_technologies':jsha(T['technologies']),'opening':jsha(T['opening']),'staging_additions':jsha(R['additions']),'staging_existing':jsha(R['existing']),'topics':jsha(SOC['topics']),'practices':jsha(SOC['practices'])},
 'directions':R['directions'],'research':tech,'opening_governments':T['opening'],'organization_opening_v2':V,'commodity_relationships':G,'base_recipes':B,'production_methods':M,'social_topics':SOC['topics'],'cultural_practices':SOC['practices'],'runtime_observations':{'source_library':'libfile_e147a37efe448191913b212795a6e193','source_archive_sha256':'2fecfc5aa73130cc4428f71ac51af84458a4739efd22b6f6fcec498f5c1c0401','factory_counts':load('r1-625-factory-source-classification.json')['counts'],'daily_counts':A['counts'],'scope':'1900-01-01 to 03; original unseeded stock; no history extrapolation; nominal recipes x actual batches not invoices','evidence_ref':'inputs/r1-result-summary.md'}}
out=P/'technology_economy_candidate.json'
out.write_text(json.dumps(D,ensure_ascii=False,indent=1)+'\n')
print(out.name,digest(out))
