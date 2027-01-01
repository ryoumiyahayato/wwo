//! Daily issues for one treasury and one command priority. Quotes are local
//! to this call. Only a paid booking or an actual issue changes ownership.
use super::*;
use crate::{
    formal_bootstrap::{allocation::Claim, finance::armories::Draw},
    formal_ledger::MAX_AMOUNT, formal_macro::PRICE_SCALE,
};
use std::cmp::Reverse;

const FOOD:&str="preserved_food";
type Sources=Vec<(String,String,bool)>;
type Delivery=fn(&mut InitialWorld,&str,&str,i64)->(i64,i64);

struct Issue {
    id:String,
    sources:Sources,
    preposition:bool,
    rations:Option<RationIssue>,
    daily:BTreeMap<String,i64>,
    lines:std::ops::Range<usize>,
}

struct Request {
    unit:usize,
    good:String,
    need:i64,
    issued:i64,
    delayed:i64,
    freight:Option<Shipment>,
    fare:i64,
    offers:Vec<Offer>,
    quoted:i64,
    invoice:i64,
    marginal:i64,
    bought:i64,
    spent:i64,
}

struct Shipment {
    center:Option<String>,
    from:String,
    to:String,
    quantity:i64,
    fare:i64,
}

struct Offer {
    source:usize,
    good:String,
    quantity:i64,
    price:i64,
    ticks:i64,
}

fn bill(q:i64,ticks:i64)->i64 {
    crate::formal_household::demand::precise_expense(q as u64,ticks as u64)
        .min(MAX_AMOUNT as u64) as i64
}

impl Request {
    fn new(unit:usize,good:String,need:i64)->Self {
        Self {unit,good,need,issued:0,delayed:0,freight:None,fare:0,offers:Vec::new(),
            quoted:0,invoice:0,marginal:0,bought:0,spent:0}
    }

    fn open(&self)->i64 {
        self.need-self.issued-self.delayed-self.freight.as_ref().map_or(0,|f|f.quantity)
    }

    fn cash_claim(&self)->Claim<'_> {
        let fare=self.freight.as_ref().map_or(self.fare,|f|f.fare);
        let ceiling=self.invoice.saturating_add(fare).min(MAX_AMOUNT);
        let unpriced=self.open()-self.quoted;
        let extra=if self.marginal>0 { bill(unpriced,self.marginal) }
            else if let Some(f)=&self.freight {
                (i128::from(f.fare)*i128::from(unpriced)/i128::from(f.quantity))
                    .min(i128::from(MAX_AMOUNT)) as i64
            } else {0};
        Claim::new(&self.good,ceiling.saturating_add(extra).min(MAX_AMOUNT)).offered(ceiling)
    }
}

