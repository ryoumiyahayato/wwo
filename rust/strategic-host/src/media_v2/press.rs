//! Read-only facts enter from the host. Dispatches are delivered over the supplied operating
//! network, not a country-wide broadcast. Days are scenario days; each link specifies its
//! actual local transit time, not a universal historical cable or mail speed.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

pub const PAPER_GOOD: &str = "paper";
pub type Day = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Medium {
    SubmarineCable,
    LandTelegraph,
    MailSteamer,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Link {
    pub to: String,
    pub medium: Medium,
    pub days: NonZeroU32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Topic {
    RegimeChange,
    CurrencySuspension,
    WarOutcome,
    ScientificMilestone,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dispatch {
    /// Stable ID of the confirmed source fact, not a freshly allocated bulletin nonce.
    pub fact_id: String,
    pub origin: String,
    pub topic: Topic,
    pub headline: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Stance {
    Conservative,
    Liberal,
    Syndicalist,
    Nationalist,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Censorship {
    Open,
    Restricted,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Edition {
    Newspaper,
    Leaflet,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Market {
    pub population: u64,
    pub literacy_bp: u16,
    pub censorship: Censorship,
}

impl Market {
    fn readers(&self) -> u64 {
        ((self.population as u128 * self.literacy_bp as u128) / 10_000) as u64
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Newsroom {
    /// ID of the tier-3 press organization and owner of the issuing cash/paper account.
    pub organization: String,
    pub market: String,
    pub printer_payee: String,
    pub stance: Stance,
    /// Physical paper grams per copy (the standard catalogue good is in tonnes).
    pub paper_g_per_copy: NonZeroU32,
    /// Positive same-currency minor units paid to the print shop per copy.
    pub fee_per_copy: NonZeroU32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arrival {
    pub day: Day,
    pub fact_id: String,
    pub market: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct IssueKey {
    fact: String,
    newsroom: String,
    edition: Edition,
}

/// Issue-level gameplay signals in reader-impressions, never a list of changed people.
/// Demand impulses are for the local faction stream with this editorial alignment;
/// they are not already-applied changes to a person's opinions or tags.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resonance {
    pub attention: u64,
    pub debate: u64,
    pub hidden_discontent: u64,
    pub demand_impulses: BTreeMap<Stance, u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Suppressed,
    Printed {
        day: Day,
        market: String,
        copies: u32,
        paper_g: u64,
        paid: u64,
        payee: String,
    },
}

/// Authoritative print-settlement account slice. The host must move or bind real
/// owner balances here at integration, never mirror them as additional money. The two
/// postings and paper consumption succeed or fail together. No free restock or grant.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrintAccounts {
    pub cash_minor: BTreeMap<String, u64>,
    pub paper_grams: BTreeMap<String, u64>,
}

impl PrintAccounts {
    fn settle(&mut self, room: &Newsroom, paper: u64, fee: u64) -> Result<(), Error> {
        if room.organization == room.printer_payee {
            return Err(Error::Invalid);
        }
        let before = self
            .cash_minor
            .get(&room.organization)
            .ok_or(Error::Account)?;
        let funds = before.checked_sub(fee).ok_or(Error::Funds)?;
        let receipts = self
            .cash_minor
            .get(&room.printer_payee)
            .ok_or(Error::Account)?
            .checked_add(fee)
            .ok_or(Error::Overflow)?;
        let stock = self
            .paper_grams
            .get(&room.organization)
            .ok_or(Error::Paper)?
            .checked_sub(paper)
            .ok_or(Error::Paper)?;
        self.cash_minor.insert(room.organization.clone(), funds);
        self.cash_minor.insert(room.printer_payee.clone(), receipts);
        self.paper_grams.insert(room.organization.clone(), stock);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    UnknownMarket,
    UnknownRoom,
    NotArrived,
    Duplicate,
    Conflict,
    NoReaders,
    Paper,
    Account,
    Funds,
    Overflow,
    ClockReversed,
}

/// Archive this alongside the real paper/cash ledger at the same day boundary.
/// The queue and deduplication keys are ordered and survive JSON save/restore.
/// `BTreeSet` is used for composite keys so the JSON encoding contains no map-key coercion.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "PressWire")]
pub struct PressWorld {
    day: Day,
    markets: BTreeMap<String, Market>,
    links: BTreeMap<String, BTreeSet<Link>>,
    newsrooms: BTreeMap<String, Newsroom>,
    dispatches: BTreeMap<String, Dispatch>,
    // (due day, source fact, destination) ordered for deterministic catch-up.
    pending: BTreeSet<(Day, String, String)>,
    arrivals: BTreeMap<String, BTreeMap<String, Day>>,
    handled: BTreeSet<IssueKey>,
    // Suppression creates at most one grievance per story/market, not per retry or newsroom.
    suppression_seen: BTreeSet<(String, String)>,
    opinion: BTreeMap<String, BTreeMap<Topic, Resonance>>,
}

// Keep the archive format; validate the links between restored records.
#[derive(Deserialize)]
struct PressWire {
    day: Day,
    markets: BTreeMap<String, Market>,
    links: BTreeMap<String, BTreeSet<Link>>,
    newsrooms: BTreeMap<String, Newsroom>,
    dispatches: BTreeMap<String, Dispatch>,
    // (due day, source fact, destination) ordered for deterministic catch-up.
    pending: BTreeSet<(Day, String, String)>,
    arrivals: BTreeMap<String, BTreeMap<String, Day>>,
    handled: BTreeSet<IssueKey>,
    // Suppression creates at most one grievance per story/market, not per retry or newsroom.
    suppression_seen: BTreeSet<(String, String)>,
    opinion: BTreeMap<String, BTreeMap<Topic, Resonance>>,
}

impl TryFrom<PressWire> for PressWorld {
    type Error = &'static str;

    fn try_from(raw: PressWire) -> Result<Self, Self::Error> {
        let world = Self {
            day: raw.day,
            markets: raw.markets,
            links: raw.links,
            newsrooms: raw.newsrooms,
            dispatches: raw.dispatches,
            pending: raw.pending,
            arrivals: raw.arrivals,
            handled: raw.handled,
            suppression_seen: raw.suppression_seen,
            opinion: raw.opinion,
        };
        if world.markets.iter().any(|(id, m)| id.is_empty() || m.literacy_bp > 10_000)
            || world.newsrooms.iter().any(|(id, room)| {
                id.is_empty() || id != &room.organization || room.printer_payee.is_empty()
                    || id == &room.printer_payee || !world.markets.contains_key(&room.market)
            })
        {
            return Err("invalid press directory");
        }
        let mut inbound: BTreeMap<&str, Vec<(&str, Day)>> = BTreeMap::new();
        for (from, links) in &world.links {
            let mut routes = BTreeSet::new();
            if !world.markets.contains_key(from) {
                return Err("invalid press link origin");
            }
            for link in links {
                if from == &link.to || !world.markets.contains_key(&link.to)
                    || !routes.insert((&link.to, link.medium))
                {
                    return Err("invalid press link");
                }
                inbound.entry(link.to.as_str()).or_default()
                    .push((from.as_str(), u64::from(link.days.get())));
            }
        }
        let supports_hop = |fact: &str, city: &str, day: Day| {
            world.arrivals.get(fact).is_some_and(|visited| {
                inbound.get(city).is_some_and(|links| {
                    links.iter().any(|&(from, delay)| {
                        visited.get(from).and_then(|at| at.checked_add(delay)) == Some(day)
                    })
                })
            })
        };
        for (id, story) in &world.dispatches {
            if id.is_empty() || id != &story.fact_id || story.headline.is_empty()
                || !world.markets.contains_key(&story.origin)
                || (world.arrived_at(id, &story.origin).is_none()
                    && !world.pending.contains(&(world.day, id.clone(), story.origin.clone())))
            {
                return Err("invalid press dispatch");
            }
        }
        for (day, fact, city) in &world.pending {
            let story = world.dispatches.get(fact).ok_or("unknown queued dispatch")?;
            if *day < world.day || !world.markets.contains_key(city)
                || if city == &story.origin {
                    *day != world.day || world.arrived_at(fact, city).is_some()
                } else {
                    !supports_hop(fact, city, *day)
                }
            {
                return Err("invalid press transit");
            }
        }
        for (fact, cities) in &world.arrivals {
            let story = world.dispatches.get(fact).ok_or("unknown arrived dispatch")?;
            let start = cities.get(&story.origin).ok_or("missing origin arrival")?;
            if cities.iter().any(|(city, day)| {
                !world.markets.contains_key(city) || *day > world.day
                    || (city != &story.origin && (day <= start || !supports_hop(fact, city, *day)))
            }) {
                return Err("invalid press arrival");
            }
        }
        for issue in &world.handled {
            let room = world.newsrooms.get(&issue.newsroom).ok_or("unknown issuing newsroom")?;
            if world.arrived_at(&issue.fact, &room.market).is_none() {
                return Err("unarrived dispatch has an issue receipt");
            }
        }
        if world.suppression_seen.iter().any(|(fact, city)| world.arrived_at(fact, city).is_none())
            || world.opinion.keys().any(|city| !world.markets.contains_key(city))
        {
            return Err("invalid press reaction");
        }
        Ok(world)
    }
}

impl PressWorld {
    pub fn add_market(&mut self, id: &str, market: Market) -> Result<(), Error> {
        if id.is_empty() || market.literacy_bp > 10_000 {
            return Err(Error::Invalid);
        }
        if self.markets.contains_key(id) {
            return Err(Error::Duplicate);
        }
        self.markets.insert(id.to_owned(), market);
        Ok(())
    }
    pub fn set_censorship(&mut self, id: &str, policy: Censorship) -> Result<(), Error> {
        self.markets
            .get_mut(id)
            .ok_or(Error::UnknownMarket)?
            .censorship = policy;
        Ok(())
    }
    /// Directed historical edge. Register a reverse edge separately only if operational.
    pub fn add_link(&mut self, from: &str, link: Link) -> Result<(), Error> {
        if from == link.to {
            return Err(Error::Invalid);
        }
        if !self.markets.contains_key(from) || !self.markets.contains_key(&link.to) {
            return Err(Error::UnknownMarket);
        }
        let links = self.links.entry(from.to_owned()).or_default();
        if links
            .iter()
            .any(|l| l.to == link.to && l.medium == link.medium)
        {
            return Err(Error::Duplicate);
        }
        links.insert(link);
        Ok(())
    }
    pub fn add_newsroom(&mut self, room: Newsroom) -> Result<(), Error> {
        if room.organization.is_empty()
            || room.printer_payee.is_empty()
            || room.organization == room.printer_payee
        {
            return Err(Error::Invalid);
        }
        if !self.markets.contains_key(&room.market) {
            return Err(Error::UnknownMarket);
        }
        if self.newsrooms.contains_key(&room.organization) {
            return Err(Error::Duplicate);
        }
        self.newsrooms.insert(room.organization.clone(), room);
        Ok(())
    }
    /// Read-only confirmed fact adapter; never grants the underlying historical effect.
    /// An identical repeat is a no-op. An existing source ID cannot be rewritten.
    pub fn submit(&mut self, fact: &Dispatch) -> Result<bool, Error> {
        if fact.fact_id.is_empty() || fact.headline.is_empty() {
            return Err(Error::Invalid);
        }
        if !self.markets.contains_key(&fact.origin) {
            return Err(Error::UnknownMarket);
        }
        if let Some(old) = self.dispatches.get(&fact.fact_id) {
            return if old == fact {
                Ok(false)
            } else {
                Err(Error::Conflict)
            };
        }
        self.dispatches.insert(fact.fact_id.clone(), fact.clone());
        self.pending
            .insert((self.day, fact.fact_id.clone(), fact.origin.clone()));
        Ok(true)
    }
    /// On arrival, schedule the next hops from the *arrival day*, not the final day
    /// of a catch-up tick. Cycles and slower parallel paths cannot emit a second arrival.
    pub fn advance_to(&mut self, through: Day) -> Result<Vec<Arrival>, Error> {
        if through < self.day {
            return Err(Error::ClockReversed);
        }
        let mut out = Vec::new();
        while self.pending.first().is_some_and(|p| p.0 <= through) {
            let (day, id, city) = self.pending.pop_first().expect("nonempty frontier");
            let visited = self.arrivals.entry(id.clone()).or_default();
            if visited.contains_key(&city) {
                continue;
            }
            visited.insert(city.clone(), day);
            out.push(Arrival {
                day,
                fact_id: id.clone(),
                market: city.clone(),
            });
            for link in self.links.get(&city).into_iter().flatten() {
                if !visited.contains_key(&link.to) {
                    // An arrival beyond the last representable scenario day is unreachable.
                    if let Some(due) = day.checked_add(u64::from(link.days.get())) {
                        self.pending.insert((due, id.clone(), link.to.clone()));
                    }
                }
            }
        }
        self.day = through;
        Ok(out)
    }
    pub fn arrived_at(&self, fact: &str, market: &str) -> Option<Day> {
        self.arrivals.get(fact)?.get(market).copied()
    }
    pub fn local_dispatch(&self, fact: &str, market: &str) -> Option<&Dispatch> {
        self.arrived_at(fact, market)?;
        self.dispatches.get(fact)
    }
    pub fn local_opinion(&self, market: &str, topic: Topic) -> Option<&Resonance> {
        self.opinion.get(market)?.get(&topic)
    }
    /// Simulation calibration, not historical rates. Restrictions reduce public circulation;
    /// alternative editions cost more under the same policy, never a free fallback.
    pub fn publish(
        &mut self,
        accounts: &mut PrintAccounts,
        newsroom: &str,
        fact_id: &str,
        edition: Edition,
        requested: u32,
    ) -> Result<Outcome, Error> {
        if requested == 0 {
            return Err(Error::Invalid);
        }
        let room = self.newsrooms.get(newsroom).ok_or(Error::UnknownRoom)?;
        let market = self.markets.get(&room.market).ok_or(Error::UnknownMarket)?;
        let fact = self
            .local_dispatch(fact_id, &room.market)
            .ok_or(Error::NotArrived)?;
        let topic = fact.topic;
        let key = IssueKey {
            fact: fact_id.into(),
            newsroom: newsroom.into(),
            edition,
        };
        if self.handled.contains(&key) {
            return Err(Error::Duplicate);
        }
        let readers = market.readers();
        if readers == 0 {
            return Err(Error::NoReaders);
        }
        let normal = u64::from(requested).min(readers);
        let copies = match (market.censorship, edition) {
            (Censorship::Closed, Edition::Newspaper) => 0,
            (Censorship::Restricted, Edition::Newspaper) => normal / 2,
            // A leaflet run is smaller even with sufficient paper and payment.
            (_, Edition::Leaflet) => normal.min(readers.div_ceil(4)),
            _ => normal,
        };
        let id = (fact_id.to_owned(), room.market.clone());
        let suppressed = copies < normal && edition == Edition::Newspaper;
        let mut response = self
            .local_opinion(&room.market, topic)
            .cloned()
            .unwrap_or_default();
        let grievance = suppressed && !self.suppression_seen.contains(&id);
        if grievance {
            response.hidden_discontent = response.hidden_discontent.saturating_add(normal - copies);
        }
        let result = if copies == 0 {
            Outcome::Suppressed
        } else {
            let multiplier = match (edition, market.censorship) {
                (Edition::Leaflet, Censorship::Restricted) => 2,
                (Edition::Leaflet, Censorship::Closed) => 3,
                _ => 1,
            };
            let paper = copies
                .checked_mul(u64::from(room.paper_g_per_copy.get()))
                .ok_or(Error::Overflow)?;
            let fee = copies
                .checked_mul(u64::from(room.fee_per_copy.get()))
                .and_then(|v| v.checked_mul(multiplier))
                .ok_or(Error::Overflow)?;
            accounts.settle(room, paper, fee)?;
            let emphasis = matches!(
                (room.stance, topic),
                (Stance::Conservative, Topic::RegimeChange)
                    | (Stance::Liberal, Topic::CurrencySuspension)
                    | (Stance::Syndicalist, Topic::ScientificMilestone)
                    | (Stance::Nationalist, Topic::WarOutcome)
            );
            response.attention = response.attention.saturating_add(copies);
            let debate = if emphasis { copies } else { copies.div_ceil(2) };
            response.debate = response.debate.saturating_add(debate);
            let entry = response.demand_impulses.entry(room.stance).or_default();
            *entry = entry.saturating_add(debate.div_ceil(4));
            Outcome::Printed {
                day: self.day,
                market: room.market.clone(),
                copies: copies as u32,
                paper_g: paper,
                paid: fee,
                payee: room.printer_payee.clone(),
            }
        };
        if grievance {
            self.suppression_seen.insert(id);
        }
        self.opinion
            .entry(room.market.clone())
            .or_default()
            .insert(topic, response);
        self.handled.insert(key);
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn nz(n: u32) -> NonZeroU32 {
        NonZeroU32::new(n).unwrap()
    }
    fn fact() -> Dispatch {
        Dispatch {
            fact_id: "closed-event-7".into(),
            origin: "A".into(),
            topic: Topic::CurrencySuspension,
            headline: "兑付公告".into(),
        }
    }
    fn room(id: &str, city: &str, stance: Stance) -> Newsroom {
        Newsroom {
            organization: id.into(),
            market: city.into(),
            printer_payee: format!("{city}-printer"),
            stance,
            paper_g_per_copy: nz(8),
            fee_per_copy: nz(2),
        }
    }
    fn link(w: &mut PressWorld, a: &str, b: &str, m: Medium, days: u32) {
        w.add_link(
            a,
            Link {
                to: b.into(),
                medium: m,
                days: nz(days),
            },
        )
        .unwrap();
    }
    fn world() -> PressWorld {
        let mut w = PressWorld::default();
        for id in ["A", "B", "C", "X"] {
            w.add_market(
                id,
                Market {
                    population: 100,
                    literacy_bp: 5_000,
                    censorship: Censorship::Open,
                },
            )
            .unwrap();
        }
        link(&mut w, "A", "B", Medium::LandTelegraph, 1);
        link(&mut w, "B", "C", Medium::SubmarineCable, 2);
        link(&mut w, "A", "C", Medium::MailSteamer, 9);
        link(&mut w, "C", "A", Medium::MailSteamer, 9);
        for (id, m, s) in [
            ("a", "A", Stance::Liberal),
            ("b", "B", Stance::Liberal),
            ("c", "C", Stance::Nationalist),
            ("a2", "A", Stance::Conservative),
        ] {
            w.add_newsroom(room(id, m, s)).unwrap();
        }
        w.submit(&fact()).unwrap();
        w.advance_to(0).unwrap();
        w
    }
    fn money() -> PrintAccounts {
        PrintAccounts {
            cash_minor: ["a", "b", "c", "a2"]
                .into_iter()
                .map(|v| (v.into(), 1000))
                .chain(
                    ["A-printer", "B-printer", "C-printer"]
                        .into_iter()
                        .map(|v| (v.into(), 0)),
                )
                .collect(),
            paper_grams: ["a", "b", "c", "a2"]
                .into_iter()
                .map(|v| (v.into(), 1000))
                .collect(),
        }
    }
    const STORY: &str = "closed-event-7";
    const NEWS: Edition = Edition::Newspaper;
    fn print(
        w: &mut PressWorld,
        a: &mut PrintAccounts,
        room: &str,
        n: u32,
    ) -> Result<Outcome, Error> {
        w.publish(a, room, STORY, NEWS, n)
    }
    fn counts(o: Outcome) -> (u32, u64, u64) {
        match o {
            Outcome::Printed {
                copies,
                paper_g,
                paid,
                ..
            } => (copies, paper_g, paid),
            _ => panic!("expected paid run"),
        }
    }
    #[test]
    fn hop_delays_and_disconnected_market() {
        let mut w = world();
        assert_eq!(w.arrived_at(STORY, "A"), Some(0));
        assert!(w.local_dispatch(STORY, "B").is_none());
        assert_eq!(w.advance_to(1).unwrap()[0].market, "B");
        assert!(w.advance_to(2).unwrap().is_empty());
        assert_eq!(
            w.advance_to(3).unwrap()[0],
            Arrival {
                day: 3,
                fact_id: STORY.into(),
                market: "C".into()
            }
        );
        assert_eq!(w.local_dispatch(STORY, "C").unwrap().headline, "兑付公告");
        assert!(w.advance_to(99).unwrap().is_empty());
        assert!(w.arrived_at(STORY, "X").is_none());
    }
    #[test]
    fn mail_only_does_not_take_cable_time() {
        let mut w = world();
        link(&mut w, "B", "X", Medium::MailSteamer, 9);
        w.advance_to(9).unwrap();
        assert!(w.arrived_at(STORY, "X").is_none());
        w.advance_to(10).unwrap();
        assert_eq!(w.arrived_at(STORY, "X"), Some(10));
    }
    #[test]
    fn catchup_matches_daily() {
        let mut w = world();
        let mut v = w.clone();
        let batched = w.advance_to(22).unwrap();
        let daily = (1..=22)
            .flat_map(|day| v.advance_to(day).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(batched, daily);
        assert_eq!(w, v);
    }
    #[test]
    fn restored_pending_is_byte_identical_and_not_duplicated() {
        let mut w = world();
        w.advance_to(1).unwrap();
        let b = serde_json::to_vec(&w).unwrap();
        let mut v: PressWorld = serde_json::from_slice(&b).unwrap();
        assert_eq!(serde_json::to_vec(&v).unwrap(), b);
        let notices = v.advance_to(22).unwrap();
        assert_eq!(notices, w.advance_to(22).unwrap());
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].day, 3);
        assert_eq!(
            serde_json::to_vec(&v).unwrap(),
            serde_json::to_vec(&w).unwrap()
        );
    }
    #[test]
    fn press_restore_rejects_invalid_or_disconnected_arrivals() {
        let mut w = world();
        w.advance_to(1).unwrap();
        let clean = serde_json::to_value(w).unwrap();
        for (key, replacement) in [
            ("pending", serde_json::json!([[3, "ghost", "C"]])),
            ("pending", serde_json::json!([[0, STORY, "C"]])),
            ("pending", serde_json::json!([[3, STORY, "X"]])),
            ("arrivals", serde_json::json!({"closed-event-7": {"A": 0, "C": 5}})),
            ("arrivals", serde_json::json!({"closed-event-7": {"A": 0, "X": 1}})),
        ] {
            let mut bad = clean.clone();
            bad[key] = replacement;
            assert!(serde_json::from_value::<PressWorld>(bad).is_err(), "{key}");
        }
        let mut bad = clean;
        bad["markets"]["A"]["literacy_bp"] = serde_json::json!(10_001);
        assert!(serde_json::from_value::<PressWorld>(bad).is_err());
    }

    #[test]
    fn maximum_print_and_overflowing_leaflet_preserve_integer_accounts() {
        let mut w = world();
        w.markets.get_mut("A").unwrap().population = u64::MAX;
        let room = w.newsrooms.get_mut("a").unwrap();
        room.paper_g_per_copy = nz(u32::MAX);
        room.fee_per_copy = nz(u32::MAX);
        let mut accounts = money();
        accounts.cash_minor.insert("a".into(), u64::MAX);
        accounts.paper_grams.insert("a".into(), u64::MAX);
        let total = |a: &PrintAccounts| {
            a.cash_minor.values().copied().map(u128::from).sum::<u128>()
        };
        let before = total(&accounts);
        w.set_censorship("A", Censorship::Closed).unwrap();
        let snapshot = serde_json::to_vec(&(&w, &accounts)).unwrap();
        assert_eq!(
            w.publish(&mut accounts, "a", STORY, Edition::Leaflet, u32::MAX),
            Err(Error::Overflow)
        );
        assert_eq!(snapshot, serde_json::to_vec(&(&w, &accounts)).unwrap());
        w.set_censorship("A", Censorship::Open).unwrap();
        let volume = u64::from(u32::MAX).pow(2);
        assert_eq!(
            counts(print(&mut w, &mut accounts, "a", u32::MAX).unwrap()),
            (u32::MAX, volume, volume)
        );
        assert_eq!(accounts.cash_minor["A-printer"], volume);
        assert_eq!(accounts.cash_minor["a"], u64::MAX - volume);
        assert_eq!(accounts.paper_grams["a"], u64::MAX - volume);
        assert_eq!(total(&accounts), before);
    }

    #[test]
    fn duplicate_or_changed_source_rejected() {
        let mut w = world();
        let before = w.clone();
        assert!(!w.submit(&fact()).unwrap());
        let mut duplicate = fact();
        duplicate.topic = Topic::WarOutcome;
        assert_eq!(w.submit(&duplicate), Err(Error::Conflict));
        assert_eq!(w, before);
    }
    #[test]
    fn paid_publication_conserves_cash_consumes_existing_paper() {
        let mut w = world();
        let mut a = money();
        let cash = a.cash_minor.values().sum::<u64>();
        assert_eq!(counts(print(&mut w, &mut a, "a", 8).unwrap()), (8, 64, 16));
        assert_eq!(a.cash_minor["a"], 984);
        assert_eq!(a.cash_minor["A-printer"], 16);
        assert_eq!(a.cash_minor.values().sum::<u64>(), cash);
        assert_eq!(a.paper_grams["a"], 936);
    }
    #[test]
    fn cannot_print_foreign_or_undelivered_dispatch() {
        let mut w = world();
        let mut a = money();
        let before = (w.clone(), a.clone());
        assert_eq!(print(&mut w, &mut a, "b", 4), Err(Error::NotArrived));
        assert_eq!((w, a), before);
    }
    #[test]
    fn literacy_limits_local_not_global_reception() {
        let mut w = world();
        let mut a = money();
        assert_eq!(counts(print(&mut w, &mut a, "a", 100).unwrap()).0, 50);
        w.advance_to(12).unwrap();
        assert_eq!(
            w.local_opinion("A", Topic::CurrencySuspension)
                .unwrap()
                .attention,
            50
        );
        assert!(w.local_opinion("B", Topic::CurrencySuspension).is_none());
        assert!(w.local_opinion("A", Topic::RegimeChange).is_none());
    }
    #[test]
    fn zero_literacy_has_no_readership_or_cost() {
        let mut w = world();
        w.markets.get_mut("A").unwrap().literacy_bp = 0;
        let mut a = money();
        let before = (w.clone(), a.clone());
        assert_eq!(print(&mut w, &mut a, "a", 5), Err(Error::NoReaders));
        assert_eq!((w, a), before);
    }
    #[test]
    fn no_partial_debits_on_shortages_and_overflow() {
        for fault in 0..4 {
            let mut w = world();
            let mut a = money();
            match fault {
                0 => {
                    a.paper_grams.insert("a".into(), 7);
                }
                1 => {
                    a.cash_minor.insert("a".into(), 0);
                }
                2 => {
                    a.cash_minor.remove("A-printer");
                }
                _ => {
                    a.cash_minor.insert("A-printer".into(), u64::MAX);
                }
            }
            let before = (w.clone(), a.clone());
            assert_eq!(
                print(&mut w, &mut a, "a", 1),
                Err([Error::Paper, Error::Funds, Error::Account, Error::Overflow][fault])
            );
            assert_eq!((w, a), before);
        }
    }
    #[test]
    fn closed_public_press_does_not_mint_or_charge_and_is_not_replayable() {
        let mut w = world();
        w.set_censorship("A", Censorship::Closed).unwrap();
        let mut a = money();
        let old = a.clone();
        assert_eq!(print(&mut w, &mut a, "a", 8).unwrap(), Outcome::Suppressed);
        assert_eq!(a, old);
        let r = w.local_opinion("A", Topic::CurrencySuspension).unwrap();
        assert_eq!((r.attention, r.hidden_discontent), (0, 8));
        assert_eq!(print(&mut w, &mut a, "a", 8), Err(Error::Duplicate));
        assert_eq!(print(&mut w, &mut a, "a2", 8).unwrap(), Outcome::Suppressed);
        assert_eq!(
            w.local_opinion("A", Topic::CurrencySuspension)
                .unwrap()
                .hidden_discontent,
            8
        );
    }
    #[test]
    fn restricted_editions_smaller_with_unmet_local_attention() {
        let mut w = world();
        w.set_censorship("A", Censorship::Restricted).unwrap();
        let mut a = money();
        assert_eq!(counts(print(&mut w, &mut a, "a", 10).unwrap()), (5, 40, 10));
        let r = w.local_opinion("A", Topic::CurrencySuspension).unwrap();
        assert_eq!((r.attention, r.hidden_discontent), (5, 5));
    }
    #[test]
    fn leaflets_under_censorship_still_need_paper_and_higher_fees() {
        for (policy, paid) in [
            (Censorship::Open, 20),
            (Censorship::Restricted, 40),
            (Censorship::Closed, 60),
        ] {
            let mut w = world();
            let mut a = money();
            w.set_censorship("A", policy).unwrap();
            assert_eq!(
                counts(w.publish(&mut a, "a", STORY, Edition::Leaflet, 10).unwrap()),
                (10, 80, paid)
            );
            assert_eq!(a.cash_minor["A-printer"], paid);
            assert_eq!(a.paper_grams["a"], 920);
        }
    }
    #[test]
    fn different_editorials_same_local_circulation() {
        let mut x = world();
        let mut y = x.clone();
        let mut a = money();
        let mut b = a.clone();
        print(&mut x, &mut a, "a", 8).unwrap();
        print(&mut y, &mut b, "a2", 8).unwrap();
        let l = x.local_opinion("A", Topic::CurrencySuspension).unwrap();
        let c = y.local_opinion("A", Topic::CurrencySuspension).unwrap();
        assert_eq!(l.attention, c.attention);
        assert!(l.debate > c.debate);
        assert!(l.demand_impulses.contains_key(&Stance::Liberal));
        assert!(c.demand_impulses.contains_key(&Stance::Conservative));
    }
    #[test]
    fn only_posted_signals_and_no_population_tag_mutation() {
        let mut w = world();
        let old = w.markets.clone();
        let mut a = money();
        w.advance_to(200).unwrap();
        print(&mut w, &mut a, "b", 4).unwrap();
        assert_eq!(old, w.markets);
        let v =
            serde_json::to_value(w.local_opinion("B", Topic::CurrencySuspension).unwrap()).unwrap();
        let keys: BTreeSet<_> = v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "attention",
                "debate",
                "demand_impulses",
                "hidden_discontent"
            ]
            .into_iter()
            .collect()
        );
    }
    #[test]
    fn reloaded_print_receipt_cannot_spend_twice() {
        let mut w = world();
        let mut a = money();
        print(&mut w, &mut a, "a", 8).unwrap();
        let bytes = serde_json::to_vec(&(w, a)).unwrap();
        let (mut x, mut b): (PressWorld, PrintAccounts) = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(print(&mut x, &mut b, "a", 8), Err(Error::Duplicate));
        assert_eq!(serde_json::to_vec(&(x, b)).unwrap(), bytes);
    }
    #[test]
    fn invalid_topology_cannot_silently_broadcast() {
        let mut w = world();
        assert_eq!(
            w.add_link(
                "A",
                Link {
                    to: "A".into(),
                    medium: Medium::LandTelegraph,
                    days: nz(1)
                }
            ),
            Err(Error::Invalid)
        );
        assert_eq!(
            w.add_link(
                "A",
                Link {
                    to: "unknown".into(),
                    medium: Medium::LandTelegraph,
                    days: nz(1)
                }
            ),
            Err(Error::UnknownMarket)
        );
        assert_eq!(
            w.add_link(
                "A",
                Link {
                    to: "B".into(),
                    medium: Medium::LandTelegraph,
                    days: nz(10)
                }
            ),
            Err(Error::Duplicate)
        );
        w.advance_to(3).unwrap();
        assert_eq!(w.advance_to(2), Err(Error::ClockReversed));
    }
}
