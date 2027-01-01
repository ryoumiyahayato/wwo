// Same-day, paid gauge lots only. The soldier's issued rifle is converted
// in place. One fresh equivalent supplies the mechanism and spares.
// A signed ordinary replenishment never authorizes this extra withdrawal.
use super::*;
#[path="assault.rs"]
mod assault;
pub(in crate::formal_bootstrap::army) use assault::ASSAULT;

pub(in crate::formal_bootstrap::army) const SEMI:&str="semi_automatic_rifles";
const TERM:i64=28;
const GOOD:&str="small_arms";

#[derive(Clone,Copy,Default,Debug,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap::army) struct Rapid {
    issued:i64,
    day:i64,
    #[serde(skip_serializing_if="Option::is_none")]
    waiting:Option<i64>,
    #[serde(skip_serializing_if="assault::Assault::empty")]
    assault:assault::Assault,
    #[serde(skip_serializing_if="Option::is_none")]
    order:Option<(i64,i64)>,
}
impl Rapid {
    pub(in crate::formal_bootstrap::army) fn empty(&self)->bool{self.issued==0 && self.day==0 && self.order.is_none() && self.assault.empty()}
    pub(in crate::formal_bootstrap::army) fn total(&self)->i64{self.issued.saturating_add(self.assault.total())}
    pub(in crate::formal_bootstrap::army) fn retain(&mut self,room:i64){
        self.issued=self.issued.min(room);
        self.waiting=self.waiting.map(|n|n.min(self.issued));
        if self.issued==0 {self.day=0;self.waiting=None;}
        self.assault.retain(room-self.issued);
    }
    pub(in crate::formal_bootstrap::army) fn valid(&self,w:&InitialWorld,owner:&str)->bool{
        let day=w.clock.current_day();
        (self.issued==0 && self.day==0 || self.issued>0 && self.day>0 && self.day<=day
            && w.technology_known_by(owner,SEMI,self.day-1))
            && self.waiting.is_none_or(|n|n>0 && n<=self.issued) && self.assault.valid(w,owner)
            && self.order.is_none_or(|(d,n)|d>0 && d<=day && n>0 && n<=MAX_AMOUNT/2
                && w.technology_known_by(owner,SEMI,d))
    }
}

impl StrategicArmy {
    fn rapid(&self)->Rapid{self.ordnance.pattern_issue.sections.rapid}
    fn rapid_mut(&mut self)->&mut Rapid{&mut self.ordnance.pattern_issue.sections.rapid}
    pub(in crate::formal_bootstrap::army) fn rapid_strength(&self,day:i64)->u64{
        let r=self.rapid();
        if r.day<=0 || day<r.day {return 0;}
        let ready=if day==r.day {r.issued-r.waiting.unwrap_or(r.issued)}else{r.issued};
        let c=self.effective_composition();
        let armed=(self.ordnance.pattern_issue.rifles.max(0) as u64).saturating_sub(c.cavalry).min(c.infantry);
        (ready as u64).min(c.infantry/8).min(armed.saturating_sub(self.section_strength().into_iter().sum()))
    }
    fn replacement_room(&self)->i64{
        let c=self.effective_composition();
        let regular=self.equipped_personnel().0.saturating_sub(c.cavalry);
        (c.infantry/8).saturating_sub(self.rapid().issued as u64).min(regular).min((MAX_AMOUNT/2) as u64) as i64
    }
}

