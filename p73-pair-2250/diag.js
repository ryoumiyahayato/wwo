const fs=require('node:fs'),path=require('node:path'),sha=b=>require('crypto').createHash('sha256').update(b).digest('hex');
const out='D:/programs/WWO/p73-pair-2250';
for(const J of [false,true]){
const tag=J?'j':'a';
const dir='D:/programs/WWO/wwo-p73-pair2250-'+tag+'/rust/strategic-host/src';
const files={},orig={};
const read=file=>files[file]??=(orig[file]=fs.readFileSync(path.join(dir,file),'utf8')).replace(/\r\n/g,'\n');
const append=(file,val)=>files[file]=read(file)+'\n'+val+'\n';
const ins=(file,key,val,after=false)=>{
const txt=read(file);
if(txt.indexOf(key)<0||txt.indexOf(key)!==txt.lastIndexOf(key))throw new Error(tag+' '+file+' '+key+' #'+(txt.split(key).length-1));
files[file]=txt.replace(key,()=>after?key+'\n'+val:val+'\n'+key);};
const mac='formal_macro.rs', led='formal_ledger.rs', plant='formal_enterprise/market_production.rs', pc='formal_ledger/producer_clearing.rs', bulk='formal_bootstrap/bulk_trade.rs', la='formal_macro/local.rs', step='formal_step.rs', st='formal_macro/settlement.rs';
append(led,'#[cfg(test)]\nimpl Ledger {\n'+
'pub(crate) fn pt_balance(&self,m:&str)->(i64,i64) { self.accounts.get(&Self::market_account_id(m)).map_or((0,0),|a|(a.balance,a.reserved)) }\n'+
'pub(crate) fn pt_posted(&self,market:&str,day:i64){ let k=Self::market_account_id(market); let lo=(day-1)*1440; let i=self.transactions.partition_point(|r| r.minute<=lo); for (idx,r) in self.transactions.iter().enumerate().skip(i){ if r.from.as_ref()==k || r.to.as_ref()==k || r.id.contains("gw_850") || (day==1 && r.minute==1440 && (r.from.contains("firm:")||r.to.contains("firm:"))) {eprintln!("PTRACE TX day={day} t={} idx={idx} id={} from={} to={} amount={} kind={} ref={}",r.minute,r.id,r.from,r.to,r.amount,r.kind,r.reference);} }\n'+
'for v in self.monetary_vouchers().iter().rev().take_while(|v|v.minute>lo) { if v.id.contains("gw_850") || (day==1 && v.id.contains("firm:")) { eprintln!("PTRACE VOUCHER day={day} t={} id={} amount={} kind={:?}",v.minute,v.id,v.amount,v.kind); }} }\n}\n');
append(mac,'#[cfg(test)]\nimpl MacroEconomy {\n'+
'pub(crate) fn pt_gw(&self, ledger:&Ledger, minute:i64, stage:&str) { let unit="cshapes_gw_850"; let Some(m)=self.markets.get(unit) else { eprintln!("PTRACE missing unit={unit}");return; }; let due=Self::producer_receipts_due(&self.producer_receipts,unit); let (bal,res)=ledger.pt_balance(&m.id); let raw=ledger.market_cash(&m.id); let free=m.available_cash(ledger,due);let budget=self.trade_budget(unit,ledger);let backing='+ (J?'m.convertible()':'m.gold_reserve_units.floor() as i64')+'; let imports='+(J?'m.import_budget()':'-1i64')+';let float=m.gold_reserve_units;\n'+
'for (stock,n) in self.local.iter().filter(|(_,n)|n.unit==unit){ let reorder='+(J?'self.reorder_cash(stock)':'0i64')+'; let cap=budget.saturating_add(reorder).min(MAX_AMOUNT);eprintln!("PTRACE GW t={minute} stage={stage} unit={unit} market={} stock={stock} bal={bal} reserved={res} cash={raw} due={due} free={free} float={float:.6} backing={backing} marketcap={budget} reorder={reorder} cap={cap} import={imports} producer={:.6} stockdue={} sales={:.6}",m.id,n.producer_cash,n.receipts_due,n.sales);}\n'+
'if stage=="close" {ledger.pt_posted(&m.id,minute/1440);}\n}\n}\n');
append('formal_p73_alignment_tests.rs','#[test]\n#[ignore="paired 20-day audit"]\nfn p73_pair_only_20days()->io::Result<()> {\n'+
'let (_,mut world)=installed()?; world.macro_economy.pt_gw(&world.ledger,0,"init");eprintln!("PTRACE OPEN {:?}",world.ledger.cash_conservation());\n'+
'for d in 1..=20 {advance(&mut world,d,"continuous")?;world.macro_economy.pt_gw(&world.ledger,d*1440,"close"); if d==1 {let reasons=world.stopped_plant_attributions(); for (p,_) in world.industrial_plants() {if p.recipe=="steelworks" {let firm=p.firm();let n=world.enterprises.industry_daily_batches.get(&firm).copied().unwrap_or_default(); eprintln!("PTRACE STEEL firm={firm} batches={n} stop={:?}",reasons.get(&firm).map(|x|&x.reason));}}} } Ok(())\n}');
const pt=(s,t='minute')=>'        #[cfg(test)] self.macro_economy.pt_gw(&self.ledger,'+t+',"'+s+'");';
for(const [key,s,after] of [['        let first_arrival = self.macro_economy.begin_settlement(','pre_redeem',false],['mark("begin_settlement");','post_redeem',true],['self.settle_factory_shifts(boundary, &mut local)?;','post_industry',true],['self.macro_economy.finish_resident_settlement(boundary, &local, &mut self.ledger)?;','post_retail',true],['let inbound = self.settle_market_orders()?;','post_auction',true],['self.settle_arbitrage_with(inbound)?;','post_arbitrage',true]])ins(step,key,pt(s),after);
for(const [key,s,after] of [['super::step::mark("policy_admin");','auction',true],['self.clear_offers(offers, &mut ordered)?;','post_dispatch',true],['self.place_restock_bids(bids, &ordered)?;','post_bids',true]])ins(bulk,key,pt(s,'now'),after);

ins(plant,'        let mut rejected = None;','        #[cfg(test)] if minute<=1440 && plant.recipe=="steelworks" {\n'+
'            let (gross,draw,profit)=settlement(1); let premium=wages.round() as i64-ordinary.round() as i64; let net=profit+premium; let due=Self::producer_receipts_due(&self.producer_receipts,&plant.polity); let (bal,res)=ledger.pt_balance(&market.id);let cash=ledger.market_cash(&market.id);let free=market.available_cash(ledger,due);let trade=market.available_trade_budget(ledger,due);let float=market.gold_reserve_units; let backing='+(J?'market.convertible()':'market.gold_reserve_units.floor() as i64')+';let imports='+(J?'market.import_budget()':'-1i64')+';let room='+(J?'clearing.as_ref().map_or(0,|(_,_,room)| **room)':'-1i64')+'; let gate='+(J?'buyer':'-1i64')+';\n'+
'            eprintln!("PTRACE GATE t={minute} firm={} unit={} market={} stock={center} ref={} bal={bal} reserved={res} cash={cash} due={due} free={free} float={float:.6} backing={backing} import={imports} marketcap={trade} room={room} buyer={gate} producer={:.6} payroll_hold={:.6} working={:.6} gross={gross} draw={draw:.6} profit={profit} premium={premium} net={net} wage={wages:.6} ordinary={ordinary:.6} margin={replacement_margin:.6} operating={operating} commission={commission:?} name={:?} site={:?}",plant.firm(),plant.polity,market.id,plant.production_payment_reference(minute),local.map_or(0.,|n|n.producer_cash),self.industrial_payroll.get(center).copied().unwrap_or_default(),available.unwrap_or(-1.),plant.name,plant.site_name);\n        }');
ins(plant,'        let (_, _, surplus) = settlement(batches);','        #[cfg(test)] if minute<=1440 && plant.recipe=="steelworks" {eprintln!("PTRACE RUN t={minute} firm={} batches={batches} settle={:?}",plant.firm(),settlement(batches));}');
ins(plant,'            IndustrialRun::Stopped(reason, Some(assessment))','            #[cfg(test)] if minute<=1440 && plant.recipe=="steelworks" {eprintln!("PTRACE BLOCK t={minute} firm={} reason={reason:?}",plant.firm());}');
ins(pc,'            invoice.pay(self, market, minute, funded)?;','            #[cfg(test)] if minute<=1440 { eprintln!("PTRACE PAID t={minute} market={market} stock={center} ref={} amount={} funded={funded} conversion={} premium={} working={working_cash}",invoice.reference,invoice.surplus,invoice.surplus-funded,invoice.premium); }',true);
if(J)ins(plant,'                        invoice.pay(ledger, market, minute, surplus)\n                    })?;','                    #[cfg(test)] if minute<=1440 && plant.recipe=="steelworks" { eprintln!("PTRACE DIRECT t={minute} market={} stock={center} ref={} amount={surplus} premium={premium}",market.id,invoice.reference); }',true);
else ins(plant,'                    invoice.pay(ledger, &market.id, minute, 0)?;','                    #[cfg(test)] if minute<=1440 && plant.recipe=="steelworks" { eprintln!("PTRACE DIRECT t={minute} market={} stock={center} ref={} amount={surplus} premium={premium}",market.id,invoice.reference); }',true);
ins(bulk,'        if !self.can_cover_fare(amount) { return None; }','        #[cfg(test)] if self.destination.pool.unit=="cshapes_gw_850" { eprintln!("PTRACE TRY stock={} src={} good={} initial={budget} amount={amount} fare_ok={} capital={capital:.3}", self.destination.pool.stock,self.origin.pool.stock,self.good,self.can_cover_fare(amount)); }');
ins(bulk,'        if capital < 1. || budget <= 0 { return None; }','        #[cfg(test)] if self.destination.pool.unit=="cshapes_gw_850" { eprintln!("PTRACE LIMIT stock={} src={} good={} cap={budget} amount={amount} capital={capital:.3} accept={}", self.destination.pool.stock,self.origin.pool.stock,self.good,capital>=1. && budget>0); }');
ins(st,'        self.local.get_mut(destination).unwrap().producer_cash -= value as f64;', '        #[cfg(test)] if receiver=="cshapes_gw_850" || origin=="cshapes_gw_850" {eprintln!("PTRACE SHIP t={now} id={id} dest={destination} src={source} good={} value={value} fare={fare} due={receipts_due} cash_after={} float_after={:.6} reorder_used={}",row.commodity,ledger.market_cash(&market.id),market.gold_reserve_units,'+(J?'used':'0')+');}');
if(J){
ins(la,'                    self.reorders.insert(id.clone(), draw);','                    #[cfg(test)] if node.unit=="cshapes_gw_850" {eprintln!("PTRACE AUTH t={minute} stock={id} granted={} requested={reorder} protect={protected} due={due:.6}",draw.left());}');
ins(la,'                let protected = (node.sales + due).ceil() as i64 - reorder;', '                #[cfg(test)] if node.unit=="cshapes_gw_850" {eprintln!("PTRACE RESTOCK t={minute} stock={id} requested={reorder} sales={} unpaid={due} commission={commission} withholding={withholding} wholesale={wholesale} balance={}",node.sales,ledger.market_cash(&market.id));}');
ins(mac,'        self.withdraw_float(shortfall as f64);','        #[cfg(test)] if self.id.contains("gw_850") || now<=1440 && reference.contains("industrial") {eprintln!("PTRACE ORDER t={now} market={} amount={amount} due={receipts_due} ref={reference} shortfall={shortfall} cash_after={} float_after={} backing_after={}",self.id,ledger.market_cash(&self.id),self.gold_reserve_units,self.convertible());}',true);
}
ins(la,'            let audit = market.wholesale_reserve_audit.as_mut().unwrap();\n            audit.rebate', '            #[cfg(test)] if node.unit=="cshapes_gw_850" {eprintln!("PTRACE FLOAT stock={id} commission={commission} withholding={withholding} rebate={rebate} after={} pcash={}",market.gold_reserve_units,node.producer_cash);}');
ins(la,'                self.local.get_mut(&id).unwrap().producer_cash += returned;', '                #[cfg(test)] if unit=="cshapes_gw_850" {eprintln!("PTRACE ADVANCE stock={id} returned={returned} after={}",market.gold_reserve_units);}');
for (const [file,value] of Object.entries(files)){
 const before=orig[file],after=before.includes('\r\n')?value.replace(/\n/g,'\r\n'):value;
 const lines=before.split(/\r?\n/);let i=0;
 for(const line of after.split(/\r?\n/))if(line===lines[i]) i++;
 if(i!==lines.length) throw new Error('source line altered '+file+' '+i);
 console.log(tag,file,sha(before),sha(after));
 if (process.argv.includes('--write'))fs.writeFileSync(path.join(dir,file),after);
}
}