impl InitialWorld {
    pub(super) fn procure_army_group(&mut self,group:&[String],sites:&board::Sites,
        delivery:Option<Delivery>)->io::Result<()> {
        let day=self.clock.current_day();
        let mut ids=Vec::with_capacity(group.len());
        for id in group {
            let a=self.armies.units.get_mut(id).unwrap();
            if a.ordnance.last_day==Some(day) {continue;}
            if a.strength==0 && a.condition.wounded==0 {
                a.ordnance.last_day=Some(day);
                a.ordnance.last_spending=0;
                a.ordnance.rations=None;
                a.ordnance.last_bought_milli.clear();
                a.ordnance.close_field_issue();
                continue;
            }
            ids.push(id.clone());
        }
        let Some(first)=ids.first() else {return Ok(())};
        let owner=self.armies.units[first].government.clone();
        let payer=self.ledger.treasury_account(&owner)?;
        let opening=self.ledger.default_account(&owner).unwrap().available;
        self.rearm_present_group(&ids);
        let mut units=Vec::with_capacity(ids.len());
        let mut rows=Vec::new();
        for (i,id) in ids.into_iter().enumerate() {
            let start=rows.len();
            let a=&self.armies.units[&id];
            let sources=self.local_army_supply_sources(&id,sites);
            let daily=self.current_army_demand(&id);
            let mut demand=BTreeMap::<String,i64>::new();
            let book=&self.org_registry.allocation;
            for (g,n) in &daily {
                if !book.stopped(&id,g) { demand.insert(g.clone(),book.target(&id,g).limit(*n)); }
            }
            if a.strength>0 {
                for (g,n) in a.equipment_targets() {
                    if book.stopped(&id,&g) {continue;}
                    let owned=a.ordnance.equipment_milli.get(&g).copied().unwrap_or(0);
                    let missing=(book.target(&id,&g).limit(n)-owned).max(0);
                    let amount=demand.entry(g).or_default();
                    *amount=amount.saturating_add(missing).min(MAX_AMOUNT);
                }
            }
            let personnel=a.strength.checked_add(a.condition.wounded)
                .ok_or_else(||invalid("army ration headcount overflow"))?;
            let rations=if personnel==0 {None} else {
                let full=i64::try_from(i128::from(personnel)*i128::from(self.staple_weight_target()))
                    .ok().filter(|n|(1..=MAX_AMOUNT).contains(n)).ok_or_else(||invalid("口粮需求超限。"))?;
                if !book.stopped(&id,FOOD) {demand.insert(FOOD.into(),book.target(&id,FOOD).limit(full));}
                Some(RationIssue {payer:owner.clone(),personnel,required_milli:full,depot_food_milli:0,
                    linked:!sources.is_empty(),lots:Vec::new()})
            };
            for (g,n) in demand {
                if n<=0 {continue;}
                let mut row=Request::new(i,g,n);
                let good=row.good.as_str();
                let (landed,outstanding)=if good==FOOD {
                    (self.take_army_allocation(&id,good,n),self.in_transit_army_milli(&id,good))
                } else {delivery.map_or((0,0),|draw|draw(self,&id,good,n))};
                if !(0..=n).contains(&landed) || outstanding<0 {
                    return Err(invalid("invalid army freight delivery"));
                }
                row.issued=landed;
                row.delayed=outstanding.min(n-landed);
                if row.delayed>0 {self.resume_depot_freight(&id,good,n-landed)?;}
                rows.push(row);
            }
            let preposition=delivery.is_some() && self.preposition_due(&id,day);
            units.push(Issue{id,sources,preposition,rations,daily,lines:start..rows.len()});
        }
        self.draw_field_stores(&owner,&units,&mut rows,delivery.is_some(),false,true)?;
        self.fund_field_orders(&owner,&payer,&mut units,&mut rows,delivery.is_some(),false)?;
        if delivery.is_some() {
            for r in &mut rows {
                let unit=&units[r.unit];
                if unit.sources.is_empty() && r.freight.is_none() && r.open()>0 {
                    r.issued+=self.dispatch_motor_load(&owner,&unit.id,&r.good,r.open())?;
                }
            }
        }
        for unit in units {
            let range=unit.lines.clone();
            let id=unit.id.clone();
            self.close_field_day(unit,&rows[range],opening)?;
            if crate::calendar::date_at_day(day).0>=1944 {self.issue_assault(&id,day);}
        }
        Ok(())
    }

    // The direct depot command quotes only existing equipment gaps. It never
    // collects a daily ration, takes local stock, or closes a daily receipt.
    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn preposition_depot_equipment(&mut self,id:&str)->io::Result<()> {
        let Some(a)=self.armies.units.get(id) else {return Ok(())};
        if self.deployed_district(a).is_none() || self.army_unavailable_for_land(id)
            || !self.military_counter_public(a) || !self.army_supplied_by_home(a)
            || a.destination.is_some() || self.armies.engaged(id) {return Ok(());}
        let owner=a.government.clone();
        let mut rows=Vec::new();
        for (g,full) in a.equipment_targets() {
            if self.org_registry.allocation.stopped(id,&g) {continue;}
            let need=self.org_registry.allocation.target(id,&g).limit(full)
                -a.ordnance.equipment_milli.get(&g).copied().unwrap_or(0)
                -self.in_transit_army_milli(id,&g)-self.unissued_army_freight_milli(id,&g);
            if need>0 {rows.push(Request::new(0,g,need));}
        }
        let mut units=[Issue{id:id.into(),sources:vec![],preposition:true,rations:None,
            daily:BTreeMap::new(),lines:0..rows.len()}];
        let payer=self.ledger.treasury_account(&owner)?;
        self.draw_field_stores(&owner,&units,&mut rows,true,true,true)?;
        self.fund_field_orders(&owner,&payer,&mut units,&mut rows,true,true)
    }

