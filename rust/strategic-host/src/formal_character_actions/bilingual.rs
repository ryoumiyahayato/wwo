//! The population margin determines whether a class can be offered.
//! Only the enrolled pupil's own declared written register selects a text.
use super::*;
const TOPIC:&str="mother_tongue_education";
struct Site<'a>{
    owner:&'a str,
    pool:&'a str,
    text:Language,
    common:Language,
    issue:&'a Reading,
    paper:&'a Publication,
    seats:usize,
}
impl InitialWorld{
    fn local_text(&self,id:&str,minute:i64)->Option<Site<'_>>{
        let (r,p)=self.reading_at(id,minute)?;
        let day=minute/MINUTES_PER_DAY;
        let seats=r.teaching?.min(self.teaching_copies(id,r.copies));
        if day<0 || crate::calendar::date_at_day(day).0<1910 || seats<1 || !r.room || p.closed || !self.organization_operating(id) || !self.organization_operating(&p.organization)
            || self.organization(id).is_none_or(|o|o.kind!=OrganizationKind::LaborUnion || o.place!=p.place)
            || self.labor_union(id).is_some_and(|u|u.dissolved())
            || self.civic_legality(id)!=Some(CivicLegality::Legal) || self.civic_legality(&p.organization)!=Some(CivicLegality::Legal)
            || !self.reading_budgets().any(|(owner,_)|owner==id)
            || !self.technology_known_by(id,"workers_evening_schools",r.minute/MINUTES_PER_DAY-1)
            || r.tickets().iter().any(|t|self.ledger.disputed(t)){return None;}
        let district=self.character_location_at(&p.place).admin_id?;
        if self.administration().get(district)?.contested{return None;}
        let owner=self.fiscal_district_owner(district)?;
        let pool=self.population.partition_at(&p.place)?;
        let center=self.market_center_at(&p.place)?;
        let book=self.administrative_market_book()?;
        if book.pool_markets.get(pool)!=Some(&center) || book.fixed_residence_district(pool)!=Some(district)
            || !self.population.taught_pools(owner,day).any(|(a,_)|a==pool){return None;}
        let unit=&self.sources.place_polity(&p.place)?.id;
        let common=*self.activities.openings.get(unit)?;
        let text=self.character.system.language(&p.editor)?;
        if text==common || !self.character.system.can_read(&p.editor,text)
            || self.population.reported_mother_tongue(pool,text)==0{return None;}
        Some(Site{owner,pool,text,common,issue:r,paper:p,seats:seats as usize})
    }
    fn bilingual_role(&self,s:&Site<'_>,p:&str)->Option<bool>{
        if self.current_place(p)!=Some(s.paper.place.as_str()) || !self.eligible_for_civil_work(p)
            || !self.personal_signature_available(p) || !self.person_age_years(p).is_ok_and(|age|age>=18)
            || self.service.named_target(p).is_some() || self.on_union_strike(p){return None;}
        let l=self.character.system.literacy(p).ok()?;
        if l.can_read(s.common) && l.can_write(s.common) && l.can_read(s.text) && l.can_write(s.text){return Some(true);}
        (l.language()==Some(s.text) && !l.can_read(s.text) && self.population.unit_for_person(p)==Some(s.pool)).then_some(false)
    }
    fn written_candidates(&self,id:&str,s:&Site<'_>)->[Vec<String>;2]{
        let mut sides=[vec![],vec![]];
        let volunteers=self.organization_members(id).into_iter().filter(|m|matches!(m.role,OrganizationRole::Member|OrganizationRole::Coordinator))
            .map(|m|m.person).chain([s.paper.editor.as_str()]).chain(self.character_actions.oral.signed.keys().map(String::as_str))
            .collect::<BTreeSet<_>>();
        for who in volunteers{
            let Some(tutor)=self.bilingual_role(s,who) else{continue};
            let signed=self.character_actions.oral.signed.get(who);
            if self.work.industrial.contains_key(who) || self.work.dock.contains_key(who)
                || signed.is_some_and(|q|!q.written || !q.matches(id,s.issue) || q.tutor!=tutor)
                || signed.is_none() && (who==self.player || who==s.paper.editor && (!tutor || self.player_directs(&s.paper.organization))){continue;}
            sides[usize::from(tutor)].push(who.to_owned());
        }
        for v in &mut sides{v.sort_by_key(|p|!self.character_actions.oral.signed.contains_key(p));}
        sides
    }
    pub(in crate::formal_bootstrap) fn bilingual_site(&self,owner:&str)->bool{
        let now=self.clock.snapshot().total_minutes;
        self.clock.current_date().year>=1910 && !self.character_actions.readings.is_empty()
            && self.political_organization(owner).is_some()
            && self.population.taught_pools(owner,now/MINUTES_PER_DAY).next().is_some() && self.can_vote_bilingual(owner)
            && self.character_actions.readings.keys().any(|id|self.local_text(id,now).is_some_and(|s|
                s.owner==owner && self.written_candidates(id,&s).iter().all(|v|!v.is_empty())))
    }
    pub(super) fn written_signup(&self,id:&str,now:i64)->Option<(String,SignUp)>{
        let s=self.local_text(id,now)?;
        if !self.can_vote_bilingual(s.owner) && self.bilingual_since(s.owner,s.issue.minute/MINUTES_PER_DAY).is_none(){return None;}
        let tutor=self.bilingual_role(&s,&self.player)?;
        let status=if !self.technology_known_by(s.owner,TOPIC,now/MINUTES_PER_DAY){"拟办，待研究"}
            else if self.bilingual_since(s.owner,s.issue.minute/MINUTES_PER_DAY).is_none(){"待决议生效后购新刊"}else{"开课须有余席"};
        Some((format!("{id} · {}教材与{}书面对照 · {} · 本期每日自愿，可退出 · {status}",s.text.label(),s.common.label(),
            if tutor{"备课授课两小时"}else{"精读一小时"}),SignUp{written:true,signed:now,room:id.into(),press:s.issue.publication,issue:s.issue.minute,tutor}))
    }
    pub(super) fn written_groups(&self,minute:i64,worked:&BTreeMap<String,String>,actions:&BTreeMap<String,i64>,
        plan:&mut super::super::evening::Evening,lesson:bool){
        if crate::calendar::date_at_day(minute/MINUTES_PER_DAY-1).0<1910{return;}
        let day=minute/MINUTES_PER_DAY;
        for id in self.character_actions.readings.keys(){
            let Some(s)=self.local_text(id,minute-1) else{continue};
            if s.issue.minute>minute-120 || self.bilingual_since(s.owner,s.issue.minute/MINUTES_PER_DAY).is_none()
                || self.gallery_attended(id,s.issue.minute,day){continue;}
            let used=plan.sites.get(id).map_or(0,|(_,_,_,detail,n)|n[0]+n[1]+detail[5]+detail[10]);
            if s.seats<=used+self.room_listening(id,day-1){continue;}
            let [students,teachers]=self.written_candidates(id,&s);
            let free=|p:&String|self.free_press_shift(p,minute,worked,actions,&plan.occupied,lesson)
                && (p!=&self.player || self.commute_base().is_none())
                && self.character_actions.oral.signed.get(p).is_none_or(|q|q.signed<=minute-120);
            let Some(teacher)=teachers.iter().find(|p|free(p)) else{continue};
            let Some(student)=students.iter().find(|p|free(p)) else{continue};
            let effort=(i64::from(self.activities.lesson_effort)/self.activities.lesson_hours).max(1) as u16;
            plan.occupied.insert(teacher.clone(),120);
            plan.occupied.insert(student.clone(),60);
            plan.bilingual.push((teacher.clone(),student.clone(),s.text,effort,s.issue.publication,s.issue.minute));
            plan.local_classes.insert(id.clone(),(s.owner.into(),day,s.text,s.issue.minute,teacher.clone(),student.clone()));
        }
    }
}
