//! Reserve the final hour of the closed day, after a separate preparation
//! hour for the tutor. Earlier shifts have already accrued their wages.
//! Factory and dock assignments settle later and are never presumed free.
use super::{CivicLegality, InitialWorld, MINUTES_PER_DAY, OrganizationRole};
use crate::formal_bootstrap::organization_registration::OrganizationKind;
use std::collections::BTreeMap;
use wwo_character_core::Language;

const HOUR:i64=60;
const REST:i64=8*HOUR;

#[derive(Default)]
pub(in crate::formal_bootstrap) struct Evening {
    pub(in crate::formal_bootstrap) gallery_guides:BTreeMap<String,String>,
    pub(in crate::formal_bootstrap) occupied:BTreeMap<String,i64>,
    pub(in crate::formal_bootstrap) studies:Vec<super::practice::classroom::Planned>,
    pub(in crate::formal_bootstrap) bilingual:Vec<(String,String,Language,u16,u64,i64)>,
    pub(in crate::formal_bootstrap) local_classes:BTreeMap<String,(String,i64,Language,i64,String,String)>,
    pub(in crate::formal_bootstrap) oral:Vec<(String,Vec<String>,Language,u16,u64,i64)>,
    pub(in crate::formal_bootstrap) lessons:Vec<(String,String,Language,u16)>,
    pub(in crate::formal_bootstrap) sites:BTreeMap<String,(i64,i64,[bool;2],[usize;11],[usize;2])>,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn exchange_class_site(&self,id:&str)->bool{
        let Some(&(day,issue,_,counts,_))=self.character_actions.evening_sites.get(id) else{return false};
        day==self.clock.current_day() && counts[5]>0 && self.evening_research_sites(id).into_iter().any(|v|v)
            && self.current_reading(id).is_some_and(|(r,_)|r.minute==issue && r.room && (self.reprinted_source(r).is_some() || self.guest_text(id,day*MINUTES_PER_DAY).is_some()))
    }

    pub(in crate::formal_bootstrap) fn evening_research_sites(&self,id:&str)->[bool;2] {
        let Some(&(day,issue,sites,_,_))=self.character_actions.evening_sites.get(id) else {return [false;2]};
        if day!=self.clock.current_day()
            || !self.reading_budgets().any(|(owner,_)|owner==id)
            || self.current_reading(id).is_none_or(|(r,p)| r.minute!=issue || p.closed
                || r.teaching.is_none() || self.teaching_copies(id,r.copies)==0)
        {return [false;2];}
        sites
    }

    pub(in crate::formal_bootstrap) fn proposed_teaching_copies(&self,id:&str)->Option<i64> {
        let &(day,issue,sites,_,_)=self.character_actions.evening_sites.get(id)?;
        let (r,p)=self.current_reading(id)?;
        (day==self.clock.current_day() && issue==r.minute && !p.closed
            && sites.into_iter().any(|eligible|eligible)
            && self.reading_budgets().any(|(owner,_)|owner==id)).then_some(r.copies)
    }

