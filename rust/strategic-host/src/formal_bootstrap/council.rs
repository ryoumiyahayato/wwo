//! Organization business runs on the world clock. Only motions, the choices of
//! existing people, and commitments have a persistent record. A faction can
//! deliberate, hold office and execute a mandate without any individual proxy.
use super::{
    allocation::{AllocationChange, AllocationPhase, Priority, Satisfaction},
    ideology::{Ideology, IDEOLOGIES},
    invalid, market_party::OrgId, InitialWorld,
};
use crate::org_core::{
    AffiliationAction, Amendment, Distribution, Kind, Leader, Org, Owner, Percent, Power,
    Principal, Status, Succession, SuperiorRight,
};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

mod franchise;
mod budget_seats;
mod screen_rights;
mod business;
mod meetings;
mod peace;
mod strike_aid;
mod injury;
mod pensions;
mod cooperative;
mod income;
pub use income::PoolQuote;
mod bargain;
pub use bargain::{Bargain,Consult};
pub(in crate::formal_bootstrap) use bargain::WageTalk;
mod conference;
pub use conference::Conference;
mod recall;
mod secrecy;
mod broadcast_charter;
mod language_policy;
mod home_rule;
mod appeals;
mod mandates;
pub use mandates::Brief;
mod negotiation;
mod daily;
mod information;
mod platform;
mod positions;
mod coalitions;
mod subscriptions;
mod pacts;
mod revenue;
mod statement;
mod placement;
#[cfg(test)]
mod tests;
pub use information::*;
pub use negotiation::*;
pub use positions::PolicyAxis;
pub use revenue::Levy;
pub use statement::*;

pub fn meeting_date(day: i64) -> String {
    if day < 0 { return "未登记".into(); }
    let (year, month, day) = crate::calendar::date_at_day(day);
    format!("{year}.{month:02}.{day:02}")
}

const HISTORY: usize = 8;
const DRAFT_DAYS: i64 = 2;
const REVIEW_DAYS: i64 = 4;
const COMMISSION_DAYS: i64 = 30;
pub(in crate::formal_bootstrap) const MANDATE_DAYS:u16=COMMISSION_DAYS as u16;
pub(in crate::formal_bootstrap) const RECALL_DAYS:u16=(2*(DRAFT_DAYS+REVIEW_DAYS)) as u16;
const REPRESENTATION_DAYS: i64 = 90;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Ballot { Support, Oppose, Abstain, Neutral, Veto }

impl Ballot {
    pub const ALL: [Self; 5] = [Self::Support, Self::Oppose, Self::Abstain, Self::Neutral, Self::Veto];

