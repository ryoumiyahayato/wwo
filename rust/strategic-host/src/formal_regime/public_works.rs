//! Compare the last completed local labour balance with paid relief. These
//! are hours, never named relief recipients or an unemployment headcount.
use super::*;
use crate::formal_ledger::WINDOW;

const TOPIC:&str="public_works_planning";
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Hire {
    pub(super) order:String, edge:String, district:AdminId, day:i64, hours:u32, idle:u32, rate:i64, wage:String,
}

impl DistrictPolicy{
    pub(super) fn close_hires(&mut self,now:i64,live:&mut crate::formal_ledger::Retention){
        self.hires.retain(|h|h.day*MINUTES_PER_DAY>=now-WINDOW);
        for h in &self.hires{live.ids.insert(h.wage.clone());}
    }
}

impl InitialWorld {
    // Same residual as regional mobility. Cap the comparison at the maximum
    // first shift, then subtract the hours already placed at this centre.
    fn road_labor_offer(&self,gov:&str,center:&str,district:AdminId,day:i64,hours:u32,rate:i64)
        ->Option<(&str,u32)>{
        let policy=&self.regime.district_policy;
        let (closed,idle)=self.macro_economy.local.get(center)?.unplaced_shift?;
        if day!=closed+1 || rate<=0 || hours<8 || idle<8 || self.fiscal_district_owner(district)!=Some(gov)
            || self.administration().get(district)?.contested
            || self.administrative_market_book()?.districts.get(&district)?.0!=center{return None;}
        let prior=policy.hires.iter().filter(|h|h.day==day &&
            policy.relief_centers.get(&h.order).is_some_and(|s|s==center)).map(|h|h.idle).sum::<u32>();
        let room=hours.min(u32::from(idle).saturating_sub(prior))/8*8;
        if room==0{return None;}
        let row=policy.relief_centers.iter().filter(|(_,c)|*c==center)
            .filter_map(|(id,_)|policy.entries.get(id))
            .filter(|r|r.order.government==gov && r.minute<=day*MINUTES_PER_DAY && r.minute>=day*MINUTES_PER_DAY-WINDOW
                && r.paid>0 && matches!(r.order.action,DistrictAction::GrainRelief{..})
                && self.fiscal_district_owner(r.order.district)==Some(gov)
                && !self.ledger.disputed(&format!("district_policy:{}",r.order.id)))
            .max_by_key(|r|(r.paid,r.minute))?;
        // Compare the purchasing power of the relief already distributed
        // with the quoted wage. Neither budget nor food is reassigned.
        let comparable=u32::try_from(row.paid/rate).unwrap_or(u32::MAX)/8*8;
        (comparable>0).then_some((row.order.id.as_str(),room.min(comparable)))
    }

    pub(in crate::formal_bootstrap) fn road_planning_site(&self,gov:&str)->bool{
        if self.clock.current_date().year<1932 || self.political_organization(gov).is_none()
            || !self.regime.district_policy.relief_centers.keys().any(|id|
                self.regime.district_policy.entries.get(id).is_some_and(|r|r.order.government==gov)){return false;}
        let day=self.clock.current_day()+1;
        self.viable_road_sites(gov).into_iter().any(|(center,d,h,r)|
            self.road_labor_offer(gov,&center,d,day,h,r).is_some())
    }
    pub(in crate::formal_bootstrap) fn road_relief_priority(&self,gov:&str,center:&str,district:AdminId,
        day:i64,hours:u32,rate:i64)->u32{
        if !self.technology_known_by(gov,TOPIC,day-1){return 0;}
        self.road_labor_offer(gov,center,district,day,hours,rate).map_or(0,|(_,h)|h)
    }
    pub(in crate::formal_bootstrap) fn record_road_relief(&mut self,gov:&str,edge:&str,center:&str,
        district:AdminId,day:i64,hours:u32,rate:i64,wage_id:&str){
        if !self.technology_known_by(gov,TOPIC,day-1){return;}
        let Some((order,idle))=self.road_labor_offer(gov,center,district,day,hours,rate) else{return};
        let h=Hire{order:order.into(),edge:edge.into(),district,day,hours,idle,rate,wage:wage_id.into()};
        if self.paid_road_hire(&h,gov,center) && !self.regime.district_policy.hires.iter().any(|v|v.wage==wage_id){
            self.regime.district_policy.hires.push(h);
        }
    }
    fn paid_road_hire(&self,h:&Hire,gov:&str,center:&str)->bool{
        let Ok(worker)=self.ledger.opening_class_account(center,0) else{return false};
        let Some(pay)=h.rate.checked_mul(i64::from(h.hours)) else{return false};
        h.rate>0 && h.hours>=8 && h.idle>=8 && h.idle<=h.hours.min(64) && h.idle%8==0
            && h.wage.starts_with(&format!("road-shift:{}:",h.edge))
            && h.wage.ends_with(&format!(":{}:wage",h.day))
            && self.ledger.payment_minute(&h.wage)==h.day.checked_mul(MINUTES_PER_DAY)
            && self.ledger.has_payment(&h.wage,&format!("account:treasury:{gov}"),&worker,pay,"wage",&h.edge)
    }
    pub(super) fn validate_road_hires(&self)->io::Result<()>{
        let p=&self.regime.district_policy;
        let bad=||invalid("道路招工缺原救济、工资或本地工时依据");
        for (key,center) in &p.relief_centers{
            if !self.macro_economy.local.contains_key(center)
                || !p.entries.get(key).is_some_and(|r|matches!(r.order.action,DistrictAction::GrainRelief{..})){
                return Err(bad());
            }
        }
        let mut seen=std::collections::BTreeSet::new();
        let mut used=BTreeMap::new();
        for h in &p.hires{
            let center=p.relief_centers.get(&h.order).ok_or_else(bad)?;
            let r=&p.entries[&h.order];
            let gov=&r.order.government;
            let total=used.entry((center,h.day)).or_insert(0u32);
            if !(1..=self.clock.current_day()).contains(&h.day) || self.administration().get(h.district).is_none()
                || !(0..=WINDOW).contains(&(h.day*MINUTES_PER_DAY-r.minute))
                || !self.held_before_retirement(gov,TOPIC,h.day-1)
                || !seen.insert(&h.wage) || !self.paid_road_hire(h,gov,center)
                || i64::from(h.idle)>r.paid/h.rate || *total+h.idle>64{return Err(bad());}
            *total+=h.idle;
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn road_planning_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        let p=&self.regime.district_policy;
        for h in &p.hires{
            let Some(center)=p.relief_centers.get(&h.order) else{continue};
            if !p.entries.get(&h.order).is_some_and(|r|r.order.government==owner)
                || self.ledger.disputed(&h.wage) || !self.paid_road_hire(h,owner,center){continue;}
            out.used(TOPIC,h.day,format!("{} · 公路首班 · 对应工资 {} 分",self.place_name(center),
                i64::from(h.idle)*h.rate),i64::from(h.idle),"小时本地闲工");
        }
    }
}
