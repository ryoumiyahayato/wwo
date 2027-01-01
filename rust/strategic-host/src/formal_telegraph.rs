//! Completed formal-world decisions feed this bounded, read-only newspaper.
use super::{invalid, GameClock, InitialWorld, MINUTES_PER_DAY};
use crate::{administrative::AdminId, diagnostics::{Diagnostic, DiagnosticReport}};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, VecDeque};

#[path = "formal_telegraph/sources.rs"]
mod sources;
#[path = "formal_telegraph/subsea_cable.rs"]
pub mod subsea_cable;
#[path = "formal_telegraph/telephone.rs"]
mod telephone;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Section {
    Diplomacy,
    Economy,
    Military,
    Science,
    Society,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Importance {
    Headline,
    Brief,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegraphDispatch {
    pub dispatch_id: u64,
    pub day: i64,
    pub date: String,
    pub place: String,
    /// Geographic polity, when the dispatch can be attributed to one jurisdiction.
    pub polity: Option<String>,
    pub polity_name: Option<String>,
    pub dateline: String,
    pub section: Section,
    pub importance: Importance,
    pub source_id: String,
    pub actors: Vec<String>,
    pub organizations: Vec<String>,
    pub locations: Vec<String>,
    pub polities: Vec<String>,
    pub districts: Vec<AdminId>,
    pub title: String,
    pub summary: String,
}

#[derive(Default)]
pub struct DispatchQuery<'a> {
    pub section: Option<Section>,
    /// Opening polity ID, also matches the other party to a bilateral dispatch.
    pub polity: Option<&'a str>,
    pub district: Option<AdminId>,
    pub from_day: Option<i64>,
    pub through_day: Option<i64>,
    pub headlines_only: bool,
}

#[derive(Default, Serialize, Deserialize, PartialEq, Eq)]
enum NewsWindow { Legacy, #[default] Last60 }
fn legacy_window() -> NewsWindow { NewsWindow::Legacy }

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorldTelegraph {
    #[serde(default,skip_serializing_if="telephone::Network::empty")]
    phones:telephone::Network,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    cable_restored: std::collections::BTreeMap<subsea_cable::CivilCircuit, i64>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    cable_outages: std::collections::BTreeMap<subsea_cable::CivilCircuit, subsea_cable::Outage>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(super) press: std::collections::BTreeMap<AdminId, crate::org_core::public_opinion::DistrictPress>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    last_refused_bill: std::collections::BTreeMap<String, i64>,
    #[serde(default = "legacy_window")]
    window: NewsWindow,
    rows: VecDeque<TelegraphDispatch>,
    /// Keep consumption separate from the bounded newspaper window.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    reported_armistice_expirations: BTreeSet<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    armistice_cursor: Option<usize>,
    #[serde(skip_serializing_if = "VecDeque::is_empty")]
    wire: VecDeque<WireDispatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    major_events_through: Option<i64>,
}

/// One copy per fact in transit to the player's newspaper catchment at filing.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireDispatch {
    filed_minute: i64,
    arrives_minute: i64,
    row: TelegraphDispatch,
}

impl WorldTelegraph {
    pub const CAPACITY: usize = 60;
    const LEGACY_CAPACITY: usize = 400;
    const WIRE_CAPACITY: usize = 60;

    pub(super) fn legacy_armistice_sources(&self) -> BTreeSet<String> {
        self.reported_armistice_expirations.clone()
    }

    fn queue(&mut self, item: WireDispatch) {
        let id = &item.row.source_id;
        let same = |row: &TelegraphDispatch| &row.source_id == id && row.importance == item.row.importance;
        if id.is_empty() || self.rows.iter().any(same)
            || self.wire.iter().any(|prior| same(&prior.row))
        {
            return;
        }
        if self.wire.len() == Self::WIRE_CAPACITY {
            // Shed the oldest filing on a surge rather than keep unbounded traffic.
            let oldest = self.wire.iter().enumerate()
                .min_by_key(|(_, item)| (item.filed_minute, item.row.source_id.as_str()))
                .map_or(0, |(i, _)| i);
            self.wire.remove(oldest);
        }
        let index = self.wire.partition_point(|prior| {
            (prior.arrives_minute, prior.row.source_id.as_str(), prior.row.importance)
                < (item.arrives_minute, item.row.source_id.as_str(), item.row.importance)
        });
        self.wire.insert(index, item);
    }