    pub fn label(self) -> &'static str {
        match self {
            Self::Support => "支持", Self::Oppose => "反对", Self::Abstain => "弃权",
            Self::Neutral => "中立", Self::Veto => "主动否决",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Tally {
    pub support: u64,
    pub oppose: u64,
    pub abstain: u64,
    pub neutral: u64,
    pub veto: u64,
}

impl Tally {
    pub fn total(self) -> u64 {
        self.checked_total().unwrap_or(u64::MAX)
    }

    fn checked_total(self) -> Option<u64> {
        self.support.checked_add(self.oppose)?.checked_add(self.abstain)?
            .checked_add(self.neutral)?.checked_add(self.veto)
    }

    fn quorum(self) -> bool {
        self.neutral <= self.total() / 2
    }

    fn supermajority(self) -> bool {
        u128::from(self.support) * 3 >= u128::from(self.total()) * 2
    }

    fn count(&mut self, vote: Ballot, weight: u64) {
        let n = match vote {
            Ballot::Support => &mut self.support, Ballot::Oppose => &mut self.oppose,
            Ballot::Abstain => &mut self.abstain, Ballot::Neutral => &mut self.neutral,
            Ballot::Veto => &mut self.veto,
        };
        *n += weight;
    }

    fn carried(self, amendment: bool) -> bool {
        self.veto == 0 && self.support > self.oppose && self.quorum()
            && (!amendment || self.supermajority())
    }
}

/// A choice addresses exactly one article, appointment, relationship, item
/// property or prior mandate. There are no executable strings or patch lists.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Measure {
    OpenFund,
    Subscriptions(u16),
    Invest { issuer: String, units: i64 },
    Issue { subscriber: String, authorization: u64, units: i64 },
    Programme(Ideology),
    LayoffAid{limit:i64},
    Pension{limit:i64},
    InjuryAid{limit:i64},
    StrikeAid{agent:String,limit:i64},
    Bargain(Bargain),
    Conference(Conference),
    Recall {person:String,slot:usize,until:i64,receipt:u64},
    Mandate {person:String,slot:usize,joined:i64,topic:Brief},
    PeacePetition { government:String, opponent:String, declaration:String, declared:i64 },
    Position(PolicyAxis, u16),
    Levy { axis: Levy, before: u16, after: u16 },
    HomeAct{child:String,link:u64},
    LocalWorks{district:crate::administrative::AdminId,service:u8,act:u64},
    Secrecy(bool),
    Disclosure(u8),
    Franchise(Power),
    Succession(Succession),
    Distribution(Distribution),
    Appoint(Principal),
    Allocate(AllocationChange),
    Affiliation { other: String, action: AffiliationAction },
    Revoke(u64),
    FillDesignation { nominee: Principal, vacancy_day: i64 },
    HomePetition{child:String,parent:String,link:u64,publisher:String,tickets:[String;2]},
    PooledAid{limit:i64,extra:i64},
    Consult(Consult),
    BudgetSeats(bool),
    ConsumerStore(String,i64),
    PublicRadio(bool),
    Bilingual(bool),
    LocalReception(bool),
    ScreenLimit{owner:String,premiere:i64,host:String},
    ScreenPetition{government:String,rule:u64},
    ScreenRestore{rule:u64,petition:u64},
}

#[derive(Debug, Eq, PartialEq)]
enum Subject<'a> {
    Fund, Subscriptions, LayoffAid, Pension, InjuryAid, StrikeAid, Bargain, Conference, Recall(usize), Mandate(usize), PeacePetition, Programme, Position(PolicyAxis), Levy(Levy),
    Investment(&'a str), NewCapital,
    HomeAct(&'a str), LocalWorks, Secrecy, Disclosure, Franchise, Succession, Distribution, Office, Affiliation(&'a str),
    Priority(&'a str), Share(&'a str), Target(&'a str), Project(&'a str), Revocation(u64), HomePetition, Consult, BudgetSeats, ConsumerStore, PublicRadio, Bilingual, LocalReception, ScreenLimit(&'a str,i64,&'a str), ScreenPetition(u64), ScreenRestore(u64),
}

impl Measure {
    fn affiliation_subject<'a>(&'a self, issuer: &'a OrgId) -> Option<&'a str> {
        match self {
            Self::Affiliation { action: AffiliationAction::Withdraw | AffiliationAction::Secede, .. } =>
                Some(issuer.as_str()),
            Self::Affiliation { other, .. } => Some(other),
            _ => None,
        }
    }

    fn subject(&self) -> Subject<'_> {
        match self {
            Self::OpenFund => Subject::Fund,
            Self::Invest { issuer, .. } => Subject::Investment(issuer),
            Self::Issue { .. } => Subject::NewCapital,
            Self::Subscriptions(_) => Subject::Subscriptions,
            Self::Programme(_) => Subject::Programme,
            Self::LayoffAid{..} | Self::PooledAid{..} => Subject::LayoffAid,
            Self::Pension{..} => Subject::Pension,
            Self::InjuryAid{..} => Subject::InjuryAid,
            Self::StrikeAid{..} => Subject::StrikeAid,
            Self::Consult(_) => Subject::Consult,
            Self::Bargain(_) => Subject::Bargain,
            Self::Conference(_) => Subject::Conference,
            Self::Recall{slot,..} => Subject::Recall(*slot),
            Self::Mandate{slot,..} => Subject::Mandate(*slot),
            Self::PeacePetition{..} => Subject::PeacePetition,
            Self::HomePetition{..} => Subject::HomePetition,
            Self::BudgetSeats(_)=>Subject::BudgetSeats,
            Self::PublicRadio(_)=>Subject::PublicRadio,
            Self::Bilingual(_)=>Subject::Bilingual,
            Self::LocalReception(_)=>Subject::LocalReception,
            Self::ScreenLimit{owner,premiere,host}=>Subject::ScreenLimit(owner,*premiere,host),
            Self::ScreenPetition{rule,..}=>Subject::ScreenPetition(*rule),
            Self::ScreenRestore{rule,..}=>Subject::ScreenRestore(*rule),
            Self::ConsumerStore(..)=>Subject::ConsumerStore,
            Self::Position(axis, _) => Subject::Position(*axis),
            Self::Levy { axis, .. } => Subject::Levy(*axis),
            Self::HomeAct{child,..}=>Subject::HomeAct(child),
            Self::LocalWorks{..}=>Subject::LocalWorks,
            Self::Secrecy(_) => Subject::Secrecy,
            Self::Disclosure(_) => Subject::Disclosure,
            Self::Franchise(_) => Subject::Franchise,
            Self::Succession(_) => Subject::Succession,
            Self::Distribution(_) => Subject::Distribution,
            Self::Appoint(_) | Self::FillDesignation { .. } => Subject::Office,
            Self::Affiliation { other, .. } => Subject::Affiliation(other),
            Self::Revoke(n) => Subject::Revocation(*n),
            Self::Allocate(change) => match change {
                AllocationChange::Priority(key, _) => Subject::Priority(key),
                AllocationChange::Share(key, _) => Subject::Share(key),
                AllocationChange::Target(key, _) => Subject::Target(key),
                AllocationChange::Start(key) | AllocationChange::Stop(key) | AllocationChange::Resume(key)
                | AllocationChange::Kit(key, ..) => Subject::Project(key),
                AllocationChange::KitExecution { item, .. } => Subject::Project(item),
            },
        }
    }

