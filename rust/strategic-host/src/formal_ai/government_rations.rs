use super::*;
use crate::formal_bootstrap::allocation::{Claim,RationWait,Satisfaction};
use crate::formal_household::demand::precise_expense;

const KEY:&str="rations";

// Enabled only by the long-running world observation. No extra route queries.
#[cfg(test)]
#[derive(Default)]
struct RationObservation {
    totals: [i64; 3],
    outcomes: BTreeMap<&'static str, usize>,
    reviews: BTreeMap<String,(i64,i64,usize,&'static str)>,
    sites: BTreeMap<String,(i64,String,i64,usize,String)>,
    quotes: BTreeMap<String,Vec<(usize,String,String,i64,String)>>,
    fiscal: BTreeMap<String,(i64,&'static str)>,
}

#[cfg(test)]
thread_local! {
    static OBSERVATION: std::cell::RefCell<Option<RationObservation>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn observe(f: impl FnOnce(&mut RationObservation)) {
    OBSERVATION.with(|slot| { if let Some(sample)=slot.borrow_mut().as_mut() { f(sample); } });
}

#[cfg(test)]
impl InitialWorld {
    pub(in crate::formal_bootstrap) fn start_ration_observation(&self) {
        OBSERVATION.with(|slot| *slot.borrow_mut()=Some(RationObservation::default()));
    }

    pub(super) fn observe_fiscal_review(&self,owner:&str,reason:&'static str) {
        observe(|o| {o.fiscal.insert(owner.into(),(self.clock.current_day(),reason));});
    }

    pub(in crate::formal_bootstrap) fn report_ration_site(&self, center:&str, place:&str, person:&str) {
        observe(|o| {
            let node=&self.macro_economy.local[center];
            let stop=center.strip_prefix("market:center:").or_else(||self.transport.network().area_node(&node.unit)).unwrap_or(place);
            let station=self.administrative_opening.station_district(self.transport.network(),stop);
            let control=station.and_then(|d|self.administration().get(d))
                .map(|s|(s.controlling_government_org_id.as_deref(),s.contested));
            let mut owners=BTreeSet::new();
            if let Some(book)=self.administrative_market_book() {
                let mut unresolved=Vec::new();
                let mut examples=Vec::new();
                for &d in book.center_districts.get(center).into_iter().flatten() {
                    let state=self.administration().get(d);
                    if let Some(owner)=state.filter(|s|!s.contested)
                        .and_then(|s|s.controlling_government_org_id.as_deref()) {
                        if owners.insert(owner) && station.is_none() && examples.len()<3 {
                            examples.push((self.administrative_opening.region_id(d),owner));
                        }
                    }
                    else if station.is_none() && unresolved.len()<3 {
                        unresolved.push((self.administrative_opening.region_id(d),match state {
                            None=>"missing",Some(s) if s.contested=>"contested",_=>"uncontrolled",
                        }));
                    }
                }
                if station.is_none() && (owners.len()!=1 || !unresolved.is_empty()) {
                    println!("relief catchment {center} owners {examples:?} unresolved {unresolved:?}");
                }
            }
            if let Some((Some(id),false))=control {owners.insert(id);}
            if owners.is_empty() {owners.extend(self.regime_office_for(person));}
            let review=owners.iter().take(2).map(|&id|(id,o.fiscal.get(id),o.reviews.get(id))).collect::<Vec<_>>();
            let eligible=self.public_meal_requests(self.clock.current_day() as u32).get(center)
                .is_some_and(|people|people.iter().any(|p|p==person));
            let stock=node.relief_food.values().sum::<f64>();
            let edible=crate::formal_livelihood::MEAL_GOODS.iter().filter_map(|g|node.relief_food.get(*g)).sum::<f64>();
            let need=node.goods.iter().filter(|(g,_)|self.macro_economy.is_staple(g)).map(|(_,r)|r.demanded).sum::<f64>();
            println!("relief {center} station {control:?} fiscal/review(day,cap,sites,result) {review:?} site(day,good,kg,sources,quote) {:?} residents {:.0} demand/store/named-compatible t {need:.4}/{stock:.4}/{edible:.4} eligible {eligible} pending {:?} offers(station,source,good,kg,result) {:?}",
                o.sites.get(center),node.residents_served,self.pending_public_meal(person),o.quotes.get(center));
        });
    }

    pub(in crate::formal_bootstrap) fn report_short_ration_centers(&self,centers:&BTreeSet<String>) {
        let pending=self.pending_rations();
        let net=self.transport.network();
        let mut counts=[0usize;6];
        let mut tonnes=[0.;5];
        for center in centers {
            let node=&self.macro_economy.local[center];
            let place=center.strip_prefix("market:center:").or_else(||net.area_node(&node.unit));
            let district=place.and_then(|p|self.administrative_opening.station_district(net,p))
                .or_else(||self.administrative_market_book()?.center_districts.get(center)?.iter().next().copied());
            let owner=district.and_then(|d|self.administration().get(d))
                .and_then(|s|s.controlling_government_org_id.as_deref());
            if !owner.is_some_and(|o|self.controls_relief_store(center,o)) {counts[5]+=1;}
            let mut amounts=[0.;5];
            for good in crate::formal_livelihood::MEAL_GOODS {
                let Some(row)=node.goods.get(good) else {continue};
                let supply=node.public_ration_supply(good,row.demanded);
                amounts[0]+=node.public_flows(good).1.max(0.)+row.imports.max(0.);
                amounts[1]+=supply.free;
                amounts[2]+=supply.locked;
                amounts[3]+=supply.awarded;
                amounts[4]+=pending.get(&(center.as_str(),good)).copied().unwrap_or_default();
            }
            for (i,n) in amounts.into_iter().enumerate() {
                counts[i]+=usize::from(n>=0.001);
                tonnes[i]+=n;
            }
        }
        println!("shortage centers {} counts/net+imports,free,locked,awarded,public inbound,no control {counts:?} volumes t {tonnes:.4?}",centers.len());
    }

    pub(in crate::formal_bootstrap) fn report_ration_totals(&self) {
        observe(|o|println!("public purchases cumulative [local kg,local cost,loaded kg] {:?} review outcomes {:?}",o.totals,o.outcomes));
    }
}

#[cfg(test)]
fn outcome(owner:&str, reason:&'static str) {
    observe(|o| {
        if let Some(r)=o.reviews.get_mut(owner) {r.3=reason;}
        *o.outcomes.entry(reason).or_default()+=1;
    });
}
type Cell=(i32,i32);
fn cell([x,y]:[f64;2])->Cell { ((x/10.).floor() as i32,(y/10.).floor() as i32) }

// One candidate index per staggered review day. Never carries a price,
// route, stock claim or spending right into dispatch.
pub(in crate::formal_bootstrap) struct RationSources {
    day:i64,
    bins:BTreeMap<Cell,Vec<String>>,
    exporters:BTreeMap<String,Vec<(i64,String)>>,
    incoming:BTreeMap<String,f64>,
    forward:BTreeMap<String,(f64,f64)>,
}

// One station-wide ceiling across substitutes, not an additional order.
#[derive(Default)]
struct Buffer { days:i64, kcal:f64, tonnes:f64, ratio:f64 }

impl Buffer {
    fn limit(&self,good:&str, demand:f64, covered:f64, kcal_per_kg:f64)->i64 {
        if self.days<2 || !matches!(good,"wheat"|"rice"|"rye"|"maize"|"flour"|"pulses")
            || kcal_per_kg<=0. {return 0;}
        // Shared energy is in thousands of kcal (tonnes times kcal/kg).
        let tonnes=self.tonnes.min(self.kcal/kcal_per_kg).min(demand*self.days as f64*self.ratio-covered);
        (tonnes.max(0.)*1000.).floor() as i64
    }
}

struct Lot {
    center:String,
    good:String,
    kg:i64,
    daily:i64,
    ticks:i64,
    urgent:bool,
    alternatives:Vec<(String,i64)>,
    route:Option<RouteBid>,
}

struct RouteBid {
    source:String,
    good:String,
    kg:i64,
    cost:i64,
    reductions_left:usize,
}

// Preserve the menu's order within each pass. A second shelf or good at the
// same station can still win when fewer than four departures are available.
fn varied_departures<T>(rows: impl Iterator<Item=(usize,T)>) -> Vec<(usize,T)> {
    let mut choices=Vec::with_capacity(4);
    let mut reserve=Vec::new();
    for (station,row) in rows {
        if choices.iter().any(|(s,_)|*s==station) {
            if reserve.len()<3 {reserve.push((station,row));}
        } else {
            choices.push((station,row));
            if choices.len()==4 {break;}
        }
    }
    choices.extend(reserve.into_iter().take(4-choices.len()));
    choices
}

#[test]
fn ration_departures_use_distinct_stations_before_shared_shelves() {
    let mut buffer=Buffer {days:8,kcal:3400.,tonnes:1.,ratio:1.};
    assert_eq!(buffer.limit("wheat",0.003,0.,3400.),24);
    assert_eq!(buffer.limit("wheat",0.003,0.003,3400.),21);
    assert_eq!(buffer.limit("bread",0.003,0.,2570.),0);
    buffer.ratio=0.5;
    assert_eq!(buffer.limit("wheat",0.003,0.,3400.),12);
    buffer.kcal=17.;
    assert_eq!(buffer.limit("wheat",0.003,0.,3400.),5);
    buffer.tonnes=0.002;
    assert_eq!(buffer.limit("wheat",0.003,0.,3400.),2);
    let shelves=[(2,"wheat"),(2,"rice"),(2,"other warehouse"),(3,"maize"),(4,"rye"),(5,"flour")];
    assert_eq!(varied_departures(shelves.into_iter()),[shelves[0],shelves[3],shelves[4],shelves[5]]);
    assert_eq!(varied_departures(shelves[..4].iter().copied()),[shelves[0],shelves[3],shelves[1],shelves[2]]);
}

pub(super) struct RationBatch {
    lots:Vec<Lot>,
    limit:i64,
    slots:usize,
    gap:i64,
    cost:i64,
}

impl RationBatch {
    pub(super) fn claim(&self)->Claim<'static> {
        Claim::new(KEY,self.cost).offered(self.limit)
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn ration_centers(&self, owner:&str)->BTreeSet<String> {
        let mut centers=BTreeSet::new();
        if let Some(book)=self.administrative_market_book() {
            for district in self.administration().controlled_by(owner) {
                if self.administration().get(district).is_some_and(|s| !s.contested) {
                    if let Some((center,_))=book.districts.get(&district) {centers.insert(center.clone());}
                }
            }
        }
        centers.retain(|center|self.controls_relief_store(center,owner));
        centers
    }

    fn ration_position(&self,center:&str)->Option<[f64;2]> {
        let local=self.macro_economy.local.get(center)?;
        let place=center.strip_prefix("market:center:").or_else(||self.transport.network().area_node(&local.unit))?;
        self.place_coordinates(place)
    }

    fn index_ration_sources(&mut self) {
        let day=self.clock.current_day();
        if self.org_registry.allocation.ration_sources.as_ref().is_some_and(|r|r.day==day) {return;}
        let mut bins=BTreeMap::<Cell,Vec<String>>::new();
        let mut exporters=BTreeMap::<String,Vec<(i64,String)>>::new();
        for (center,node) in &self.macro_economy.local {
            let Some(p)=self.ration_position(center) else {continue};
            bins.entry(cell(p)).or_default().push(center.clone());
            for (good,row) in &node.goods {
                if row.inventory<=row.demanded || !self.macro_economy.is_staple(good)
                    || self.relief_available_milli(center,good)<=0 {continue;}
                let v=exporters.entry(good.clone()).or_default();
                v.push((row.ask_ticks_at(row.price_centimes),center.clone()));
                v.sort_unstable();
                v.truncate(8);
            }
        }
        let mut incoming=BTreeMap::<String,f64>::new();
        // Private cargo can cover the daily shortage but is not a public
        // winter reserve. This book excludes the separate relief consignments.
        let inbound=self.inbound_book();
        let forward=self.ration_forward(inbound.all);
        for ((center,good),units) in inbound.soon {
            if self.macro_economy.is_staple(&good) {*incoming.entry(center).or_default()+=units;}
        }
        self.org_registry.allocation.ration_sources=Some(RationSources {day,bins,incoming,exporters,forward});
    }

    // All expected private deliveries use space. Edible cargo also covers need.
    fn ration_forward(&self, rows:BTreeMap<(String,String),f64>)->BTreeMap<String,(f64,f64)> {
        let mut out=BTreeMap::<String,(f64,f64)>::new();
        for ((center,good),units) in rows {
            let Some(node)=self.macro_economy.local.get(&center) else {continue};
            let Ok(mass)=self.macro_economy.freight_mass(&good) else {continue};
            let tonnes=mass.tonnes(units);
            let (food,space)=out.entry(center).or_default();
            *food+=tonnes*node.public_kcal_per_kg(&good);
            *space+=tonnes;
        }
        out
    }

    fn ration_buffer(&self,center:&str,target:Satisfaction,pending:&BTreeMap<(&str,&str),f64>,fresh:bool)->Buffer {
        let economy=&self.macro_economy;
        let Some(node)=economy.local.get(center) else {return Buffer::default()};
        if self.clock.current_day()<REVIEW_DAYS {return Buffer::default();}
        let days=node.public_shortfall_days(REVIEW_DAYS).min(8);
        if days<2 || node.residents_served<=0. {return Buffer::default();}
        let Some(store)=economy.warehouse(center).filter(|s|s.unpaid_centimes==0) else {return Buffer::default()};
        let mut space=store.capacity_slots-economy.occupied_slots(center).unwrap_or(store.capacity_slots);
        if space<=0. {return Buffer::default();}
        let (mut demand,mut eaten,mut unmet,mut output,mut cover)=(0_f64,0_f64,0_f64,0_f64,0_f64);
        for (good,row) in &node.goods {
            let kcal=node.public_kcal_per_kg(good);
            if kcal<=0. {continue;}
            let Ok(mass)=economy.freight_mass(good) else {return Buffer::default()};
            let weight=mass.tonnes(1.);
            let booked=pending.get(&(center,good.as_str())).copied().unwrap_or_default();
            let free=node.public_ration_supply(good,row.demanded).free;
            space-=weight*booked;
            cover+=(row.inventory+node.seasonal.private(good)+free+booked)*weight*kcal;
            demand+=row.demanded*weight*kcal;
            eaten+=row.consumed*weight*kcal;
            unmet+=row.unmet*weight*kcal;
            output+=node.public_flows(good).1.max(0.)*weight*kcal;
        }
        let gap=(demand-eaten.max(output)).min(unmet);
        if gap<=0. || space<=0. {return Buffer::default();}
        let (food,cargo)=if fresh {
            self.ration_forward(self.inbound_book().all).get(center).copied().unwrap_or_default()
        } else {
            let Some(index)=self.org_registry.allocation.ration_sources.as_ref()
                .filter(|i|i.day==self.clock.current_day()) else {return Buffer::default()};
            index.forward.get(center).copied().unwrap_or_default()
        };
        // A tonne occupies at most one indoor slot. Retain the smaller
        // bound even where dispersed storage would permit a larger booking.
        let ratio=f64::from(target.percent())/100.;
        Buffer {days,kcal:gap*days as f64*ratio-cover-food,tonnes:space-cargo,ratio}
    }

    pub(in crate::formal_bootstrap) fn ration_buffer_limit(&self, owner:&str, center:&str, good:&str, fresh:bool)->i64 {
        let node=&self.macro_economy.local[center];
        if self.clock.current_day()<REVIEW_DAYS || node.public_shortfall_days(REVIEW_DAYS)<2 {return 0;}
        let target=self.org_registry.allocation.target(owner,KEY);
        let pending=self.pending_rations();
        let demand=node.goods[good].demanded;
        let covered=node.public_ration_supply(good,demand).free+pending.get(&(center,good)).copied().unwrap_or_default();
        self.ration_buffer(center,target,&pending,fresh)
            .limit(good,demand,covered,node.public_kcal_per_kg(good))
    }

    // One menu per warehouse. Never purchase the same day's emergency
    // quantity once per substitute. Winter reserves are crop-specific.
    fn ration_lot(&self,center:&str,target:Satisfaction,incoming:f64,
        pending_by_good:&BTreeMap<(&str,&str),f64>)->Option<Lot> {
        let node=self.macro_economy.local.get(center)?;
        if node.residents_served<=0. {return None;}
        let buffer=self.ration_buffer(center,target,pending_by_good,false);
        let mut menu=vec![];
        let (mut daily,mut held,mut missing,mut shelf)=(0.,0.,0.,0.);
        for (good,row) in &node.goods {
            if !self.macro_economy.is_staple(good) {continue;}
            let stored=node.relief_food.get(good).copied().unwrap_or_default();
            let pending=pending_by_good.get(&(center,good.as_str())).copied().unwrap_or_default();
            let supply=node.public_ration_supply(good,row.demanded);
            let winter=supply.locked;
            let reserve=supply.reserve_gap;
            let kg=|n:f64|(n.max(0.)*1000.).floor() as i64;
            daily+=row.demanded;
            held+=supply.free+pending;
            if row.demanded>0. {
                missing+=row.unmet.max(row.demanded-row.consumed).max(0.);
                shelf+=row.inventory.min(row.demanded);
            }
            let day_need=target.limit(kg(row.demanded))-kg(supply.free+pending);
            let seasonal=if reserve>0. {
                target.limit(kg(reserve+winter))-kg(winter+pending)
            } else {0};
            let physical=MAX_AMOUNT-kg(stored+pending);
            let room=kg(supply.ceiling-pending).min(physical);
            let extended=buffer.limit(good,row.demanded,supply.free+pending,node.public_kcal_per_kg(good)).min(physical);
            if extended>0 || room>0 && day_need.max(seasonal)>0 {
                menu.push((good,row,day_need,seasonal,room,extended));
            }
        }
        let common=(target.limit((daily*1000.).floor() as i64)-((held+incoming)*1000.).ceil() as i64).max(0);
        let shortage=(missing-held-shelf-incoming).max(0.);
        let urgent=shortage>0. || node.nutrition<0.8 && daily>held+shelf+incoming;
        let mut best=None;
        let mut rank=(false,0);
        let mut alternatives=Vec::new();
        for (good,row,need,reserve,room,extended) in menu {
            let ordinary=need.min(common).max(0);
            let upper=ordinary.max(reserve).min(room).max(0);
            if upper==0 && extended<=0 {continue;}
            let local=(((row.inventory-row.demanded).max(0.)*1000.).floor() as i64).min(upper);
            let kg=if local>0 {local} else {
                let ordinary=ordinary.min((shortage*1000.).floor() as i64);
                // The extended horizon includes today. Only the winning
                // remote option can draw on the common deficit.
                ordinary.max(reserve).min(room).max(extended)
            };
            if kg<=0 {continue;}
            if local==0 {alternatives.push((good.clone(),kg));}
            if (local>0,kg)>rank {
                rank=(local>0,kg);
                best=Some(Lot {center:center.into(),good:good.clone(),kg,daily:ordinary,
                    ticks:if local>0 {row.ask_ticks_at(row.price_centimes)} else {0},urgent,
                    alternatives:Vec::new(),route:None});
            }
        }
        if let Some(lot)=best.as_mut().filter(|l|l.ticks==0) {
            alternatives.sort_by_key(|(_,kg)|std::cmp::Reverse(*kg));
            lot.alternatives=alternatives;
        }
        best
    }

    fn pending_rations(&self)->BTreeMap<(&str,&str),f64> {
        let mut pending=BTreeMap::<(&str,&str),f64>::new();
        for s in self.macro_economy.shipment_rows() {
            if !matches!(s.settlement(),crate::formal_macro::SettlementMode::Relief(_)) {continue;}
            if let Some(pair)=s.carriage.as_ref().filter(|c|!c.returning).and_then(|c|c.stock_markets.as_ref()) {
                *pending.entry((&pair[1],&s.commodity)).or_default()+=s.units;
            }
        }
        pending
    }

    pub(in crate::formal_bootstrap) fn ration_demand(&self,owner:&str)->bool {
        let target=self.org_registry.allocation.target(owner,KEY);
        let pending=self.pending_rations();
        self.ration_centers(owner).iter().any(|center|self.ration_lot(center,target,0.,&pending).is_some())
    }

    pub(super) fn prepare_rations(&mut self,owner:&str,centers:&BTreeSet<(u16,String)>,limit:i64)->Option<RationBatch> {
        let day=self.clock.current_day();
        let book=&self.org_registry.allocation;
        let explicit=book.pending(owner,KEY) && !book.ration_signed(owner);
        #[cfg(test)]
        observe(|o| {
            o.reviews.insert(owner.into(),(day,limit,centers.len(),"review"));
            for (_,id) in centers {o.sites.insert(id.clone(),(day,String::new(),0,0,"not selected".into()));}
        });
        if book.stopped(owner,KEY) || !self.organization_operating(owner) || !self.diplomatic_mandate(owner)
            || self.org_registry.reporting_row(owner).is_none_or(|r|r.kind()!=crate::org_core::Kind::CentralGovernment)
            || self.player_directs(owner) && !explicit
            || book.last_served(owner,KEY).is_some_and(|d| day-d<REVIEW_DAYS)
            || !book.pending(owner,KEY) && !book.can_issue_rations() {
            #[cfg(test)]
            outcome(owner,if book.stopped(owner,KEY) {"stopped"} else if !self.organization_operating(owner) {"inactive"}
                else if !self.diplomatic_mandate(owner) {"no mandate"} else if self.player_directs(owner) && !explicit {"player"}
                else if book.last_served(owner,KEY).is_some_and(|d|day-d<REVIEW_DAYS) {"interval"} else {"kind/serial"});
            return None;
        }
        let slots=self.allocation_room(owner)+usize::from(explicit);
        let target=book.target(owner,KEY);
        self.org_registry.allocation.reviewed(owner,KEY,day);
        if limit<=0 {
            #[cfg(test)]
            outcome(owner,"budget");
            if explicit {self.org_registry.allocation.ration_wait(owner,day,RationWait::Budget);}
            return None;
        }
        if slots==0 || centers.is_empty() {
            #[cfg(test)]
            outcome(owner,if slots==0 {"capacity"} else {"jurisdiction"});
            return None;
        }
        let authorized=centers.iter().filter(|(_,center)| {
            let allowed=self.controls_relief_store(center,owner);
            #[cfg(test)]
            if !allowed {observe(|o| {if let Some(r)=o.sites.get_mut(center) {r.4="救济仓实控不符".into();}});}
            allowed
        }).collect::<Vec<_>>();
        if authorized.is_empty() {
            #[cfg(test)]
            outcome(owner,"jurisdiction");
            return None;
        }
        self.index_ration_sources();
        let index=self.org_registry.allocation.ration_sources.as_ref().unwrap();
        let pending=self.pending_rations();
        let mut lots=authorized.into_iter().filter_map(|(_,center)|
            self.ration_lot(center,target,index.incoming.get(center).copied().unwrap_or_default(),&pending)).collect::<Vec<_>>();
        drop(pending);
        if lots.is_empty() {
            #[cfg(test)]
            outcome(owner,"no lot");
            return None;
        }
        // Rotate the first opportunity, then process the most stressed
        // catchments first. A small station cannot lose every tied review.
        lots.sort_by_key(|l|!l.urgent);
        let offset=(day/REVIEW_DAYS) as usize%lots.len();
        lots[..=offset].rotate_right(1);
        let mut searches=0;
        let mut departures=0;
        let mut gap=0_i64;
        let mut cost=0_i64;
        lots.retain_mut(|l| {
            #[cfg(test)]
            observe(|o| {o.quotes.remove(&l.center);o.sites.insert(l.center.clone(),(day,l.good.clone(),l.kg,0,
                if l.ticks>0 {"local".into()} else {"queued".into()}));});
            gap=gap.saturating_add(l.kg);
            if departures==slots {return false;}
            let amount=if l.ticks==0 {
                if searches>=slots.saturating_mul(2) {return false;}
                searches+=1;
                let Some(bid)=self.best_ration_route(owner,l,limit) else {return false};
                departures+=1;
                let amount=bid.cost;
                l.route=Some(bid);
                amount
            } else {
                precise_expense(l.kg as u64,l.ticks as u64).min(MAX_AMOUNT as u64) as i64
            };
            cost=cost.saturating_add(amount);
            true
        });
        Some(RationBatch {lots,limit,slots,gap,cost})
    }

    fn best_ration_route(&mut self, owner:&str, lot:&Lot, cap:i64)->Option<RouteBid> {
        #[cfg(test)]
        observe(|o| {if let Some(r)=o.sites.get_mut(&lot.center) {r.4="no coordinates".into();}});
        let p=self.ration_position(&lot.center)?;
        let destination=match self.relief_endpoint(&lot.center,Some(owner)) {
            Ok(endpoint)=>endpoint,
            Err(_err)=>{
                #[cfg(test)]
                observe(|o| {if let Some(r)=o.sites.get_mut(&lot.center) {r.4=_err.to_string();}});
                return None;
            }
        };
        let (x,y)=cell(p);
        let index=self.org_registry.allocation.ration_sources.as_ref()?;
        let round=(index.day/REVIEW_DAYS) as usize;
        // One spatial scan and one four-offer limit across all substitutes.
        let mut menu=lot.alternatives.iter().filter(|(good,_)|index.exporters.contains_key(good))
            .map(|(good,kg)|(good,*kg,Vec::new())).collect::<Vec<_>>();
        if menu.len()>4 {
            let n=menu.len()-1;
            menu[1..].rotate_left(round%n);
            menu.truncate(4);
        }
        for ring in 0_i32..=3 {
            for dx in -ring..=ring {
                for dy in -ring..=ring {
                    if dx.abs().max(dy.abs())!=ring {continue;}
                    let key=((x+dx+18).rem_euclid(36)-18,y+dy);
                    let Some(sites)=index.bins.get(&key) else {continue};
                    for source in sites.iter().cycle().skip(round*4%sites.len()).take(4.min(sites.len())) {
                        if source==&lot.center {continue;}
                        let Some(position)=self.ration_position(source) else {continue};
                        let mut distance=None;
                        for (good,limit,rows) in &mut menu {
                            let kg=self.relief_available_milli(source,good).min(*limit);
                            if kg<=0 {continue;}
                            let km=*distance.get_or_insert_with(||crate::transport::map_data::distance_km(p,position) as u64);
                            let row=&self.macro_economy.local[source].goods[good.as_str()];
                            rows.push((km,row.ask_ticks_at(row.price_centimes),source.clone(),kg));
                        }
                    }
                }
            }
            if menu.iter().all(|(_,_,rows)|rows.len()>=4) {break;}
        }
        for (good,limit,rows) in &mut menu {
            rows.sort_unstable();
            // Bound the screen to eight local shelves and the existing eight
            // exporters per good. No new geographic search or freight quote.
            rows.truncate(8);
            let nearby=rows.len();
            let exporters=&index.exporters[good.as_str()];
            for (ticks,source) in exporters.iter().cycle().skip(round%exporters.len()).take(exporters.len()) {
                if source==&lot.center || rows.iter().any(|r|r.2==*source) {continue;}
                let kg=self.relief_available_milli(source,good).min(*limit);
                if kg>0 {rows.push((u64::MAX,*ticks,source.clone(),kg));}
            }
            // Preserve the previous fourth chance for a low-priced exporter.
            if nearby>3 && rows.len()>nearby {rows[3..=nearby].rotate_right(1);}
        }
        if menu.is_empty() {
            #[cfg(test)]
            observe(|o| {if let Some(r)=o.sites.get_mut(&lot.center) {r.4="no source".into();}});
            return None;
        }
        let policy=self.trade_policy();
        let rows=(0..16).flat_map(|i|menu.iter().filter_map(move |(good,_,rows)| {
            let (_,ticks,source,stock)=rows.get(i)?;
            let kg=affordable_lot(cap,*ticks,*stock);
            (kg>0).then_some((*good,source,kg))
        }));
        // Four goods x sixteen shelves fit one reverse reachability mask.
        let (origins,offers):(Vec<_>,Vec<_>)=rows.filter_map(|(good,source,kg)| {
            let (mass,_,_)=self.macro_economy.center_terms(good)?;
            let min_slots=mass.slots_milli((kg/8).max(1)).ok()?;
            let origin=self.relief_origin(source,good,&destination,&policy,min_slots)?;
            Some((origin,(origin.0,(good,source,kg))))
        }).unzip();
        let mut routes=crate::transport::operations::BunkerRoutes::default();
        let eligible=self.transport.supplied_departures(destination.2,&origins,&mut routes,
            |port,kg|self.can_supply_bulk_quay(port,kg));
        let candidates=varied_departures(offers.into_iter().enumerate().filter_map(|(i,row)| {
            (eligible & (1_u64<<i)!=0).then_some(row)
        }));
        let mut best:Option<(f64,RouteBid)>=None;
        #[cfg(test)]
        observe(|o| {if let Some(r)=o.sites.get_mut(&lot.center) {
            r.3=candidates.len();
            r.4=if candidates.is_empty() {"no eligible departure".into()} else {"no quote".into()};
        }});
        for (_station,(good,source,mut kg)) in candidates {
            let Some((mass,_,_))=self.macro_economy.center_terms(good) else {continue};
            let mut disconnected=None;
            for attempt in 0..4 {
                if kg==0 {break;}
                let Ok(slots)=mass.slots_milli(kg) else {break};
                if disconnected==Some(slots) {kg/=2;continue;}
                let quote=self.preview_relief_freight(owner,source,&lot.center,good,kg,cap,&policy,&mut routes);
                #[cfg(test)]
                observe(|o| {
                    let result=match &quote {
                        Ok(q)=>format!("cost {} ETA {}",q.total,q.arrival_minute),
                        Err(err)=>err.to_string(),
                    };
                    o.quotes.entry(lot.center.clone()).or_default().push((_station,source.clone(),good.clone(),kg,result));
                });
                if quote.as_ref().is_err_and(|err|err.kind()==io::ErrorKind::NotConnected) {
                    disconnected=Some(slots);
                }
                if let Ok(q)=quote {
                    let delay=(q.arrival_minute-self.clock.snapshot().total_minutes).max(0) as f64;
                    let weight=if lot.urgent {1.} else {REVIEW_DAYS as f64};
                    let score=q.total as f64/q.expected_units*(1.+delay/(weight*MINUTES_PER_DAY as f64));
                    if best.as_ref().is_none_or(|(old,..)|score<*old) {
                        best=Some((score,RouteBid {source:source.clone(),good:good.clone(),kg,
                            cost:q.total,reductions_left:3-attempt}));
                    }
                    break;
                }
                kg/=2;
            }
        }
        #[cfg(test)]
        if let Some((_,bid))=&best {
            observe(|o| {if let Some(r)=o.sites.get_mut(&lot.center) {
                r.1=bid.good.clone(); r.2=bid.kg; r.4=format!("{} cost {}",bid.source,bid.cost);
            }});
        }
        best.map(|(_,bid)|bid)
    }

    pub(super) fn settle_rations(&mut self,owner:&str,batch:RationBatch,grant:i64)->io::Result<()> {
        let day=self.clock.current_day();
        let now=self.clock.snapshot().total_minutes;
        let payer=self.ledger.treasury_account(owner)?;
        let mut free=grant.min(batch.limit).min(self.discretionary_cash(owner)).max(0);
        let mut paid=0;
        let mut kg=0;
        let mut dispatched=0;
        let mut tickets=vec![];
        for l in batch.lots {
            if free==0 || tickets.len()>=batch.slots {break;}
            if !self.controls_relief_store(&l.center,owner) {continue;}
            if l.ticks==0 {
                let Some(bid)=l.route else {continue};
                let mut quantity=bid.kg;
                let cap=free.min(bid.cost);
                let mut quoted=None;
                for attempt in 0..=bid.reductions_left {
                    if attempt>0 {quantity/=2;}
                    if quantity==0 {break;}
                    if let Ok(q)=self.quote_relief_freight(owner,&bid.source,&l.center,&bid.good,quantity,cap) {
                        quoted=Some(q);
                        break;
                    }
                }
                let Some(q)=quoted else {continue};
                // A later diversion must not spend the authorization already
                // assigned to another station in this same treasury batch.
                let q=if q.total==cap {q} else {
                    self.quote_relief_freight(owner,&bid.source,&l.center,&bid.good,quantity,q.total)?
                };
                let cost=q.total;
                let id=self.dispatch_relief_freight(q)?;
                dispatched+=quantity;
                tickets.push((l.center,id));
                free-=cost;
                continue;
            }
            let local=&self.macro_economy.local[&l.center];
            let unit=local.unit.clone();
            let market=self.macro_economy.markets()[&unit].id.clone();
            let seller=format!("account:market_receipts:{market}");
            let id=format!("public_rations:{owner}:{}:{}:{day}",l.center,l.good);
            if self.ledger.payment(&id).is_some() {continue;}
            let row=&local.goods[&l.good];
            let available=(((row.inventory-row.demanded).max(0.)*1000.).floor() as i64).min(l.kg);
            let milli=affordable_lot(free.min(MAX_AMOUNT-local.receipts_due),l.ticks,available);
            if milli<=0 {continue;}
            self.ledger.ensure_market_seller(&market)?;
            let ledger=&mut self.ledger;
            let amount=self.macro_economy.procure_crisis_relief(&unit,&l.center,&l.good,milli,false,|amount|{
                if amount>free {return Err(invalid("口粮采购超过本批授权"));}
                ledger.transfer(&id,&payer,&seller,amount,now,"purchase",&l.center)
            })?;
            if milli>l.daily {
                let node=self.macro_economy.local.get_mut(&l.center).unwrap();
                *node.seasonal.granary.entry(l.good).or_default()+=(milli-l.daily) as f64/1000.;
            }
            free-=amount;
            paid+=amount;
            kg+=milli;
        }
        let book=&mut self.org_registry.allocation;
        #[cfg(test)]
        {
            observe(|o| {o.totals[0]+=kg;o.totals[1]+=paid;o.totals[2]+=dispatched;});
            outcome(owner,if dispatched>0 {"signed"} else if paid>0 {"local"} else if batch.cost==0 {"no quote"}
                else if grant<=0 {"no grant"} else {"minimum/requote"});
        }
        if paid>0 || !tickets.is_empty() {book.post_rations(owner,day,batch.gap,kg,paid,dispatched,tickets);}
        else {
            if !book.ration_signed(owner) {book.observe(owner,KEY,day,batch.gap,0,"千克");}
            book.ration_wait(owner,day,if batch.cost==0 {RationWait::Quote}
                else if grant<=0 {RationWait::Grant} else {RationWait::Minimum});
        }
        Ok(())
    }
}
