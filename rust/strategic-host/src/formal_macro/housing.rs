//! Habitable floor space, not a storable housing commodity. The opening census
//! supplies resident counts, not a title register: do not charge rent on that
//! accommodation. Only subsequently financed lettings have an identified owner.
use crate::administrative::AdminId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const UNIT_M2: u64 = 46; // new modest municipal letting
const LIMIT: u64 = 100_000_000_000;
const TERM: u64 = 28;

pub(crate) fn occupancy(people: u64, urban: u64) -> (u64, u64) {
    let urban = u128::from(urban.min(people));
    let rural = u128::from(people) - urban;
    ((urban * 10 * 56 + rural * 10 * 47).div_ceil(47 * 56) as u64,
     (urban * 9625 + rural * 8785).div_ceil(1000) as u64)
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct HousingBook {
    pub districts: BTreeMap<AdminId, Houses>,
    #[serde(skip)] pub crowded_residents: u64,
}

#[derive(Default, Clone, Copy, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Houses {
    // The two independent constraints are usable rooms/floor and separate homes.
    // Closed space remains repairable; it is never also available to rent.
    initial_homes: u64, initial_m2: u64,
    public_homes: u64, offline: [u64;2], wear_remainder: [u64;2],
    pub last_review: Option<i64>, pub sought: [u64;2],
    pub leased: u64, pub price: i64, urban: u64,
}

impl Houses {
    pub fn opening(people:u64, urban:u64) -> Self {
        let (homes, area) = occupancy(people, urban);
        Self { initial_homes:homes, initial_m2:area, sought:[homes,area], urban, ..Self::default() }
    }
    pub fn stock(self) -> [u64;2] {
        let floor = self.initial_m2 - self.offline[0];
        let public = self.public_homes*UNIT_M2 - self.offline[1];
        let homes = if self.initial_m2==0 {0} else {
            (u128::from(self.initial_homes)*u128::from(floor)/u128::from(self.initial_m2)) as u64
        };
        [homes + public/UNIT_M2, floor + public]
    }
    pub fn public_usable(self)->u64 { (self.public_homes*UNIT_M2-self.offline[1])/UNIT_M2 }
    pub fn valid(self, day:i64)->bool {
        self.initial_homes<=LIMIT && self.initial_m2<=LIMIT && self.public_homes<=LIMIT/UNIT_M2
            && (self.initial_homes==0)==(self.initial_m2==0) && self.initial_homes<=self.initial_m2
            && self.offline[0]<=self.initial_m2 && self.offline[1]<=self.public_homes*UNIT_M2
            && self.wear_remainder.iter().all(|&r|r<365*80)
            && self.urban<=LIMIT && self.sought.iter().all(|&n|n<=LIMIT) && self.leased<=self.public_usable()
            && (0..=crate::formal_ledger::MAX_AMOUNT).contains(&self.price)
            && self.last_review.is_none_or(|d|(1..=day).contains(&d))
    }
    pub fn review(&mut self, day:i64, people:u64, urban:u64)->bool {
        if self.last_review.is_some_and(|d|day-d<28) {return false}
        let elapsed=self.last_review.map_or(day,|prev| day-prev).max(0) as u64;
        self.last_review=Some(day);
        let (homes,area)=occupancy(people,urban);
        self.sought=[homes,area];
        self.urban=urban.min(people);
        self.leased=0;
        self.price=0;
        for (i,base) in [self.initial_m2,self.public_homes*UNIT_M2].into_iter().enumerate(){
            // One eightieth of built area falls out of service per year without repair.
            let wear=u128::from(base)*u128::from(elapsed)+u128::from(self.wear_remainder[i]);
            let period=365*80;
            self.offline[i]+=(wear/period).min(u128::from(base-self.offline[i])) as u64;
            self.wear_remainder[i]=(wear%period) as u64;
        }
        true
    }
    pub fn shortage(self)->u64 {
        let [homes,area]=self.stock();
        self.sought[0].saturating_sub(homes).max(self.sought[1].saturating_sub(area).div_ceil(UNIT_M2))
    }
    pub fn crowded_residents(self)->u64 {
        // Exposed residents are proportional to *uncovered* demand. A small
        // crowded village cannot flag an entire metropolitan catchment.
        self.sought.into_iter().zip(self.stock()).filter(|(need,_)|*need>0)
            .map(|(need,stock)|(u128::from(self.urban)*u128::from(need.saturating_sub(stock))
                /u128::from(need)) as u64).max().unwrap_or(0)
    }
    pub fn repair_needed(self)->u64 {self.offline.iter().sum()}
    pub fn repair(&mut self, area:u64){
        let public=area.min(self.offline[1]); self.offline[1]-=public;
        self.offline[0]-=(area-public).min(self.offline[0]);
    }
    pub fn build(&mut self,n:u64){self.public_homes+=n;}
    pub fn build_room(self)->u64 {(LIMIT/UNIT_M2)-self.public_homes}
    pub fn rental_demand(self)->u64 {
        let public=self.public_usable();
        let [homes,area]=self.stock();
        let public_area=self.public_homes*UNIT_M2-self.offline[1];
        self.sought[0].saturating_sub(homes-public)
            .max(self.sought[1].saturating_sub(area-public_area).div_ceil(UNIT_M2))
    }
    // A posted floor recovers a modest share of local labor cost. The auction
    // clears above it only when actually funded bids exhaust the available lets.
    pub fn ask(hourly_wage:i64)->i64 { hourly_wage.max(1).saturating_mul(TERM as i64/2) }
}
