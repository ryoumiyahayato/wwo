//! A spare evening classroom may run one oral group after the regular
//! allocation. Listen first, then practise speaking; neither teaches reading.
use super::*;
#[path="bilingual.rs"]mod bilingual;
use crate::formal_bootstrap::organization_registration::OrganizationKind;
use std::collections::BTreeSet;
use wwo_character_core::Language;
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct SignUp{signed:i64,room:String,press:u64,issue:i64,tutor:bool,#[serde(default)]written:bool}
impl SignUp{
    fn key(&self)->String{format!("{}:{}:{}:{}:{}",self.room,self.press,self.issue,self.tutor,self.written)}
    fn matches(&self,id:&str,r:&Reading)->bool{self.room==id && self.press==r.publication && self.issue==r.minute}
}
#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(in super::super) struct Oral{
    signed:BTreeMap<String,SignUp>,
}
impl Oral{
    pub(in super::super) fn empty(&self)->bool{self.signed.is_empty()}
}

impl InitialWorld{
    fn spoken_text(&self,id:&str,at:i64)->Option<(&Reading,&Publication,Language,usize)>{
        let (r,p)=self.reading_at(id,at)?;
        let n=r.teaching?.min(self.teaching_copies(id,r.copies));
        if n<2 || p.closed || !r.room || !self.organization_operating(id)
            || self.organization(id).is_none_or(|o|o.kind!=OrganizationKind::LaborUnion || o.place!=p.place)
            || self.labor_union(id).is_some_and(|u|u.dissolved())
            || self.civic_legality(id)!=Some(CivicLegality::Legal)
            || !self.reading_budgets().any(|(owner,_)|owner==id)
            || !self.technology_known_by(id,"workers_evening_schools",r.minute/MINUTES_PER_DAY-1)
            || r.tickets().iter().any(|t|self.ledger.disputed(t)){return None;}
        Some((r,p,self.character.system.language(&p.editor)?,n as usize))
    }
    fn oral_tutor(&self,who:&str,l:Language)->bool{
        self.character.system.literacy(who).is_ok_and(|s|s.can_speak(l) && s.can_listen(l) && s.can_read(l))
    }
    fn oral_signups(&self)->Vec<(String,SignUp)>{
        let mut rows=vec![];
        let now=self.clock.snapshot().total_minutes;
        let Some(place)=self.player_current_place() else{return rows};
        if !self.personal_signature_available(&self.player) || !self.eligible_for_civil_work(&self.player)
            || !self.person_age_years(&self.player).is_ok_and(|a|a>=18){return rows;}
        let Ok(lit)=self.character.system.literacy(&self.player) else{return rows};
        for id in self.character_actions.readings.keys(){
            if let Some(row)=self.written_signup(id,now){rows.push(row);}
            let Some((r,p,l,_))=self.spoken_text(id,now) else{continue};
            if p.place!=place{continue;}
            let tutor=self.oral_tutor(&self.player,l);
            if !tutor && lit.can_speak(l){continue;}
            let [a,b]=lit.oral_progress(l);
            let label=if tutor {"志愿领读，两小时".into()}
                else if lit.can_listen(l){format!("练说一小时 {b}/1000")}
                else {format!("听讲一小时 {a}/1000")};
            rows.push((format!("{} · {} · {} · 仅余席，本期每天复核，至少两名学员，可退出",id,l.label(),label),
                SignUp{written:false,signed:now,room:id.clone(),press:r.publication,issue:r.minute,tutor}));
        }
        rows
    }
    pub fn spoken_choices(&self)->Vec<(String,String)>{
        if let Some(q)=self.character_actions.oral.signed.get(&self.player){
            return vec![(format!("退出 {} 本期{}",q.room,if q.written{"双文课"}else if q.tutor{"领读"}else{"听说课"}),format!("cancel:{}",q.key()))];
        }
        self.oral_signups().into_iter().map(|(s,q)|(s,q.key())).collect()
    }
    pub fn sign_spoken_course(&mut self,key:&str)->io::Result<String>{
        self.ensure_no_incomplete_day()?;
        if let Some(q)=self.character_actions.oral.signed.get(&self.player){
            if key!=format!("cancel:{}",q.key()){return Err(invalid("听说课登记已变"));}
            self.character_actions.oral.signed.remove(&self.player);
            return Ok("已退出，既往到课保留".into());
        }
        self.check_leisure()?;
        let (_,q)=self.oral_signups().into_iter().find(|(_,q)|q.key()==key).ok_or_else(||invalid("本期师资、地点或教材已变"))?;
        self.character_actions.oral.signed.insert(self.player.clone(),q);
        Ok("已登记，原有排班和行动优先".into())
    }
    pub(super) fn validate_oral(&self)->io::Result<()>{
        let now=self.clock.snapshot().total_minutes;
        for (who,q) in &self.character_actions.oral.signed{
            if self.person(who).is_none() || q.issue<0 || q.issue>q.signed || q.signed>now || now-q.issue>=ISSUE_INTERVAL
                || q.room.is_empty() || !self.character_actions.publications.contains_key(&q.press){return Err(invalid("听说课登记无原件"));}
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn close_spoken_classes(&mut self,minute:i64,worked:&BTreeMap<String,String>,
        actions:&BTreeMap<String,i64>,plan:&mut super::evening::Evening,lesson:bool){
        let day=minute/MINUTES_PER_DAY;
        self.written_groups(minute,worked,actions,plan,lesson);
        let effort=(i64::from(self.activities.lesson_effort)/self.activities.lesson_hours).max(1) as u16;
        for id in self.character_actions.readings.keys(){
            let Some((r,p,l,cap))=self.spoken_text(id,minute-1) else{continue};
            if r.minute>minute-120 || self.character_actions.panels.get(&p.place)
                .is_some_and(|_|self.gallery_attended(id,r.minute,day)){continue;}
            let used=plan.sites.get(id).map_or(0,|(_,_,_,detail,n)|n[0]+n[1]+detail[5]+detail[10]);
            let available=cap.saturating_sub(used).saturating_sub(self.room_listening(id,day-1))
                .saturating_sub(usize::from(plan.local_classes.contains_key(id)));
            if available<2 {continue;}
            let mut volunteers=self.organization_members(id).into_iter()
                .filter(|m|matches!(m.role,OrganizationRole::Member|OrganizationRole::Coordinator))
                .map(|m|m.person).chain(self.work_opening.automatic()).chain(self.referral_members())
                .chain([p.editor.as_str(),self.player.as_str()]).collect::<BTreeSet<_>>();
            volunteers.extend(self.character_actions.oral.signed.keys().map(String::as_str));
            let mut teachers=vec![];
            let mut pupils=vec![];
            for who in volunteers{
                if self.current_place(who)!=Some(p.place.as_str()) || who==self.player && self.commute_base().is_some()
                    || !self.free_press_shift(who,minute,worked,actions,&plan.occupied,lesson){continue;}
                let Ok(lit)=self.character.system.literacy(who) else{continue};
                let tutor=self.oral_tutor(who,l);
                let q=self.character_actions.oral.signed.get(who);
                if q.is_some_and(|v|v.written || !v.matches(id,r) || v.tutor!=tutor || v.signed>minute-(if tutor{120}else{60}))
                    || who==self.player && q.is_none(){continue;}
                if tutor{
                    if q.is_some() || who==p.editor && !self.player_directs(&p.organization) || self.character_is_member(id,who){
                        teachers.push((q.is_none(),who));
                    }
                }else if !lit.can_speak(l) && (q.is_some() || self.character_is_member(id,who)
                    || !self.work.has_contract(who) && self.work_opening.entry_jobs_at(&p.place)
                        .any(|j|self.work.vacancies(j)>0 && self.can_take_organization_job(who,j))){
                    pupils.push((q.is_none(),!lit.can_listen(l),who));
                }
            }
            if pupils.len()<2 || teachers.is_empty(){continue;}
            teachers.sort();pupils.sort();
            let tutor=teachers[0].1;
            let group=pupils.into_iter().take(available).map(|(_,_,p)|p.to_owned()).collect::<Vec<_>>();
            plan.occupied.insert(tutor.into(),120);
            for who in &group{plan.occupied.insert(who.clone(),60);}
            plan.oral.push((tutor.into(),group,l,effort,r.publication,r.minute));
        }
        self.character_actions.oral.signed.retain(|_,q|minute-q.issue<ISSUE_INTERVAL);
    }
}
