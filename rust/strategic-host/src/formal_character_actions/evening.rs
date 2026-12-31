//! Reserve the final hour of the closed day, after a separate preparation
//! hour for the tutor. Earlier shifts have already accrued their wages.
//! Factory and dock assignments settle later and are never presumed free.
use super::{InitialWorld, MINUTES_PER_DAY, OrganizationRole};
use crate::formal_bootstrap::organization_registration::OrganizationKind;
use std::collections::BTreeMap;
use wwo_character_core::Language;

const HOUR:i64=60;
const REST:i64=8*HOUR;

#[derive(Default)]
pub(in crate::formal_bootstrap) struct Evening {
    pub(in crate::formal_bootstrap) occupied:BTreeMap<String,i64>,
    pub(in crate::formal_bootstrap) lessons:Vec<(String,String,Language,u16)>,
    pub(in crate::formal_bootstrap) sites:BTreeMap<String,(i64,i64,[bool;2])>,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn evening_research_sites(&self,id:&str)->[bool;2] {
        let Some(&(day,issue,sites))=self.character_actions.evening_sites.get(id) else {return [false;2]};
        if day!=self.clock.current_day()
            || !self.reading_budgets().any(|(owner,_)|owner==id)
            || self.current_reading(id).is_none_or(|(r,p)| r.minute!=issue || p.closed
                || r.teaching.is_none() || self.teaching_copies(id,r.copies)==0)
        {return [false;2];}
        sites
    }

    pub(in crate::formal_bootstrap) fn proposed_teaching_copies(&self,id:&str)->Option<i64> {
        let &(day,issue,sites)=self.character_actions.evening_sites.get(id)?;
        let (r,p)=self.current_reading(id)?;
        (day==self.clock.current_day() && issue==r.minute && !p.closed
            && sites.into_iter().any(|eligible|eligible)
            && self.reading_budgets().any(|(owner,_)|owner==id)).then_some(r.copies)
    }

    pub(in crate::formal_bootstrap) fn settle_evening_classes(&self,minute:i64,
        worked:&BTreeMap<String,String>,actions:&BTreeMap<&str,i64>)->Evening {
        let mut plan=Evening::default();
        let day=minute/MINUTES_PER_DAY;
        let start=minute-MINUTES_PER_DAY;
        for id in self.character_actions.readings.keys() {
            let Some((r,p))=self.reading_at(id,minute-1) else {continue};
            let authorized=r.teaching.unwrap_or(0);
            let seats=authorized.min(self.teaching_copies(id,r.copies));
            if r.minute>minute-2*HOUR || p.closed
                || self.organization(id).is_none_or(|o|o.kind!=OrganizationKind::LaborUnion || o.place!=p.place)
                || !self.organization_operating(id) || self.labor_union(id).is_some_and(|u|u.dissolved())
                || !self.reading_budgets().any(|(owner,_)|owner==id)
            {continue;}
            let Some(language)=self.character.system.language(&p.editor) else {continue};
            let mut teachers=Vec::new();
            let mut workers=Vec::new();
            let mut adults=Vec::new();
            for member in self.organization_members(id) {
                let who=member.person;
                if who==self.player || who==p.editor || plan.occupied.contains_key(who)
                    || !matches!(member.role,OrganizationRole::Member|OrganizationRole::Coordinator)
                    || self.current_place(who)!=Some(p.place.as_str())
                    || !self.personal_signature_available(who) || !self.eligible_for_civil_work(who) || !self.person_age_years(who).is_ok_and(|n|n>=18)
                    || self.work.industrial.contains_key(who) || self.work.dock.contains_key(who)
                    || self.on_union_strike(who)
                {continue;}
                let Ok(lit)=self.character.system.literacy(who) else {continue};
                let tutor=lit.can_read(language) && lit.can_write(language);
                // Copying a written lesson follows the same local course
                // register as personal study. It grants no oral skills.
                if !tutor && (lit.can_read(language) || self.written_course_language(who)!=Some(language)) {continue;}
                let occupied=if tutor {2*HOUR} else {HOUR};
                let cutoff=minute-occupied;
                let mut work_minutes=0;
                if let Some(job_id)=worked.get(who) {
                    let Some(job)=self.work.contract(&self.work_opening,who) else {continue};
                    let Some(booked)=self.work.contract_booking(who) else {continue};
                    work_minutes=job.hours*HOUR;
                    if job.id!=*job_id || job.place!=p.place || booked<start || work_minutes<=0
                        || booked+work_minutes>cutoff {continue;}
                } else if self.work.booking(who).is_some() {continue;}
                let used=actions.get(who).copied().unwrap_or(0);
                if used+work_minutes+occupied+REST>MINUTES_PER_DAY
                    || used>0 && self.character_action_records().any(|a|a.actor==who && a.start_minute<minute
                        && a.completed_minute.unwrap_or(a.end_minute)>cutoff) {continue;}
                if tutor {teachers.push(who);}
                else if work_minutes>0 {workers.push(who);}
                else {adults.push(who);}
            }
            if teachers.is_empty() || workers.is_empty() && adults.is_empty() {continue;}
            let trained=self.technology_known_by(id,"workers_evening_schools",day-1);
            plan.sites.insert(id.clone(),(day,r.minute,[!workers.is_empty(),trained && !adults.is_empty()]));
            if !trained || seats==0 {continue;}
            if self.technology_known_by(id,"adult_literacy",day-1) {workers.extend(adults);}
            // One hour at the ordinary lesson rate. No full-session credit
            // for a shorter sitting and no teacher can supervise two pupils.
            let effort=(i64::from(self.activities.lesson_effort)/self.activities.lesson_hours).max(1) as u16;
            for (teacher,pupil) in teachers.into_iter().zip(workers).take(seats as usize) {
                plan.occupied.insert(teacher.into(),2*HOUR);
                plan.occupied.insert(pupil.into(),HOUR);
                plan.lessons.push((teacher.into(),pupil.into(),language,effort));
            }
        }
        plan
    }
}
