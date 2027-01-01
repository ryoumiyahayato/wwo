use crate::administrative::AdminId;
use serde::{Deserialize,Serialize};
use std::collections::BTreeMap;

pub(crate) const TOPIC:&str="regional_variety_trials";
pub(crate) const LIFE:i64=730;
pub(crate) const RESISTANCE:&str="disease_resistant_crops";
// Independent game calendar. Affected strips lose 10%, certified strips 5%.
pub(crate) fn event(d:AdminId,crop:u8,harvest:i64)->bool{
    if harvest<=0{return false;}
    let (year,month,_)=crate::calendar::date_at_day(harvest-1);
    year>=1930 && matches!(crop,0|3)
        && (year+d.index() as i64+i64::from(crop==3)+i64::from(month>6)).rem_euclid(3)==0
}

#[derive(Default,Clone,Copy,Deserialize,Serialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Harvest{
    pub(crate) before:u32,
    pub(crate) control:u32,
    pub(crate) saved:u32,
}

#[derive(Default,Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LocalTrial{
    pub(crate) local_only:bool,
    pub(crate) cover:[bool;3],
    pub(crate) samples:[Harvest;3],
}

#[derive(Default,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Book {
    pub(crate) lots:BTreeMap<String,Lot>,
    // Preserve the original paid study's delivery if a later trial replaces it.
    pub(crate) originals:BTreeMap<String,Lot>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    pub(crate) comparisons:BTreeMap<String,Vec<Lot>>,
    #[serde(skip)]
    pub(crate) offers:BTreeMap<String,Vec<Offer>>,
}

impl Book {
    pub(crate) fn empty(&self)->bool {self.lots.is_empty() && self.originals.is_empty() && self.comparisons.is_empty()}
}

pub(crate) struct Offer {
    pub(crate) local:bool,
    pub(crate) owner:String,
    pub(crate) crop:u8,
    pub(crate) plot:AdminId,
    pub(crate) cap:i64,
    pub(crate) rate:i64,
}

#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Lot {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(crate) trial:Option<LocalTrial>,
    pub(crate) center:String,
    pub(crate) farm:String,
    pub(crate) crop:u8,
    pub(crate) plots:[AdminId;2],
    pub(crate) day:i64,
    pub(crate) days:[i64;3],
    pub(crate) price:i64,
    pub(crate) fare:i64,
    pub(crate) rate:i64,
    pub(crate) output:String,
    pub(crate) transfer:i64,
    pub(crate) sown:i64,
    pub(crate) harvest:i64,
    pub(crate) grams:[u32;2],
    pub(crate) loss_bp:[u32;2],
    pub(crate) extended:i64,
    pub(crate) extended_harvest:i64,
    pub(crate) extended_grams:u32,
}

impl Lot {
    pub(crate) fn good(&self)->&'static str {if self.crop==0 {"wheat"} else {"maize"}}
    pub(crate) fn method(&self)->&'static str {if self.crop==0 {"farm_wheat.spring"} else {"farm_maize.hybrid"}}
    pub(crate) fn key(&self)->String {
        format!("seed:{}:{}:{}:{}:{}:{}:{}:{}",self.farm,self.day,self.crop,self.plots[0].index(),
            self.plots[1].index(),self.days[0],self.days[1],self.days[2])
    }
    pub(crate) fn arrived(&self,day:i64)->bool {
        self.transfer>0 && self.transfer.saturating_add(self.days[1].max(self.days[2]))<=day
            && day<=self.day.saturating_add(LIFE)
    }
    pub(crate) fn winner(&self)->Option<usize> {
        if self.harvest==0 {return None;}
        let score=|i:usize|(self.grams[i],std::cmp::Reverse(self.loss_bp[i]));
        match score(0).cmp(&score(1)) {
            std::cmp::Ordering::Greater=>Some(0),
            std::cmp::Ordering::Less=>Some(1),
            _ if self.trial.as_ref().is_some_and(|t|t.local_only)=>Some(0),
            _=>None,
        }
    }
    // One tonne of annual strip capacity. Use the source method's seed
    // input per tonne of output, rounded up to whole grams.
    pub(crate) fn dose(&self)->i64 {if self.crop==0 {43_982} else {30_233}}
    pub(crate) fn remaining(&self,day:i64)->i64 {
        if !(self.day..=self.day+LIFE).contains(&day) {return 0;}
        let bp=crate::formal_macro::warehouse::base_loss_bp(self.good()).unwrap();
        let keep=1.-f64::from(bp)/10_000.;
        let aged=|n:i64,from:i64|(n as f64*keep.powi((day-from) as i32)).floor() as i64;
        if self.sown==0 || day<=self.sown {return aged(100_000,self.day);}
        let left=(100_000.*keep.powi((self.sown-self.day) as i32)).floor() as i64-self.dose();
        aged(left.max(0),self.sown)
    }
}
