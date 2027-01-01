//! Civil pole lines follow an open, named rail alignment. Neither access
//! to the right of way nor payment for one end constitutes a connection.
use super::*;
#[path="phone_calls.rs"]
mod calls;
use crate::transport::map_data::distance_km;

#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct Route { edge:String, nodes:[String;2], centers:[String;2], km:i64, gov:String }

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Order { route:Route, end:usize, signed:i64, signer:String, cap:i64 }

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Span {day:i64,end:usize,km:i64,rate:i64,prices:[i64;3],order:Option<Order>}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Circuit {route:Route,paid:Vec<Span>}

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Lines {
    lines:BTreeMap<String,Circuit>,
    desk:calls::Desk,
    orders:BTreeMap<String,Order>,
    #[serde(skip)] crews:BTreeSet<String>,
}
impl Lines {
    pub(super) fn empty(&self)->bool {self.lines.is_empty() && self.orders.is_empty()}
    pub(super) fn posts(&self)->impl Iterator<Item=&String>{
        self.crews.iter().flat_map(|p|std::iter::repeat(p).take(3))
    }
}

impl Route {
    fn batch(&self,day:i64)->String {format!("wire-build:{}:{}:{day}",self.gov,self.edge)}
    fn reference(&self,end:usize,km:i64)->String {
        format!("{}|{}|{}|{}|{end}|{km}|{}",self.nodes[0],self.nodes[1],self.centers[0],self.centers[1],self.km)
    }
    fn lengths(&self)->[i64;2]{[(self.km+1)/2,self.km/2]}
    // A light pair at one fifth the copper of an industrial grid line,
    // independent timber poles at the grid rate, with the same 12 h/km.
    // Three workers complete at most two km in an eight-hour shift.
    fn lots(km:i64)->[(&'static str,i64);3] { [("copper",20*km),("lumber",180*km),("glass",2*km)] }
    fn clean(&self,l:&Ledger,w:&Span)->bool {
        let b=self.batch(w.day);
        !l.disputed(&b) && !l.disputed(&format!("{b}:pay"))
            && Self::lots(w.km).iter().all(|(g,_)|!l.disputed(&format!("{b}:{g}")))
    }
}
impl Circuit {
    fn remaining(&self)->[i64;2] {
        let mut left=self.route.lengths();
        for s in &self.paid {left[s.end]-=s.km;}
        left
    }
}

impl InitialWorld {
    // Supply is tested at both centers before opening either school.
    // A lone commissioned office may only attract an adjacent partner.
    pub(super) fn paired_phone_sites(&self,day:i64)->Vec<(String,AdminId)> {
        let Some(book)=self.administrative_market_book() else{return Vec::new()};
        let network=&self.telegraph.phones;
        let net=self.transport.network();
        let mut stops=BTreeMap::new();
        let mut installed=BTreeMap::<&str,usize>::new();
        for s in network.stations.values(){*installed.entry(&s.site.owner).or_default()+=1;}
        for (center,node) in &book.nodes {
            let Some(stop)=node.resources.short_leg_station() else {continue};
            let Some(d)=self.administrative_opening.station_district(net,stop) else {continue};
            let Some(gov)=self.fiscal_district_owner(d) else {continue};
            if book.districts.get(&d).is_none_or(|(id,_)|id!=center) || self.player_directs(gov)
                || installed.get(gov).copied().unwrap_or(0)>=2 || !self.technology_known_by(gov,TECH,day-1)
                || !self.local_utility_shift(center,day-1)
                || self.organization_directory.merchants_by_station.get(stop).is_none_or(|shops|!shops.iter().any(|shop|
                    self.organization(shop).is_some_and(|o|self.market_center_at(&o.place).as_ref()==Some(center)
                        && self.merchant_operator(o).is_some()))) {continue;}
            let built=if let Some(s)=network.stations.get(center) {
                if s.site.owner!=gov || s.site.district!=d || !s.clean(&self.ledger){continue;}
                true
            } else {
                let Some((site,t))=self.phone_site(gov,d,day) else {continue};
                if self.phone_offer(&site,t,day,false).is_none(){continue;}
                false
            };
            stops.insert(stop,(gov,d,built));
        }
        let mut selected=BTreeMap::new();
        for (&from,&(gov,d,old)) in &stops {
            for (edge,to) in self.transport.direct_grid_edges(from) {
                let Some(&(other,d2,old2))=stops.get(to) else {continue};
                if gov!=other || d==d2 || old && old2 || !old && !old2 && installed.contains_key(gov)
                    || net.availability(edge).is_none_or(|a|!a.open || a.cause.is_some()){continue;}
                let Some(km)=self.phone_alignment(from,to,edge) else {continue};
                let target=if old {d2}else{d};
                let rank=(km,target);
                let best=selected.entry(gov).or_insert(rank);
                *best=(*best).min(rank);
            }
        }
        selected.into_iter().map(|(g,(_,d))|(g.to_owned(),d)).collect()
    }
    fn phone_station_node(&self,center:&str)->Option<&str> {
        self.administrative_market_book()?.nodes.get(center)?.resources.short_leg_station()
    }
    fn phone_alignment(&self,from:&str,to:&str,edge:&str)->Option<i64> {
        let net=self.transport.network();
        if from>=to || !self.transport.direct_grid_edges(from).any(|(id,end)|id==edge && end==to) {return None;}
        let km=distance_km(net.node_coordinates(from)?,net.node_coordinates(to)?).ceil() as i64;
        (2..=320).contains(&km).then_some(km)
    }
    fn phone_route_live(&self,r:&Route,day:i64)->bool {
        let net=self.transport.network();
        net.availability(&r.edge).is_some_and(|v|v.open && v.cause.is_none())
            && self.phone_alignment(&r.nodes[0],&r.nodes[1],&r.edge)==Some(r.km)
            && (0..2).all(|i|{
                let Some(s)=self.telegraph.phones.stations.get(&r.centers[i]) else {return false};
                let d=s.site.district;
                s.work.len()==ORDER.len() && s.site.owner==r.gov && s.work.last().is_some_and(|w|w.day<day)
                    && s.clean(&self.ledger) && self.fiscal_district_owner(d)==Some(r.gov.as_str())
                    && self.phone_station_node(&s.site.center)==Some(r.nodes[i].as_str())
                    && self.administrative_opening.station_district(net,&r.nodes[i])==Some(d)
                    && self.technology_known_by(&r.gov,TECH,day-1)
            })
    }
    fn phone_routes(&self,gov:&str,day:i64)->Vec<Route> {
        let network=&self.telegraph.phones;
        let ends=network.stations.values().filter(|r|r.site.owner==gov && r.work.len()==ORDER.len())
            .filter_map(|r|Some((self.phone_station_node(&r.site.center)?,r.site.center.as_str())))
            .collect::<BTreeMap<_,_>>();
        let mut rows=Vec::new();
        for (&from,&a) in &ends {
            for (edge,to) in self.transport.direct_grid_edges(from) {
                let Some(&b)=ends.get(to) else {continue};
                let Some(km)=self.phone_alignment(from,to,edge) else {continue};
                let route=Route{edge:edge.into(),gov:gov.into(),km,nodes:[from.into(),to.into()],centers:[a.into(),b.into()]};
                if self.phone_route_live(&route,day) && network.trunks.lines.values().all(|c|
                    c.route==route || !c.route.centers.iter().any(|x|route.centers.contains(x))) {rows.push(route);}
            }
        }
        rows.sort_by_key(|r|(!network.trunks.lines.contains_key(&r.edge),r.km));
        rows
    }
    fn pole_quote(&self,r:&Route,end:usize,day:i64)->Option<(Span,i64)> {
        let net=&self.telegraph.phones;
        let left=if let Some(c)=net.trunks.lines.get(&r.edge) {
            if c.route!=*r || c.paid.last()?.day>=day || c.paid.iter().any(|s|!r.clean(&self.ledger,s)) {return None;}
            c.remaining()
        } else {r.lengths()};
        let km=(*left.get(end)?).min(2);
        if km<=0{return None;}
        let center=&r.centers[end];
        let s=&net.stations.get(center)?.site;
        let node=self.macro_economy.local.get(center)?;
        let rate=node.paid_sector_work(day*DAY)[1].0.filter(|v|(1..=1_000_000).contains(v))?;
        if self.macro_economy.markets().get(&node.unit)?.id!=s.market || self.administrative_market_book()?.pool_markets.get(&s.pool)!=Some(center)
            || !self.phone_staff(&s.pool,day,3) || !self.local_utility_shift(center,day-1) {return None;}
        let mut total=rate*24;
        let mut prices=[0;3];
        for ((g,q),n) in Route::lots(km).into_iter().zip(&mut prices) {
            if self.org_registry.allocation.stopped(&r.gov,g) {return None;}
            *n=self.macro_economy.construction_input_quote(&node.unit,center,g,q).ok()?;
            total=total.checked_add(*n).filter(|v|*n>0 && *v<=MAX_AMOUNT)?;
        }
        let payer=format!("account:treasury:{}",r.gov);
        let cash=self.discretionary_cash(&r.gov).saturating_sub(i64::try_from(self.wages.unpaid_for(&payer)).ok()?);
        if self.military_pay_overdue(&r.gov) || total>self.ledger.opening_cash_available(&payer).ok()?
            || total>if self.player_directs(&r.gov){cash}else{cash/28} {return None;}
        Some((Span{day,end,km,rate,prices,order:None},total))
    }

    pub(super) fn lay_poles(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        let network=&mut self.telegraph.phones;
        network.trunks.crews.clear();
        network.trunks.orders.retain(|_,p|day-p.signed<=28);
        if network.stations.len()<2 {return Ok(());}
        let owners=network.stations.values().filter(|s|s.work.len()==ORDER.len()).map(|s|s.site.owner.clone()).collect::<BTreeSet<_>>();
        for gov in owners {
            let order=self.telegraph.phones.trunks.orders.get(&gov).cloned();
            let manual=self.player_directs(&gov);
            if manual!=order.is_some() || !self.public_works_authorized(&gov,manual.then_some(self.player.as_str()))
                || order.as_ref().is_some_and(|o|o.signed>=day || o.signer!=self.player)
                || !manual && self.fiscal_standing(&gov).is_none_or(|v|v.under_pressure)
                || self.telegraph.phones.reserved.iter().any(|(s,_)|s.owner==gov) {continue;}
            'route: for r in self.phone_routes(&gov,day) {
                let existing=self.telegraph.phones.trunks.lines.get(&r.edge);
                if !manual && existing.is_none() && day%28!=0 {continue;}
                let first=existing.and_then(|c|c.paid.last()).map_or(0,|s|1-s.end);
                for end in [first,1-first] {
                    if order.as_ref().is_some_and(|p|p.route!=r || p.end!=end){continue;}
                    let Some((mut shift,total))=self.pole_quote(&r,end,day) else {continue};
                    if order.as_ref().is_some_and(|p|p.cap<total){continue;}
                    let site=&self.telegraph.phones.stations[&r.centers[end]].site;
                    if self.yard_shifts().any(|p|p==&site.pool) || self.telegraph.phones.occupied.contains(&site.pool){continue;}
                    let Some(i)=local.get_mut(&site.center) else {continue};
                    if i.resources.combine_drivers.contains(&site.pool) || !(i.hours>=24. && i.people*i.classes[0]>=3.) || !i.hours.is_finite(){continue;}
                    let Some(h)=i.resources.district_budget(site.district).filter(|v|v.is_finite() && **v>=24.) else {continue};
                    let payer=self.ledger.treasury_account(&gov)?;
                    let Ok(worker)=self.ledger.opening_class_account(&site.center,0) else {continue};
                    let seller=Ledger::market_account_id(&site.market);
                    let wage=shift.rate*24;
                    let batch=r.batch(day);
                    let node=&self.macro_economy.local[&site.center];
                    if self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
                        || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<total-wage
                        || node.receipts_due>MAX_AMOUNT-(total-wage)
                        || self.ledger.retired_order(&batch) || self.ledger.has_payment_batch(&batch) {continue;}
                    let unit=node.unit.clone();
                    let lots=Route::lots(shift.km);
                    let reference=r.reference(end,shift.km);
                    let pay=format!("{batch}:pay");
                    let ids=lots.map(|(g,_)|format!("{batch}:{g}"));
                    let ledger=&mut self.ledger;
                    self.macro_economy.purchase_construction_inputs(&unit,&site.center,&lots,|invoice|{
                        if invoice!=shift.prices.as_slice(){return Err(invalid("敷线物料报价变动"));}
                        let mut legs=vec![PaymentLeg{id:&pay,from:&payer,to:&worker,amount:wage,kind:"wage",reference:&reference}];
                        for (((g,_),id),&amount) in lots.iter().zip(&ids).zip(invoice){
                            legs.push(PaymentLeg{id,from:&payer,to:&seller,amount,kind:"goods",reference:g});
                        }
                        ledger.with_market_seller(&site.market,|l|l.batch_payment(&batch,&legs,day*DAY,&BTreeMap::new()))
                    })?;
                    *h-=24.;
                    i.hours-=24.;
                    let pool=site.pool.clone();
                    let network=&mut self.telegraph.phones;
                    network.occupied.insert(pool.clone());
                    network.trunks.crews.insert(pool);
                    shift.order=order.clone();
                    network.trunks.lines.entry(r.edge.clone()).or_insert_with(||Circuit{route:r,paid:Vec::new()}).paid.push(shift);
                    break 'route;
                }
            }
        }
        Ok(())
    }
    pub(super) fn phone_line_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.telegraph.phones.trunks.lines.values().flat_map(|c|c.paid.iter().map(move |s|format!("{}:pay",c.route.batch(s.day))))
    }
    pub(super) fn validate_poles(&self)->io::Result<()> {
        let network=&self.telegraph.phones;
        let now=self.clock.current_day();
        let mut used=BTreeSet::new();
        let mut dates=BTreeSet::new();
        for (edge,c) in &network.trunks.lines {
            let r=&c.route;
            if &r.edge!=edge || c.paid.is_empty()
                || (0..2).any(|i|network.stations.get(&r.centers[i]).is_none_or(|s|
                    self.administrative_opening.station_district(self.transport.network(),&r.nodes[i])!=Some(s.site.district))) || self.phone_alignment(&r.nodes[0],&r.nodes[1],edge)!=Some(r.km)
                || r.centers.iter().any(|a|!used.insert(a) || network.stations.get(a).is_none_or(|s|
                    s.site.owner!=r.gov || s.work.len()!=ORDER.len() || s.work.last().is_none_or(|w|w.day>=c.paid[0].day))) {
                return Err(invalid("敷线走廊或两端验收不符"));
            }
            let mut last=0;
            let mut left=r.lengths();
            for s in &c.paid {
                if s.day<=last || s.day>now || s.end>=2 || s.km<=0 || s.km!=left[s.end].min(2)
                    || !dates.insert((&r.gov,s.day)) || !(1..=1_000_000).contains(&s.rate) {
                    return Err(invalid("敷线重复占岗或里程不符"));
                }
                let site=&network.stations[&r.centers[s.end]].site;
                let b=r.batch(s.day);
                let pay=format!("{b}:pay");
                let payer=format!("account:treasury:{}",r.gov);
                let seller=Ledger::market_account_id(&site.market);
                let worker=self.ledger.opening_class_account(&site.center,0)?;
                if !self.ledger.has_payment_batch(&b) || self.ledger.payment_minute(&pay)!=Some(s.day*DAY)
                    || !self.ledger.has_payment(&pay,&payer,&worker,s.rate*24,"wage",&r.reference(s.end,s.km))
                    || Route::lots(s.km).into_iter().zip(s.prices).any(|((g,_),n)|{
                        let id=format!("{b}:{g}");
                        n<=0 || self.ledger.payment_minute(&id)!=Some(s.day*DAY)
                            || !self.ledger.has_payment(&id,&payer,&seller,n,"goods",g)
                    }) || s.order.as_ref().is_some_and(|o|o.route!=*r || o.end!=s.end || o.signer.is_empty()
                        || o.signed<0 || o.signed>=s.day || s.day-o.signed>28 || o.cap>MAX_AMOUNT
                        || s.prices.into_iter().try_fold(s.rate*24,i64::checked_add).is_none_or(|n|n>o.cap))
                    {return Err(invalid("敷线实付或授权不符"));}
                last=s.day;
                left[s.end]-=s.km;
            }
        }
        for (gov,o) in &network.trunks.orders {
            let r=&o.route;
            if &r.gov!=gov || o.signer.is_empty() || o.end>=2 || !(1..=MAX_AMOUNT).contains(&o.cap)
                || !(0..=now).contains(&o.signed) || now-o.signed>28 || r.centers[0]==r.centers[1]
                || self.phone_alignment(&r.nodes[0],&r.nodes[1],&r.edge)!=Some(r.km)
                || r.centers.iter().any(|a|network.stations.get(a).is_none_or(|s|s.site.owner!=*gov || s.work.len()!=ORDER.len()))
                {return Err(invalid("电话线路施工许可无效"));}
        }
        Ok(())
    }

