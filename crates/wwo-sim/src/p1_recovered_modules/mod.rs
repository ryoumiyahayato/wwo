#![forbid(unsafe_code)]
pub mod diet;
use std::collections::BTreeMap;

mod catalogue {
    include!("../standard_goods.rs");
}
pub fn standard_good(id: &str) -> bool { catalogue::IDS.binary_search(&id).is_ok() }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error { InvalidInput, Overflow, Replay }

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Housing { pub rural: u64, pub urban: u64 }
impl Housing {
    /// Demand for a 365-day year, in grams. The caller converts to lot units.
    pub fn annual(self) -> BTreeMap<&'static str, u128> {
        [("timber",5000,3000),("lumber",2000,4000),("cement",500,5000),
         ("glass",80,400),("steel",50,900)].into_iter().map(|(id,r,u)|
         (id,u128::from(self.rural)*r+u128::from(self.urban)*u)).collect()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ServiceLoad { pub personnel: u64, pub fleet_tonnes: u64, pub rail_km: u64, pub ports: u64, pub towns: u64 }
impl ServiceLoad {
    /// One four-week review, in 1/1000th of each catalogue unit.
    pub fn review(self) -> [(&'static str,u128);9] {
        let service = u128::from(self.personnel) + u128::from(self.fleet_tonnes)/20;
        let rail = u128::from(self.rail_km);
        let ports = u128::from(self.ports);
        let towns = u128::from(self.towns);
        let works = rail + 100*ports + 25*towns;
        [("preserved_food",service),("clothing",service/10),("coal",works*2),("steel",works/2),
         ("lumber",works+25*towns),("cement",works+50*ports),
         ("railway_equipment",rail/20),("small_arms",service/100),("ammunition",service/100)]
    }
}

/// Remaining discretionary room after protected cash and this review's settled outflow.
/// Receipts define a ceiling; they are not redeposited.
pub fn procurement_budget(free:u64, available:u64, outstanding:u64, paid_subsidies:u64,
    subsidy_reserve:u64, eligible_receipts:u64, already_spent:u64) -> u64 {
    let room=free.min(available.saturating_sub(outstanding))
        .saturating_sub(paid_subsidies.max(subsidy_reserve));
    let cap=u128::from(eligible_receipts/3)
        .max((u128::from(room)+u128::from(already_spent))/8);
    room.min(u64::try_from(cap.saturating_sub(u128::from(already_spent))).unwrap_or(u64::MAX))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listing { pub available:u64, pub price:u64, pub seller_cash:u64 }

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settlement {
    pub buyer_cash:u64,
    pub reserved:u64,
    pub listings:BTreeMap<String,Listing>,
    pub consumed:BTreeMap<String,u64>,
    last_paid_review: Option<u64>,
}
impl Settlement {
    /// One monotonic review per buyer's account. Demand and offers are whole lot units.
    /// Only settled funds and stocks move; a no-purchase review may be retried.
    pub fn settle(&mut self, review:u64, limit:u64, demand:&[(&str,u64)]) -> Result<u64,Error> {
        if self.last_paid_review.is_some_and(|last| review<=last){return Err(Error::Replay);}
        if self.reserved>self.buyer_cash {return Err(Error::InvalidInput);}
        let mut seen=std::collections::BTreeSet::new();
        for &(id,_) in demand {
            if !standard_good(id)||!seen.insert(id){return Err(Error::InvalidInput);}
        }
        let mut next=self.clone();
        let mut paid=0u64;
        let budget=limit.min(next.buyer_cash-next.reserved);
        for &(id,need) in demand {
            let Some(offer)=next.listings.get_mut(id) else {continue};
            if offer.price==0 {return Err(Error::InvalidInput);}
            let qty=need.min(offer.available).min((budget-paid)/offer.price);
            if qty==0 {continue;}
            let cash=qty*offer.price;
            offer.seller_cash=offer.seller_cash.checked_add(cash).ok_or(Error::Overflow)?;
            offer.available-=qty;
            next.buyer_cash-=cash;
            paid+=cash;
            let old=next.consumed.entry(id.to_owned()).or_default();
            *old=old.checked_add(qty).ok_or(Error::Overflow)?;
        }
        if paid>0 {next.last_paid_review=Some(review);*self=next;}
        Ok(paid)
    }
}
#[cfg(test)]
mod tests;
