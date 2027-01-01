//! A government does not receive the supplier's process or standards when
//! buying spares. Its own fitting is a reason to fund independent study.
use super::*;

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn arsenal_parts_record(&self,owner:&str,day:i64)->bool {
        self.technology_v2.spares.fittings.get(owner).is_some_and(|o|
            o.installed.as_ref().is_some_and(|i|i.owner==owner && i.day<=day && i.pairs>0)
            && o.second.is_some() && o.cases.len()==CASES && o.price>0)
    }

    pub(in crate::formal_bootstrap) fn arsenal_parts_site(&self,owner:&str)->bool {
        let day=self.clock.current_day();
        let Some(o)=self.technology_v2.spares.fittings.get(owner) else {return false};
        // Inspected lines require moving assembly and process control.
        // Each of the four cases has an individually paid maker's gauge.
        self.arsenal_parts_record(owner,day) && self.political_organization(owner).is_some()
            && !self.ledger.disputed(&o.key_sale())
            && o.field_id().is_some_and(|id|!self.ledger.disputed(&id))
            && o.cases.iter().enumerate().all(|(n,c)|
                !self.ledger.disputed(&c.shift) && !self.ledger.disputed(&c.output)
                && !self.ledger.disputed(&o.key_pack(n))
                && !self.ledger.disputed(&format!("{}:gauge",o.key_pack(n))))
            && (0..o.checks.len()).all(|n|!self.ledger.disputed(&o.key_check(n)))
    }

    pub(in crate::formal_bootstrap) fn validate_arsenal_parts(&self)->io::Result<()> {
        // The parent has already checked the plant histories, payments,
        // military installation and unique use of each producing shift.
        for (owner,o) in &self.technology_v2.spares.fittings {
            if !self.arsenal_parts_record(owner,self.clock.current_day())
                || self.political_organization(owner).is_none()
                || self.technology_v2.spares.orders.get(&o.buyer).filter(|live|live.key()==o.key())
                    .is_some_and(|live|live.field_id()!=o.field_id() || live.used<o.used) {
                return Err(invalid("军需双源装配原单、实装部队或签收政府不符"));
            }
        }
        Ok(())
    }
}