    fn protected(&self) -> bool {
        matches!(self, Self::ScreenLimit{..} | Self::ScreenRestore{..} | Self::LocalReception(_) | Self::Bilingual(_) | Self::PublicRadio(_) | Self::ConsumerStore(..) | Self::BudgetSeats(_) | Self::HomeAct{..} | Self::Secrecy(_) | Self::Disclosure(_) | Self::Franchise(_) | Self::Succession(_)
            | Self::Distribution(_) | Self::Subscriptions(_) | Self::Allocate(AllocationChange::Share(..)))
    }

    fn article(&self) -> io::Result<Amendment> {
        match self {
            Self::Disclosure(v) => Ok(Amendment::Openness(Percent::new(*v)?)),
            Self::Franchise(v) => Ok(Amendment::Power(*v)),
            Self::Succession(v) => Ok(Amendment::Succession(*v)),
            Self::Distribution(v) => Ok(Amendment::Distribution(*v)),
            _ => Err(invalid("议案没有对应章程条款")),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Stage {
    Draft, Review, Approved, Executing, Completed, Rejected, Failed, Revoked,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Draft => "起草", Self::Review => "审议", Self::Approved => "已通过",
            Self::Executing => "落实中", Self::Completed => "已完成", Self::Rejected => "未通过",
            Self::Failed => "执行失败", Self::Revoked => "已终止",
        }
    }

    pub fn open(self) -> bool { matches!(self, Self::Draft | Self::Review) }
    pub fn binding(self) -> bool { matches!(self, Self::Approved | Self::Executing) }
    pub fn finished(self) -> bool { !self.open() && !self.binding() }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stance {
    pub principal: Principal,
    pub ballot: Ballot,
    // A personal mandate lapses on loss of office. The holder cannot bind
    // their successor. An institutional agreement is attached to the principal.
    author: Option<String>,
    pub agreement: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Motion {
    pub number: u64,
    pub sponsor: usize,
    pub measure: Measure,
    pub basis: Power,
    pub stage: Stage,
    pub opened: i64,
    pub decide: i64,
    pub deadline: i64,
    pub closed: Option<i64>,
    pub project: Option<u64>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    seal:Option<mandates::Seal>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    cover:Option<injury::Cover>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    income:Option<income::Income>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    store:Option<cooperative::Store>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    appeal:Option<appeals::Appeal>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    signature:Option<conference::Signature>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    departed:bool,
    /// A withdrawal or intervention cannot be reused after detaching and
    /// reattaching the same two organizations. Legacy links start at zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    affiliation_revision: Option<u64>,
    pub tally: Tally,
    /// The actual decision-day voice. No entry for a bloc without this right.
    #[serde(default, skip_serializing_if = "coalitions::no_votes")]
    pub faction_votes: [Option<Ballot>; 4],
    #[serde(default,skip_serializing_if="Option::is_none")]
    secret:Option<u64>,
    pub(super) stances: Vec<Stance>,
    pub note: String,
}

impl Motion {
    pub fn secret_ballot(&self)->bool {self.secret.is_some()}
    pub fn review_day(&self) -> i64 { self.opened + DRAFT_DAYS }

    pub fn implementation_day(&self) -> i64 {
        self.decide + if matches!(self.measure, Measure::Revoke(_)) { 0 }
            else if self.measure.protected() { 7 } else { 1 }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Participation {
    pub support: Option<usize>,
    pub joined: Option<usize>,
    pub joined_day: Option<i64>,
    pub pledged_until: i64,
    pub representative_until: i64,
    pub chair_until: i64,
    pub delivered: u16,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Chamber {
    #[serde(default,skip_serializing_if="Option::is_none")]
    poll:Option<budget_seats::Poll>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    term:Option<budget_seats::Term>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    agreements: Vec<pacts::Entry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    subscriptions: Option<subscriptions::Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    programme: Option<platform::Adoption>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    motions: Vec<Motion>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    participation: BTreeMap<String, Participation>,
    #[serde(default)]
    reputation: [i8; 4],
    #[serde(default, skip_serializing_if = "coalitions::no_history")]
    trust: [[i8; 4]; 4],
    #[serde(default)]
    successes: [u32; 4],
    #[serde(default)]
    setbacks: [u32; 4],
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CouncilTotals {
    pub filed: u64,
    pub approved: u64,
    pub rejected: u64,
    pub completed: u64,
    pub failed: u64,
    pub revoked: u64,
    pub agreements: u64,
    pub orders: u64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CouncilBook {
    pub(super) day: Option<i64>,
    totals: CouncilTotals,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    offers:BTreeMap<u64,bargain::Offer>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    savings:BTreeMap<u64,pensions::Saving>,
    #[serde(default,skip_serializing_if="BTreeSet::is_empty")]
    pension_pauses:BTreeSet<String>,
    sessions: BTreeMap<OrgId, Chamber>,
}

impl InitialWorld {
    pub fn council_totals(&self) -> CouncilTotals { self.org_registry.councils.totals }

    pub fn organization_motions(&self, id: &OrgId) -> &[Motion] {
        self.org_registry.councils.sessions.get(id).map_or(&[], |b| &b.motions)
    }

    fn motion(&self, id: &OrgId, number: u64) -> io::Result<&Motion> {
        self.organization_motions(id).iter().find(|m| m.number == number)
            .ok_or_else(|| invalid("本组织无此议案"))
    }

    fn chamber_mut(&mut self, id: &OrgId) -> &mut Chamber {
        self.org_registry.councils.sessions.entry(id.clone()).or_default()
    }

    /// Idle registrations used as templates by the directory are not extra
    /// economic actors. Military units and sovereign governments need no shop.
    pub fn convened(&self, row: &Org) -> bool {
        let raw = row.id().as_str();
        if row.status() == Status::Closed || raw.starts_with("organization:historical_")
            || self.removed_factory(raw) || self.labor_union(raw).is_some_and(|u| u.dissolved()) {
            return false;
        }
        match row.kind() {
            Kind::CentralGovernment | Kind::ProvincialGovernment =>
                self.political_successor(raw).is_none(),
            Kind::MilitaryUnit | Kind::Bank | Kind::TaxOffice | Kind::Exchange => true,
            Kind::Department if self.fiscal_subject(raw).is_some() => true,
            _ => self.organization(raw).is_some(),
        }
    }

    fn same_mandate(&self, id: &OrgId, motion: &Motion) -> bool {
        motion.measure.affiliation_subject(id).is_none_or(|subject| {
            self.org_registry.reporting_row(subject).is_some_and(|row|
                row.affiliation_revision() == motion.affiliation_revision.unwrap_or_default())
        })
    }

    fn meeting_body(&self, id: &OrgId) -> io::Result<&Org> {
        let row = self.org_registry.live(id)?;
        if !self.convened(row) || row.status() != Status::Active {
            return Err(invalid("组织未开业、停业或已改组"));
        }
        if !self.organization_operating(id.as_str()) {
            return Err(invalid("企业已由债权处置程序接管，原经营机构暂停议事"));
        }
        Ok(row)
    }
}
