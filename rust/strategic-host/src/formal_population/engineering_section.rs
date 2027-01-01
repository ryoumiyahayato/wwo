//! A second paid section keeps its own attendance and can remain open
//! after the ordinary course graduates. The two share one credential ladder.
use super::*;

impl Population {
    pub(crate) fn supplement_in(&self,pool:&str)->bool {
        self.history.development.get(pool).is_some_and(|r|r.supplement.is_some())
    }

    pub(crate) fn ordinary_school_load(&self,pool:&str)->[u64;3] {
        let Some(t)=self.history.development.get(pool).and_then(|r|r.course.as_ref())
            .and_then(|c|c.term.as_ref()) else{return [0;3]};
        [t.instructors,t.vocational[0],t.vocational[1]]
    }

    pub(crate) fn add_supplement(&mut self,pool:&str,c:Course) {
        self.history.school_sponsors.take();
        self.history.development.entry(pool.into()).or_default().supplement=Some(c);
    }

    pub(crate) fn reserve_supplement(&mut self,pool:&str,day:i64,hours:u64,teachers:u64)->u64 {
        let Some(c)=self.history.development.get_mut(pool).and_then(|r|r.supplement.as_mut()) else{return 0};
        let Some(t)=c.term.as_mut() else{return 0};
        if day<=c.due-TERM || t.attendance.last_day.is_some_and(|d|d>=day)
            || t.attendance.reservation.is_some_and(|(d,_)|d==day){return 0;}
        let given=hours.min(t.theory_room()).min(teachers.min(1)*LESSON_HOURS_PER_DAY);
        let pairs=((hours-given)/(2*LESSON_HOURS_PER_DAY)).min(c.graduates)
            .min((c.graduates*TERM_HOURS-t.attendance.practical_hours[1]).div_ceil(LESSON_HOURS_PER_DAY));
        t.attendance.reservation=Some((day,given));
        t.attendance.paired=Some((day,pairs));
        given+pairs*2*LESSON_HOURS_PER_DAY
    }

    pub(super) fn supplement_claims(&self,pool:&str,day:i64)->u64{
        let Some(t)=self.history.development.get(pool).and_then(|r|r.supplement.as_ref())
            .and_then(|c|c.term.as_ref()) else{return 0};
        let n=|x:Option<(i64,u64)>|x.filter(|(d,_)|*d==day).map_or(0,|(_,h)|h);
        n(t.attendance.reservation).div_ceil(LESSON_HOURS_PER_DAY)+n(t.attendance.paired)
    }

    pub(super) fn close_supplement(&mut self,pool:&str,day:i64,teachers:u64,posts:u64)->Option<Course>{
        let row=self.history.development.get_mut(pool)?;
        let c=row.supplement.as_mut()?;
        let t=c.term.as_mut()?;
        if day<=c.due-TERM || t.attendance.last_day.is_some_and(|d|d>=day){return None;}
        let h=t.attendance.reservation.take().filter(|(d,_)|*d==day).map_or(0,|(_,h)|h)
            .min(t.theory_room()).min(teachers.min(1)*LESSON_HOURS_PER_DAY);
        let n=t.attendance.paired.take().filter(|(d,_)|*d==day).map_or(0,|(_,n)|n).min(posts);
        t.attendance.theory_hours+=h;
        t.attendance.practical_hours[1]=(t.attendance.practical_hours[1]+n*LESSON_HOURS_PER_DAY).min(c.graduates*TERM_HOURS);
        t.attendance.last_day=Some(day);
        let (seen,claims)=&mut self.history.school_claims;
        if *seen!=day{*seen=day;claims.clear();}
        *claims.entry(pool.into()).or_default()+=h.div_ceil(LESSON_HOURS_PER_DAY)+n;
        if day<c.due || t.theory_room()!=0 || t.attendance.practical_hours[1]!=c.graduates*TERM_HOURS{return None;}
        t.attendance.awarded=[true;4];
        row.supplement.take()
    }
}
