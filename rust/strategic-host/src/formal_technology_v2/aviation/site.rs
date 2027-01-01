use super::*;
use crate::resource_geography::agriculture::{CellId,Field as Area};

fn open_cell(points:&[[f64;2]])->Option<CellId>{
    let c=CellId::at(points[0])?;
    if points.iter().any(|p|CellId::at(*p)!=Some(c)){return None;}
    let free=c.hectares(Area::Land)?-c.hectares(Area::Cropland)?-c.hectares(Area::Grazing)?;
    (free>=2.).then_some(c)
}

pub(super) fn point(p:[i32;2])->[f64;2]{p.map(|v|f64::from(v)/1_000_000.)}
fn metres([x,y]:[f64;2],east:f64,north:f64)->[f64;2]{
    [x+east/(111_320.*y.to_radians().cos()),y+north/111_320.]
}

impl InitialWorld {
    // Select one game-scale 500 x 40 m strip, using atlas district slope
    // only as a regional screen. Check both margins, the centre line,
    // cross sections and the actual land access to the station.
    pub(super) fn air_strip(&self,center:&str,d:AdminId)->io::Result<Option<[[i32;2];2]>>{
        if !district_natural_traits(d).and_then(|t|t.mean_slope_deg).is_some_and(|s|(0. ..=3.).contains(&s)){
            return Ok(None);
        }
        let net=self.transport.network();
        let Some(id)=center.strip_prefix("market:center:") else{return Ok(None)};
        let Some(a)=net.node_coordinates(id) else{return Ok(None)};
        let opening=&self.administrative_opening;
        if a[1].abs()>80. || opening.station_district(net,id)!=Some(d){return Ok(None);}
        'direction:for [x,y] in [[1.,0.],[0.,1.],[-1.,0.],[0.,-1.]]{
            let round=|v:[f64;2]|v.map(|n|(n*1_000_000.).round() as i32);
            let strip=[round(metres(a,800.*x,800.*y)),round(metres(a,1300.*x,1300.*y))];
            let [start,end]=strip.map(point);
            let mut path=vec![a,start,end];
            for side in [-20.,20.]{
                path.extend([metres(end,side*y,-side*x),metres(start,side*y,-side*x),start,end]);
            }
            if open_cell(&path[1..]).is_none(){continue;}
            for w in path.windows(2){if !opening.land_segment(w[0],w[1])?{continue 'direction;}}
            if opening.districts_on_alignment(&path).is_some_and(|set|set.len()==1 && set.contains(&d)){return Ok(Some(strip));}
        }
        Ok(None)
    }
    pub(in crate::formal_bootstrap) fn air_headcount(&self,pool:&str,day:i64,[a,b,c,_]:[i64;4])->bool{
        let [skilled,engineers,_]=self.population.school_qualifications(pool);
        let away=self.migration_reserved_at(pool).saturating_add(self.population.industrial_school_claims(pool,day))
            .saturating_add(self.research_post(pool,day));
        let mut adults=0_u64;
        for (cohort,def,n) in self.population.cohorts_in(pool){
            let serving=self.service.cohort_serving(pool,cohort);
            if self.population.cohort_age_at(cohort,def,self.clock)
                .is_some_and(|age|age.youngest>=18 && age.oldest.is_some_and(|v|v<=64)){
                adults=adults.saturating_add(n.saturating_sub(serving));
            }
        }
        let [hands,techs,pilots]=self.embarked_workers(pool);
        engineers.saturating_sub(away).saturating_sub(pilots)>=c as u64
            && skilled.saturating_sub(engineers).saturating_sub(away).saturating_sub(techs)>=b as u64
            && adults.saturating_sub(away).saturating_sub(hands+techs+pilots)>=(a+b+c) as u64
    }
    pub(super) fn air_location(&self,f:&str,day:i64,petrol:bool)->io::Result<Option<Location>>{
        let Some(line)=self.enterprises.lines.get(f) else{return Ok(None)};
        let p=&line.plant;
        let d=p.district_id;
        let Some(gov)=self.jurisdiction_controller(d) else{return Ok(None)};
        if p.recipe!="machine_works" || self.supply_controller(d)!=Some(gov)
            || self.administration().get(d).is_none_or(|s|s.contested)
            || crate::calendar::date_at_day(day-1).0<1903
            || self.maintenance_principal(p)!=Some((p.organization(),f.into()))
            || self.org_registry.allocation.stopped(&p.organization(),"production"){return Ok(None);}
        let Ok(center)=self.credit_center(p) else{return Ok(None)};
        let Some(book)=self.administrative_market_book() else{return Ok(None)};
        let Some(node)=self.macro_economy.local.get(&center) else{return Ok(None)};
        let market=self.macro_economy.markets()[&node.unit].id.clone();
        if p.polity!=node.unit || book.districts.get(&d).is_none_or(|k|k.0!=center){return Ok(None);}
        let old=self.technology_v2.air.fields.get(f);
        let (pool,strip)=if let Some(v)=old{
            if v.site.owner!=gov || v.site.center!=center || v.site.d!=d || v.site.market!=market
                || v.site.petrol!=petrol || book.pool_markets.get(&v.site.pool)!=Some(&center)
                || book.fixed_residence_district(&v.site.pool)!=Some(d){return Ok(None);}
            (v.site.pool.clone(),v.site.strip)
        }else{
            if self.technology_v2.air.fields.values().any(|s|s.site.center==center)
                || petrol && self.petrol_quote(&center,12).is_none(){return Ok(None);}
            let Some((pool,_))=book.pool_markets.iter().find(|(pool,m)|**m==center && book.fixed_residence_district(pool)==Some(d)
                && book.portions(pool,&center,1).len()==1 && self.air_headcount(pool,day,Frame(1).crew())) else{return Ok(None)};
            let Some(strip)=self.air_strip(&center,d)? else{return Ok(None)};
            if self.technology_v2.air.fields.values().flat_map(|f|std::iter::once(&f.site).chain(f.destination().map(|v|&v.ground)))
                .any(|r|r.d==d || CellId::at(point(r.strip[0]))==CellId::at(point(strip[0]))){return Ok(None);}
            (pool.clone(),strip)
        };
        Ok(Some(Location{works:f.into(),owner:gov.into(),center,market,d,pool,strip,petrol}))
    }
    pub(super) fn air_task(&self,s:&Location,day:i64)->Option<Task>{
        let b=&self.technology_v2.air;
        let t=if let Some(f)=b.fields.get(&s.works){
            if f.site!=*s || !f.clear(&self.ledger){return None;}
            if f.flew() && !self.org_registry.allocation.stopped(&s.owner,"machinery")
                && (b.signed.get(&s.owner).is_some_and(|p|p.through>=5)
                    || f.next(day).is_none_or(|t|f.restart_requires_order(day,t))
                    || !self.technology_known_by(&s.owner,SCHOOL,day-1)){
                if let Some((j,_))=self.civil_candidate(f,day){return Some(Civil(j));}
            }
            f.next(day)?
        }else{Survey};
        let id=if t.group()<=2{AIR}else{SCHOOL};
        if !self.technology_known_by(&s.owner,"internal_combustion",day-1) || !self.air_headcount(&s.pool,day,t.crew())
            || t.group()>=2 && !self.technology_known_by(&s.owner,id,day-1)
            || t.group()>=3 && !self.technology_known_by(&s.owner,AIR,day-1)
            || self.org_registry.allocation.stopped(&s.owner,"machinery")
            || t.airborne() && !s.flyable(day){return None;}
        // A full term needs three dry flying days. Do not pay a new
        // standby roster if the known seasonal window already rules it out.
        if t==Duty && b.fields.get(&s.works)?.log.last().is_none_or(|p|p.task.group()!=4 || p.day+1<day)
            && [1,11,21].into_iter().any(|n|!s.flyable(day+n)){return None;}
        Some(t)
    }
    pub(in crate::formal_bootstrap) fn flight_shifts(&self)->impl Iterator<Item=&String>{
        self.technology_v2.air.reserved.iter().flat_map(|(s,t)|{
            let [_,b,c,_]=t.crew();
            std::iter::repeat(&s.pool).take((b+c) as usize).chain(self.technology_v2.air.ground.get(&s.works)
                .into_iter().flat_map(move|v|std::iter::repeat(&v.dest.ground.pool).take((t.ground()[1]+t.ground()[2]) as usize)))
        }).chain(self.technology_v2.air.foreign.booked.iter().flat_map(|q|q.crews())
            .flat_map(|(p,[_,b,c,_])|std::iter::repeat(p).take((b+c) as usize)))
            .chain(self.technology_v2.air.water.crews().flat_map(|(p,[_,b,c,_])|std::iter::repeat(p).take((b+c) as usize)))
            .chain(self.group_workers(true))
    }
    pub(in crate::formal_bootstrap) fn flight_labor(&self)->impl Iterator<Item=&String>{
        self.technology_v2.air.reserved.iter().flat_map(|(s,t)|std::iter::repeat(&s.pool).take(t.crew()[0] as usize)
            .chain(self.technology_v2.air.ground.get(&s.works).into_iter()
                .flat_map(move|v|std::iter::repeat(&v.dest.ground.pool).take(t.ground()[0] as usize))))
            .chain(self.technology_v2.air.foreign.booked.iter().flat_map(|q|q.crews())
                .flat_map(|(p,[a,_,_,_])|std::iter::repeat(p).take(a as usize)))
            .chain(self.technology_v2.air.water.crews().flat_map(|(p,[a,_,_,_])|std::iter::repeat(p).take(a as usize)))
            .chain(self.group_workers(false))
    }
    pub(in crate::formal_bootstrap) fn flight_mentors(&self,pool:&str,day:i64)->u64{
        self.technology_v2.air.fields.values().filter_map(|f|{
            let w=f.log.last().filter(|w|w.day==day)?;
            if f.site.pool==pool{Some(w.task.crew()[2] as u64)}
            else{w.civil.as_ref().filter(|q|q.dest.ground.pool==pool).map(|_|w.task.ground()[2] as u64)}
        }).sum::<u64>()+self.foreign_mentors(pool,day)+self.boat_mentors(pool,day)
    }
}
