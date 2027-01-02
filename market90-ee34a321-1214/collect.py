from pathlib import Path
import sys
d=Path(__file__).parent
r=Path('rust/strategic-host/src')
def load(name):
 global p,t,sep
 p=r/name
 b=p.read_bytes()
 sep='\r\n' if b'\r\n' in b else '\n'
 if not (d/(p.name+'.before')).exists(): (d/(p.name+'.before')).write_bytes(b)
 t=(d/(p.name+'.before')).read_text(encoding='utf8')
def add(q,j,after=False):
 global t
 assert t.count(q)==1,(q,t.count(q))
 t=t.replace(q,q+'\n'+j if after else j+'\n'+q)
def save():
 v=t.replace('\n',sep).encode()
 p.write_bytes(v)
 (d/(p.name+'.temp')).write_bytes(v)
load('formal_bootstrap/market_stability_soak.rs')
add('fn ratio(n: f64, d: f64) -> Option<f64> {','include!("'+(d/'observe.rs').as_posix()+'");')
add('    for day in 1..=DAYS {','''    *OUT.lock().unwrap()=Some(io::BufWriter::with_capacity(1048576,File::create_new(report.dir.join("detail.tsv"))?));
    extra90(&world);''')
add('        let tick = Instant::now();','        DAY.store(day,Ordering::Relaxed);')
add('        report.record(&world, tape, step.as_secs_f64(), start.elapsed().as_secs_f64())?;', '        extra90(&world);')
add('        let units = classes.iter().sum::<u64>() as f64 / 1000.;',r'''        soak_dummy90(id,classes);''')
t+=r'''
fn soak_dummy90(id:&str,c:[u64;5]){log90(format_args!("H\t{}\t{}\t{}\t{}\t{}\t{}",id,c[0],c[1],c[2],c[3],c[4]));}
'''
save()
load('formal_macro/local.rs')
add('            let audit = recording.then(soak::LocalTape::begin);','            #[cfg(test)] if recording {soak::SITE.with_borrow_mut(|k|k.clone_from(id));}',True)
add('            row.clear_price(g, traded, open_bids, previous[i], gap);',r'''            #[cfg(test)] if soak::recording(){soak::SITE.with_borrow(|k|soak::log90(format_args!("Q\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",k,g.commodity_id,row.unit_price(),traded,open_bids,previous[i],gap,import_quotes[i],row.inventory,row.produced,row.imports,free_meals[i])));}''')
add('            if process.inputs.is_empty() {\n                let (primary, units) = process.outputs[0];',r'''            #[cfg(test)] let pre90=batches;''')
add('            let hours = batches * process.hours / capacity;',r'''            #[cfg(test)] if orders>0. && (margin<=0. || pre90>batches+1e-9) {for &(o,_) in &process.outputs {soak::SITE.with_borrow(|k|soak::log90(format_args!("B\t{}\t{}\t{}\t{}\t{}\t{}",k,goods[o].commodity_id,orders,margin,pre90,batches)));}}''')
add('                let mut actual = batches * fraction;',r'''                #[cfg(test)] let mut block90="";''',True)
add('                    actual = actual.min(rows[i].inventory / q);',r'''                    #[cfg(test)] if actual>rows[i].inventory/q {block90=&goods[i].commodity_id;}''')
add('                if retry {\n                    // Failed kits',r'''                #[cfg(test)] let raw90=actual;''')
add('                    actual = actual.min((pop.hours - self.worked_hours).max(0.) * batches / hours);',r'''                    #[cfg(test)] if actual>(pop.hours-self.worked_hours).max(0.)*batches/hours {block90="LABOR";}''')
add('                        actual = actual.min((self.producer_cash - plant_wages - wages).max(0.) / rate);',r'''                        #[cfg(test)] if actual>(self.producer_cash-plant_wages-wages).max(0.)/rate {block90="CASH";}''')
add('                let mut added_value = 0.;',r'''                #[cfg(test)] if actual+1e-9<batches*fraction {for &(o,u) in &process.outputs {soak::SITE.with_borrow(|k|soak::log90(format_args!("I\t{}\t{}\t{}\t{}\t{}\t{}",k,goods[o].commodity_id,if block90=="" {"RESOURCE"}else{block90},(batches*fraction-actual)*u,raw90,retry as u8)));}}''')
add('                market.gold_reserve_units -= returned;',r'''                #[cfg(test)] soak::log90(format_args!("V\t{}\t{}\t{}",id,shortfall,returned));''')

