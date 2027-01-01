//! Existing homes have no inferred landlord title. The municipality can let
//! only dwellings actually completed on its account. One review per 28 days.
use super::*;
use crate::formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT};
use crate::formal_macro::{LocalInputs, housing::{Houses, HousingBook}};

// Milli catalogue units per new 46 m² modest dwelling. Timber and sawn wood
// are separate posts/framing and finished boards; steel is ties and fixings.
const BUILD: [i64;5]=[650, 1900, 1200, 110, 85];
const HOURS:i64=240;
// Prior four-week civic deliveries per m² of repair: no second purchase
// or double allocation of last month's local building materials.
const REPAIR:[u64;5]=[8,18,12,1,1];

impl InitialWorld {
    pub fn district_housing_stock(&self,d:AdminId)->Option<(u64,u64,u64,i64)>{
        let (center,_)=self.administrative_market_book()?.districts.get(&d)?;
        let h=self.macro_economy.local.get(center)?.housing.as_ref()?.districts.get(&d)?;
        let [homes,area]=h.stock(); Some((homes,area,h.leased,h.price))
    }

    pub(super) fn settle_district_housing(&mut self,day:i64,minute:i64,inputs:&mut BTreeMap<String,LocalInputs>,
        limits:&mut BTreeMap<String,[i64;2]>, crowd:&BTreeMap<AdminId,u64>)->io::Result<()> {
        let Some(book)=self.administrative_market_book.as_ref() else {return Ok(())};
        let slot=(day-1).rem_euclid(REVIEW_DAYS) as usize;
        let units=&self.ai_calendar.days[slot].taxes;
        if units.is_empty(){return Ok(())}
        let mut tasks=Vec::new();
        for (center,n) in &book.nodes {
            if !units.contains(&n.unit){continue}
            let Some(m)=self.macro_economy.local.get(center) else {continue};
            let rate=m.paid_sector_work(minute).into_iter().filter_map(|(r,_)|r).max().unwrap_or(0);
            let districts=m.housing.iter().flat_map(|h|h.districts.keys())
                .chain(n.population.district_residents.keys()).copied().collect::<BTreeSet<_>>();
            let mut rows=Vec::with_capacity(districts.len());
            for d in districts {
                let people=n.population.district_residents.get(&d).copied().unwrap_or(0);
                let urban=n.population.district_urban_residents.get(&d).copied().unwrap_or(0);
                let owner=self.administration().get(d).filter(|s|!s.contested)
                    .and_then(|_|self.fiscal_district_owner(d)).map(str::to_owned);
                rows.push((d,people,urban,owner));
            }
            if rows.iter().any(|(d,_,_,_)| crowd.contains_key(d)) {
                // A pre-existing repair claim takes priority over a new build.
                rows.sort_by_key(|(d,_,_,_)| {
                    let repair = m.housing.as_ref().and_then(|h|h.districts.get(d)).is_some_and(|h| h.repair_needed() > 0);
                    (!repair, std::cmp::Reverse(crowd.get(d).copied().unwrap_or(0)))
                });
            }
            tasks.push((center.clone(),rows,rate,n.population.classes,n.population.residents));
        }
        // Reorder only the sampled centers of each payer, leaving the slots
        // of all other authorities and unsurveyed centers untouched.
        let mut order = BTreeMap::<(&str, &str), Vec<_>>::new();
        for (i,(center, rows, ..)) in tasks.iter().enumerate() {
            let Some(score) = rows.iter().filter_map(|(d,_,_,_)| crowd.get(d)).max() else { continue };
            let Some(owner) = rows.iter().find_map(|(d,_,_,o)| crowd.contains_key(d).then_some(o.as_deref()).flatten()) else { continue };
            let m = &self.macro_economy.local[center];
            let repair = m.housing.as_ref().is_some_and(|h| h.districts.values().any(|s|s.repair_needed() > 0));
            order.entry((owner, &m.unit)).or_default().push((!repair,std::cmp::Reverse(*score),i));
        }
        let mut ranks: Vec<usize> = (0..tasks.len()).collect();
        for mut group in order.into_values() {
            let slots: Vec<_> = group.iter().map(|r|r.2).collect();
            group.sort_unstable();
            for (slot,(_,_,index)) in slots.into_iter().zip(group) { ranks[index] = slot; }
        }
        let mut tasks = tasks.into_iter().enumerate().collect::<Vec<_>>();
        tasks.sort_by_key(|(i,_)| ranks[*i]);
        for (_, (center,rows,rate,classes,residents)) in tasks {
            let Some(input)=inputs.get_mut(&center) else {continue};
            let mut owner_people=BTreeMap::<String,u64>::new();
            for (_,n,_,owner) in &rows {
                if let Some(o)=owner {*owner_people.entry(o.clone()).or_default()+=*n;}
            }
            let mut crowded_residents=0_u64;
            for (d,people,urban,owner) in rows {
                // A newly populated place starts without houses; migration never
                // creates dwellings. Only the opening seed installs existing stock.
                let node=&self.macro_economy.local[&center];
                let mut house=node.housing.as_ref().and_then(|h|h.districts.get(&d)).copied().unwrap_or_default();
                if house.review(day,people,urban) {
                    if let Some(owner)=owner.as_deref() {
                        let title=self.ledger.default_account(owner)
                            .filter(|b|b.account_id==format!("account:treasury:{owner}"))
                            .map(|b|b.account_id.to_owned());
                        if let Some(payer)=title {
                            if rate>0 && people>0 {
                                let budget=limits.entry(owner.to_owned()).or_insert_with(||self.public_works_limits(owner))[0];
                                let used=self.procure_housing(&center,d,owner,&payer,day,minute,people,
                                    owner_people[owner],budget,rate,&mut house,input)?;
                                limits.get_mut(owner).unwrap()[0]-=used;
                            }
                            if house.public_usable()>0 && house.rental_demand()>0 && rate>0 {
                                self.let_housing(&center,d,&payer,day,minute,rate,classes,residents,
                                    &mut house,input.reserved_household_cash)?;
                            }
                        }
                    }
                }
                crowded_residents=crowded_residents.saturating_add(house.crowded_residents());
                self.macro_economy.local.get_mut(&center).unwrap().housing
                    .get_or_insert_with(HousingBook::default).districts.insert(d,house);
            }
            let node=self.macro_economy.local.get_mut(&center).unwrap();
            if let Some(book)=node.housing.as_mut(){book.crowded_residents=crowded_residents;}
            if let Some(accounts)=node.class_accounts.as_mut(){
                for (i,a) in accounts.iter_mut().enumerate(){
                    if let Some(w)=self.ledger.default_account(&format!("cohort:producers:{center}:{i}")){
                        a.cash=w.cash as f64;
                    }
                }
                node.household_cash=accounts.iter().map(|a|a.cash).sum();
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn procure_housing(&mut self,center:&str,d:AdminId,owner:&str,payer:&str,day:i64,minute:i64,
        people:u64,owner_people:u64,cap:i64,rate:i64,h:&mut Houses,input:&mut LocalInputs)->io::Result<i64>{
        let Some(hours)=input.resources.district_budget(d) else {return Ok(0)};
        if input.classes[0]<=0. || cap<=0 {return Ok(0)}
        let Ok(worker)=self.ledger.opening_class_account(center,0) else {return Ok(0)};
        let budget=cap.min(self.ledger.opening_cash_available(payer)?);
        let mut room=budget;
        let node=&self.macro_economy.local[center];
        let unit=node.unit.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let seller=Ledger::market_account_id(&market);
        let id=format!("housing:{center}:{}:{day}",d.index());
        // The previous civic receipt exhausted the paid goods at this market.
        // Apportion its complementary material sets only to the districts of
        // that payer; rounding residuals do not invent or re-sell material.
        if let Some(prev)=node.civic_upkeep.get(owner).filter(|p|day-p.day==REVIEW_DAYS){
            let mut delivered=[0_u64;5];
            for (_,g,q) in prev.delivered_lots().filter(|(k,_,_)|*k=="housing"){
                if let Some(i)=HOUSING_GOODS.iter().position(|&s|s==g){delivered[i]=q as u64;}
            }
            let fit=delivered.iter().zip(REPAIR).map(|(&n,q)|
                ((u128::from(n)*u128::from(people)/u128::from(owner_people.max(1))) as u64)/q)
                .min().unwrap_or(0);
            let area=h.repair_needed().min(fit).min(hours.min(input.hours).floor().max(0.) as u64)
                .min((room.min(self.ledger.room_for_receipt(&worker).unwrap_or(0))/rate) as u64);
            if area>0{
                let pay=area as i64*rate;
                self.ledger.transfer(&format!("{id}:repair"),payer,&worker,pay,minute,"wage",center)?;
                h.repair(area); room-=pay; *hours-=area as f64; input.hours-=area as f64;
            }
        }
        let (shells,test)=self.panel_reserve(owner,d,center,day,room);
        room-=test;
        let (spent,worked)=self.rebuild_before_expansion(owner,d,center,day,minute,rate,room,h,
            hours.min(input.hours).min((input.classes[0]*input.people).floor()*8.))?;
        room-=spent; *hours-=worked as f64; input.hours-=worked as f64;
        let need=h.shortage().min(h.build_room()).saturating_sub(shells);
        let mut hi=need.min(100_000)
            .min((hours.min(input.hours).floor().max(0.) as u64)/HOURS as u64) as i64;
        let mut lo=0;
        let seller_room=self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)
            .min(MAX_AMOUNT-self.macro_economy.local[center].receipts_due);
        let worker_room=self.ledger.room_for_receipt(&worker).unwrap_or(0);
        while lo<hi {
            let n=lo+(hi-lo+1)/2;
            let goods=HOUSING_GOODS.iter().zip(BUILD).try_fold(0_i64,|s,(&g,q)|
                s.checked_add(self.macro_economy.construction_input_quote(&unit,center,g,q*n).ok()?));
            let fits=goods.zip(rate.checked_mul(HOURS*n)).is_some_and(|(g,w)|
                w<=worker_room && g<=seller_room && w<=room && g<=room-w);
            if fits {lo=n;} else {hi=n-1;}
        }
        if shells==0 && need>=2 {
            if let Some((labor,reserved))=self.buy_panel_sets(owner,d,center,day,rate,lo,need,
                hours.min(input.hours).floor() as i64,room,worker_room,seller_room,BUILD)? {
                *hours-=labor as f64;input.hours-=labor as f64;
                return Ok(budget-room+reserved);
            }
        }
        if lo>0 {
            let pay=rate*HOURS*lo;
            let lots=HOUSING_GOODS.into_iter().zip(BUILD.map(|q|q*lo)).collect::<Vec<_>>();
            let ids=HOUSING_GOODS.map(|g|format!("{id}:{g}"));
            let wage=format!("{id}:construction-pay");
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&unit,center,&lots,|prices|{
                let mut legs=vec![PaymentLeg{id:&wage,from:payer,to:&worker,amount:pay,kind:"wage",reference:center}];
                for ((&amount,tx),g) in prices.iter().zip(&ids).zip(HOUSING_GOODS){
                    legs.push(PaymentLeg{id:tx,from:payer,to:&seller,amount,kind:"goods",reference:g});
                }
                ledger.with_market_seller(&market,|l|l.batch_payment(&id,&legs,minute,&BTreeMap::new()))?;
                room-=pay+prices.iter().sum::<i64>();Ok(())
            })?;
            *hours-=(HOURS*lo) as f64; input.hours-=(HOURS*lo) as f64;
            h.build(lo as u64);
            if shells==0 {self.note_housing_shortfall(d,owner,center,&market,day,rate,lo,need);}
        }
        Ok(budget-room)
    }

    #[allow(clippy::too_many_arguments)]
    fn let_housing(&mut self,center:&str,d:AdminId,lessor:&str,day:i64,minute:i64,rate:i64,
        classes:[u64;5],residents:u64,h:&mut Houses,held:[f64;5])->io::Result<()>{
        let demand=h.rental_demand();
        let homes=h.public_usable();
        let ask=Houses::ask(rate).min(MAX_AMOUNT);
        let wallets=self.ledger.household_wallets(center,minute)?;
        let total=classes.iter().map(|&n|u128::from(n)).sum::<u128>();
        if total==0 || residents==0{return Ok(())}
        let mut prior=0_u128;
        let mut bids=Vec::with_capacity(5);
        for (i,&n) in classes.iter().enumerate(){
            let next=prior+u128::from(n);
            let demand_i=((u128::from(demand)*next/total)-(u128::from(demand)*prior/total)) as u64;
            prior=next;
            if n==0 || demand_i==0 {continue}
            let available=wallets[i].available.saturating_sub(held[i].ceil() as i64).max(0);
            // A class purse covers every household of that class in the center, not
            // just tenants at this site. Set aside food money before making a bid.
            let cost=self.macro_economy.local[center].class_accounts.as_ref()
                .and_then(|a|a[i].basic_cost_centimes).unwrap_or(0).min(MAX_AMOUNT as u64) as i64;
            let free=available.saturating_sub(cost).max(0);
            let max_bid=((u128::from(free as u64)*47)/(10*u128::from(n)*5))
                .min(u128::from(MAX_AMOUNT as u64)) as i64;
            if max_bid>=ask {bids.push((max_bid,i,demand_i.min((free/max_bid) as u64)));}
        }
        bids.sort_unstable_by_key(|&(bid,i,_)|(std::cmp::Reverse(bid),i));
        let mut seen=0_u64;
        let mut price=ask;
        for &(bid,_,q) in &bids {
            if seen.saturating_add(q)>homes {price=bid;break}
            seen+=q;
        }
        let mut seats=homes;
        let mut liquidity=self.ledger.room_for_receipt(lessor).unwrap_or(0);
        for (_,i,q) in bids {
            let qty=q.min(seats).min((liquidity/price) as u64);
            if qty==0 {continue}
            let amount=qty as i64*price;
            let from=self.ledger.opening_class_account(center,i)?;
            self.ledger.transfer(&format!("housing-rent:{center}:{}:{day}:{i}",d.index()),&from,lessor,
                amount,minute,"lease_rent",center)?;
            seats-=qty; liquidity-=amount;
        }
        h.leased=homes-seats;
        if h.leased>0{h.price=price;}
        Ok(())
    }
}
