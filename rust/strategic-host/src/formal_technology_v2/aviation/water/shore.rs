use super::*;
use crate::l0_seasons::{wet_road_month,crop_day,Shock};

fn ray([x,y]:[f64;2],dir:i32,m:f64)->[i32;2]{
    let (s,c)=(f64::from(dir)*std::f64::consts::PI/8.).sin_cos();
    [x+s*m/(111_320.*y.to_radians().cos()),y+c*m/111_320.].map(|p|(p*1e6).round() as i32)
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn military_seaplane_lane(&self,b:&crate::formal_bootstrap::technology_v2::AirBase)->Option<[[i32;2];2]>{
        Some(self.shoreline(b.center.strip_prefix("market:center:")?,b.d)?.1)
    }
    pub(in crate::formal_bootstrap) fn water_lane_reserved(&self,c:&str,day:i64)->bool{
        self.technology_v2.air.water.lines.values().any(|l|{
            let r=&l.route;
            (r.from.center==c || r.to.center==c) && (l.log.last().is_some_and(|q|q.day==day && q.task.flight())
                || l.open(day) && l.next().flight() && l.demand(self,day) && self.boat_weather(r,day))
        })
    }
    fn shoreline(&self,id:&str,d:AdminId)->Option<([i32;2],[[i32;2];2])>{
        let net=self.transport.network();
        let a=net.node_coordinates(id)?;
        let g=&self.administrative_opening;
        let station=net.routing_node(id)?;
        if a[1].abs()>80. || g.station_district(net,id)!=Some(d)
            || !district_natural_traits(d).and_then(|t|t.mean_slope_deg).is_some_and(|s|(0. ..=12.).contains(&s))
            || !net.segments().any(|e|!e.prototype_only && e.mode==TransportMode::Rail
                && (e.from==station || e.to==station) && net.evidence(&e.id).is_some_and(|x|x.opened_on.is_some()))
            || !g.land_segment(a,a).ok()?{return None;}
        let mut best=None;
        let mut max=8000;
        'angle:for i in 0..16{
            let mut lo=0;
            for j in 1..=32{
                if lo>=max{continue 'angle;}
                let mut hi=(j*250).min(max);
                let end=point(ray(a,i,hi as f64));
                if g.land_segment(a,end).ok()?{lo=hi;continue;}
                if !g.crossing_water(end,end).ok()?{continue 'angle;}
                while hi-lo>1{
                    let mid=(hi+lo)/2;
                    let v=point(ray(a,i,mid as f64));
                    if g.land_segment(a,v).ok()?{lo=mid;}
                    else if g.crossing_water(v,end).ok()?{hi=mid;}
                    else{continue 'angle;}
                }
                let shore=ray(a,i,lo as f64);
                let wet=ray(a,i,hi as f64);
                if !g.land_segment(a,point(shore)).ok()? || !g.districts_on_alignment(&[a,point(shore)])
                    .is_some_and(|ids|ids.len()==1 && ids.contains(&d)){continue 'angle;}
                for r in [0,1,-1,2,-2,3,-3,4,-4]{
                    let tip=ray(point(wet),i+r,1005.);
                    if g.crossing_water(point(wet),point(tip)).ok()? && distance_km(point(wet),point(tip))>=1.{
                        if distance_km(a,point(shore))<=8.{
                            best=Some((shore,[wet,tip]));
                            max=hi;
                        }
                        continue 'angle;
                    }
                }
                continue 'angle;
            }
        }
        best
    }
    pub(super) fn pier_geometry(&self,p:&Pier)->bool{
        self.shoreline(&p.station,p.d)==Some((p.shore,p.lane)) && self.transport.network().node_coordinates(&p.station)
            .is_some_and(|a|p.walk==(distance_km(a,point(p.shore))*15.).ceil() as i64)
    }
    pub(super) fn pier_control(&self,id:AdminId,o:&str)->bool{
        self.supply_controller(id)==Some(o) && self.jurisdiction_controller(id)==Some(o)
            && self.administration().get(id).is_some_and(|r|!r.contested)
    }
    fn pier(&self,id:&str,o:&str,day:i64,origin:bool)->Option<Pier>{
        let d=self.administrative_opening.station_district(self.transport.network(),id)?;
        if !self.pier_control(d,o){return None;}
        let b=self.administrative_market_book()?;
        let center=&b.districts.get(&d)?.0;
        if self.market_center_at(id)?.as_str()!=center{return None;}
        let node=self.macro_economy.local.get(center)?;
        let crew=if origin{BuildHull(1).crew()}else{PierEast.ground()};
        let (pool,_)=b.pool_markets.iter().find(|(p,c)|*c==center && b.fixed_residence_district(p)==Some(d)
            && b.portions(p,center,1).len()==1 && self.air_headcount(p,day,crew))?;
        let (shore,lane)=self.shoreline(id,d)?;
        let walk=(distance_km(self.transport.network().node_coordinates(id)?,point(shore))*15.).ceil() as i64;
        Some(Pier{station:id.into(),walk,center:center.clone(),market:self.macro_economy.markets()[&node.unit].id.clone(),
            pool:pool.clone(),d,shore,lane})
    }
    pub(super) fn pier_live(&self,r:&Route)->bool{
        let Some(b)=self.administrative_market_book() else{return false};
        if ![&r.from,&r.to].iter().all(|p|self.pier_control(p.d,&r.owner) &&
            self.market_center_at(&p.station).as_ref()==Some(&p.center) && b.pool_markets.get(&p.pool)==Some(&p.center)
            && b.fixed_residence_district(&p.pool)==Some(p.d)){return false;}
        let a=point(r.from.lane[0]);
        let z=point(r.to.lane[0]);
        let g=&self.administrative_opening;
        // A domestic air corridor may cross water. A land point with no
        // resolved civil jurisdiction never gives overflight permission.
        (0..=r.km).all(|i|{
            let u=f64::from(i)/f64::from(r.km);
            let pt=[a[0]+(z[0]-a[0])*u,a[1]+(z[1]-a[1])*u];
            g.crossing_water(pt,pt).unwrap_or(false) ||
                g.land_segment(pt,pt).unwrap_or(false) && g.district_at(pt).is_some_and(|d|self.pier_control(d,&r.owner))
        })
    }
    pub(super) fn boat_weather(&self,r:&Route,day:i64)->bool{
        [&r.from,&r.to].iter().all(|p|p.lane.iter().all(|x|{
            let a=point(*x);
            !wet_road_month(a,day) && crop_day(day,a).shock!=Shock::Flood
                && [540,780,1020].into_iter().all(|min|self.water_surface(a,day*DAY+min)<=2)
        }))
    }
    pub(super) fn propose_piers(&self,from:&str)->Vec<Route>{
        let net=self.transport.network();
        let day=self.clock.current_day();
        let Some(a)=net.node_coordinates(from) else{return vec![]};
        let Some(d)=self.administrative_opening.station_district(net,from) else{return vec![]};
        let Some(o)=self.jurisdiction_controller(d) else{return vec![]};
        let book=&self.technology_v2.air;
        if self.clock.current_date().year<1914 || !book.fields.values().any(|f|f.site.owner==o && f.flew() && f.clear(&self.ledger))
            || book.water.lines.values().any(|l|l.route.from.station==from){return vec![];}
        if !self.enterprises.lines.values().any(|l|l.plant.recipe=="machine_works" && self.pier_control(l.plant.district_id,o)){return vec![];}
        let Some(p)=self.pier(from,o,day+1,true) else{return vec![]};
        let Some((works,_))=self.enterprises.lines.iter().filter(|(k,l)|{
            let t=&l.plant;
            t.recipe=="machine_works" && !book.water.lines.contains_key(*k)
                && self.engine_origin(o,k,&p,day+1).is_some()
                && self.maintenance_principal(t)==Some((t.organization(),(*k).clone()))
                && !self.org_registry.allocation.stopped(&t.organization(),"production")
        }).min_by_key(|(_,l)|l.plant.district_id!=d) else{return vec![]};
        net.nodes().filter(|n|n.kind==crate::transport::NodeKind::City && n.id!=from).filter_map(|n|{
            let z=net.node_coordinates(&n.id)?;
            if (a[0]-z[0]).abs()>180. || distance_km(a,z)>107.{return None;}
            let q=self.pier(&n.id,o,day+1,false)?;
            if q.d==d || q.center==p.center || q.market!=p.market{return None;}
            let km=distance_km(point(p.lane[0]),point(q.lane[0])).ceil() as u16;
            let r=Route{owner:o.into(),works:works.clone(),from:p.clone(),to:q,km};
            ((1..=90).contains(&km) && r.arrive()<=780 && self.pier_live(&r)).then_some(r)
        }).collect()
    }
}