    /// Newest first. Both day bounds are inclusive.
    pub fn query<'a>(
        &'a self,
        q: DispatchQuery<'a>,
    ) -> impl Iterator<Item = &'a TelegraphDispatch> {
        self.rows.iter().rev().filter(move |r| {
            q.section.is_none_or(|s| s == r.section)
                && q.polity.is_none_or(|p| r.polities.iter().any(|id| id == p))
                && q.district.is_none_or(|d| r.districts.contains(&d))
                && q.from_day.is_none_or(|d| r.day >= d)
                && q.through_day.is_none_or(|d| r.day <= d)
                && (!q.headlines_only || r.importance == Importance::Headline)
        })
    }

    fn push(&mut self, mut row: TelegraphDispatch) {
        row.dispatch_id = self.rows.back().map_or(1, |r| r.dispatch_id + 1);
        if self.rows.len() >= Self::CAPACITY { self.rows.pop_front(); }
        self.rows.push_back(row);
    }

    pub(super) fn diagnostics(&self, world: &InitialWorld) -> Vec<Diagnostic> {
        #[derive(Deserialize)]
        struct Units { units: Vec<Unit> }
        #[derive(Deserialize)]
        struct Unit { id: String }

        let mut errors = Vec::new();
        let error = |id: &str, field: &str, cause: &str| Diagnostic::error(
            "SAVE_TELEGRAPH_INVALID", "formal_telegraph", "save.restore.integrity", "电讯报筛选归属或报文顺序失效", cause)
            .with_record(id).with_field(field);
        // Historical registry identities are deliberately broader than the current
        // active map/controllers: old dispatches retain their historical owners.
        let district_ids = match crate::administrative::registered_district_ids() {
            Ok(ids) => Some(ids),
            Err(cause) => {
                errors.extend(DiagnosticReport::from_error("save.restore.integrity", &cause).diagnostics);
                None
            }
        };
        let polity_ids = match serde_json::from_slice::<Units>(include_bytes!(
            "../../../data/world_map/historical/political_units_1900.json")) {
            Ok(rows) => Some(rows.units.into_iter().map(|row| row.id).collect::<BTreeSet<_>>()),
            Err(cause) => {
                errors.push(error("world_telegraph", "polities.registry", &cause.to_string())
                    .embedded("data/world_map/historical/political_units_1900.json"));
                None
            }
        };
        let day = world.clock.current_day();
        let now = world.clock.snapshot().total_minutes;
        if self.press.iter().any(|(id, p)| world.administration().get(*id).is_none() || !p.valid(day)
            || p.government.as_ref().is_some_and(|g| world.political_organization(g).is_none()))
            || self.last_refused_bill.iter().any(|(g, d)| world.political_organization(g).is_none() || !(0..=day).contains(d))
        {
            errors.push(error("world_telegraph", "press", "地方报务日期或属地失实"));
        }
        if self.cable_restored.values().any(|t| !(0..=now).contains(t)) || self.cable_outages.values().any(|outage| !outage.valid(now)) {
            errors.push(error("world_telegraph", "cable_outages", "电路停报时间无效"));
        }
        let mut last_wire = None;
        let mut wire_ids = BTreeSet::new();
        if self.major_events_through.is_some_and(|minute| minute < 0 || minute > now) {
            errors.push(error("world_telegraph", "major_events_through", "要闻结报时刻越界"));
        }
        if self.wire.len() > Self::WIRE_CAPACITY {
            errors.push(error("world_telegraph", "wire", "在途电讯超过容量"));
        }
        for item in &self.wire {
            let key = (item.arrives_minute, item.row.source_id.as_str(), item.row.importance);
            if item.row.dispatch_id != 0 || item.row.source_id.is_empty()
                || !(0..=now).contains(&item.filed_minute)
                || item.arrives_minute <= now
                || item.arrives_minute.saturating_sub(item.filed_minute) > subsea_cable::MAX_POST_MINUTES
                || item.row.day != item.filed_minute / MINUTES_PER_DAY
                || last_wire.is_some_and(|prior| prior >= key)
                || !wire_ids.insert((item.row.source_id.as_str(), item.row.importance))
                || self.rows.iter().any(|row| row.source_id == item.row.source_id && row.importance == item.row.importance)
            {
                errors.push(error(&item.row.source_id, "wire", "电讯传递分钟、顺序或来源重复"));
            }
            last_wire = Some(key);
        }
        let mut last = (0, 0);
        let capacity = if self.window == NewsWindow::Legacy { Self::LEGACY_CAPACITY } else { Self::CAPACITY };
        if self.rows.len() > capacity {
            errors.push(error("world_telegraph", "rows", "电讯报档案超过容量")
                .with_expected(capacity.to_string()).with_actual(self.rows.len().to_string()));
        }
        for (r, on_wire) in self.rows.iter().map(|r| (r, false))
            .chain(self.wire.iter().map(|item| (&item.row, true)))
        {
            let id = if on_wire { r.source_id.clone() } else { r.dispatch_id.to_string() };
            if !on_wire && (r.dispatch_id <= last.0 || r.dispatch_id >= u64::MAX - 1) {
                errors.push(error(&id, "dispatch_id", "报文编号未递增或已溢出有效范围"));
            }
            let earliest = if on_wire { 0 } else { last.1 };
            if !(earliest..=day).contains(&r.day) || r.day < 0 {
                errors.push(error(&id, "day", "报文日期未按顺序排列或超出世界日期").with_actual(r.day.to_string()));
            }
            if (0..=day).contains(&r.day) && format_date(r.day) != r.date {
                errors.push(error(&id, "date", "报文日期文本与天数不一致").with_actual(&r.date));
            }
            for (field, value) in [("place", &r.place), ("dateline", &r.dateline), ("title", &r.title), ("summary", &r.summary)] {
                if !is_copy(value) { errors.push(error(&id, field, "报文显示文本无效")); }
            }
            for (index, district) in r.districts.iter().enumerate() {
                if district_ids.as_ref().is_some_and(|ids| !ids.contains(district))
                    && world.administrative_opening.region_id(*district).is_none() {
                    errors.push(error(&id, &format!("districts[{index}]"), "政区 ID 从未登记，政区筛选归属失效")
                        .with_dependency(format!("admin_id:{}", district.index())));
                }
            }
            for (field, polity) in r.polities.iter().enumerate().map(|(index, polity)| (format!("polities[{index}]"), polity))
                .chain(r.polity.as_ref().map(|polity| ("polity".into(), polity))) {
                let source = polity.strip_prefix("state:").unwrap_or(polity);
                if polity_ids.as_ref().is_some_and(|ids| !ids.contains(source))
                    && !world.sources.polities().contains_key(source)
                    && !world.sources.polity_population_bindings().values().any(|unit| unit == source) {
                    errors.push(error(&id, &field, "政体 ID 从未登记，政体筛选归属失效").with_dependency(polity));
                }
            }
            if !on_wire { last = (r.dispatch_id, r.day); }
        }
        errors
    }
}

