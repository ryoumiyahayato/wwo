// A dedicated packet is physical inventory. The ordinary issue and transport
// bills are settled first. The packet stays with the armed section until one
// close assault, or is lost with the last surviving weapon.
use super::*;

pub(in crate::formal_bootstrap::army) const ASSAULT:&str="assault_rifles";

#[derive(Default,Clone,Copy,Debug,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Assault {
    issued:i64,
    day:i64,
    waiting:i64,
    packet:Option<i64>,
    // Issue date, remaining conversions, one additional ammunition draw.
    order:Option<(i64,i64,bool)>,
}
impl Assault {
    pub(super) fn empty(&self)->bool{self.issued==0 && self.day==0 && self.packet.is_none() && self.order.is_none()}
    pub(super) fn total(&self)->i64{self.issued}
    pub(super) fn retain(&mut self,n:i64){
        self.issued=self.issued.min(n);
        self.waiting=self.waiting.min(self.issued);
        if self.issued==0 {self.day=0;self.packet=None;}
    }
    pub(super) fn valid(&self,w:&InitialWorld,owner:&str)->bool{
        let day=w.clock.current_day();
        let learned=|d|w.technology_known_by(owner,ASSAULT,d);
        (self.issued==0 && self.day==0 && self.packet.is_none()
            || self.issued>0 && self.day>0 && self.day<=day && learned(self.day-1)
                && self.packet.is_none_or(|p|p>0 && p<=day && learned(p-1)))
            && (0..=self.issued).contains(&self.waiting)
            && self.order.is_none_or(|(d,n,load)|d>0 && d<=day && (0..=MAX_AMOUNT/2).contains(&n)
                && (load || n>0) && learned(d))
    }
}

impl StrategicArmy {
    fn assault_room(&self)->i64{
        let c=self.effective_composition();
        let spare=self.equipped_personnel().0.saturating_sub(c.cavalry);
        (c.infantry/8).saturating_sub(self.rapid().assault.issued as u64).min(spare).min((MAX_AMOUNT/2) as u64) as i64
    }
    pub(in crate::formal_bootstrap::army) fn assault_strength(&self,day:i64)->u64{
        let r=self.rapid();
        let s=r.assault;
        if s.day<=0 || s.day>day {return 0;}
        let ready=s.issued-if day==s.day {s.waiting}else{0};
        let c=self.effective_composition();
        let armed=(self.ordnance.pattern_issue.rifles.max(0) as u64).saturating_sub(c.cavalry).min(c.infantry);
        let used=self.section_strength().into_iter().sum::<u64>().saturating_add(r.issued as u64);
        (ready as u64).min(c.infantry/8).min(armed.saturating_sub(used))
    }
    pub(in crate::formal_bootstrap::army) fn has_assault_packet(&self)->bool{self.rapid().assault.packet.is_some()}
}