impl InitialWorld {
    fn replacement_site(&self,id:&str,a:&StrategicArmy)->Option<AdminId>{
        let owner=&a.government;
        if a.strength==0 || a.condition.organization_bp<7500 || self.armies.engaged(id) || self.armies.pending.iter().any(|x|x==id)
            || self.army_unavailable_for_land(id) || !self.home_commands_army(a) || self.military_refuses_orders(id)
            || [id,owner.as_str()].into_iter().any(|key|self.org_registry.allocation.stopped(key,GOOD)
                || self.org_registry.allocation.target(key,GOOD).percent()!=100)
            || self.in_transit_army_milli(id,GOOD)>0 || self.unissued_army_freight_milli(id,GOOD)>0
            || a.ordnance.pattern_issue.rifles<a.equipment_targets().get(GOOD).copied().unwrap_or_default(){return None;}
        self.local_arsenal_district(id)
    }
    pub(in crate::formal_bootstrap::army) fn rifle_choices(&self,owner:&str)->Vec<(String,String)>{
        let day=self.clock.current_day();
        let mut out=Vec::new();
        if !self.technology_known_by(owner,SEMI,day) || !self.player_directs(owner){return out;}
        for (id,a) in self.armies.units.iter().filter(|(_,a)|a.government==owner && self.military_counter_public(a)){
            let r=a.rapid();
            if let Some((d,n))=r.order.filter(|(d,_)|day-*d<=TERM){
                out.push((format!("motor:rifles:cancel:{d}:{id}"),format!("撤回 {id} 半自动步枪换装 · 尚有{n}支额度 · 至第{}日",d+TERM)));
                continue;
            }
            let n=a.replacement_room();
            if n>0 && self.replacement_site(id,a).is_some() && self.public_works_authorized(owner,Some(&self.player)){
                out.push((format!("motor:rifles:semi:{day}:{n}:{id}"),format!(
                    "{id} · 28日内改半自动步枪至多{n}支 · 每支保留原枪，实领同日已购制式枪一支等值专件 · 次日起首轮速射另耗实弹")));
            }
        }
        out.extend(self.assault_choices(owner));
        out
    }
    pub(in crate::formal_bootstrap::army) fn sign_rifle_choice(&mut self,owner:&str,key:&str)->io::Result<()>{
        let day=self.clock.current_day();
        for (id,a) in self.armies.units.iter_mut().filter(|(_,a)|a.government==owner){
            if a.rapid().order.is_some_and(|(d,_)|key==format!("motor:rifles:cancel:{d}:{id}")){
                a.rapid_mut().order=None;
                return Ok(());
            }
            let n=a.replacement_room();
            if n>0 && key==format!("motor:rifles:semi:{day}:{n}:{id}"){
                a.rapid_mut().order=Some((day,n));
                return Ok(());
            }
        }
        self.sign_assault(owner,key)
    }
    pub(super) fn issue_rapid(&mut self,ids:&[String],day:i64){
        if crate::calendar::date_at_day(day).0<1936{return;}
        for id in ids {
            let a=&self.armies.units[id];
            let owner=&a.government;
            let Some(stores)=self.armies.local_arsenals.get(owner) else{continue;};
            let Some(d)=self.local_arsenal_district(id) else{continue;};
            let Some((_,fresh))=stores.get(&d).and_then(|s|s.fresh)
                .filter(|(at,n)|*at==day && *n>0) else{continue;};
            if a.rapid().order.is_some_and(|(at,_)|at>=day){continue;}
            let limit=a.rapid().order.filter(|(at,_)|(1..=TERM).contains(&(day-*at)));
            let manual=self.player_directs(owner);
            if limit.is_none() && (manual || self.active_opponent(owner).is_none()
                || [id.as_str(),owner.as_str()].into_iter().any(|s|self.org_registry.allocation.signed_rearmament(s,GOOD)))
                || !self.technology_known_by(owner,SEMI,day-1)
                || !self.public_works_authorized(owner,manual.then_some(self.player.as_str()))
                || self.replacement_site(id,a)!=Some(d){continue;}
            let n=a.replacement_room().min(fresh).min(limit.map_or(i64::MAX,|(_,n)|n));
            if n<=0 {continue;}
            let s=self.armies.local_arsenals.get_mut(owner).unwrap().get_mut(&d).unwrap();
            s.take_fresh(day,n);
            s.rifles-=n;
            let r=self.armies.units.get_mut(id).unwrap().rapid_mut();
            r.waiting=Some(n+if r.day==day {r.waiting.unwrap_or(r.issued)}else{0});
            r.issued+=n;
            r.day=day;
            r.order=limit.and_then(|(d,left)|(left>n).then_some((d,left-n)));
        }
    }
}
