//! Treasury authority is attached to a specific signatory, catchment and crop.
//! Nothing is reserved on signing. Each review buys from current local stock.
use super::*;
use crate::formal_macro::ag_modernization::FieldOrder;

const TERM: i64 = 6 * REVIEW_DAYS;
const MAX_CAP: i64 = 1_000_000_000;

impl InitialWorld {
    pub fn may_sign_field_orders(&self) -> bool {
        self.government_roster().any(|g| self.player_commands_government(&g.identity.id))
    }

    fn public_plot(&self, d: AdminId) -> Option<(&str,&str,u8,u8)> {
        let owner = self.fiscal_district_owner(d)?;
        if !self.player_commands_government(owner)
            || self.administration().get(d)?.contested
            || self.ledger.default_account(owner)?.account_id != format!("account:treasury:{owner}") {
            return None;
        }
        let (center,_) = self.administrative_market_book.as_ref()?.districts.get(&d)?;
        let node = self.macro_economy.local.get(center)?;
        let prior = node.farm_fields.get(&d);
        if prior.is_some_and(|f| f.private_works)
            || !self.ai_calendar.jurisdictions.get(&node.unit)?.districts.contains(&d)
            || self.district_crop_day(d,self.clock.current_day()).is_none()
            || !district_natural_traits(d)?.annual_precipitation_mm.is_some_and(|r| r.is_finite() && r > 0.) {
            return None;
        }
        let indices = CEREALS.map(|id| self.macro_economy.commodity_index(id).expect("standard cereal"));
        let (good,_,_) = self.district_resources.districts.get(&d)?.annual_slots()
            .filter(|(g,cap,crop)| *crop && *cap * 365. >= 1. && indices.contains(g)
                && prior.is_none_or(|f| indices.get(usize::from(f.crop)) == Some(g)))
            .max_by(|a,b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))?;
        Some((owner,center,indices.iter().position(|&i| i == good)? as u8,prior.map_or(0,|f| f.stage)))
    }

    fn field_mandate(&self,d:AdminId,day:i64) -> Option<&FieldOrder> {
        let o = self.technology_v2.field_orders.get(&d)?;
        if o.signer != self.player || !(0..=TERM).contains(&(day - o.signed_day)) { return None; }
        let (owner,center,crop,_) = self.public_plot(d)?;
        (o.owner == owner && o.center == center && o.crop == crop).then_some(o)
    }

    pub(super) fn expire_field_orders(&mut self,day:i64) {
        let stale: Vec<_> = self.technology_v2.field_orders.keys().copied()
            .filter(|&d| self.field_mandate(d,day).is_none()).collect();
        for d in stale { self.technology_v2.field_orders.remove(&d); }
    }

    pub(super) fn validate_field_orders(&self) -> io::Result<()> {
        let now = self.clock.current_day();
        for (&d,o) in &self.technology_v2.field_orders {
            // A district can change hands between settlement and saving.
            // The next settlement cancels revoked mandates before any payment.
            if !(1..=MAX_CAP).contains(&o.cap) || !(0..=now).contains(&o.signed_day)
                || now - o.signed_day > TERM || usize::from(o.crop) >= CEREALS.len()
                || !self.district_resources.districts.contains_key(&d)
                || !self.macro_economy.local.contains_key(&o.center)
                || self.political_organization(&o.owner).is_none() || self.person_profile(&o.signer).is_err() {
                return Err(invalid("invalid public field mandate"));
            }
        }
        Ok(())
    }

    // Treasury, district, crop, construction stage, current ceiling, days left, days to review.
    pub fn player_field_plots(&self, selected:Option<AdminId>) -> Vec<(String,AdminId,u8,u8,i64,i64,i64)> {
        let now = self.clock.current_day();
        let mut plots = Vec::new();
        let owners: BTreeSet<_> = self.government_roster().map(|g| g.identity.id.as_str())
            .filter(|owner| self.player_commands_government(owner)).collect();
        if owners.is_empty() {return plots;}
        for offset in 0..REVIEW_DAYS {
            let batch = &self.ai_calendar.days[(now+offset).rem_euclid(REVIEW_DAYS) as usize];
            for unit in &batch.taxes {
                for &d in &self.ai_calendar.jurisdictions[unit].districts {
                    if selected.is_some_and(|id| id != d)
                        || self.fiscal_district_owner(d).is_none_or(|id| !owners.contains(id)) {continue;}
                    let Some((owner,_,crop,stage)) = self.public_plot(d) else {continue};
                    let (cap,left) = self.field_mandate(d,now+1).map_or((0,0),|o| (o.cap,o.signed_day+TERM-now));
                    plots.push((owner.to_owned(),d,crop,stage,cap,left,offset+1));
                }
            }
        }
        plots.sort_by_key(|row| row.4 == 0);
        plots
    }

    pub fn player_field_cash(&self,owner:&str) -> Option<i64> {
        self.player_commands_government(owner).then(|| self.discretionary_cash(owner))
    }

    pub fn set_player_field_order(&mut self,owner:&str,d:AdminId,crop:u8,cap:i64) -> io::Result<()> {
        let Some((_,center,_,_)) = self.public_plot(d).filter(|(id,_,c,_)| *id == owner && *c == crop)
            else { return Err(invalid("无该田财政签署权，或田块条件已变")); };
        if cap == 0 {
            if self.field_mandate(d,self.clock.current_day()+1).is_none() {
                return Err(invalid("该田没有生效的授权"));
            }
            self.technology_v2.field_orders.remove(&d);
            return Ok(());
        }
        if !(1..=MAX_CAP).contains(&cap) {return Err(invalid("田务预算超限"));}
        let order = FieldOrder { owner:owner.into(), signer:self.player.clone(), center:center.into(),
            crop, signed_day:self.clock.current_day(), cap,local_trials:true };
        self.technology_v2.field_orders.insert(d,order);
        Ok(())
    }
}