add('        let next = (price * (1. + change)).clamp(floor, ceiling);',r'''        #[cfg(test)] if change>=MAX_MARKUP || change<=-NORMAL_STEP || next>=ceiling || next<=floor {soak::SITE.with_borrow(|k|soak::log90(format_args!("Y\t{}\t{}\t{}\t{}\t{}\t{}\t{}",k,good.commodity_id,change,price,next,floor,ceiling)));}''',True)
save()
load('formal_bootstrap/bulk_trade.rs')
log='super::market_stability_soak::log90'
add('            let mut replacement = f64::INFINITY;',r'''            #[cfg(test)] let mut z90=[0u32;4];''')
add('                let ordinary = ask < local_price;',r'''                #[cfg(test)] if from!=*to && supply>=0.001 {z90[0]+=1;}''')
add('                let access = by_source[index].get_or_insert_with(|| {',r'''                #[cfg(test)] if supply>=0.001 {z90[1]+=1;}''')
add('                let route_units = mass.units_fitting(rate.slots);',r'''                #[cfg(test)] if supply>=0.001 {z90[2]+=1;}''')
add('                        list.push(offer(wholesale, local_price, restock));','                        #[cfg(test)] {z90[3]+=1;}')
add('                        list.push(offer(price, bid, quantity));','                        #[cfg(test)] {z90[3]+=1;}')
add('            if replacement.is_finite() && replacement > local_price {',r'''            #[cfg(test)] if want_orders || pricing {LOG(format_args!("R\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",key,good,pricing as u8,local_price,replacement,need,incoming,z90[0],z90[1],z90[2],z90[3]));}'''.replace('LOG',log))
add('        let carriers = self.bulk_carriers();',r'''        #[cfg(test)] let mut fail90=BTreeMap::<(&str,&str),[u32;8]>::new();''')
add('                if !offer.can_cover_fare(amount) || (path.full && (!candidate.spot || path.wider_full)) { continue; }',r'''                #[cfg(test)] {let a=fail90.entry((&offer.destination.stock,&offer.good)).or_default();a[0]+=1;if !offer.can_cover_fare(amount){a[1]+=1;}else if path.full&&(!candidate.spot||path.wider_full){a[2]+=1;}}''')
add('                batch.push((candidate, amount, budget));',r'''                #[cfg(test)] {let a=fail90.entry((&offer.destination.stock,&offer.good)).or_default();if path.primary.is_none(){a[3]+=1;}else if budget<=0 || self.macro_economy.local[&offer.destination.stock].producer_cash<1. {a[4]+=1;}}''')
add('                let Some(Lot { units, value, landed, plan }) = result else { continue };',r'''                #[cfg(test)] if result.is_none(){fail90.entry((&offer.destination.stock,&offer.good)).or_default()[if path.full {5}else{6}]+=1;}''')
add('                let plan = assign_carrier(plan, &carriers);',r'''                #[cfg(test)] {fail90.entry((&offer.destination.stock,&offer.good)).or_default()[7]+=1;LOG(format_args!("T\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",offer.origin.stock,offer.destination.stock,offer.good,units,value,plan.fare_centimes(),landed,offer.bid,plan.arrival_minute(),plan.route().legs.len(),offer.aggregate as u8));}'''.replace('LOG',log))
add('        for (label, elapsed) in ["dispatch_primary", "dispatch_wider", "quote_routes", "commit_auction"].into_iter().zip(phases) {',r'''        #[cfg(test)] for ((k,g),[a,b,c,d,e,f,h,i]) in fail90{LOG(format_args!("X\t{k}\t{g}\t{a}\t{b}\t{c}\t{d}\t{e}\t{f}\t{h}\t{i}"));}'''.replace('LOG',log))
save()
load('formal_trade_arbitrage.rs')
add('        let merchants = self.freight_merchants();',r'''        #[cfg(test)] crate::formal_bootstrap::market_stability_soak::log90(format_args!("M\t{}",merchants.len()));''',True)
add('        let profit = bid.amount_centimes - ask.amount_centimes - fare - duties - loss;',r'''        #[cfg(test)] crate::formal_bootstrap::market_stability_soak::log90(format_args!("J\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",good,quantity,ask.amount_centimes,bid.amount_centimes,fare,duties,loss,profit));''',True)
save()

load('formal_finance.rs')
add('            let dues = self.import_duties(&row.origin, &row.destination, places, row.value_centimes);',r'''            #[cfg(test)] crate::formal_bootstrap::market_stability_soak::log90(format_args!("D\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",row.id,self.macro_economy.receiving_market(row),row.commodity,row.units,row.value_centimes,row.carriage.as_ref().map_or(0,|c|c.fare_centimes),dues.iter().map(|x|x.1).sum::<i64>(),row.dispatch_hour));''',True)
save()
load('formal_counter.rs')
add('            self.counters.recent.entry(order.shop).or_default().insert(order.customer, Outcome {',r'''            #[cfg(test)] crate::formal_bootstrap::market_stability_soak::log90(format_args!("C\t{}\t{}\t{}\t{}\t{}",id,order.good,order.quantity_milli,minute-order.placed,serde_json::to_string(&settlement).unwrap()));''')
save()