fn format_date(day: i64) -> String {
    let mut clock = GameClock::default();
    clock
        .advance_minutes(day * MINUTES_PER_DAY)
        .expect("day from world clock");
    let t = clock.current_date();
    format!("{:04}-{:02}-{:02}", t.year, t.month, t.day)
}

fn is_copy(s: &str) -> bool {
    s.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
        && !s.chars().any(|c| c == '_' || c.is_control())
        && !["organization:", "person:", "place:", "state:", "firm:", "character-action:"]
            .iter().any(|prefix| s.contains(*prefix))
}

fn chinese<'a>(s: &'a str, fallback: &'a str) -> &'a str {
    if is_copy(s) {
        s.trim()
    } else {
        fallback
    }
}

#[derive(Default)]
struct Attribution {
    source: String,
    actors: Vec<String>,
    orgs: Vec<String>,
    locations: Vec<String>,
    districts: Vec<AdminId>,
    place_label: Option<String>,
    polity: Option<String>,
}

fn unique<T: PartialEq>(values: &mut Vec<T>, v: T) {
    if !values.contains(&v) {
        values.push(v);
    }
}

impl InitialWorld {
    pub fn player_telegraph<'a>(&'a self, query: DispatchQuery<'a>) -> impl Iterator<Item = &'a TelegraphDispatch> {
        self.telegraph.query(query).filter(|row| {
            row.section != Section::Science || !row.source_id.starts_with("dynamic_crisis:")
                || (!row.organizations.is_empty() && row.organizations.iter().all(|id| self.player_controls_research(id)))
        })
    }

