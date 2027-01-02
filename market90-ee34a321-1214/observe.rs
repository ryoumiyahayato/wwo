use std::sync::{Mutex,atomic::{AtomicI64,Ordering}};
static DAY:AtomicI64=AtomicI64::new(0);
static OUT:Mutex<Option<io::BufWriter<File>>>=Mutex::new(None);
pub(crate) fn log90(args:std::fmt::Arguments) {
    if let Some(f)=OUT.lock().unwrap().as_mut(){writeln!(f,"{}\t{}",DAY.load(Ordering::Relaxed),args).unwrap();}
}
fn extra90(w:&InitialWorld) {
    let e=w.macro_economy();
    if w.clock().current_day()==90 {for g in e.trade_catalogue() {for (day,b) in e.daily_trades(crate::formal_macro::MarketScope::Global,g){log90(format_args!("K\t{}\t{}\t{}\t{}",day,g,b.map_or(0.,|x|x.volume),b.and_then(|x|x.vwap()).unwrap_or(0.)));}}}
    let mut acc=BTreeMap::<&str,[i64;3]>::new();
    for (_,role,cash) in w.ledger().cash_accounts(){let r=acc.entry(role).or_default();r[0]+=1;r[1]+=i64::from(cash==0);r[2]+=cash;}
    for (k,[a,b,c]) in acc{log90(format_args!("A\t{k}\t{a}\t{b}\t{c}"));}
    log90(format_args!("W\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", w.population().global_total(),w.named_people().count(),w.private_credit().banks().count(),w.private_credit().loans().count(),w.private_credit().loans().filter(|l|l.personal.is_none()&&!l.closed).count(),e.settled_cargo().len(),e.last_arrivals().len(),e.local.len(),e.local.values().filter(|n|n.class_accounts.is_some()).count(),serde_json::to_string(&serde_json::to_value(&w.counters).unwrap()["orders"]).unwrap()));
    log90(format_args!("F\t{}",serde_json::to_string(&w.freight).unwrap()));
    for l in w.private_credit().loans(){log90(format_args!("L\t{}",serde_json::to_string(l).unwrap()));}
    for (p,_) in w.industrial_plants(){
        let id=p.firm();let n=w.enterprises.industry_daily_batches.get(&id).copied().unwrap_or_default();
        let s=w.stopped_plant_attributions().get(&id);
        log90(format_args!("P\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",id,p.polity,p.recipe,p.daily_capacity,n,serde_json::to_string(&p.outputs).unwrap(),serde_json::to_string(&s).unwrap(),p.account()));
    }
    for x in e.shipments(){
        let c=x.carriage.as_ref();
        log90(format_args!("S\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",x.id,x.commodity,x.dispatch_hour,x.arrival_hour,c.is_some_and(|a|a.held) as u8,x.units,x.origin,x.destination));
    }
    for (k,node) in &e.local {
        if let Some((s,c))=e.household_flows(k){log90(format_args!("U\t{}\t{}\t{}\t{}\t{}",k,s.produced_kg,s.available_to_retain_kg,c.food_grams,c.spent_centimes));}
        log90(format_args!("N\t{}\t{}\t{}\t{}\t{}",k,node.unit,node.producer_cash,node.household_cash,node.residents_served));
        for (g,r) in &node.goods{
            let (paid,open)=e.commissioned_orders(k,g);
            let [h,u]=node.funded_household_orders(g);
            log90(format_args!("G\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",k,g,r.inventory,r.produced,r.demanded,r.consumed,r.unmet,r.imports,r.exports,r.unit_price(),paid-node.paid_order_rate(g),open,h,u,node.input_orders.get(g).copied().unwrap_or_default(),node.export_bids.get(g).copied().unwrap_or_default(),e.industrial_input_price(k,g),e.target_stock_days(g).unwrap(),e.commodity_info(g).unwrap().1,node.paid_order_rate(g)));
        }
    }
    OUT.lock().unwrap().as_mut().unwrap().flush().unwrap();
}
thread_local! {pub(crate) static SITE:RefCell<String>=RefCell::new(String::new());}