    fn distribute_stock(&self,units:&[Issue],rows:&[Request],indices:&[usize],stock:i64)->Vec<i64> {
        let claims=indices.iter().map(|&i|{
            let r=&rows[i];
            (units[r.unit].id.as_str(),Claim::new(&r.good,r.open()-r.quoted))
        }).collect::<Vec<_>>();
        self.org_registry.allocation.split_shared(stock,&claims)
    }

    // A store is shared only by units actually entitled to draw from it.
    // Remote shares are offers. Debit the bin only after the train or ship
    // has accepted and charged that particular load.
    fn draw_field_stores(&mut self,owner:&str,units:&[Issue],rows:&mut [Request],
        ordinary:bool,preview:bool,new_routes:bool)->io::Result<()> {
        let mut local=BTreeMap::<_,Vec<usize>>::new();
        let mut requests=BTreeMap::<String,Vec<usize>>::new();
        for (i,r) in rows.iter().enumerate() {
            if r.open()==0 || !ordinary && r.good!=FOOD {continue;}
            if !preview && self.armies.local_arsenals.contains_key(owner)
                && matches!(r.good.as_str(),"small_arms"|"machinery"|"ammunition") {
                if let Some(d)=self.local_arsenal_district(&units[r.unit].id) {
                    local.entry((d,r.good.clone())).or_default().push(i);
                }
            }
            requests.entry(r.good.clone()).or_default().push(i);
        }
        for ((d,g),indices) in local {
            let Some(stock)=self.local_issue_stock(owner,d,&g).map(|n|*n) else {continue};
            let grants=self.distribute_stock(units,rows,&indices,stock);
            let bin=self.local_issue_stock(owner,d,&g).unwrap();
            for (i,n) in indices.into_iter().zip(grants) {
                rows[i].issued+=n;
                *bin-=n;
            }
        }
        let mut terminals=BTreeMap::new();
        let mut capital=None;
        for (good,indices) in requests {
            let mut bins=self.treasury_arms(owner,&good)
                .map(|(c,d,n)|(Some(c.to_owned()),d,n)).collect::<Vec<_>>();
            if let Some(&stock)=self.military_depot(owner).and_then(|s|s.get(&good)).filter(|n|**n>0) {
                let from=capital.get_or_insert_with(||self.depot_service_station(owner).map(str::to_owned));
                if let Some(d)=from.as_ref().and_then(|s|
                    self.administrative_opening.station_district(self.transport.network(),s)) {
                    bins.push((None,d,stock));
                }
            }
            if bins.is_empty() {continue;}
            // District and distant requisitions compete for each physical
            // bin. A remote claim needs a usable service before it can
            // displace any local issue. A provisional quote holds no cargo.
            for (center,site,stock) in bins {
                let from=if let Some(c)=center.as_ref() {
                    let network=self.transport.network();
                    c.strip_prefix("market:center:").and_then(|s|network.routing_node(s))
                        .filter(|s|self.administrative_opening.station_district(network,s)==Some(site))
                        .map(str::to_owned)
                } else {capital.clone().flatten()};
                let mut eligible=Vec::new();
                let mut claims=Vec::new();
                for &i in &indices {
                    let r=&rows[i];
                    if r.need==r.issued+r.delayed {continue;}
                    let id=&units[r.unit].id;
                    let a=&self.armies.units[id];
                    let Some(d)=self.deployed_district(a) else {continue};
                    let remote=d!=site;
                    if remote && (!new_routes || r.freight.is_some() || from.is_none()) {continue;}
                    if center.is_some() {
                        if !self.treasury_issue_authorized(id,&good) || self.supply_controller(d)!=Some(owner)
                            || !self.administration().get(d).is_some_and(|s|
                                s.controlling_government_org_id.as_deref()==Some(owner)
                                && s.occupation==crate::administrative::Occupation::Unoccupied) {continue;}
                    } else if !self.army_supplied_by_home(a) || !self.military_counter_public(a)
                        || a.destination.is_some() {continue;}
                    if remote || center.is_none() {
                        let terminal=terminals.entry(r.unit).or_insert_with(||
                            self.controlled_logistics_station(owner,d,a.point).map(str::to_owned));
                        if terminal.is_none() {continue;}
                    }
                    // A later bin can be in this unit's own district. A
                    // remote quote has no claim against free local stock.
                    let mut claim=Claim::new(&good,r.need-r.issued-r.delayed);
                    let route=if remote {
                        let to=terminals[&r.unit].as_ref().unwrap();
                        let Some((n,plan))=self.quote_depot_freight(owner,id,from.as_ref().unwrap(),to,
                            &good,stock.min(r.open()))? else {continue};
                        claim=claim.offered(n);
                        Some((n,plan.fare_centimes()))
                    } else {None};
                    eligible.push((i,route));
                    claims.push((id.as_str(),claim));
                }
                let grants=self.org_registry.allocation.split_shared(stock,&claims);
                for ((i,route),n) in eligible.into_iter().zip(grants) {
                    if n==0 {continue;}
                    let r=&mut rows[i];
                    let id=&units[r.unit].id;
                    if let Some((quoted,fare))=route {
                        let from=from.as_ref().unwrap();
                        let to=terminals[&r.unit].as_ref().unwrap();
                        let (quantity,fare)=if quoted==n {(n,fare)} else {
                            let Some((part,plan))=self.quote_depot_freight(owner,id,from,to,&good,n)?
                                else {continue};
                            (part,plan.fare_centimes())
                        };
                        r.freight=Some(Shipment{center:center.clone(),from:from.clone(),to:to.clone(),
                            quantity,fare});
                    } else {
                        if !preview {self.debit_store(owner,id,&good,center.as_deref(),n,Draw::Supply);}
                        r.issued+=n;
                    }
                }
            }
            for i in indices {
                let r=&mut rows[i];
                let Some(mut f)=r.freight.take() else {continue};
                let need=r.open();
                if need==0 {continue;}
                if need<f.quantity {
                    let Some((n,plan))=self.quote_depot_freight(owner,&units[r.unit].id,&f.from,
                        &f.to,&good,need)? else {continue};
                    f.quantity=n;
                    f.fare=plan.fare_centimes();
                }
                r.freight=Some(f);
            }
        }
        Ok(())
    }

