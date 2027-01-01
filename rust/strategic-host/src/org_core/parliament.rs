//! A budget vote authorizes a proposed action: it neither pays nor issues money.
use super::{Charter, Distribution, Org, Power, Succession};
use std::{fmt, io};

#[derive(Clone, Copy)]
pub(crate) enum Bill {
    Rates { domestic_delta: i32, customs_delta: i32 },
    WarDebt(i64),
    Settlement(i64),
    Demand(i64),
    Labor(super::labor_law::FactoryAct),
    Army(u64),
    Navy(u64),
}

impl Bill {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Rates { domestic_delta: 0, .. } => "关税议案",
            Self::Rates { customs_delta: 0, .. } => "税赋议案",
            Self::Rates { .. } => "税则总案",
            Self::WarDebt(_) => "战时公债案",
            Self::Settlement(_) => "跨境公粮短券预算案",
            Self::Demand(_) => "闲工地区追加购粮短券预算案",
            Self::Labor(_) => "工厂法与工人保险案",
            Self::Army(_) => "增编陆军案",
            Self::Navy(_) => "造舰预算案",
        }
    }

    fn burden(self, people: u64, cash: i64) -> i32 {
        fn ratio(value: u64, base: u64, scale: u64) -> i32 {
            ((u128::from(value) * u128::from(scale) / u128::from(base.max(1))).min(5_000)) as i32
        }
        match self {
            Self::Rates { domestic_delta, customs_delta } =>
                (domestic_delta + customs_delta / 2).clamp(-3_000, 5_000),
            Self::WarDebt(principal) | Self::Settlement(principal) | Self::Demand(principal) => ratio(principal.max(0) as u64, cash.max(0) as u64, 1_000),
            Self::Labor(act) => 100 * (i32::from(act.accident_cover) + i32::from(act.old_age_cover)),
            Self::Army(members) => ratio(members, people, 100_000),
            Self::Navy(tonnes) => ratio(tonnes, people, 20_000),
        }
    }
}

#[derive(Default)]
pub(crate) struct Votes { mass: u128, yes: u128 }
impl Votes {
    pub(crate) fn add(&mut self, mass: u128, support: i32) {
        self.mass += mass;
        self.yes += mass * support.clamp(0, 10_000) as u128;
    }
    fn support(&self) -> Option<i32> {
        (self.mass > 0).then(|| (self.yes / self.mass) as i32)
    }
}

pub(crate) fn organization_support(org: &Org, executive: bool) -> i32 {
    weighted_support(org,executive,None)
}
fn weighted_support(org:&Org,executive:bool,seats:Option<[u32;4]>)->i32 {
    let mut tally = Votes::default();
    for (i, f) in org.factions().iter().enumerate() {
        let weight = seats.map_or_else(||u128::from(f.control.get()),|s|u128::from(s.get(i).copied().unwrap_or(0))) * if executive && i == org.ruling_faction() { 2 } else { 1 };
        tally.add(weight, 6_000 - i32::from(f.discontent.get()) * 65
            + i32::from(f.traits.gratitude.get()) * 10 - i32::from(f.traits.greed.get()) * 10);
    }
    tally.support().unwrap_or(0)
}

#[derive(Clone, Copy)]
pub(crate) struct Ruling { pub assembly: bool, pub outcome: std::cmp::Ordering }
impl Ruling {
    pub(crate) fn label(self) -> &'static str {
        match self.outcome { std::cmp::Ordering::Greater => "议准", std::cmp::Ordering::Equal => "未决",
            std::cmp::Ordering::Less => "否决" }
    }
}

pub(crate) fn uses_assembly(charter: Charter, elected_councils: bool) -> bool {
    charter.power == Power::Members || charter.succession == Succession::Election
        || (elected_councils && charter.power == Power::Command
            && matches!(charter.distribution, Distribution::Budget { .. }))
}

pub(crate) fn decide(charter: Charter, elected_councils: bool, bill: Bill, people: u64, cash: i64,
    residents: Votes, institutions: Votes, government: &Org, seats:Option<[u32;4]>) -> Ruling
{
    let assembly = uses_assembly(charter, elected_councils);
    let mut votes = Votes::default();
    let openness = u128::from(charter.openness.get());
    if let Some(s) = residents.support() { votes.add(if assembly { 45 + openness / 5 } else { 5 + openness / 20 }, s); }
    if let Some(s) = institutions.support() { votes.add(if assembly { 20 } else { 30 }, s); }
    votes.add(if assembly { 20 } else { 65 }, weighted_support(government, !assembly, seats.filter(|_|assembly)));
    let score = votes.support().unwrap_or(0) - bill.burden(people, cash);
    Ruling { assembly, outcome: score.cmp(&5_000) }
}

#[derive(Debug)]
pub(crate) struct Veto;
impl fmt::Display for Veto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str("此案未获议准，原有定例照旧。") }
}
impl std::error::Error for Veto {}
pub(crate) fn is_veto(e: &io::Error) -> bool { e.get_ref().is_some_and(|e| e.is::<Veto>()) }
