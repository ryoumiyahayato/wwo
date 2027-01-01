use super::*;
impl Field{
    pub(in super::super) fn destination(&self)->Option<&Destination>{
        self.log.iter().find_map(|s|Some(&s.civil.as_ref()?.dest))
    }
    pub(in super::super) fn flew(&self)->bool{self.log.iter().any(|s|s.task==Trial(2))}
    pub(in super::super) fn has_job(&self,j:Job)->bool{self.log.iter().any(|w|w.task==Civil(j))}
    pub(in super::super) fn route_open(&self,day:i64)->bool{
        let Some(first)=self.log.iter().find(|w|w.task==Civil(Build(1,18))) else{return false};
        // Wait for an uncommitted edition and a dry day. A delay shifts
        // the next slot, never permitting two runs in the same seven days.
        day>first.day && self.log.iter().rev().take_while(|w|day-w.day<7)
            .all(|w|!matches!(w.task,Civil(Run(..))))
    }
    pub(in super::super) fn valid_step(&self,t:Job,d:&Destination,day:i64)->bool{
        if !self.flew() || self.destination().is_some_and(|r|r!=d)
            || self.log.last().is_some_and(|w|w.day>=day) || !matches!(t,Run(..)) && self.has_job(t){return false;}
        let has=|j|self.has_job(j);
        match t{
            Select=>self.destination().is_none(),
            Grade=>has(Select),Dispatch=>has(Grade),Certify=>has(Dispatch),
            Build(n,k)=>(1..=18).contains(&k) && match k{
                1=>if n==1{has(Certify)}else{n==2 && has(Tower(10))},_=>has(Build(n,k-1)),
            },
            Plot(1)=>has(Build(1,18)),Plot(2)=>has(Plot(1)),Plot(_)=>false,
            Check(km)=>has(Plot(2)) && km==d.km,File=>has(Check(d.km)),
            Tower(1)=>has(File) && self.log.iter().any(|v|v.civil.as_ref().is_some_and(|q|q.bags.len()>=2)),
            Tower(n)=>(2..=10).contains(&n) && has(Tower(n-1)),
            Run(n,km)=>km==d.km && (km<=90 || has(File)) && self.route_open(day)
                && (n==1 || n==2 && has(Tower(10)) && has(Build(2,18))),
        }
    }
}