impl InitialWorld {
    pub(super) fn assault_choices(&self,owner:&str)->Vec<(String,String)>{
        let day=self.clock.current_day();
        let mut rows=Vec::new();
        if !self.technology_known_by(owner,ASSAULT,day) || !self.player_directs(owner){return rows;}
        for (id,a) in self.armies.units.iter().filter(|(_,a)|a.government==owner && self.military_counter_public(a)){
            let s=a.rapid().assault;
            if let Some((at,n,load))=s.order.filter(|(at,..)|day-*at<=TERM){
                rows.push((format!("motor:rifles:withdraw:{at}:{id}"),format!(
                    "撤回 {id} 突击步枪委托 · 余{n}支、{}包弹 · 至第{}日",u8::from(load),at+TERM)));
                continue;
            }
            let n=a.assault_room();
            let load=s.packet.is_none();
            if (n>0 || load && s.issued>0) && self.replacement_site(id,a).is_some()
                && self.public_works_authorized(owner,Some(&self.player)){
                rows.push((format!("motor:rifles:assault:{day}:{n}:{load}:{id}"),format!(
                    "{id} · 已改{}支突击步枪 · 28日内再改至多{n}支，每支耗同日实购一支等值专件，另领{}包专弹（每包1000发） · 中近距离突击耗一包",
                    s.issued,u8::from(load))));
                if n>0 && load && s.issued>0 {
                    rows.push((format!("motor:rifles:reload:{day}:{id}"),format!(
                        "{id} · 28日内仅补突击步枪专弹一包（1000发），不改枪")));
                }
            }
        }
        rows
    }
    pub(super) fn sign_assault(&mut self,owner:&str,key:&str)->io::Result<()>{
        let day=self.clock.current_day();
        for (id,a) in self.armies.units.iter_mut().filter(|(_,a)|a.government==owner){
            let s=a.rapid().assault;
            if s.order.is_some_and(|(at,..)|key==format!("motor:rifles:withdraw:{at}:{id}")){
                a.rapid_mut().assault.order=None;
                return Ok(());
            }
            let n=a.assault_room();
            let load=s.packet.is_none();
            if load && s.issued>0 && key==format!("motor:rifles:reload:{day}:{id}"){
                a.rapid_mut().assault.order=Some((day,0,true));
                return Ok(());
            }
            if key==format!("motor:rifles:assault:{day}:{n}:{load}:{id}"){
                a.rapid_mut().assault.order=Some((day,n,load));
                return Ok(());
            }
        }
        Err(invalid("突击步枪签单已失效"))
    }
    // Called after the whole group's ordinary issue. Never unpack carried
    // or incoming ammunition, or debit another government's bins.
    pub(in crate::formal_bootstrap::army) fn issue_assault(&mut self,id:&str,day:i64){
        let a=&self.armies.units[id];
        let owner=&a.government;
        let r=a.rapid().assault;
        if r.order.is_some_and(|(at,..)|at>=day){return;}
        let limit=r.order.filter(|(at,..)|(1..=TERM).contains(&(day-*at)));
        let manual=self.player_directs(owner);
        if limit.is_none() && (manual || self.active_opponent(owner).is_none()
            || [id,owner.as_str()].into_iter().any(|k|[GOOD,"ammunition"].into_iter().any(|g|self.org_registry.allocation.signed_rearmament(k,g))))
            || !self.technology_known_by(owner,ASSAULT,day-1)
            || !self.public_works_authorized(owner,manual.then_some(self.player.as_str()))
            || !a.supplied_infantry(day){return;}
        let Some(d)=self.replacement_site(id,a) else{return;};
        let n=a.assault_room().min(limit.map_or(i64::MAX,|(_,n,_)|n));
        let load=r.packet.is_none() && limit.is_none_or(|(_,_,yes)|yes)
            && [id,owner.as_str()].into_iter().all(|k|!self.org_registry.allocation.stopped(k,"ammunition")
                && self.org_registry.allocation.target(k,"ammunition").percent()==100);
        let Some(s)=self.armies.local_arsenals.get_mut(owner).and_then(|b|b.get_mut(&d)) else{return;};
        let n=if n>0 {s.take_fresh(day,n)}else{0};
        s.rifles-=n;
        let load=load && r.issued+n>0 && s.rounds>0;
        if load {s.rounds-=1;}
        let q=&mut self.armies.units.get_mut(id).unwrap().rapid_mut().assault;
        if load {q.packet=Some(day);}
        if n>0 {q.waiting=n+if q.day==day {q.waiting}else{0};q.issued+=n;q.day=day;}
        q.order=limit.and_then(|(at,left,yes)|{
            let packet=yes && !load;
            (left>n || packet).then_some((at,left-n,packet))
        });
    }

    pub(in crate::formal_bootstrap) fn spend_assault_packet(&mut self,id:&str){
        if let Some(a)=self.armies.units.get_mut(id){a.rapid_mut().assault.packet=None;}
    }
}
