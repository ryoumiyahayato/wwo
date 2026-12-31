use super::*;
use crate::formal_clock::MINUTES_PER_DAY;

// The processor sold this meat to the market in the ordinary shift.
// Keep it off both the hub shelf and the quay while it is under seal.
// The prepaid cold plates cover the journey and seven counter days.
// A missed transfer or interrupted cold room cannot restart the clock.
#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Parcel {
    pub firm:String,
    pub dispatched:i64,
    pub due:i64,
    pub arrived:Option<i64>,
    pub spoiled:bool,
    pub as_of:i64,
    pub left:u64,
    pub sales:BTreeMap<i64,u64>,
}

impl Parcel {
    pub(crate) fn sold(&self)->u64 {self.sales.values().copied().sum()}
    pub(crate) fn receipts(&self,center:&str)->Vec<String> {
        let mut keys=Vec::new();
        if let Some(start)=self.arrived {
            for d in start..=self.as_of-i64::from(self.spoiled) {
                keys.push(format!("cold:room:{center}:{}",d*MINUTES_PER_DAY));
            }
        }
        keys.extend(self.sales.keys().map(|d|format!("household-retail:{center}:{}",d*MINUTES_PER_DAY)));
        keys
    }
    fn limit(&self,day:i64)->u64 {
        let age=(day-self.dispatched)*MINUTES_PER_DAY;
        let chilled=if self.spoiled && day==self.as_of {age-MINUTES_PER_DAY} else {age};
        (1000.*crate::formal_macro::cold_chain::retention("meat",age,chilled)).floor() as u64
    }
    pub(crate) fn valid(&self,firm:&str,day:i64,travel:i64,now:i64,center:&str,ledger:&Ledger)->bool {
        if self.firm!=firm || self.dispatched!=day || self.due!=day+travel
            || !(day..=now.min(self.due+7)).contains(&self.as_of)
            || self.arrived.is_some_and(|d|d!=self.due || d>self.as_of)
            || self.spoiled && (self.as_of<=self.due || self.left>0 || self.sales.contains_key(&self.as_of))
            || self.as_of>self.due && self.arrived.is_none() && (!self.spoiled || self.as_of!=self.due+1)
            || self.as_of==self.due+7 && !self.spoiled
            || self.left>0 && self.as_of!=now
            || self.left==0 && self.as_of<self.due
            || self.sales.iter().any(|(&d,&q)|self.arrived.is_none() || d<self.due || d>self.as_of
                || d>=self.due+7 || !(1..=1000).contains(&q)) {return false;}
        let mut sold=0;
        for (&d,&q) in &self.sales {
            sold+=q;
            if sold>self.limit(d) {return false;}
        }
        self.receipts(center).iter().all(|key|ledger.has_payment_batch(key))
            && self.left==self.limit(self.as_of).saturating_sub(sold)
    }
    pub(super) fn available(&self,day:i64)->u64 {
        if self.as_of==day && self.arrived.is_some() {self.left} else {0}
    }
    pub(super) fn sell(&mut self,day:i64,n:u64) {
        if n>0 {
            self.left-=n;
            self.sales.insert(day,n);
        }
    }
}

impl LocalMarket {
    pub(crate) fn frozen_parcel(&self)->Option<&Parcel> {self.frozen.as_ref()}
    pub(crate) fn freeze_meat(&mut self,firm:String,day:i64,travel:i64) {
        *self.named_origin_milli.entry("meat".into()).or_default()+=1000;
        self.frozen=Some(Parcel{firm,dispatched:day,due:day+travel,arrived:None,
            as_of:day,spoiled:false,left:1000,sales:BTreeMap::new()});
    }
    pub(crate) fn age_frozen(&mut self,day:i64,cooled:bool) {
        let Some(p)=self.frozen.as_mut() else {return};
        if p.left==0 || p.as_of>=day {return;}
        p.as_of=day;
        // At the arrival boundary the entire road leg was cold. If the
        // transfer fails, keep the sealed load out of checkout. Only the
        // NEXT boundary has a full warm day in addition to the journey.
        if day>p.due && (p.arrived.is_none() || !cooled || day>=p.due+7) {
            // A whole warm day plus the earlier chilled exposure exhausts
            // the meat limit. An interrupted counter cannot be reopened.
            p.spoiled=true;
            p.left=p.limit(day).saturating_sub(p.sold());
            return;
        }
        if day==p.due && cooled {p.arrived=Some(day);}
        p.left=p.limit(day).saturating_sub(p.sold());
    }
}
impl MacroEconomy {
    pub(crate) fn spare_freezer_output(&self,center:&str,day:i64)->bool {
        let Some(node)=self.local.get(center) else {return false};
        if node.frozen.as_ref().is_some_and(|p|p.left>0 || p.as_of==day) {return false;}
        let made=self.industrial_output_milli.get(center).and_then(|a|a.get("meat")).copied().unwrap_or_default();
        let held=node.named_origin_milli.get("meat").copied().unwrap_or_default();
        let [paid,missing]=node.funded_household_orders("meat");
        made-held>=1000 && missing>0. && (made-held-1000) as f64 >= (paid+missing)*1000.
    }
}