    pub(super) fn debit_store(&mut self,owner:&str,id:&str,good:&str,center:Option<&str>,n:i64,kind:Draw) {
        if let Some(c)=center {
            self.draw_treasury_arms(owner,good,c,id,n,kind);
        } else {
            let depot=self.armies.depots.get_mut(owner).unwrap();
            let balance=depot.get_mut(good).unwrap();
            *balance-=n;
            if *balance==0 {depot.remove(good);}
            if depot.is_empty() {self.armies.depots.remove(owner);}
        }
    }

    // Price each stock bin once per competing request. Feed and rations
    // at the same centre can both require maize; its shelf is shared too.
    fn quote_field_markets(&self,units:&[Issue],rows:&mut [Request]) {
        let mut shelves=BTreeMap::<_,BTreeMap<usize,(usize,i64)>>::new();
        for (i,r) in rows.iter_mut().enumerate() {
            r.offers.clear();
            r.quoted=0;
            r.invoice=0;
            r.marginal=0;
            if r.open()==0 {continue;}
            let u=&units[r.unit];
            if r.good==FOOD {
                for (ticks,rank,g,_,price) in self.staple_offers(&u.id,&u.sources) {
                    shelves.entry((ticks,u.sources[rank].1.clone(),g.to_owned())).or_default()
                        .entry(i).or_insert((rank,price));
                }
            } else {
                for (rank,(unit,center,_)) in u.sources.iter().enumerate() {
                    let Some(s)=self.macro_economy.local_good(center,&r.good) else {continue};
                    if !s.inventory.is_finite() || s.inventory<0.001 {continue;}
                    let Some(price)=self.army_supply_price(&u.id,unit,center,&r.good) else {continue};
                    let ticks=s.ask_ticks_at(price);
                    if ticks<=0 {continue;}
                    shelves.entry((ticks,center.clone(),r.good.clone())).or_default()
                        .entry(i).or_insert((rank,price));
                }
            }
        }
        for ((ticks,center,g),offers) in shelves {
            let stock=self.macro_economy.local_good(&center,&g).unwrap();
            let available=(stock.inventory*1000.).floor().min(MAX_AMOUNT as f64) as i64;
            let indices=offers.keys().copied().filter(|&i|rows[i].quoted<rows[i].open()).collect::<Vec<_>>();
            let shares=self.distribute_stock(units,rows,&indices,available);
            for (i,n) in indices.into_iter().zip(shares) {
                let r=&mut rows[i];
                r.marginal=ticks;
                if n<=0 {continue;}
                let (source,price)=offers[&i];
                r.quoted+=n;
                r.invoice=r.invoice.saturating_add(bill(n,ticks)).min(MAX_AMOUNT);
                r.offers.push(Offer{source,good:g.clone(),quantity:n,price,ticks});
            }
        }
    }

