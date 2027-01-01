//! A pilot is evidence for choosing a research subject only. The caller
//! binds a retained order to its operator or competent public authority.
//! No sample grants a licence, marks a lesson or authorizes a transaction.
use super::{InitialWorld,MINUTES_PER_DAY};

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn paid_study_sample<const N:usize>(
        &self, owner:&str, at:i64, legs:[String;N],
    )->bool {
        let now=self.clock.snapshot().total_minutes;
        N>0 && at>=0 && at<=now && now-at<=56*MINUTES_PER_DAY
            && self.organization_operating(owner)
            && legs.iter().enumerate().all(|(i,key)| !legs[..i].contains(key)
                && !self.ledger.disputed(key)
                && self.ledger.payment(key).is_some_and(|p|p.minute==at && p.amount>0))
    }
}
