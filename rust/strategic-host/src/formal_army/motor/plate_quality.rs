//! The acceptance refers to the original two-hour fitting within the
//! vehicle's paid shift. It neither buys another plate nor grants mill rights.
use super::*;

const COUNT:usize=5;

impl InitialWorld {
    fn plate_spacing(&self)->u32 {
        u32::from(self.technologies()[ID_ROLL].research_days.div_ceil((COUNT-1) as u16))
    }
    fn plate_series(&self,owner:&str)->&[(u32,String)] {
        self.technology_v2.plate_returns.get(owner).map_or(&[],Vec::as_slice)
    }
    fn plate_returns_clear(&self,owner:&str)->bool {
        self.plate_series(owner).iter().all(|(day,batch)|
            self.armies.motors.chassis.paid().any(|o|o.day==*day && o.owner==owner && o.plate.is_some()
                && o.batch()==*batch && self.uncontested_chassis(o)))
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn accept_mill_plate(&mut self,o:&Order) {
        let owner=&o.owner;
        let day=i64::from(o.day);
        if o.plate.is_none() || !self.uncontested_chassis(o) || !self.valid_plate(o)
            || !self.service_observation_allowed(owner,ID_ROLL,day)
            || self.research_committed_from(owner,ID_ROLL).is_some() || self.technology_known_by(owner,ID_ROLL,day) {return;}
        let series=self.plate_series(owner);
        if series.len()>=COUNT || series.last().is_some_and(|(d,_)|o.day.saturating_sub(*d)<self.plate_spacing())
            || !self.plate_returns_clear(owner) {return;}
        self.technology_v2.plate_returns.entry(owner.clone()).or_default().push((o.day,o.batch()));
    }
    pub(in crate::formal_bootstrap) fn plate_mastered(&self,owner:&str,id:&str,day:i64)->bool {
        id==ID_ROLL && self.plate_series(owner).get(COUNT-1).is_some_and(|(d,_)|i64::from(*d)<=day)
    }
    pub(in crate::formal_bootstrap) fn pending_plate_acceptance(&self,owner:&str,id:&str,day:i64)->bool {
        if id!=ID_ROLL {return false;}
        let series=self.plate_series(owner);
        series.len()+1==COUNT && (0..=i64::from(self.plate_spacing())+TERM).contains(&(day-i64::from(series[COUNT-2].0)))
            && self.army_plate_site(owner) && self.plate_returns_clear(owner)
    }
    pub(in crate::formal_bootstrap) fn plate_evidence(&self,owner:&str)
        ->Option<(&'static str,usize,u32,(&'static str,&'static str))> {
        let series=self.plate_series(owner);
        Some((ID_ROLL,series.len(),series.last()?.0,("轧钢厂交板实装验收","批")))
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn validate_plate_returns(&self)->io::Result<()> {
        if self.technology_v2.plate_returns.is_empty() {return Ok(());}
        // validate_chassis has already verified the named mill, outputs,
        // local transfer, government invoices and the fitting payroll.
        let paid=self.armies.motors.chassis.paid().filter(|o|o.plate.is_some())
            .map(|o|(o.batch(),o)).collect::<BTreeMap<_,_>>();
        for (owner,series) in &self.technology_v2.plate_returns {
            let start=self.research_committed_from(owner,ID_ROLL);
            if series.is_empty() || series.len()>COUNT || series.len()==COUNT && start.is_some()
                || series.windows(2).any(|s|s[1].0.saturating_sub(s[0].0)<self.plate_spacing())
                || series.iter().any(|(day,batch)|paid.get(batch).is_none_or(|o|o.owner!=*owner || o.day!=*day)
                    || start.is_some_and(|d|d<i64::from(*day))
                    || !self.service_observation_allowed(owner,ID_ROLL,i64::from(*day))) {
                return Err(invalid("轧板实装验收、原件付款或研究时间不符"));
            }
        }
        Ok(())
    }
}
