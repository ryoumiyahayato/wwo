// A study reuses accepted training at one school. It creates neither a
// sortie nor a competing payroll. Dispatch still books the ordinary slot.
use super::*;

pub(super) enum Course { Link, Pair, Forward, Direction, Sea }
use Course::*;
impl InitialWorld {
    pub(super) fn air_course(&self,o:&str,day:i64,course:Course)->bool {
        if self.armies.air.orders.contains_key(o) || self.military_pay_overdue(o){return false;}
        self.military_airfields(o,day).into_iter().any(|b|{
            let log=self.armies.air.logs.get(&b.trainer).map(Vec::as_slice).unwrap_or_default();
            if log.last().is_some_and(|r|r.open_duty(day-1)) ||
                log.iter().any(|r|r.job.owner!=o || r.job.day>=day || !r.clear(self)){return false;}
            let available=|mission|{
                let j=Job{owner:o.into(),base:b.clone(),day,mission};
                self.air_headcount(&b.pool,day,j.crew()) && self.air_watch_quote(j)
                    .and_then(|r|r.cost()).is_some_and(|n|n>0 && n<=self.discretionary_cash(o))
            };
            let set=||self.radar_operator(o,b.d,day) && self.armies.units.iter().any(|(id,u)|
                u.government==o && self.deployed_district(u)==Some(b.d) && self.patrol_recipient(id,o)
                && self.support_set_ready(id,o,day) && sortie::range(&b,u.point).is_some());
            match course {
                Link=>battery::converted(log) && set() && available(Mission::Receiver),
                Forward=>bomber::ready(log) && set() && available(Mission::Bomber(bomber::Task::Desk)),
                Pair=>fighter::ready(log) && bomber::ready(log)
                    && self.air_headcount(&b.pool,day,[4,4,3,4])
                    && available(Mission::Bomber(bomber::Task::Drill))
                    && available(Mission::Fighter(fighter::Task::Drill)),
                Direction=>circuit::installed(log) && radar::aligned(log) && fighter::ready(log)
                    && log.iter().any(|r|matches!(r.job.mission,Mission::Fighter(fighter::Task::Standby(_))))
                    && set() && self.military_phone_bench(o,&b.center,b.d,day,true)
                    && available(Mission::Fighter(fighter::Task::FitRadio)),
                Sea=>battery::converted(log) && self.sea_school(o,b.strip[0].map(|p|f64::from(p)/1e6))
                    && available(Mission::Overhaul),
            }
        })
    }
}