    fn field_grants(&self,units:&[Issue],rows:&[Request],cash:i64)->Vec<i64> {
        let claims=rows.iter().map(|r|(units[r.unit].id.as_str(),r.cash_claim())).collect::<Vec<_>>();
        self.org_registry.allocation.split_shared(cash,&claims)
    }

    fn fund_field_orders(&mut self,owner:&str,payer:&str,units:&mut [Issue],rows:&mut [Request],
        ordinary:bool,only_dispatch:bool)->io::Result<()> {
        if !only_dispatch {self.quote_field_markets(units,rows);}
        let invoice=rows.iter().fold(0i64,|sum,r|sum.saturating_add(r.invoice)
            .saturating_add(r.freight.as_ref().map_or(0,|f|f.fare)).min(MAX_AMOUNT));
        if invoice<=0 {return Ok(());}
        let day=self.clock.current_day();
        let unit=units.iter().find_map(|u|u.sources.first().map(|s|s.0.as_str()))
            .or_else(||self.organization(owner).map(|o|o.unit.as_str())).map(str::to_owned);
        // One financing review only. Do not fund a second loan against a
        // failed dispatch or draw against a protected wartime reserve.
        let finance=if only_dispatch || unit.is_none() {0} else {invoice};
        let cash=self.field_purchase_cash(owner,unit.as_deref().unwrap_or(""),finance,
            &format!("ordnance:{}:{day}",units[0].id))?;
        let mut grants=self.field_grants(units,rows,cash);
        let mut queue=rows.iter().enumerate().filter_map(|(i,r)|r.freight.as_ref().map(|_|i)).collect::<Vec<_>>();
        let mut marked=BTreeSet::new();
        let book=&self.org_registry.allocation;
        queue.sort_by_key(|&i|{
            let r=&rows[i];
            let u=&units[r.unit];
            (book.priority(&u.id,&r.good),Reverse(grants[i]),book.last_served(&u.id,&r.good))
        });
        // Weekly equipment staging breaks a tie for one existing equipment
        // request. It cannot displace a higher tier or exceed that grant.
        let first=queue.iter().copied().filter(|&i|{
            let r=&rows[i];
            units[r.unit].preposition && super::ordnance::EQUIPMENT.contains(&r.good.as_str())
                && marked.insert(r.unit)
        }).collect::<BTreeSet<_>>();
        queue.sort_by_key(|&i|(book.priority(&units[rows[i].unit].id,&rows[i].good),!first.contains(&i)));
        let mut remaining=cash;
        let mut changed=false;
        let mut unbooked=BTreeMap::new();
        for i in queue {
            let r=&mut rows[i];
            let u=&units[r.unit];
            let f=r.freight.take().unwrap();
            let (n,paid)=self.book_depot_freight(owner,&u.id,&f.from,&f.to,&r.good,
                f.quantity,grants[i].min(remaining))?;
            if n>0 {
                self.debit_store(owner,&u.id,&r.good,f.center.as_deref(),n,Draw::Dispatch);
                remaining-=paid;
                r.delayed+=n;
                r.fare=paid;
                if only_dispatch {return Ok(());}
            }
            changed|=n!=f.quantity || paid!=f.fare;
            if n==0 && grants[i]<f.fare {
                // A fractional award can be below the price of one load
                // slot. Only unused grants of this tier may fund a retry.
                let tier=self.org_registry.allocation.priority(&u.id,&r.good);
                let (free,waiting)=unbooked.entry(tier).or_insert((0i64,Vec::new()));
                *free+=(grants[i]-r.invoice).max(0);
                waiting.push((i,f));
            }
        }
        for (_, (mut free,mut waiting)) in unbooked {
            // Equal awards rotate after actual delivery. Keep the original
            // staging order as the last tie-break. At most one new quote per
            // rejected share. No paid leg is submitted again.
            let book=&self.org_registry.allocation;
            waiting.sort_by_key(|(i,_)| {
                let r=&rows[*i];
                (book.last_served(&units[r.unit].id,&r.good),Reverse(grants[*i]))
            });
            for (i,f) in waiting {
                let r=&mut rows[i];
                let cap=free.min(remaining);
                if cap<=grants[i] {continue;}
                let u=&units[r.unit];
                let (n,paid)=self.book_depot_freight(owner,&u.id,&f.from,&f.to,&r.good,
                    f.quantity,cap)?;
                if n==0 {continue;}
                self.debit_store(owner,&u.id,&r.good,f.center.as_deref(),n,Draw::Dispatch);
                remaining-=paid;
                free-=paid;
                r.delayed+=n;
                r.fare=paid;
                if only_dispatch {return Ok(());}
            }
        }
        if only_dispatch {return Ok(());}
        if changed {
            // Price only the uncovered balance. Actual freight has already
            // consumed part of each award and cannot be paid or awarded twice.
            for row in rows.iter_mut() {row.quoted=0;}
            self.draw_field_stores(owner,units,rows,ordinary,false,false)?;
            self.quote_field_markets(units,rows);
            grants=self.field_grants(units,rows,cash);
        }
        remaining=remaining.min(self.ledger.default_account(owner).map_or(0,|a|a.available));
        let mut offers=Vec::new();
        for (i,r) in rows.iter().enumerate() {
            grants[i]=(grants[i]-r.fare).max(0).min(r.invoice);
            offers.push((units[r.unit].id.as_str(),Claim::new(&r.good,grants[i])));
        }
        if grants.iter().map(|&n|i128::from(n)).sum::<i128>()>i128::from(remaining) {
            grants=self.org_registry.allocation.split_shared(remaining,&offers);
        }
        let minute=self.clock.snapshot().total_minutes;
        for (r,mut grant) in rows.iter_mut().zip(grants) {
            let u=&mut units[r.unit];
            for offer in &r.offers {
                if grant<=0 {break;}
                let (unit,center,_)=&u.sources[offer.source];
                let g=&offer.good;
                let stock=self.macro_economy.local_good(center,g).unwrap();
                let available=(stock.inventory*1000.).floor() as i64;
                let affordable=(i128::from(grant)*1000*i128::from(PRICE_SCALE)/i128::from(offer.ticks))
                    .min(i128::from(MAX_AMOUNT)) as i64;
                let n=offer.quantity.min(available).min(affordable);
                if n<=0 {continue;}
                let paid=if r.good==FOOD {
                    self.settle_staple_lot(&u.id,payer,u.rations.as_mut().unwrap(),unit,center,g,n,offer.price,offer.ticks)?
                } else {
                    let market=self.macro_economy.markets()[unit].id.clone();
                    let quote=self.macro_economy.retail_quote(unit,center,g,n,offer.price)?;
                    let reference=format!("ordnance:{}:{day}:{center}:{g}",u.id);
                    self.ledger.ensure_market_seller(&market)?;
                    let to=format!("account:market_receipts:{market}");
                    let ledger=&mut self.ledger;
                    self.macro_economy.sell_existing_stock(unit,&market,quote,offer.price,|amount|
                        ledger.transfer(&reference,payer,&to,amount,minute,"purchase",&u.id))?.0
                };
                r.bought+=n;
                r.spent+=paid;
                grant-=paid;
            }
        }
        Ok(())
    }