    #[cfg(any(test, feature = "visual-audit"))]
    pub(crate) fn world_telegraph(&self) -> &WorldTelegraph {
        &self.telegraph
    }

    fn place_label(&self, id: &str) -> Option<String> {
        Some(crate::display_names::place_ref(id, false).unwrap_or_else(|| self.place_name(id)))
        .filter(|s| is_copy(s) && *s != "未知地点")
        .map(str::to_owned)
    }

    pub(super) fn org_label(&self, id: &str) -> String {
        let label = self.organization_display_name(id, false);
        chinese(&label, "当地机构").to_owned()
    }

    fn org_polity(&self, id: &str) -> Option<String> {
        self.political_organization(id)
            .and_then(|g| g.opening_polity_id.as_deref())
            .or_else(|| self.organization(id).map(|o| o.unit.as_str()))
            .map(|p| p.trim_start_matches("state:").to_owned())
    }

    fn publish(&mut self, section: Section, importance: Importance, a: Attribution, title: String, summary: String) {
        self.publish_at(section, importance, a, title, summary, None);
    }

    fn transmit(&mut self, section: Section, importance: Importance, a: Attribution, title: String, summary: String, minute: i64) {
        self.publish_at(section, importance, a, title, summary, Some(minute));
    }

    fn publish_at(
        &mut self,
        section: Section,
        importance: Importance,
        mut a: Attribution,
        title: String,
        summary: String,
        filed_at: Option<i64>,
    ) {
        let mut polities = Vec::new();
        if let Some(p) = a.polity.take() {
            unique(&mut polities, p);
        }
        for id in &a.orgs {
            if let Some(p) = self.org_polity(id) {
                unique(&mut polities, p);
            }
        }
        if a.locations.is_empty() && a.districts.is_empty() && a.place_label.is_none() {
            if let Some(org) = a.orgs.iter().find_map(|id| self.organization(id)) {
                a.locations.push(org.place.clone());
            }
        }
        if a.locations.is_empty() && a.place_label.is_none() {
            if let Some(d) = a.districts.first() {
                if let Some((id, _)) = self
                    .administrative_opening
                    .places
                    .iter()
                    .find(|(id, district)| *district == d && self.place_label(id).is_some())
                {
                    a.locations.push(id.clone());
                }
            } else if let Some(seat) = polities
                .first()
                .and_then(|p| self.transport.network().capital_node(p))
            {
                a.locations.push(seat.to_owned());
            }
        }
        for id in &a.locations {
            if let Some(&d) = self.administrative_opening.places.get(id) {
                unique(&mut a.districts, d);
            }
        }
        let district = a
            .districts
            .first()
            .and_then(|d| self.administrative_opening.market_regions.get(d));
        let local = a
            .locations
            .iter()
            .find_map(|p| {
                self.sources
                    .place_polity(p)
                    .map(|c| c.id.as_str())
                    .or_else(|| self.sources.dated_place_jurisdiction(p))
                    .or_else(|| self.market_unit_at(p))
            })
            .or_else(|| {
                // Display-only map authorities remain district locations. Only
                // registered polities can supply the dispatch's polity filter.
                let id = district?.polity()?.trim_start_matches("state:");
                self.sources.polities().get(id).map(|p| p.id.as_str())
            })
            .map(|p| p.trim_start_matches("state:").to_owned());
        if let Some(p) = &local {
            unique(&mut polities, p.clone());
        }
        let polity = local.or_else(|| polities.first().cloned());
        let country = polity.as_ref().and_then(|p| self.sources.polities().get(p));
        let polity_name = country.map(|p| crate::display_names::entity_or("political_units", &p.id, &p.name_zh, false));
        let place = a
            .place_label
            .filter(|s| is_copy(s))
            .or_else(|| a.locations.iter().find_map(|id| self.place_label(id)))
            .or_else(|| {
                a.districts.first().and_then(|d| self.administrative_opening.region_id(*d))
                    .map(|id| crate::display_names::entity_or("admin1", id, district.map_or("", |d| d.name.as_str()), false))
                    .filter(|name| is_copy(name))
            })
            .or_else(|| {
                country.and_then(|p| p.capital.as_ref().map(|capital|
                    crate::display_names::entity_or("capitals", &p.id, &capital.name, false)))
                    .filter(|name| is_copy(name))
            })
            .or_else(|| {
                polity_name.clone().filter(|name| is_copy(name))
            })
            .unwrap_or_else(|| "本埠".into());
        let local_bureau = a
            .locations
            .iter()
            .filter(|id| id.starts_with("place:"))
            .find_map(|id| self.place_label(id));
        let bureau = local_bureau
            .or_else(|| match place.as_str() {
                "华北" | "直隶" => Some("北京".into()),
                "长江下游" => Some("上海".into()),
                _ => None,
            })
            .or_else(|| {
                polity
                    .as_deref()
                    .and_then(|p| self.transport.network().capital_node(p))
                    .and_then(|seat| self.place_label(seat))
            })
            .unwrap_or_else(|| place.clone());
        let signature = if bureau == "圣彼得堡" {
            "彼得堡"
        } else {
            &bureau
        };
        let dateline = format!("{signature}电");
        let summary = if bureau != place {
            format!("据{place}来讯，{summary}")
        } else {
            summary
        };
        let delay = if filed_at.is_some() {
            let source = a.locations.iter().find_map(|place| self.market_center_at(place))
                .or_else(|| a.districts.iter().find_map(|district| {
                    self.administrative_market_book.as_ref()?.resource_centers.get(district).cloned()
                }))
                .or_else(|| polities.first()
                    .and_then(|polity| self.transport.network().capital_node(polity))
                    .and_then(|place| self.market_center_at(place)));
            let recipient = self.player_quote_center().or_else(|| self.market_center_at(self.player_home()));
            // Do not invent a relay when neither an actual source catchment nor
            // a recipient newspaper market can be resolved.
            let Some(delay) = recipient.zip(source).and_then(|(to, from)| self.market_quote_delay_minutes(&to, &from)) else {
                return;
            };
            Some(delay.max(1))
        } else { None };
        let mut location_ids: std::collections::BTreeSet<_> = a.locations.drain(..).collect();
        for d in &a.districts {
            if let Some(id) = self.administrative_opening.region_id(*d) {
                location_ids.insert(id.to_owned());
            }
        }
        let day = filed_at.map_or_else(|| self.clock.current_day(), |m| m / MINUTES_PER_DAY);
        let row = TelegraphDispatch {
            dispatch_id: 0,
            day,
            date: format_date(day),
            dateline,
            place,
            polity,
            polity_name,
            section,
            importance,
            source_id: a.source,
            actors: a.actors,
            organizations: a.orgs,
            locations: location_ids.into_iter().collect(),
            polities,
            districts: a.districts,
            title,
            summary,
        };
        if let Some((filed_minute, delay)) = filed_at.zip(delay) {
            if let Some(arrives_minute) = filed_minute.checked_add(delay) {
                self.telegraph.queue(WireDispatch { filed_minute, arrives_minute, row });
            }
        } else {
            self.telegraph.push(row);
        }
    }

    pub(super) fn next_telegraph_minute(&self) -> Option<i64> {
        let now = self.clock.snapshot().total_minutes;
        self.telegraph.wire.front().map(|item| item.arrives_minute).filter(|&minute| minute > now)
    }

    pub(super) fn deliver_telegraph(&mut self, through: i64) {
        self.end_brief_holds(through);
        if !self.character_actions.panels.is_empty() {
            if let Some(place)=self.player_current_place().map(str::to_owned) {
                self.read_job_panel(&self.player.clone(),&place);
            }
        }
        while self.telegraph.wire.front().is_some_and(|item| item.arrives_minute <= through) {
            let mut row = self.telegraph.wire.pop_front().expect("checked wire queue").row;
            // The publication date is the delivery date, not the filing date.
            row.day = through / MINUTES_PER_DAY;
            row.date = format_date(row.day);
            self.telegraph.push(row);
        }
    }
}

#[cfg(test)]
#[path = "formal_telegraph/tests.rs"]
mod tests;