impl InitialWorld{
    fn endpoint(&self,s:&Location,place:&str,day:i64)->Option<Destination>{
        let net=self.transport.network();
        let d=self.administrative_opening.station_district(net,place)?;
        if d==s.d || self.supply_controller(d)!=Some(&s.owner) || self.jurisdiction_controller(d)!=Some(&s.owner)
            || self.administration().get(d)?.contested{return None;}
        let b=self.administrative_market_book()?;
        let center=&b.districts.get(&d)?.0;
        if center==&s.center || self.market_center_at(place)?.as_str()!=center{return None;}
        let node=self.macro_economy.local.get(center)?;
        if node.unit!=self.macro_economy.local.get(&s.center)?.unit{return None;}
        let (pool,_)=b.pool_markets.iter().find(|(p,c)|*c==center && b.fixed_residence_district(p)==Some(d)
            && b.portions(p,center,1).len()==1 && self.air_headcount(p,day,[2,1,1,4]))?;
        let strip=self.air_strip(&format!("market:center:{place}"),d).ok()??;
        if self.technology_v2.air.fields.values().flat_map(|f|std::iter::once(&f.site).chain(f.destination().map(|v|&v.ground)))
            .any(|r|r.d==d || CellId::at(site::point(r.strip[0]))==CellId::at(site::point(strip[0]))){return None;}
        let km=distance_km(site::point(s.strip[0]),site::point(strip[0])).ceil() as u16;
        if !(1..=180).contains(&km){return None;}
        let ground=Location{owner:s.owner.clone(),works:s.works.clone(),center:center.clone(),market:self.macro_economy.markets()[&node.unit].id.clone(),
            d,pool:pool.clone(),strip,petrol:s.petrol};
        Some(Destination{ground,km,place:place.into()})
    }
    fn air_path_live(&self,s:&Location,d:&Destination)->bool{
        let g=&d.ground;
        let Some(b)=self.administrative_market_book() else{return false};
        if b.pool_markets.get(&g.pool)!=Some(&g.center) || b.fixed_residence_district(&g.pool)!=Some(g.d)
            || self.market_center_at(&d.place).as_ref()!=Some(&g.center){return false;}
        self.administrative_opening.districts_on_alignment(&[site::point(s.strip[0]),site::point(g.strip[0])])
            .is_some_and(|ids|ids.contains(&s.d) && ids.contains(&g.d) && ids.into_iter().all(|id|
                self.supply_controller(id)==Some(&s.owner) && self.jurisdiction_controller(id)==Some(&s.owner)
                && self.administration().get(id).is_some_and(|r|!r.contested)))
    }
    pub(in super::super) fn civil_demand(&self,f:&Field,day:i64)->Option<(Destination,Vec<MailBag>)>{
        if !f.flew() || crate::calendar::date_at_day(day-1).0<1918{return None;}
        let s=&f.site;
        let from=s.center.strip_prefix("market:center:")?;
        let fee=self.macro_economy.local.get(&s.center)?.paid_sector_work(day*DAY)[1].0?;
        let fixed=f.destination();
        let mut rows=self.air_readers(from,fixed.map(|d|d.place.as_str()),day,fee,if fixed.is_some(){4}else{usize::MAX});
        let dest=if let Some(d)=fixed{d.clone()}else{
            rows.iter().find_map(|v|self.endpoint(s,&v.address,day).filter(|p|self.air_path_live(s,p)))?
        };
        rows.retain(|v|v.address==dest.place);
        rows.truncate(4);
        if !self.air_path_live(s,&dest){return None;}
        Some((dest,rows))
    }
    pub(in super::super) fn civil_candidate(&self,f:&Field,day:i64)->Option<(Job,Detail)>{
        let s=&f.site;
        let (d,mut rows)=self.civil_demand(f,day)?;
        let has=|v|f.has_job(v);
        let tech=|id|self.technology_known_by(&s.owner,id,day-1);
        if rows.is_empty() || !tech(MAIL) || !tech("railway_post"){return None;}
        let chart=tech(NAV) && tech("triangulation_mapping");
        let busy=rows.len()>2 && has(File) && tech(CONTROL) && f.log.iter().any(|w|w.civil.as_ref().is_some_and(|v|v.bags.len()>=2));
        let dry=s.flyable(day) && d.ground.flyable(day);
        let job=if !has(Select){Select}else if !has(Grade){Grade}else if !has(Dispatch){Dispatch}else if !has(Certify){Certify}
            else if let Some(n)=(1..=18).find(|n|!has(Build(1,*n))){Build(1,n)}
            else if dry && f.route_open(day) && (d.km<=90 || has(File)) && !rows.is_empty(){
                let twins=busy && has(Build(2,18)) && self.technology_v2.air.ground.get(&s.works)
                    .map_or_else(||self.local_utility_shift(&s.center,day-1),|v|v.bags.len()>2 && self.macro_economy.public_kwh(&s.center)>=5)
                    && self.air_headcount(&s.pool,day,Run(2,d.km).crew())
                    && self.air_headcount(&d.ground.pool,day,Run(2,d.km).ground());
                Run(if twins{2}else{1},d.km)
            }else if chart && !has(Plot(1)){Plot(1)}else if chart && !has(Plot(2)){Plot(2)}
            else if chart && !has(Check(d.km)) && dry{Check(d.km)}
            else if chart && has(Check(d.km)) && !has(File){File}
            else if busy{
                if let Some(n)=(1..=10).find(|n|!has(Tower(*n))){Tower(n)}
                else{Build(2,(1..=18).find(|n|!has(Build(2,*n)))?)}
            }else{return None};
        if !f.valid_step(job,&d,day) || !self.air_headcount(&s.pool,day,job.crew()){return None;}
        let rate=if job.ground()[3]>0{
            if !self.air_headcount(&d.ground.pool,day,job.ground()){return None;}
            self.macro_economy.local.get(&d.ground.center)?.paid_sector_work(day*DAY)[1].0.filter(|v|(1..=1_000_000).contains(v))?
        }else{0};
        if let Run(n,_)=job{rows.truncate(n as usize*2);}else{rows.clear();}
        let (leave,land,back)=timing(job,d.km,day);
        Some((job,Detail{dest:d,rate,bags:rows,leave,land,back}))
    }
}
pub(super) fn timing(t:Job,km:u16,day:i64)->(i64,i64,i64){
    if t.flights()==0{return (0,0,0);}
    let leave=(day-1)*DAY+540;
    let minutes=(i64::from(km)*60+89)/90;
    (leave,leave+minutes,leave+minutes*2+30)
}