    fn wire_menu(&self,gov:&str)->Vec<(String,String,Option<Order>)> {
        let mut rows=Vec::new();
        let day=self.clock.current_day();
        if !self.player_directs(gov) || !self.public_works_authorized(gov,Some(&self.player)) {return rows;}
        let network=&self.telegraph.phones;
        for c in network.trunks.lines.values().filter(|c|c.route.gov==gov) {
            let r=&c.route;
            let left=c.remaining();
            let status=if !self.phone_route_live(r,day+1) || c.paid.iter().any(|s|!r.clean(&self.ledger,s)) {"中断"}
                else if left==[0,0] {"已敷通，须另付接线班费"} else {"施工中"};
            rows.push((String::new(),format!("{} ↔ {} · {status} · 两端各余 {} / {} 公里",r.centers[0],r.centers[1],left[0],left[1]),None));
        }
        if let Some(o)=network.trunks.orders.get(gov) {
            rows.push((format!("line-stop:{}:{}:{}",o.route.edge,o.end,o.signed),
                format!("撤回 {} 端敷线 · 第{}日止",o.route.centers[o.end],o.signed+28),None));
            return rows;
        }
        for r in self.phone_routes(gov,day+1) {
            for end in 0..2 {
                let Some((_,cap))=self.pole_quote(&r,end,day+1) else {continue};
                let key=format!("line:{}:{}:{day}:{cap}",r.edge,r.reference(end,r.km));
                let label=format!("从 {} 向 {} 敷线 · 仅本端，28日内每班至多2公里、{cap}分",r.centers[end],r.centers[1-end]);
                rows.push((key,label,Some(Order{route:r.clone(),end,signed:day,signer:self.player.clone(),cap})));
            }
        }
        rows
    }
    pub(super) fn wire_choices(&self,gov:&str)->Vec<(String,String)> {
        self.wire_menu(gov).into_iter().map(|(k,label,_)|(k,label)).collect()
    }
    pub(super) fn sign_wire(&mut self,gov:&str,key:&str)->io::Result<()> {
        let (_,_,order)=self.wire_menu(gov).into_iter().find(|(k,_,_)|!key.is_empty() && k==key)
            .ok_or_else(||invalid("线路、施工报价或授权已变"))?;
        let book=&mut self.telegraph.phones.trunks;
        if let Some(o)=order {book.orders.insert(gov.into(),o);}
        else {book.orders.remove(gov);}
        Ok(())
    }
}

impl InitialWorld {
    // Check the corridor independently of the repeater syllabus. Studying
    // a missing prerequisite does not commission a telephone line.
    pub(in crate::formal_bootstrap) fn repeater_districts(&self,owner:&str)->bool {
        let Some(book)=self.administrative_market_book() else{return false};
        let net=self.transport.network();
        let powered=self.repeater_power_centers(self.clock.current_day());
        if powered.len()<2 {return false;}
        let ok=|stop:&str|{
            let d=self.administrative_opening.station_district(net,stop)?;
            let center=&book.districts.get(&d)?.0;
            (self.fiscal_district_owner(d)==Some(owner)
                && self.phone_station_node(center)==Some(stop)
                && powered.contains(center)).then_some(d)
        };
        book.nodes.values().filter_map(|n|n.resources.short_leg_station()).any(|from|{
            let Some(d)=ok(from) else{return false};
            self.transport.direct_grid_edges(from).any(|(edge,to)|self.phone_alignment(from,to,edge).is_some()
                && net.availability(edge).is_some_and(|a|a.open && a.cause.is_none())
                && ok(to).is_some_and(|v|v!=d))
        })
    }
}