    pub(in crate::formal_bootstrap) fn settle_evening_classes(&self,minute:i64,
        worked:&BTreeMap<String,String>,actions:&BTreeMap<String,i64>)->Evening {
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
            let mut extended=std::collections::BTreeSet::new();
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
                // An extended session starts one hour earlier. Conservatively
                // exclude any other actions, including personal correspondence.
                if used==0 && work_minutes+occupied+HOUR+REST<=MINUTES_PER_DAY
                    && (work_minutes==0 || self.work.contract_booking(who).is_some_and(|s|s+work_minutes<=cutoff-HOUR)){
                    extended.insert(who);
                }
                if tutor {teachers.push(who);}
                else if work_minutes>0 {workers.push(who);}
                else {adults.push(who);}
            }
            if teachers.is_empty() || workers.is_empty() && adults.is_empty() {continue;}
            let trained=self.technology_known_by(id,"workers_evening_schools",day-1);
            plan.sites.insert(id.clone(),(day,r.minute,[!workers.is_empty(),trained && !adults.is_empty()],[0;11],[0;2]));
            if seats==0 {continue;}
            if !trained {
                // Approved materials and an actual working adult. The
                // rehearsal consumes time, but cannot grant a reading lesson.
                if let Some(&worker)=workers.first(){
                    if let Some(study)=worked.get(worker).and_then(|job|
                        self.plan_evening_study(id,r,day,teachers[0],worker,job,false)){
                        plan.occupied.insert(teachers[0].into(),HOUR);
                        plan.occupied.insert(worker.into(),HOUR);
                        plan.studies.push(study);
                    }
                }
                continue;
            }
            let employee_count=workers.len();
            if self.technology_known_by(id,"adult_literacy",day-1) {workers.extend(adults);}
            let actual=teachers.len().min(workers.len()).min(seats as usize);
            // A discussion happens inside the preparation hour. Only seated
            // readers actually scheduled to teach may volunteer. The paper,
            // curriculum, copy count and lesson duration remain unchanged.
            let mut matches=[0_usize;11];
            let mut paired=std::collections::BTreeSet::new();
            // Only one paid, locally printed issue and one preparation hour.
            // Written comparison needs no inferred proficiency in speech.
            let archive=&self.research_foundation().society.practices;
            let applicable=|key:&str|archive.get(key).is_some_and(|a|
                i64::from(a.reference_year)<=crate::calendar::date_at_day(r.minute/MINUTES_PER_DAY).0
                    && a.related_research.is_empty() && a.related_practices.is_empty());
            let urban=self.population.partition_at(&p.place).is_some_and(|u|self.population.urban_household_pool(u));
            let public=urban && self.civic_legality(id)==Some(CivicLegality::Legal)
                && self.civic_legality(&p.organization)==Some(CivicLegality::Legal)
                && self.organization_operating(&p.organization)
                && r.tickets().iter().all(|k|!self.ledger.disputed(k));
            let source=self.reprinted_source(r);
            if let Some(original)=source.filter(|_|public && actual>0 && applicable("literary_modernism")){
                let district=self.character_location_at(&p.place).admin_id;
                let origin=self.character_location_at(&original.place).admin_id;
                let other=self.character.system.language(&original.editor);
                if let Some(from)=other.filter(|&l|l!=language && origin.is_some() && district.is_some()
                    && origin!=district && self.character.system.literacy(&p.editor)
                        .is_ok_and(|lit|lit.can_read(l) && lit.can_write(language))){
                    let readers=self.seated_readers(id,r,p).unwrap_or_default();
                    let translator=|who:&str| readers.contains(&who) && self.character.system.literacy(who)
                        .is_ok_and(|l|l.can_read(from) && l.can_write(language));
                    // Only already eligible teachers take the existing paid
                    // copies. Keep work attendance ahead of nonworker lessons.
                    teachers.sort_by_key(|t|!translator(t));
                    for (i,&tutor) in teachers.iter().take(actual).enumerate(){
                        if !translator(tutor){break;}
                        let end=if i<employee_count{employee_count}else{workers.len()};
                        if let Some(j)=(i..end).find(|&j|!self.character.system.can_read(workers[j],from)){
                            workers[i..=j].rotate_right(1);
                            matches[3]+=1;
                            if r.room && r.minute<=minute-3*HOUR && extended.contains(tutor)
                                && extended.contains(workers[i]) && actual+matches[5]<seats as usize {
                                // One extra, already authorized workbook per
                                // pair. Preserve every ordinary teaching seat.
                                matches[5]+=1;
                                if self.technology_known_by(id,"cultural_exchange",day-1){
                                    paired.insert(i);
                                    matches[6]+=1;
                                }
                            }
                        }
                    }
                }
            }
            if actual>=2 && source.is_none()
                && self.civic_legality(id)==Some(CivicLegality::Legal)
                && self.civic_legality(&p.organization)==Some(CivicLegality::Legal)
                && self.current_place(&p.editor)==Some(p.place.as_str())
                && self.organization_operating(&p.organization) {
                let seated=self.seated_readers(id,r,p).unwrap_or_default();
                // The author's own signed narrative, a registered move and
                // a local readership are separate facts. Count a minority of
                // declared languages at this meeting only, never ethnicity.
                let local_reader=|who:&str| self.person_home(who)==Some(p.place.as_str());
                let migrant=public && r.memoir.is_some() && applicable("minority_arts_revival")
                    && self.homes.get(&p.editor)==Some(&p.place)
                    && self.person(&p.editor).is_some_and(|person|{
                        let from=self.character_location_at(&person.place_id).admin_id;
                        let here=self.character_location_at(&p.place).admin_id;
                        from.is_some() && here.is_some() && from!=here
                    })
                    && teachers[..actual].iter().filter(|&&t|local_reader(t) && seated.contains(&t)).count()>=2;
                let revival=migrant && {
                    let mut primary=0;
                    let mut other=0;
                    for member in self.organization_members(id){
                        if self.current_place(member.person)!=Some(p.place.as_str()) || !local_reader(member.person){continue;}
                        if let Some(l)=self.character.system.language(member.person){
                            if l==language{primary+=1;}else{other+=1;}
                        }
                    }
                    primary>=2 && primary<other
                };
                let oral=|person:&str|self.character.system.literacy(person).is_ok_and(|lit|
                    lit.language()==Some(language) && lit.can_speak(language) && lit.can_listen(language));
                let volunteers=teachers[..actual].iter().copied().filter(|t|
                    seated.contains(t) && (oral(t) || revival && local_reader(t))).collect::<std::collections::BTreeSet<_>>();
                if volunteers.len()>=2 {
                    let available=|key:&str|self.research_foundation().society.practices.get(key)
                        .is_some_and(|row|i64::from(row.reference_year)<=crate::calendar::date_at_day(r.minute/MINUTES_PER_DAY).0
                            && row.related_research.is_empty() && row.related_practices.is_empty());
                    let vernacular=available("new_literature") && oral(&p.editor);
                    let workplace=available("realism");
                    let memoir=r.memoir.is_some() && available("war_literature");
                    let employer=|who:&str| {
                        if !worked.contains_key(who) || !self.employed_reader(who,&p.place,r.minute) {return None;}
                        let job=self.work.contract(&self.work_opening,who)?;
                        (!self.work_opening.market_employer(&job.employer)).then(||job.employer.clone())
                    };
                    // No adult can jump a waiting worker. In each group keep
                    // the original order on ties. An oral presentation needs
                    // a listener, and a first-person account needs a real shift.
                    for (i,&tutor) in teachers[..actual].iter().enumerate() {
                        if !volunteers.contains(tutor) {continue;}
                        let end=if i<employee_count {employee_count} else {workers.len()};
                        let staff=if workplace {employer(tutor)} else {None};
                        let score=|pupil:&str| {
                            // A signed firsthand account is read aloud. A listener
                            // need not be fluent enough to lead an oral exchange.
                            if revival && local_reader(tutor) && local_reader(pupil)
                                && self.character.system.language(pupil)==Some(language){return 5_usize;}
                            if !oral(tutor){return 0_usize;}
                            if memoir && self.character.system.literacy(pupil).is_ok_and(|l|l.can_listen(language)) {return 3_usize;}
                            if !oral(pupil) {return 0_usize;}
                            if staff.is_some() && staff==employer(pupil) {2}
                            else {usize::from(vernacular)}
                        };
                        let mut best=i;
                        let mut rank=score(workers[i]);
                        for next in i+1..end {
                            if rank==5 || !revival && (rank==3 || !memoir && (rank==2 || staff.is_none() && rank==1)) {break;}
                            let n=score(workers[next]);
                            if n>rank {best=next;rank=n;}
                        }
                        if rank>0 {
                            workers[i..=best].rotate_right(1);
                            matches[rank-1]+=1;
                        }
                    }
                }
            }
            // A signed sheet replaces only the extra workbook. It is for
            // this evening and one pair; it never creates another base seat.
            if r.room && actual>0 && r.minute<=minute-3*HOUR {
                if let Some((guest,from))=self.guest_text(id,minute){
                    if let Some(i)=(0..actual).find(|&i|!paired.contains(&i) && teachers[i]!=guest
                        && workers[i]!=guest && extended.contains(teachers[i]) && extended.contains(workers[i])
                        && self.character.system.can_read(teachers[i],from) && !self.character.system.can_read(workers[i],from)){
                        matches[5]+=1;
                        if self.technology_known_by(id,"cultural_exchange",day-1){
                            paired.insert(i);
                            matches[7]=1;
                        }
                    }
                }
            }
            // The two occupied places are reused before preparation, never
            // during translation. Rehearsal earns no additional literacy.
            let mut choir=std::collections::BTreeSet::new();
            if public && r.room && actual>0 && self.dues_paid_room(id,r) {
                let seated=self.seated_readers(id,r,p).unwrap_or_default();
                if let Some(actor)=self.active_coordinator(id) {
                    matches[9]=usize::from(teachers[..actual].contains(&actor)
                        && seated.contains(&actor) && self.require_coordinator(id,actor).is_ok());
                }
                if applicable("workers_choirs") && actual>=2 && r.minute<=minute-3*HOUR
                    && seats as usize>=2+paired.len() {
                    let mut first=None;
                    for (i,&person) in teachers[..actual].iter().enumerate() {
                        if paired.contains(&i) || !extended.contains(person) || !seated.contains(&person)
                            || !self.character.system.literacy(person).is_ok_and(|l|
                                l.can_speak(language) && l.can_listen(language)) {continue;}
                        let Some(job)=self.work.contract(&self.work_opening,person) else{continue};
                        if worked.get(person)!=Some(&job.id) || self.work_opening.manager_job(&job.id).is_some(){continue;}
                        // Different shops offering the same counter job are
                        // one occupation. Never classify by employer alone.
                        let role=match job.id.as_str(){
                            "job:opening_paris_workshop"|"job:opening_paris_bakery"=>"bakery",
                            "job:yokohama_port_handling"=>"handling",
                            _ if self.work_opening.regional_employer(&job.employer)=>"counter",
                            _=>continue,
                        };
                        if let Some((index,other))=first {
                            if other!=role {
                                choir.insert(index);
                                choir.insert(i);
                                matches[8]=2;
                                break;
                            }
                        }else{first=Some((i,role));}
                    }
                }
            }
            // The insert occupies one additional hour for an existing
            // pair. Earlier translations, visits and rehearsals keep priority.
            if public && r.room && actual>0 && self.character_actions.panels.contains_key(&p.place) {
                if let Some(i)=(0..actual.min(employee_count)).find(|&i|
                    !paired.contains(&i) && !choir.contains(&i)
                    && extended.contains(teachers[i]) && extended.contains(workers[i])
                    && self.picture_pair(id,r,p,minute,teachers[i],workers[i])) {
                    paired.insert(i);
                    matches[10]=1;
                }
            }
            if let Some(site)=plan.sites.get_mut(id) {
                site.3=matches;
                site.4=[actual.min(employee_count),actual.saturating_sub(employee_count)];
            }
            // One hour at the ordinary lesson rate. No full-session credit
            // for a shorter sitting and no teacher can supervise two pupils.
            let effort=(i64::from(self.activities.lesson_effort)/self.activities.lesson_hours).max(1) as u16;
            for (i,(teacher,pupil)) in teachers.into_iter().zip(workers).take(seats as usize).enumerate() {
                if i==0 && employee_count>0 {
                    if let Some(study)=worked.get(pupil).and_then(|job|
                        self.plan_evening_study(id,r,day,teacher,pupil,job,true)){
                        plan.studies.push(study);
                    }
                }
                let extra=i64::from(paired.contains(&i));
                if self.character_actions.panels.contains_key(&p.place) && extended.contains(teacher) {
                    plan.gallery_guides.insert(teacher.into(),id.clone());
                }
                plan.occupied.insert(teacher.into(),(2+extra+i64::from(choir.contains(&i)))*HOUR);
                plan.occupied.insert(pupil.into(),(1+extra)*HOUR);
                plan.lessons.push((teacher.into(),pupil.into(),language,effort.saturating_mul(1+extra as u16)));
            }
        }
        plan
    }
}
