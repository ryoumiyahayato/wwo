// A published position of our own escorted booking. The watch does not
// carry enemy identity or a guess about the presence of a submarine.
use super::*;

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct SeaWatch{
    pub(in crate::formal_bootstrap) escort:String,
    edge:String,port:String,zone:String,
    site:Approach,ship:Pass,
}
impl SeaWatch{
    pub(in crate::formal_bootstrap) fn at(&self)->i64{self.ship.minute.saturating_sub(5)}
    pub(in crate::formal_bootstrap) fn point(&self)->Point{self.site.point.map(|v|f64::from(v)/1e6)}
    pub(in crate::formal_bootstrap) fn ticket(&self)->u64{self.ship.ticket}
    pub(in crate::formal_bootstrap) fn fit(&self,w:&InitialWorld,o:&str,day:i64)->bool{
        let at=self.at();
        if at/DAY!=day || !(420..=1020).contains(&(at%DAY)) || self.ship.start>=at
            || self.ship.minute/DAY!=day || !w.sonar_fit_at(&self.escort,o,day)
            || Approach::site(w,&self.edge,&self.port).as_ref()!=Some(&self.site)
            || !self.site.valid_pass(&self.ship) || w.coastal_zone(&self.port,&self.edge)!=Some(self.zone.as_str())
            || sea_state(self.point(),at)>2{return false;}
        // The merchant itself must already be within the visual radius.
        let p=&self.ship;
        let since=if p.outward{at-p.start}else{p.end-at};
        let m=(u128::from(self.site.total)*since as u128/(p.end-p.start) as u128) as u64;
        let n=self.site.station;
        m>=self.site.first && m.abs_diff(n)<=3000 && m<=self.site.total/2
            && Course::load(w,&self.edge,&self.site.node).and_then(|c|c.clear(w,n.min(m),n.max(m)))==Some(true)
    }
    pub(in crate::formal_bootstrap) fn live(&self,w:&InitialWorld,o:&str)->bool{
        w.air_escort_available(&self.escort,o,&self.edge,self.ticket(),self.at())
            && w.transport.plan(self.ticket()).and_then(|p|w.administrative_opening
                .station_district(w.transport.network(),p.naval_origin()))
                .and_then(|d|w.jurisdiction_controller(d))==Some(o)
            && w.sonar_available(&self.escort,o,self.at()/DAY)
            && self.site.merchant(w,self.ticket(),&self.edge).as_ref()==Some(&self.ship)
            && w.merchant_zone(self.ticket(),&self.edge,self.at())==Some(self.zone.as_str())
    }
    pub(in crate::formal_bootstrap) fn corresponds(&self,edge:&str,ticket:u64,at:i64)->bool{
        self.edge==edge && self.ticket()==ticket && self.at()==at
    }
    pub(in crate::formal_bootstrap) fn consumed(&self,w:&InitialWorld,key:&str,coal:u64)->bool{
        let Some(b)=w.navy.submarines.get(key) else{return false;};
        let Some(o)=w.navy.shipyards.get(key) else{return false;};
        let day=self.at()/DAY;
        if b.ocean || !o.completed || o.port_id!=self.port || o.completes_day>day
            || w.navy.fleets.get(&self.escort).is_none_or(|f|f.daily_coal_milli().div_ceil(4)!=coal)
            || w.navy.sonar.get(&self.escort).and_then(|s|s.air_contact()).is_none_or(|(d,t,e)|
                d<day || d==day && (t!=self.ticket() || e!=self.edge)){return false;}
        if let Some(p)=b.patrol.as_ref().filter(|p|p.departed==day){
            return p.edge==self.edge && p.wake.as_ref().is_some_and(|v|v.early && v.met.as_ref()==Some(&self.ship));
        }
        w.clock.current_day()>=day+2
    }
}
impl InitialWorld{
    // Sea training uses a tested home vessel and a charted approach.
    // It never creates a convoy contact or reserves a commercial ticket.
    pub(in crate::formal_bootstrap) fn sea_school(&self,o:&str,origin:Point)->bool{
        let Ok(c)=catalogue() else{return false;};
        self.navy.fleets.iter().any(|(id,f)|{
            let NavalStation::Port(port)=&f.station else{return false;};
            f.government==o && f.voyage.is_none() && !f.repairing && !self.navy.convoys.contains_key(id)
                && self.domestic_yard(o,port) && self.sonar_available(id,o,self.clock.current_day()+1)
                && c.routes.values().any(|r|(r.from_port_id==*port || r.to_port_id==*port)
                    && self.passage_open(o,&r.id) && Approach::site(self,&r.id,port).is_some_and(|a|
                        distance_km(origin,a.point.map(|v|f64::from(v)/1e6))<=30.))
        })
    }
    pub(in crate::formal_bootstrap) fn sea_watches(&self,o:&str,day:i64)->Vec<SeaWatch>{
        let Ok(c)=catalogue() else{return vec![]};
        let mut out=Vec::new();
        for (id,m) in &self.navy.convoys{
            let ticket=m.ticket;
            let Some(edge)=self.air_escort_edge(id,o,day) else{continue;};
            let Some(r)=c.routes.get(edge) else{continue;};
            for port in [&r.from_port_id,&r.to_port_id]{
                let Some(site)=Approach::site(self,edge,port) else{continue;};
                let Some(ship)=site.merchant(self,ticket,edge) else{continue;};
                let Some(zone)=self.coastal_zone(port,edge) else{continue;};
                let job=SeaWatch{escort:id.clone(),port:port.clone(),edge:edge.into(),zone:zone.into(),ship,site};
                if job.fit(self,o,day) && job.live(self,o){out.push(job);}
            }
        }
        out
    }
    // Called once at the paid patrol's signal minute, after flak, fighter
    // interception, actual vessel movement and any earlier merchant recall.
    pub(in crate::formal_bootstrap) fn signal_escort(&mut self,o:&str,a:&SeaWatch)->Option<(String,u64)>{
        let at=self.transport.migration_clock();
        if at!=a.at() || !a.live(self,o){return None;}
        self.follow_convoys();
        let key=self.navy.submarines.iter().find_map(|(k,b)|{
            let p=b.patrol.as_ref()?;
            let wake=p.wake.as_ref()?;
            if p.returning || p.edge!=a.edge || p.zone!=a.zone || b.fuel<2*BURN
                || wake.through!=at || !wake.posted() || wake.met.is_some() || wake.route!=a.site{return None;}
            let (enemy,port)=self.boat_owner(k).ok()?;
            (self.passage_open(enemy,&p.edge) && self.naval_harbour_access(enemy,port)
                && self.public_works_authorized(enemy,(!p.automatic).then_some(self.player.as_str()))
                && (!p.automatic || !self.license_research_stopped(enemy)) && self.hostile_sailing(enemy,a.ticket())
                && self.escort_on_station(enemy,a.ticket(),&a.edge,&a.zone).as_ref()==Some(&a.escort)).then(||k.clone())
        })?;
        let coal=self.sound_air_report(&a.escort,a.ticket(),&a.edge,at/DAY)?;
        let wake=self.navy.submarines.get_mut(&key)?.patrol.as_mut()?.wake.as_mut()?;
        wake.early=true;
        wake.met=Some(a.ship.clone());
        Some((key,coal))
    }
}
