//! Read only the receiving plant and its own paid conversion. An anonymous
//! machine can inform commissioning, never identify or license its producer.
use super::{InitialWorld, FreightState, MINUTES_PER_DAY, BTreeMap, BTreeSet};

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn commissioned_machines(&self, minute:i64)->BTreeSet<String> {
        let mut received=BTreeSet::new();
        let mut expected=BTreeMap::new();
        for (firm,&batches) in &self.enterprises.industry_daily_batches {
            if batches<=0 {continue;}
            let Some(line)=self.enterprises.lines.get(firm) else {continue};
            let Some(job)=line.state.contracts().last() else {continue};
            let Some(m)=line.plant.method.as_deref() else {continue};
            // Exactly the first possible paid shift after downtime. A missed
            // production day cannot be backdated by a later delivery.
            if job.remaining_days!=0 || job.target_id!=m.id || job.machinery_milli==0
                || job.started_minute!=minute-(i64::from(m.retrofit_days)+1)*MINUTES_PER_DAY
                || line.state.operating_id()!=Some(m.id.as_str()) {continue;}
            let owner=line.plant.organization();
            let fee=job.receipt(line.state.key());
            if self.ledger.payment_party(&fee,true)!=Some(firm.as_str())
                || self.ledger.payment_minute(&fee)!=Some(job.started_minute) || self.ledger.disputed(&fee)
                || !self.industrial_shift_principal(&line.plant).is_some_and(|(org,payer)| org==owner && payer==*firm)
            {continue;}
            if !job.uses_freight() {
                let bill=format!("{fee}:equipment");
                if self.ledger.payment_party(&bill,true)==Some(firm.as_str())
                    && self.ledger.payment(&bill).is_some_and(|v|v.minute==job.started_minute && v.amount>0)
                    && !self.ledger.disputed(&bill) {received.insert(owner);}
                continue;
            }
            let Ok(center)=self.credit_center(&line.plant) else {continue};
            expected.insert(firm.as_str(),(owner,center,job.started_minute,i64::from(job.machinery_milli)));
        }
        if expected.is_empty() {return received;}
        // Group split cargo by the one installed contract. Count the actual
        // machine quantity, never a comparison per invoice or per component.
        for lot in self.freight.lots.values() {
            if lot.good!="machinery" {continue;}
            let Some((owner,center,start,remaining))=expected.get_mut(lot.owner.as_str()) else {continue};
            let Some(e)=lot.equipment.as_ref().filter(|e|e.is_conversion() && e.installed_minute==Some(*start)) else {continue};
            let Some(payer)=self.ledger.default_account(&lot.owner) else {continue};
            let reference=lot.purchase_reference();
            let paid=format!("purchase:{reference}");
            if e.organization!=*owner || e.destination_stock!=*center || lot.quantity_milli<=0
                || !matches!(lot.state,FreightState::Delivered{..})
                || !self.ledger.has_purchase(&lot.owner,&reference) || self.ledger.disputed(&paid)
                || !self.ledger.payment(&paid).is_some_and(|v|v.amount==lot.purchase_centimes && v.amount>0 && v.minute<=*start)
                || self.kit_invoice(lot,payer.account_id,&reference).is_err()
                || lot.dispatches.iter().any(|d|d.posted_fare(&self.ledger,payer.account_id).is_err()
                    || self.ledger.disputed(&format!("transport:fare:{}",d.reservation_id)))
            { *remaining=-1; continue; }
            *remaining=remaining.saturating_sub(lot.quantity_milli);
        }
        received.extend(expected.into_values().filter_map(|(owner,_,_,left)|(left==0).then_some(owner)));
        received
    }
}
