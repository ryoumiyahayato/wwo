//! Only a commissioned, continuous domestic pair can carry a programme.
//! Preserve the original circuit on a saved bill even after an outage.
use super::*;
impl InitialWorld{
    pub(in super::super::super) fn air_line_matches(&self,edge:&str,a:&str,b:&str,day:i64,live:bool)->bool{
        let n=&self.telegraph.phones.trunks;
        let Some(c)=n.lines.get(edge) else{return false};
        a!=b && [a,b].into_iter().all(|s|c.route.centers.iter().any(|k|k==s))
            && c.remaining()==[0,0] && c.paid.last().is_some_and(|s|s.day<day)
            && n.desk.current.get(edge).is_none_or(|s|s.meeting.day!=day)
            && n.desk.copies.get(edge).is_none_or(|s|s.meeting.day!=day)
            && (!live || self.phone_route_live(&c.route,day) && c.paid.iter().all(|s|c.route.clean(&self.ledger,s)))
    }
    pub(in super::super::super) fn free_air_lines(&self,gov:&str,day:i64)->Vec<(String,[String;2])>{
        self.telegraph.phones.trunks.lines.iter().filter(|(k,c)|c.route.gov==gov
            && self.air_line_matches(k,&c.route.centers[0],&c.route.centers[1],day,true))
            .map(|(k,c)|(k.clone(),c.route.centers.clone())).collect()
    }
}
