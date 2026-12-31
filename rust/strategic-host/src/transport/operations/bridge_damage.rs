//! Paid bridges are closed using the same restriction as military crossings.
// Existing moving legs retain their windows. Scheduled legs fail can_start.
use super::*;
use crate::transport::InterruptionCause::BrokenBridge;
const OUT:SegmentAvailability=SegmentAvailability{open:false,capacity_units:0,cause:Some(BrokenBridge)};

impl Operations {
    pub(crate) fn paid_bridge_out(&self,edge:&str)->bool {
        self.network.bridge_limits.contains_key(edge) && self.state.restrictions.get(edge)==Some(&OUT)
    }
    pub(crate) fn break_paid_bridge(&mut self,edge:&str)->Option<SegmentAvailability> {
        if !self.network.bridge_limits.contains_key(edge) || self.paid_bridge_out(edge) {return None;}
        let capacity_units=self.network.segment(edge)?.profile.capacity_units;
        let previous=self.state.restrictions.get(edge).copied().unwrap_or(SegmentAvailability{
            open:!self.state.closed.contains(edge),capacity_units,cause:None});
        self.change_access(edge,OUT).expect("accepted bridge can always be closed");
        self.freight_rates.get_mut().unwrap().clear();
        Some(previous)
    }
    pub(crate) fn reopen_paid_bridge(&mut self,edge:&str,previous:SegmentAvailability)->io::Result<()> {
        if !self.paid_bridge_out(edge){return Err(invalid("桥损封锁记录不符"));}
        self.change_access(edge,previous)?;
        self.freight_rates.get_mut().unwrap().clear();
        Ok(())
    }
}
