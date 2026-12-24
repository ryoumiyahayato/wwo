//! Registered overseas offices file paid, delayed observations. Looking up a
//! report never polls an army, fleet, treasury, or the map.
use super::super::{invalid, market_party::OrgId, navy::NavalStation, organization_diplomacy::Conflict, InitialWorld};
use crate::{
    administrative::AdminId, formal_clock::MINUTES_PER_DAY as DAY, formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT},
    resource_layers::contract::{ForeignPost, MilitaryBulletin, MilitarySignal::ActivityObserved, ViewerScope},
};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, VecDeque}, io};

const MAX_POSTS: usize = 128;
const ARCHIVE_LIFE: i64 = 30 * DAY;
const FILE_PERIOD: i64 = 7 * DAY;
const CORRESPONDENT_FEE: i64 = 100;

const REPORT_CAP: usize = 60;

#[derive(Default, Serialize, Deserialize)]
#[serde(from = "SavedPosts")]
pub(super) struct Posts {
    desks: BTreeMap<String, Desk>,
    archive: VecDeque<Filing>,
    #[serde(skip)]
    migrating: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Stamp { observed: i64, arrives: i64 }
impl Stamp {
    fn of(r: &MilitaryBulletin) -> Self { Self { observed: r.observed_minute, arrives: r.delivered_minute } }
    fn valid(self, watermark: Option<i64>) -> bool {
        self.observed >= 0 && watermark.is_some_and(|m| self.observed <= m)
            && self.arrives > self.observed && self.arrives - self.observed < ARCHIVE_LIFE
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Desk {
    sponsor: String,
    station: String,
    #[serde(default)] assignment: Option<ForeignPost>,
    #[serde(default)] last_filed: Option<i64>,
    #[serde(default)] pending: Option<Stamp>,
    #[serde(default)] delivered: Option<Stamp>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Filing { officer: String, bulletin: MilitaryBulletin }

#[derive(Deserialize)]
#[serde(untagged)]
enum SavedPosts { Current(Current), Old(BTreeMap<String, OldDesk>) }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Current { desks: BTreeMap<String, Desk>, #[serde(default)] archive: VecDeque<Filing> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OldDesk {
    sponsor: String, station: String, assignment: Option<ForeignPost>, last_filed: Option<i64>,
    pending: Option<MilitaryBulletin>, delivered: Option<MilitaryBulletin>,
}

impl From<SavedPosts> for Posts {
    fn from(saved: SavedPosts) -> Self {
        match saved {
            SavedPosts::Current(c) => Self { desks: c.desks, archive: c.archive, migrating: false },
            SavedPosts::Old(old) => {
                let mut posts = Self { migrating: true, ..Default::default() };
                for (officer, old) in old {
                    let desk = Desk { sponsor: old.sponsor, station: old.station, assignment: old.assignment,
                        last_filed: old.last_filed, pending: old.pending.as_ref().map(Stamp::of),
                        delivered: old.delivered.as_ref().map(Stamp::of) };
                    for bulletin in old.delivered.into_iter().chain(old.pending) {
                        posts.archive.push_back(Filing { officer: officer.clone(), bulletin });
                    }
                    posts.desks.insert(officer, desk);
                }
                posts.archive.make_contiguous().sort_by(|a,b| (a.bulletin.observed_minute, &a.officer)
                    .cmp(&(b.bulletin.observed_minute, &b.officer)));
                posts
            }
        }
    }
}

impl Posts {
    pub(super) fn is_empty(&self) -> bool { self.desks.is_empty() && self.archive.is_empty() }
    // Called only after validating every legacy row. Even if detail has rotated out,
    // the paid-period watermark and pending delivery still remain with the officer.
    pub(super) fn finish_restore(&mut self) {
        let n = self.archive.len().saturating_sub(REPORT_CAP);
        self.archive.drain(..n);
        self.migrating = false;
    }
    fn forget_reports(&mut self, officer: &str) {
        self.archive.retain(|report| report.officer != officer);
    }
    pub(super) fn validate(&self, w: &InitialWorld, now: i64) -> io::Result<()> {
        let limit = if self.migrating { MAX_POSTS * 2 } else { REPORT_CAP };
        if self.desks.len() > MAX_POSTS || self.archive.len() > limit { return Err(invalid("海外驻员名册或电讯超额")); }
        for (person, desk) in &self.desks {
            if w.person(person).is_none() || w.political_organization(&desk.sponsor).is_none()
                || w.character_location_at(&desk.station).admin_id.is_none()
                || desk.last_filed.is_some_and(|m| !(0..=now).contains(&m))
                || (desk.assignment.is_none() && (desk.pending.is_some() || desk.delivered.is_some()))
                || desk.pending.zip(desk.delivered).is_some_and(|(a,b)| a.observed <= b.observed)
                || desk.pending.into_iter().chain(desk.delivered).any(|s| !s.valid(desk.last_filed))
                || desk.delivered.is_some_and(|s| s.arrives > now)
            { return Err(invalid("海外驻员或收报记录无效")); }
        }
        let mut prev = None;
        for f in &self.archive {
            let desk = self.desks.get(&f.officer).ok_or_else(|| invalid("电讯无驻员"))?;
            let r = &f.bulletin;
            let stamp = Stamp::of(r);
            let order = (stamp.observed, f.officer.as_str());
            if prev.is_some_and(|p| p >= order) || !stamp.valid(desk.last_filed)
                || desk.assignment.is_none() || w.character_location_at(&desk.station).admin_id != Some(r.district)
                || r.government == desk.sponsor || w.political_organization(&r.government).is_none()
                || (desk.assignment == Some(ForeignPost::Consul) && (r.mobilization.is_some() || r.defensive_works.is_some()))
                || desk.pending.into_iter().chain(desk.delivered).any(|s| s.observed == stamp.observed && s != stamp)
                || (stamp.arrives > now && desk.pending != Some(stamp))
            { return Err(invalid("驻外电讯观测或到报日期无效")); }
            prev = Some(order);
        }
        Ok(())
    }
}

impl InitialWorld {
    fn foreign_officer(&self, gov: &str, actor: &str) -> bool {
        self.population.unit_for_person(actor).is_some() && (self.serves_government(gov, actor) || self.org_can_operate(gov, actor))
    }

    /// Commission a real officer already at the foreign station. This command
    /// does not create a diplomat, move a person, open a free relay, or reveal a fact.
    pub fn appoint_foreign_reporter(&mut self, sponsor: &str, person: &str, role: ForeignPost) -> io::Result<()> {
        if !self.player_commands_government(sponsor) || !self.diplomatic_actor(sponsor)
            || !self.foreign_officer(sponsor, person) { return Err(invalid("无权委派此驻员")); }
        let location = self.character_location(person).ok_or_else(|| invalid("驻员尚未到站"))?;
        let district = location.admin_id.ok_or_else(|| invalid("驻地未设政区"))?;
        let host = self.administration().get(district).and_then(|row| row.controlling_government_org_id.as_deref())
            .ok_or_else(|| invalid("驻地尚无政府"))?;
        if self.bilateral_relation(sponsor, host).is_none_or(|r| r.conflict == Conflict::War)
            || self.market_center_at(location.place).is_none() { return Err(invalid("此地不能设立驻外电讯席")); }
        let station = location.place.to_owned();
        let posts = &mut self.resource_clues.posts.desks;
        if !posts.contains_key(person) && posts.len() >= MAX_POSTS { return Err(invalid("驻外席位已满")); }
        if posts.get(person).is_some_and(|old| old.sponsor == sponsor && old.station == station && old.assignment == Some(role)) {
            return Ok(());
        }
        let last_filed = posts.get(person).and_then(|old| old.last_filed);
        posts.insert(person.to_owned(), Desk { sponsor: sponsor.into(), station, assignment: Some(role),
            last_filed, pending: None, delivered: None });
        self.resource_clues.posts.forget_reports(person);
        Ok(())
    }

    pub fn recall_foreign_reporter(&mut self, sponsor: &str, person: &str) -> io::Result<()> {
        if !self.player_commands_government(sponsor) { return Err(invalid("无权撤回驻员")); }
        let post = self.resource_clues.posts.desks.get_mut(person).filter(|p| p.sponsor == sponsor)
            .ok_or_else(|| invalid("本国未派该员"))?;
        post.assignment = None; post.delivered = None; post.pending = None;
        self.resource_clues.posts.forget_reports(person);
        Ok(())
    }

    /// Evaluate only the filing office's district. Confirmations are positive
    /// sightings, not a census of enemy assets; a consul sees port activity only.
    fn local_military_bulletin(&self, office: ForeignPost, district: AdminId, host: &str, station: &str,
        now: i64, delivery: i64) -> MilitaryBulletin {
        let attache = office == ForeignPost::MilitaryAttache;
        let mobilization = attache && self.armies().iter().any(|(id, a)| a.government == host
            && a.strength > 0 && a.ordnance.mobilized && !self.army_unavailable_for_land(id)
            && self.deployed_district(a) == Some(district));
        let fleet = self.naval_fleets().values().any(|f| f.government == host && matches!(&f.station,
            NavalStation::Port(port) if port == station || self.character_location_at(port).admin_id == Some(district))
            && f.voyage.as_ref().is_some_and(|v| v.departure_day == now / DAY));
        let t = self.clock.current_date();
        let date = format!("{:04}-{:02}-{:02}", t.year, t.month, t.day);
        let fort = attache && self.administrative_opening.report_forts.iter().any(|f| f.active(&date)
            && self.administrative_opening.places.get(&f.id).copied()
                .or_else(|| self.administrative_opening.district_at(f.coordinates?)) == Some(district));
        MilitaryBulletin { district, government: host.into(), observed_minute: now, delivered_minute: delivery,
            mobilization: mobilization.then_some(ActivityObserved), fleet: fleet.then_some(ActivityObserved),
            defensive_works: fort.then_some(ActivityObserved) }
    }

    pub(in crate::formal_bootstrap) fn file_foreign_reports(&mut self) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        // Inactive entries are leases, not lifetime archive records.
        self.resource_clues.posts.desks.retain(|_,p| p.assignment.is_some()
            || p.last_filed.is_some_and(|m| now.saturating_sub(m) < FILE_PERIOD));
        let officers: Vec<_> = self.resource_clues.posts.desks.keys().cloned().collect();
        for actor in officers {
            let post = self.resource_clues.posts.desks.get_mut(&actor).unwrap();
            let Some(role) = post.assignment else { continue };
            if post.pending.is_some_and(|r| r.arrives <= now) { post.delivered = post.pending.take(); }
            if post.delivered.is_some_and(|r| now.saturating_sub(r.observed) >= ARCHIVE_LIFE) { post.delivered = None; }
            let sponsor = post.sponsor.clone(); let station = post.station.clone();
            let due = post.pending.is_none() && !post.last_filed.is_some_and(|m| now.saturating_sub(m) < FILE_PERIOD);
            if !self.foreign_officer(&sponsor, &actor) || self.current_place(&actor) != Some(station.as_str())
                || !self.diplomatic_actor(&sponsor) {
                let post = self.resource_clues.posts.desks.get_mut(&actor).unwrap();
                post.assignment = None; post.pending = None; post.delivered = None;
                self.resource_clues.posts.forget_reports(&actor);
                continue;
            }
            if !due { continue; }
            let Some(district) = self.character_location_at(&station).admin_id else { continue };
            let Some(state) = self.administration().get(district) else { continue };
            let Some(host) = state.controlling_government_org_id.as_deref() else { continue };
            if state.contested || self.bilateral_relation(&sponsor,host).is_none_or(|r| r.conflict == Conflict::War)
                || self.security_age(district).is_some_and(|age| (0..7).contains(&age)) { continue; }
            let Some(capital) = self.political_organization(&sponsor).and_then(|g| g.opening_polity_id.as_deref())
                .and_then(|p| self.transport.network().capital_node(p.trim_start_matches("state:"))) else { continue };
            let Some((to,from)) = self.market_center_at(capital).zip(self.market_center_at(&station)) else { continue };
            let Some(delay) = self.market_quote_delay_minutes(&to,&from).map(|m| m.max(1)) else { continue };
            let Some(delivery) = now.checked_add(delay).filter(|_| delay < ARCHIVE_LIFE) else { continue };
            let wire_fee = 1 + delay / 60;
            let sponsor_key = OrgId::new(sponsor.clone())?;
            let treasury = Ledger::org_account_id(&sponsor_key, true);
            if self.ledger.org_account(&sponsor_key).is_none_or(|a| a.account_id != treasury || a.available < CORRESPONDENT_FEE + wire_fee) { continue; }
            let Some(payee) = self.ledger.default_account(&actor).filter(|a| a.cash <= MAX_AMOUNT - CORRESPONDENT_FEE).map(|a| a.account_id.to_owned()) else { continue };
            let Some(market) = self.market_unit_at(&station).and_then(|u| self.macro_economy.markets().get(u)) else { continue };
            let station_account = Ledger::market_account_id(&market.id);
            if !self.ledger.default_account(&market.id).is_some_and(|a| a.account_id == station_account && a.cash <= MAX_AMOUNT - wire_fee) { continue; }
            let bulletin = self.local_military_bulletin(role,district,host,&station,now,delivery);
            let batch = format!("foreign_wire:{now}:{}:{actor}", actor.len());
            let correspondent = format!("{batch}:office"); let wire = format!("{batch}:station");
            self.ledger.batch_payment(&batch, &[
                PaymentLeg { id:&correspondent, from:&treasury, to:&payee, amount:CORRESPONDENT_FEE, kind:"service_fee", reference:&station },
                PaymentLeg { id:&wire, from:&treasury, to:&station_account, amount:wire_fee, kind:"service_fee", reference:&station }
            ], now, &BTreeMap::new())?;
            let post = self.resource_clues.posts.desks.get_mut(&actor).unwrap();
            post.last_filed = Some(now); post.pending = Some(Stamp::of(&bulletin));
            let archive = &mut self.resource_clues.posts.archive;
            if archive.len() == REPORT_CAP { archive.pop_front(); }
            archive.push_back(Filing { officer: actor, bulletin });
        }
        Ok(())
    }

    /// Even explicit debug scope cannot turn this player API into a live world
    /// feed. Authority, station and clock are checked against this world.
    pub fn military_bulletins(&self, scope: &ViewerScope) -> Vec<MilitaryBulletin> {
        let ViewerScope::Observer(observer) = scope else { return Vec::new() };
        let now = self.clock.snapshot().total_minutes;
        if observer.actor() != Some(self.player.as_str()) || !self.player_alive() || observer.now_minute() != now {
            return Vec::new();
        }
        self.resource_clues.posts.desks.iter().filter(|(person, desk)| {
            desk.assignment.is_some() && self.diplomatic_actor(&desk.sponsor)
                && self.foreign_officer(&desk.sponsor, person)
                && self.current_place(person) == Some(desk.station.as_str()) && match observer.acting_for() {
                Some(org) => org.as_str() == desk.sponsor && self.player_commands_government(&desk.sponsor),
                None => person.as_str() == self.player && self.foreign_officer(&desk.sponsor, person)
                    || self.player_commands_government(&desk.sponsor),
            }
        }).filter_map(|(person, desk)| {
            let stamp = desk.pending.into_iter().chain(desk.delivered)
                .filter(|s| s.arrives <= now && now.saturating_sub(s.observed) < ARCHIVE_LIFE)
                .max_by_key(|s| s.observed)?;
            self.resource_clues.posts.archive.iter().rev().find(|f| &f.officer == person
                && Stamp::of(&f.bulletin) == stamp).map(|f| f.bulletin.clone())
        }).collect()
    }
}