    fn close_field_day(&mut self,unit:Issue,rows:&[Request],opening_cash:i64)->io::Result<()> {
        let day=self.clock.current_day();
        let id=unit.id.as_str();
        let rail=unit.sources.iter().any(|(_,_,r)|*r);
        let a=&self.armies.units[id];
        let owner=a.government.clone();
        let war=self.active_opponent(&owner).is_some() && !a.ordnance.peacetime;
        let mut demand=BTreeMap::new();
        let mut allocated=BTreeMap::new();
        let mut delayed=BTreeMap::new();
        let mut bought=BTreeMap::new();
        let mut spending=0i64;
        let mut treasury_shortfall=false;
        let mut rations=unit.rations;
        let consumables=unit.daily;
        for r in rows {
            spending+=r.spent;
            treasury_shortfall|=r.spent<r.invoice;
            if r.good==FOOD {
                let issue=rations.as_mut().unwrap();
                issue.depot_food_milli=r.issued;
                self.org_registry.allocation.observe(id,FOOD,day,r.need,issue.issued_milli(),"千分单位");
                continue;
            }
            demand.insert(r.good.clone(),r.need);
            if r.issued>0 {allocated.insert(r.good.clone(),r.issued);}
            if r.delayed>0 {delayed.insert(r.good.clone(),r.delayed);}
            if r.bought>0 {bought.insert(r.good.clone(),r.bought);}
        }
        // Installed parts cover today's maintenance only. They do not enter
        // battle stores and cannot fill a durable equipment vacancy.
        let repaired=if war && a.strength>0 && demand.contains_key("steel") {
            let daily=self.org_registry.allocation.target(id,"steel").limit(consumables.get("steel").copied().unwrap_or(0));
            let gap=daily-allocated.get("steel").copied().unwrap_or(0)-bought.get("steel").copied().unwrap_or(0)
                -delayed.get("steel").copied().unwrap_or(0);
            let (fitted,cost)=self.install_field_parts(id,&unit.sources,gap)?;
            spending+=cost;
            fitted
        } else {0};
        let army = self.armies.units.get_mut(id).unwrap();
        army.ordnance.rations = rations;
        if army.strength==0 {
            let issue=&mut army.ordnance;
            issue.last_day=Some(day);
            issue.last_spending=spending;
            issue.last_bought_milli.clear();
            issue.close_field_issue();
            return Ok(());
        }
        let issued = |good:&str| bought.get(good).copied().unwrap_or(0)
            + allocated.get(good).copied().unwrap_or(0);
        for (good,required) in &demand {
            self.org_registry.allocation.observe(id,good,day,*required,issued(good),"千分单位");
        }
        let mut ammo = 10_000u16;
        let mut maintenance = 10_000u16;
        army.ordnance.field_stores_milli.clear();
        for (good, n) in &consumables {
            // Steel is both a daily issue and durable equipment. Use the
            // authorized daily share, keeping full demand for readiness.
            let daily = self.org_registry.allocation.target(id,good).limit(*n);
            let got = issued(good).min(daily);
            if got > 0 && good != "maize" {
                army.ordnance.field_stores_milli.insert(good.clone(), got);
            }
            let served=if good=="steel" {got+repaired} else {got};
            let ratio = (i128::from(served) * 10_000 / i128::from(*n)) as u16;
            if good == "ammunition" { ammo = ratio; } else { maintenance = maintenance.min(ratio); }
        }
        for good in super::ordnance::EQUIPMENT {
            let received = issued(good)
                .saturating_sub(army.ordnance.field_stores_milli.get(good).copied().unwrap_or(0));
            *army.ordnance.equipment_milli.entry(good.into()).or_default() += received;
        }
        army.ordnance.equipment_bp = army.equipment_coverage();
        army.ordnance.ammunition_bp = ammo;
        army.ordnance.maintenance_bp = maintenance;
        army.ordnance.last_day = Some(day);
        army.ordnance.rail_supported = rail;
        army.ordnance.last_demand_milli = demand;
        army.ordnance.last_bought_milli = bought;
        army.ordnance.last_allocated_milli = allocated;
        army.ordnance.last_delayed_milli = delayed;
        army.ordnance.last_spending = spending;
        army.ordnance.mobilized = war && army.ordnance.equipment_bp == 10_000;
        let shortage = 10_000 - ammo.min(maintenance).min(army.ordnance.equipment_bp);
        army.morale = army.morale.min(30 + (u32::from(10_000 - shortage) * 7 / 1000) as u8);
        let country = self.armies.war.countries.entry(owner).or_default();
        country.daily_spending = country.daily_spending.saturating_add(spending).min(MAX_AMOUNT);
        country.fiscal_pressure |= treasury_shortfall
            || spending > 0 && i128::from(spending) * 10 >= i128::from(opening_cash);
        self.observe_service_issue(id,&unit.sources);
        Ok(())
    }
}
