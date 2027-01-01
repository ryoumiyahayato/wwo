// Only the paid convoy timetable is visible to the planner. The pilot checks
// other vessels at the observation minute and drops a note five minutes later.
use super::*;

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct FleetFix{
    pub(in crate::formal_bootstrap) escort:String,
    edge:String,ship:Pass,ahead:[i32;2],drop:[i32;2],
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct WaterReport{
    sea:u8,contact:Option<Pass>,
    pub(in crate::formal_bootstrap) delivered:bool,
}
fn position(c:&Course,p:&Pass,at:i64)->Option<u64>{
    if p.ticket==0 || p.start<0 || at<=p.start || at>=p.end{return None;}
    let dt=if p.outward{at-p.start}else{p.end-at};
    Some((u128::from(c.length)*dt as u128/(p.end-p.start) as u128) as u64)
}
fn course(w:&InitialWorld,e:&str)->Option<Course>{
    Course::load(w,e,&w.transport.network().segment(e)?.from)
}
fn pass(w:&InitialWorld,edge:&str,ticket:u64,minute:i64)->Option<Pass>{
    let (start,end,_)=w.transport.convoy_leg(ticket,edge)?;
    let (from,to)=w.transport.merchant_endpoints(ticket,edge)?;
    let s=w.transport.network().segment(edge)?;
    if !((s.from==from && s.to==to)||(s.from==to && s.to==from)){return None;}
    Some(Pass{ticket,start,end,minute,outward:s.from==from})
}
fn coordinates(p:Point)->[i32;2]{p.map(|v|(v*1e6).round() as i32)}
impl FleetFix{
    pub(in crate::formal_bootstrap) fn at(&self)->i64{self.ship.minute}
    pub(in crate::formal_bootstrap) fn point(&self,drop:bool)->Point{
        (if drop{self.drop}else{self.ahead}).map(|v|f64::from(v)/1e6)
    }
    fn planned(w:&InitialWorld,c:&Course,id:&str,edge:&str,ship:Pass)->Option<Self>{
        let at=ship.minute;
        let prev=position(c,&ship,at.checked_sub(5)?)?;
        let m=position(c,&ship,at)?;
        let n=if ship.outward{m.checked_add(4000)?}else{m.checked_sub(4000)?};
        let ahead=coordinates(c.at(n)?);
        let drop=coordinates(c.at(m)?);
        let f=Self{escort:id.into(),edge:edge.into(),ship,ahead,drop};
        if !(600..=900).contains(&(at%DAY)) || at%30!=0
            || distance_km(f.point(false),f.point(true))>5.
            || sea_state(f.point(false),at-5)>2 || sea_state(f.point(true),at)>2
            || !c.clear(w,n.min(prev),n.max(prev))?{return None;}
        Some(f)
    }
    pub(in crate::formal_bootstrap) fn fit(&self,w:&InitialWorld,o:&str,day:i64)->bool{
        // A paid series hull can later be retired or lost. Its commissioning
        // order and sponsor survive removal from the active fleet roster.
        let owner=w.serial_position(&self.escort).and_then(|(k,_)|w.navy.shipyards.get(k))
            .filter(|order|order.completed && order.completes_day<=day)
            .and_then(|order|w.navy.fleets.get(&order.fleet))
            .or_else(||w.navy.fleets.get(&self.escort).filter(|_|w.surface_escort(&self.escort)));
        self.at()/DAY==day && owner.is_some_and(|f|f.government==o)
            && course(w,&self.edge).and_then(|c|Self::planned(w,&c,&self.escort,&self.edge,self.ship.clone())).as_ref()==Some(self)
    }
    pub(in crate::formal_bootstrap) fn live(&self,w:&InitialWorld,o:&str)->bool{
        w.recon_escort(&self.escort,o,&self.edge,self.ship.ticket,self.at()-5)
            && pass(w,&self.edge,self.ship.ticket,self.at()).as_ref()==Some(&self.ship)
    }
    fn sight(&self,w:&InitialWorld,c:&Course,p:&Pass)->Option<Point>{
        if p.ticket==self.ship.ticket || p.minute!=self.at()-5{return None;}
        let m=position(c,&self.ship,self.at())?;
        let n=if self.ship.outward{m.checked_add(4000)?}else{m.checked_sub(4000)?};
        let x=position(c,p,p.minute)?;
        let point=c.at(x)?;
        if x.abs_diff(n)>3000 || distance_km(point,self.point(false))>3.
            || sea_state(point,p.minute)>2 || !c.clear(w,x.min(n),x.max(n))?{return None;}
        Some(point)
    }
    pub(in crate::formal_bootstrap) fn observe(&self,w:&InitialWorld,o:&str)->Option<WaterReport>{
        let at=self.at()-5;
        if w.transport.migration_clock()!=at || !self.live(w,o){return None;}
        let c=course(w,&self.edge)?;
        let contact=w.transport.reserved_legs(&self.edge).filter(|l|l.moving && l.starts<at && at<l.ends)
            .filter_map(|l|pass(w,&self.edge,l.id,at))
            .filter(|p|w.hostile_sailing(o,p.ticket) && self.sight(w,&c,p).is_some()).min_by_key(|p|p.ticket);
        Some(WaterReport{sea:sea_state(self.point(false),at),contact,delivered:false})
    }
    pub(in crate::formal_bootstrap) fn valid_note(&self,w:&InitialWorld,n:&WaterReport)->bool{
        n.sea==sea_state(self.point(false),self.at()-5)
            && n.contact.as_ref().is_none_or(|p|course(w,&self.edge).and_then(|c|self.sight(w,&c,p)).is_some())
    }
    pub(in crate::formal_bootstrap) fn display(&self,w:&InitialWorld,n:&WaterReport)->Option<String>{
        let t=self.at()-5;
        let now=w.clock.snapshot().total_minutes;
        if !n.delivered || now<self.at() || now>=t+360{return None;}
        let [x,y]=self.point(false);
        let [a,b]=self.point(true);
        let contact=if let Some(p)=&n.contact{
            let [u,v]=self.sight(w,&course(w,&self.edge)?,p)?;
            format!("目视敌商船 {u:.4}°, {v:.4}°")
        }else{"三公里内未见敌商船".into()};
        Some(format!("水侦 · 第{}日 {:02}:{:02} 观察 {x:.4}°, {y:.4}° · 游戏模拟海况{} · {contact} · {:02}:{:02} 向{}投递于 {a:.4}°, {b:.4}° · 有效至{:02}:{:02}",
            t/DAY,t%DAY/60,t%60,n.sea,self.at()%DAY/60,self.at()%60,self.escort,(t+360)%DAY/60,t%60))
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn fleet_fixes(&self,o:&str,day:i64)->Vec<FleetFix>{
        let mut out=vec![];
        for (id,m) in &self.navy.convoys{
            let Some(edge)=self.air_escort_edge(id,o,day) else{continue;};
            let Some(c)=course(self,edge) else{continue;};
            for slot in (600..=900).step_by(30){
                let at=day*DAY+slot;
                if !self.recon_escort(id,o,edge,m.ticket,at-5){continue;}
                let Some(p)=pass(self,edge,m.ticket,at) else{continue;};
                if let Some(f)=FleetFix::planned(self,&c,id,edge,p){out.push(f);}
            }
        }
        out
    }
}
