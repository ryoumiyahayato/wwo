use super::*;
use crate::{
    formal_ledger::TRANSPORT_ACCOUNT,
    transport::{operations::{ActiveVehicle, Plan, Traffic}, ModeSet, TransportMode},
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Purpose { Personal, Workbound, Homebound }

#[derive(Deserialize, Serialize)]
struct Passenger {
    id: u64,
    purpose: Purpose,
    #[serde(default)]
    legacy: bool,
}

#[derive(Deserialize, Serialize)]
struct Commute {
    base: String,
    next_departure: i64,
    return_after: Option<i64>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TravelState {
    #[serde(default,skip_serializing_if="BTreeSet::is_empty")]
    pub(super) flying:BTreeSet<String>,
    place: Option<String>,
    passenger: Option<Passenger>,
    commute: Option<Commute>,
    notice: String,
    #[serde(default)]
    named: BTreeMap<String, Passenger>,
    #[serde(default)]
    stations: BTreeMap<String, String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct CharacterLocation<'a> {
    pub place: &'a str,
    pub admin_id: Option<AdminId>,
    pub polity_id: Option<&'a str>,
}

impl InitialWorld {
    pub fn last_station(&self) -> &str {
        self.travel.place.as_deref().unwrap_or(&self.player().place_id)
    }

    pub fn residence(&self) -> &str { self.player_home() }

    pub fn character_location(&self, person: &str) -> Option<CharacterLocation<'_>> {
        self.current_place(person).map(|place| self.character_location_at(place))
    }

    pub fn character_location_at<'a>(&'a self, place: &'a str) -> CharacterLocation<'a> {
        let seat = self.organization_directory.office_seats.get(place);
        let admin_id = self.administrative_opening.places.get(place).copied().or_else(|| seat.map(|row| row.0));
        let polity_id = admin_id.and_then(|id| self.administration().get(id))
            .and_then(|row| row.legal_polity_id.as_deref())
            .map(|id| id.strip_prefix("state:").unwrap_or(id))
            .or_else(|| self.sources.dated_place_jurisdiction(place))
            .or_else(|| self.sources.place_polity(place).map(|row| row.id.as_str()))
            .or_else(|| seat.map(|row| row.1)).or_else(|| self.sources.polities().get(place.strip_prefix("place:government_seat_")?).map(|p|p.id.as_str()));
        CharacterLocation { place, admin_id, polity_id }
    }
    pub(super) fn present_at<'a>(&'a self, person: &str, opening: &'a str) -> Option<&'a str> {
        self.travel.present_at(person, &self.player, opening)
    }

    /// Depart on a specific existing service when a named resident has chosen it.
    pub fn travel_person(&mut self, person: &str, segment: &str, destination: &str) -> io::Result<()> {
        let from = self.passenger_origin(person)?.to_owned();
        let plan = self.transport.quote_direct(segment, &from, destination)?;
        self.start_named_passenger(person, plan)
    }

    /// Depart on a connected itinerary chosen for a named resident.
    pub fn travel_person_to(&mut self, person: &str, destination: &str, modes: ModeSet) -> io::Result<()> {
        let from = self.passenger_origin(person)?.to_owned();
        let plan = self.transport.quote(&from, destination, modes, 1, self.clock.snapshot().total_minutes)?;
        self.start_named_passenger(person, plan)
    }

    pub(super) fn passenger_origin(&self, person: &str) -> io::Result<&str> {
        if person == self.player { self.check_leisure()?; }
        if self.character_action_busy(person) || self.service.named_target(person).is_some()
            || self.work.dock.contains_key(person) || self.work.industrial.contains_key(person)
            || self.work.booking(person).zip(self.work.contract(&self.work_opening, person))
                .is_some_and(|(start, job)| self.clock.snapshot().total_minutes < start + job.hours * MINUTES_PER_HOUR)
        {
            return Err(invalid("当前工作或服役安排不允许旅行。"));
        }
        self.current_place(person).ok_or_else(|| invalid("人物不在出发地。"))
    }

    fn start_named_passenger(&mut self, person: &str, plan: Plan) -> io::Result<()> {
        if person == self.player {
            return self.start_passenger(plan, Purpose::Personal);
        }
        let amount = plan.fare_centimes();
        let id = self.transport.reserve(plan)?;
        if let Err(error) = self.pay_passage(person, amount, id) {
            self.transport.finish(id);
            return Err(error);
        }
        self.travel.named.insert(person.to_owned(), Passenger { id, purpose: Purpose::Personal, legacy: false });
        Ok(())
    }

    pub(super) fn import_legacy_travel(&mut self, legacy: crate::formal_travel::LegacyTravel) -> io::Result<()> {
        if !legacy.validate(&self.sources, self.transport.network(), self.clock, |person| {
            self.population.unit_for_person(person)?;
            self.person(person).map(|row| row.place_id.as_str())
        }) {
            return Err(invalid("旧存档的客运无效。"));
        }
        for (person, journey) in legacy.last_arrivals {
            if person == self.player {
                self.travel.place = Some(journey.destination);
            } else {
                self.travel.stations.insert(person, journey.destination);
            }
        }
        for (person, journey) in legacy.journeys {
            let id = self.transport.import_journey(&journey.route_id, &journey.origin, &journey.destination,
                journey.departure_minute, journey.arrival_minute)?;
            let ticket = Passenger { id, purpose: Purpose::Personal, legacy: true };
            if person == self.player {
                self.travel.passenger = Some(ticket);
            } else {
                self.travel.named.insert(person, ticket);
            }
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn career_ticket(&self) -> Option<u64> {
        self.travel.passenger.as_ref().map(|p| p.id)
    }

    pub fn passenger_in_transit(&self) -> bool { self.travel.passenger.is_some() || self.travel.flying.contains(&self.player) }

    pub(super) fn water_arrival(&mut self,person:&str,place:Option<&str>)->io::Result<()>{
        if !self.travel.flying.remove(person){return Err(invalid("飞行艇旅客凭证缺失"));}
        if person==self.player{
            if let Some(p)=place{
                self.travel.place=Some(p.into());
                self.register_arrival_organizations(p)?;
                self.travel.notice=format!("飞行艇已抵达 {p}");
            }else{self.travel.notice="飞行艇停航，票款已退。".into();}
        }else if let Some(p)=place{self.travel.stations.insert(person.into(),p.into());}
        Ok(())
    }

    pub fn is_player_transport_reservation(&self, reservation: u64) -> bool {
        self.travel.passenger.as_ref().is_some_and(|passenger| passenger.id == reservation)
    }
    pub fn travel_notice(&self) -> &str { &self.travel.notice }
    pub fn commute_base(&self) -> Option<&str> { self.travel.commute.as_ref().map(|c| c.base.as_str()) }
    pub fn commute_departure(&self) -> Option<i64> { self.travel.commute.as_ref().map(|c| c.next_departure) }

    pub fn travel_plan(&self) -> Option<&Plan> {
        self.travel.passenger.as_ref().and_then(|p| self.transport.plan(p.id))
    }

    pub fn passenger_moving(&self) -> bool {
        if self.travel.flying.contains(&self.player){return self.water_moving(&self.player);}
        self.travel.passenger.as_ref().is_some_and(|p| self.transport.moving(p.id))
    }

    pub fn passenger_return_progress(&self) -> Option<(&str, i64)> {
        let id = self.travel.passenger.as_ref()?.id;
        Some((self.transport.location(id)?, self.transport.return_arrival_minute(id)?))
    }

    pub fn transport_return_arrival_minute(&self, id: u64) -> Option<i64> {
        self.transport.return_arrival_minute(id)
    }

    pub fn transport_vehicles_on<'a>(&'a self, segment: &str) -> impl Iterator<Item = ActiveVehicle<'a>> + 'a {
        self.transport.active_vehicles_on(segment)
    }

    pub fn freight_progress(&self, id: u64) -> (Option<&str>, Option<&Plan>) {
        if !self.transport.is_freight(id) { return (None, None); }
        (self.transport.location(id), self.transport.plan(id))
    }

    pub fn transport_destinations(&self) -> impl Iterator<Item = &str> {
        use crate::transport::NodeKind;
        let station = self.last_station();
        let network = self.transport.network();
        let local = self.transport.connections(station).filter_map(move |(id, _, _)| {
            network.node(id).is_some_and(|node| matches!(node.kind, NodeKind::City | NodeKind::Port)).then_some(id)
        }).collect::<BTreeSet<_>>();
        let nearby = local.iter().copied().collect::<Vec<_>>();
        nearby.into_iter().chain(network.nodes().filter_map(move |node| {
            (node.id != station && matches!(node.kind, NodeKind::City | NodeKind::Area)
                && !local.contains(node.id.as_str())).then_some(node.id.as_str())
        }))
    }

    pub fn can_select_transport_destination(&self, id: &str) -> bool {
        use crate::transport::NodeKind;
        let network = self.transport.network();
        network.routing_node(id).and_then(|key| network.node(key)).is_some_and(|node|
            matches!(node.kind, NodeKind::City | NodeKind::Area | NodeKind::Port))
    }

    pub fn can_book_transport_to(&self, place: &str) -> bool {
        self.can_select_transport_destination(place) && (self.can_read_place_record(place)
            || self.transport.connections(place).any(|(end, mode, open)| {
                open && mode == TransportMode::Shipping && self.can_read_place_record(end)
            }))
    }

    pub fn transport_connections(&self, place: &str) -> Option<String> {
        let links: Vec<_> = self.transport.connections(place).take(4).map(|(to, mode, open)| {
            format!("{} {}{}", mode_name(mode), self.place_name(to), if open { "" } else { "（停运）" })
        }).collect();
        if !links.is_empty() { return Some(links.join(" · ")); }
        let network = self.transport.network();
        if let Some(note) = network.notes_at(place).next() { return Some(note.to_owned()); }
        use crate::transport::NodeCoverage;
        Some(match network.coverage(place) {
            NodeCoverage::Unknown => "该地尚缺交通资料。",
            NodeCoverage::Unrefined => "地点已登记，线路尚未细化。",
            NodeCoverage::Impassable => "该地已知通路均已中断。",
            NodeCoverage::Connected => "已接入地区交通。",
        }.to_owned())
    }

    fn opening_capital(&self,place:&str) -> Option<&super::PolityCapital> {
        let polity=place.strip_prefix("place:government_seat_")?;
        self.sources.polities().get(polity)?.capital.as_ref()
    }

    pub fn place_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.place_display_name(id, false)
    }

    /// Display preference never changes the location key used by routing or saves.
    pub fn place_display_name<'a>(&'a self, id: &'a str, english: bool) -> &'a str {
        crate::display_names::place_ref(id, english)
            .or_else(|| id.strip_prefix("place:government_seat_")
                .and_then(|polity| crate::display_names::entity_ref("capitals", polity, english)))
            .or_else(|| self.sources.places().get(id).map(|place| place.name.as_str())
                .or_else(|| self.transport.network().node_label(id))
                .or_else(|| self.opening_capital(id).map(|capital| capital.name.as_str()))
                .filter(|name| !name.is_empty() && *name != id && !name.contains('_') && !name.contains(':')))
            .unwrap_or(if english { "Unknown place" } else { "未知地点" })
    }

    pub fn place_coordinates(&self, id: &str) -> Option<[f64; 2]> {
        self.sources.places().get(id).and_then(|place| place.lon_lat)
            .or_else(|| self.transport.network().node_coordinates(id)).or_else(||self.opening_capital(id).map(|c|[c.lon,c.lat]))
    }

    pub fn close_transport_segment(&mut self, segment: &str, closed: bool) -> io::Result<()> {
        self.transport.set_closed(segment, closed)?;
        self.refresh_administrative_markets();
        Ok(())
    }

    pub fn quote_player_travel(&mut self, to: &str, modes: ModeSet) -> io::Result<Plan> {
        if !self.player_alive() { return Err(invalid("人物已无法旅行。")); }
        if self.passenger_in_transit() { return Err(invalid("请在到站后查询新的旅程。")); }
        let from = self.last_station().to_owned();
        self.transport.quote(&from, to, modes, 1, self.clock.snapshot().total_minutes)
    }

    pub fn quote_work_trip(&mut self) -> io::Result<Plan> {
        let workplace = self.employment().ok_or_else(|| invalid("须先取得真实工作合同。"))?.0.place.clone();
        self.quote_player_travel(&workplace, ModeSet::ALL)
    }

    pub fn depart_player(&mut self, plan: Plan) -> io::Result<()> {
        self.check_leisure()?;
        self.start_passenger(plan, Purpose::Personal)
    }

    pub fn can_report_for_work(&self, destination: &str) -> bool {
        self.travel.commute.is_none() && self.check_leisure().is_ok()
            && self.eligible_for_civil_work(&self.player)
            && self.employment().is_some_and(|(job, _, _)| {
                job.place == destination && self.transport.network().routing_node(self.last_station()) != Some(destination)
            })
    }

    /// Move to the contracted workplace and use it as the base for daily attendance.
    pub fn report_for_work(&mut self, plan: Plan) -> io::Result<()> {
        let workplace = &plan.route().to;
        if !self.can_report_for_work(workplace) {
            return Err(invalid("赴任须使用前往本人合同工作地的有效单人报价，且没有已安排的通勤。"));
        }
        let commute = Commute {
            base: workplace.clone(),
            next_departure: next_morning(plan.arrival_minute()),
            return_after: None,
        };
        self.start_passenger(plan, Purpose::Workbound)?;
        self.travel.commute = Some(commute);
        self.travel.notice = "已购票赴任。到达工作地后尝试登记出勤，并安排每日出勤。".into();
        Ok(())
    }

    pub fn stop_player(&mut self) -> io::Result<()> {
        let id = self.travel.passenger.as_ref().ok_or_else(|| invalid("没有已预约的旅程。"))?.id;
        self.transport.stop(id)?;
        self.travel.notice = "将在下一站下车或离船，并退还未使用路段的费用。".into();
        self.settle_passenger()
    }

    pub fn set_commute(&mut self, enabled: bool) -> io::Result<()> {
        if !enabled { self.travel.commute = None; return Ok(()); }
        if self.work.industrial.contains_key(&self.player) { return Err(invalid("已登记工厂班次，不能安排通勤。")); }
        if self.work.dock.contains_key(&self.player) { return Err(invalid("已报名本站卸货，不能安排通勤。")); }
        if !self.player_alive() || self.passenger_in_transit() {
            return Err(invalid("请在车站或城市停留后再设置通勤。"));
        }
        let (job, _, _) = self.employment().ok_or_else(|| invalid("须先取得真实工作合同。"))?;
        let base = self.last_station().to_owned();
        let workplace = job.place.clone();
        let duration = job.hours * MINUTES_PER_HOUR;
        let now = self.clock.snapshot().total_minutes;
        let first = next_morning(now);
        if base != workplace {
            let plan = self.transport.quote(&base, &workplace, ModeSet::ALL, 1, first)?;
            if plan.arrival_minute() > first - first % MINUTES_PER_DAY + MINUTES_PER_DAY - duration {
                return Err(invalid("从本站出发当天来不及完成工作。"));
            }
        }
        self.travel.commute = Some(Commute { base, next_departure: first, return_after: None });
        self.travel.notice = "已安排每日 06:00 从通勤起点出发，到岗后登记。".into();
        Ok(())
    }

    pub(super) fn check_leisure(&self) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        let working = self.work.industrial.contains_key(&self.player) || self.work.dock.contains_key(&self.player) || self.work.booking(&self.player).zip(self.employment())
            .is_some_and(|(start, (job, _, _))| now < start + job.hours * MINUTES_PER_HOUR);
        if self.character_action_busy(&self.player) || !self.player_alive() || self.player_service().is_some() || self.passenger_in_transit() || working || self.player_day.booking.is_some() {
            return Err(invalid("人物在途中、工作中，或已有个人时间安排。"));
        }
        Ok(())
    }

    fn start_passenger(&mut self, plan: Plan, purpose: Purpose) -> io::Result<()> {
        if self.transport.network().routing_node(self.last_station()) != Some(plan.route().from.as_str()) || plan.load_units() != 1 {
            return Err(invalid("出发地或乘客人数与报价不符，请重新查询。"));
        }
        let amount = plan.fare_centimes();
        let id = self.transport.reserve(plan)?;
        if let Err(error) = self.pay_transport(amount, id) {
            self.transport.finish(id);
            return Err(error);
        }
        self.travel.passenger = Some(Passenger { id, purpose, legacy: false });
        self.travel.notice = format!("已支付 {amount} 生丁并预留运力。");
        Ok(())
    }

    pub(super) fn pay_transport(&mut self, amount: i64, id: u64) -> io::Result<()> {
        self.pay_passage(&self.player.clone(), amount, id)
    }

    pub(super) fn pay_passage(&mut self, person: &str, amount: i64, id: u64) -> io::Result<()> {
        let payer = self.ledger.default_account(person).ok_or_else(|| invalid("人物账户缺失。"))?.account_id.to_owned();
        self.ledger.transfer(&format!("transport:fare:{id}"), &payer, TRANSPORT_ACCOUNT, amount,
            self.clock.snapshot().total_minutes, "transport_fare", &format!("transport:{id}"))
    }

    pub(super) fn refund_transport(&mut self, amount: i64, id: u64) -> io::Result<()> {
        self.refund_passage(&self.player.clone(), amount, id)
    }

    pub(super) fn refund_passage(&mut self, person: &str, amount: i64, id: u64) -> io::Result<()> {
        if amount == 0 { return Ok(()); }
        let payer = self.ledger.default_account(person).ok_or_else(|| invalid("人物账户缺失。"))?.account_id.to_owned();
        self.finance.trade_ledger(&mut self.ledger)?.transfer(&format!("transport:refund:{id}"), TRANSPORT_ACCOUNT, &payer, amount,
            self.clock.snapshot().total_minutes, "transport_refund", &format!("transport:{id}"))
    }

    pub(super) fn settle_passenger(&mut self) -> io::Result<()> {
        let Some(passenger) = self.travel.passenger.as_ref() else { return Ok(()); };
        let (id, purpose) = (passenger.id, passenger.purpose);
        self.travel.place = self.transport.location(id).map(str::to_owned);
        if self.transport.held(id).is_some() {
            let amount = if passenger.legacy { 0 } else { self.transport.unused_fare(id).expect("held ticket has a remaining fare") };
            self.refund_transport(amount, id)?;
            self.transport.finish(id);
            self.travel.passenger = None;
            self.arrive_career_visit(id, false);
            self.travel.notice = format!("行程在本站停止，已退还 {amount} 生丁。现在可重新查询路线。");
            if purpose == Purpose::Workbound && self.travel.commute.as_ref().is_some_and(|commute| {
                self.employment().is_some_and(|(job, _, _)| commute.base == job.place)
            }) {
                self.travel.commute = None;
                self.travel.notice.push_str(" 已取消本次赴任及每日出勤。");
            }
        } else if self.transport.completed(id).is_some() {
            if !passenger.legacy && purpose==Purpose::Personal{self.register_guest_author(id);self.carry_reel(id);}
            self.transport.finish(id);
            self.travel.passenger = None;
            self.travel.notice = "已抵达。".into();
            self.arrive_career_visit(id, true);
            if purpose == Purpose::Workbound && self.travel.commute.is_some() {
                self.attend_commute();
            }
        }
        if self.travel.passenger.is_none() {
            if let Some(place) = self.travel.place.clone() { self.register_arrival_organizations(&place)?; }
        }
        Ok(())
    }

    pub(super) fn settle_named_passengers(&mut self) -> io::Result<()> {
        for (person, ticket) in &self.travel.named {
            if let Some(station) = self.transport.location(ticket.id) {
                let initial = self.runtime_people.get(person).map(|row| &row.origin)
                    .or_else(|| self.sources.people.get(person));
                if initial.is_some_and(|row| row.place_id == station) {
                    self.travel.stations.remove(person);
                } else if self.travel.stations.get(person).map(String::as_str) != Some(station) {
                    self.travel.stations.insert(person.clone(), station.to_owned());
                }
            }
        }
        let finished: Vec<_> = self.travel.named.iter().filter_map(|(person, ticket)| {
            let completed = self.transport.completed(ticket.id).or_else(|| self.transport.held(ticket.id))?;
            let refund = if ticket.legacy { 0 } else { self.transport.unused_fare(ticket.id).unwrap_or(0) };
            Some((person.clone(), ticket.id, completed.to_owned(), refund))
        }).collect();
        for (person, id, station, refund) in finished {
            self.refund_passage(&person, refund, id)?;
            self.transport.finish(id);
            self.travel.named.remove(&person);
            self.travel.stations.insert(person, station.clone());
            self.register_arrival_organizations(&station)?;
        }
        Ok(())
    }

    pub(super) fn next_travel_event(&self) -> Option<i64> {
        let next = self.transport.next_event();
        let commute = self.travel.commute.as_ref();
        next.into_iter().chain(self.next_boat_minute()).chain(commute.map(|c| c.next_departure)).chain(commute.and_then(|c| c.return_after)).min()
    }

    pub(super) fn advance_commute(&mut self, now: i64) {
        let Some(commute) = self.travel.commute.as_mut() else { return; };
        if commute.return_after == Some(now) {
            commute.return_after = None;
            let base = commute.base.clone();
            if let Err(error) = self.commute_trip(&base, Purpose::Homebound) {
                self.travel.notice = format!("返程未发车：{error}");
            }
        }
        if self.travel.commute.as_ref().is_some_and(|c| c.next_departure == now) {
            let commute = self.travel.commute.as_mut().unwrap();
            commute.next_departure = next_morning(now);
            let base = commute.base.clone();
            if let Err(error) = self.depart_for_work(&base) {
                self.travel.notice = format!("今日未登记出勤：{error}");
            }
        }
    }

    fn depart_for_work(&mut self, base: &str) -> io::Result<()> {
        self.check_leisure()?;
        let (job, _, _) = self.employment().ok_or_else(|| invalid("没有工作合同。"))?;
        let workplace = job.place.clone();
        let duration = job.hours * MINUTES_PER_HOUR;
        if self.last_station() == workplace {
            self.attend_commute();
            return Ok(());
        }
        if self.last_station() != base { return Err(invalid("人物未在通勤起点。")); }
        let now = self.clock.snapshot().total_minutes;
        let plan = self.transport.quote(base, &workplace, ModeSet::ALL, 1, now)?;
        if plan.arrival_minute() + duration > (self.clock.current_day() + 1) * MINUTES_PER_DAY {
            return Err(invalid("当前班次无法及时到岗。"));
        }
        self.start_passenger(plan, Purpose::Workbound)
    }

    fn attend_commute(&mut self) {
        let result = self.book_work();
        match result {
            Ok(()) => {
                let now = self.clock.snapshot().total_minutes;
                let (job, _, _) = self.employment().expect("work booking has a contract");
                let end = now + job.hours * MINUTES_PER_HOUR;
                let work_place = job.place.clone();
                let commute = self.travel.commute.as_mut().expect("attendance is for active commute");
                commute.return_after = (commute.base != work_place).then_some(end);
                self.travel.notice = if commute.return_after.is_some() {
                    "已在工作地登记出勤，工作完成后自动安排返程。"
                } else {
                    "已在工作地登记出勤，班次随当日结束结算。"
                }.into();
            }
            Err(error) => self.travel.notice = format!("今日未登记出勤：{error}"),
        }
    }

    fn commute_trip(&mut self, destination: &str, purpose: Purpose) -> io::Result<()> {
        if destination == self.last_station() { return Ok(()); }
        self.check_leisure()?;
        let from = self.last_station().to_owned();
        let plan = self.transport.quote(&from, destination, ModeSet::ALL, 1, self.clock.snapshot().total_minutes)?;
        self.start_passenger(plan, purpose)
    }

    pub(super) fn validate_travel(&self) -> io::Result<()> {
        if self.travel.flying.iter().any(|id|self.travel.named.contains_key(id) ||
            *id==self.player && (self.travel.passenger.is_some() || self.travel.commute.is_some()) ||
            self.population.unit_for_person(id).is_none()){return Err(invalid("飞行艇乘客另有旅程"));}
        let now = self.clock.snapshot().total_minutes;
        let known_place = |place: &str| self.sources.places().contains_key(place)
            || self.transport.contains_node(place) || self.organization_directory.office_seats.contains_key(place)
            || place.strip_prefix("place:government_seat_")==Some(self.opening_source()) && self.opening_appointment.is_some();
        let valid_ticket = |person: &str, p: &Passenger, station: &str| {
            self.population.unit_for_person(person).is_some() && self.transport.traffic(p.id) == Some(Traffic::Passenger)
                && self.transport.location(p.id).is_some_and(|place| {
                    place == station || self.transport.network().routing_node(station) == Some(place)
                })
                && self.transport.held(p.id).is_none() && self.transport.completed(p.id).is_none()
                && self.transport.plan(p.id).zip(self.ledger.default_account(person)).is_some_and(|(plan, payer)| {
                    if p.legacy {
                        p.purpose == Purpose::Personal && plan.route().legs.len() == 1
                            && plan.first_departure_minute() <= now
                    } else {
                        self.ledger.has_payment(&format!("transport:fare:{}", p.id), payer.account_id, TRANSPORT_ACCOUNT,
                            plan.fare_centimes(), "transport_fare", &format!("transport:{}", p.id))
                    }
                })
        };
        let mut reservations = self.freight_reservation_ids().collect::<BTreeSet<_>>();
        let valid_player = self.travel.passenger.as_ref()
            .is_none_or(|ticket| reservations.insert(ticket.id) && valid_ticket(&self.player, ticket, self.last_station()));
        let valid_named = self.travel.named.iter().all(|(person, ticket)| {
            let former_commuter = || self.ledger.payment_minute(&format!("transport:fare:{}", ticket.id))
                .is_some_and(|minute| self.was_controller_at(person, minute));
            person != &self.player && (ticket.purpose == Purpose::Personal || former_commuter()) && reservations.insert(ticket.id)
                && self.person(person).is_some_and(|row| {
                    let station = self.travel.stations.get(person).map_or(row.place_id.as_str(), String::as_str);
                    valid_ticket(person, ticket, station)
                })
        }) && self.travel.stations.iter().all(|(person, place)| {
            person != &self.player && self.population.unit_for_person(person).is_some() && known_place(place)
        });
        if !known_place(self.last_station()) || !valid_player || !valid_named
            || !self.specie_reservations().all(|id| reservations.insert(id))
            || !self.macro_economy.reservation_ids().all(|id| reservations.insert(id))
            || !self.validate_postal_tickets(&mut reservations)
            || !self.validate_migrations(&mut reservations)
            || !self.transport.reservation_ids().eq(reservations)
            || self.travel.commute.as_ref().is_some_and(|c| !self.player_alive() || self.employment().is_none()
                || !known_place(&c.base) || c.next_departure <= now || c.return_after.is_some_and(|minute| minute <= now))
        {
            return Err(invalid("原生存档中的人物旅程无效。"));
        }
        Ok(())
    }

    pub(super) fn current_final_journey(&self) -> regime::FinalJourney {
        let ticket = self.travel.passenger.as_ref().and_then(|ticket| {
            let plan = self.transport.plan(ticket.id)?;
            Some(regime::ClosedTicket {
                reservation: ticket.id, purpose: ticket.purpose, legacy: ticket.legacy, route: plan.route().clone(),
                departure: plan.departure_minute(), arrival: plan.arrival_minute(),
                fare: if ticket.legacy { 0 } else { plan.fare_centimes() },
            })
        });
        regime::FinalJourney { station: self.last_station().to_owned(), ticket }
    }

    pub(super) fn valid_final_journey(&self, person: &str, minute: i64, journey: &regime::FinalJourney) -> bool {
        let station = journey.station.as_str();
        if !self.sources.places().contains_key(station) && !self.transport.contains_node(station)
            && !self.organization_directory.office_seats.contains_key(station)
            && self.person(person).is_none_or(|origin| origin.place_id != station) { return false; }
        journey.ticket.as_ref().is_none_or(|ticket| {
            let route = &ticket.route;
            let receipt = format!("transport:fare:{}", ticket.reservation);
            let booked = self.ledger.payment_minute(&receipt).is_some_and(|paid| paid <= minute)
                && self.ledger.default_account(person).is_some_and(|payer| self.ledger.has_payment(
                &receipt, payer.account_id, TRANSPORT_ACCOUNT,
                ticket.fare, "transport_fare", &format!("transport:{}", ticket.reservation)));
            ticket.reservation > 0 && ticket.departure >= 0 && ticket.arrival >= ticket.departure && !route.legs.is_empty()
                && self.transport.plan(ticket.reservation).is_none()
                && if ticket.legacy { ticket.fare == 0 && ticket.purpose == Purpose::Personal } else { booked }
        })
    }

    pub(super) fn stop_transport_on_death(&mut self, person: &str) {
        let ticket = if person == self.player {
            self.preserve_final_journey();
            self.travel.commute = None;
            self.travel.passenger.take()
        } else {
            self.travel.stations.remove(person);
            self.travel.named.remove(person)
        };
        if let Some(passenger) = ticket {
            self.transport.finish(passenger.id);
        }
    }
}

impl TravelState {
    /// Passenger reservations and station records belong to the traveler.
    pub(super) fn hand_over_player(&mut self, previous: &str, next: &str, previous_alive: bool) {
        if let Some(place) = self.place.take().filter(|_| previous_alive) {
            self.stations.insert(previous.to_owned(), place);
        }
        if let Some(ticket) = self.passenger.take() {
            self.named.insert(previous.to_owned(), ticket);
        }
        self.place = self.stations.remove(next);
        self.passenger = self.named.remove(next);
        self.commute = None;
        self.notice.clear();
    }

    pub(super) fn present_at<'a>(&'a self, person: &str, player: &str, opening: &'a str) -> Option<&'a str> {
        if self.flying.contains(person){return None;}
        if person == player {
            self.passenger.is_none().then(|| self.place.as_deref().unwrap_or(opening))
        } else {
            (!self.named.contains_key(person)).then(|| self.stations.get(person).map_or(opening, String::as_str))
        }
    }

    pub(super) fn disable_commute(&mut self) { self.commute = None; }
}

fn next_morning(now: i64) -> i64 {
    let today = now - now % MINUTES_PER_DAY + 6 * MINUTES_PER_HOUR;
    if today > now { today } else { today + MINUTES_PER_DAY }
}

pub fn mode_set(mode: &str) -> ModeSet {
    match mode {
        "rail" => ModeSet::only(TransportMode::Rail),
        "road" => ModeSet::only(TransportMode::Road),
        "shipping" => ModeSet::only(TransportMode::Shipping).with(TransportMode::PortTransfer).with(TransportMode::Domestic),
        "inland" => ModeSet::only(TransportMode::InlandWaterway).with(TransportMode::PortTransfer).with(TransportMode::Domestic),
        "domestic" => ModeSet::only(TransportMode::Domestic),
        _ => ModeSet::ALL,
    }
}

pub fn mode_name(mode: TransportMode) -> &'static str {
    match mode {
        TransportMode::Rail => "铁路", TransportMode::Road => "道路",
        TransportMode::Shipping => "轮船", TransportMode::PortTransfer => "港口换装",
        TransportMode::InlandWaterway => "内河", TransportMode::Domestic => "国内集散",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARIS: &str = "place:paris";
    const ROUEN: &str = "place:rouen";
    const RAIL: ModeSet = ModeSet::only(TransportMode::Rail);

    #[test]
    fn formal_regime_heir_keeps_its_own_ticket_and_station() {
        let mut travel = TravelState {
            place: Some("place:berlin".into()),
            passenger: Some(Passenger { id: 7, purpose: Purpose::Homebound, legacy: false }),
            stations: [("person:heir".into(), "place:hamburg".into())].into(),
            named: [("person:heir".into(), Passenger { id: 8, purpose: Purpose::Personal, legacy: false })].into(),
            ..Default::default()
        };
        travel.hand_over_player("person:former", "person:heir", true);
        assert_eq!(travel.passenger.as_ref().unwrap().id, 8);
        assert_eq!(travel.named["person:former"].id, 7);
        assert!(travel.named["person:former"].purpose == Purpose::Homebound);
        assert_eq!(travel.place.as_deref(), Some("place:hamburg"));
        assert_eq!(travel.stations["person:former"], "place:berlin");
        assert!(!travel.named.contains_key("person:heir") && !travel.stations.contains_key("person:heir"));
    }

    fn resume(bootstrap: &WorldBootstrap, world: &InitialWorld) -> InitialWorld {
        bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap()
    }

    #[test]
    fn reporting_for_work_survives_travel_save_and_settles_a_shift() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create_with_prologue("country_fra", wwo_character_core::Prologue {
            age: 20,
            family: wwo_character_core::Family::Ordinary,
            education: wwo_character_core::Education::ReadingLessons,
            youth: wwo_character_core::Youth::Labor,
            temperament: wwo_character_core::Temperament::Practice,
        }).unwrap();
        let player = world.player().id.clone();
        let job = "job:opening_paris_workshop";
        world.apply_for_work(job).unwrap();
        let wrong = world.quote_player_travel(ROUEN, RAIL).unwrap();
        assert!(world.report_for_work(wrong.clone()).is_err());
        let visit = wrong.arrival_minute();
        world.depart_player(wrong).unwrap();
        world.advance_migrated_domains(visit, &BTreeMap::new()).unwrap();
        let away = world.character_location(&player).unwrap();
        assert_eq!(away.place, ROUEN);
        assert_ne!(world.residence_unit_at(away.place), world.residence_unit_at(PARIS));
        assert!(!world.can_book_work());

        let plan = world.quote_work_trip().unwrap();
        let arrival = plan.arrival_minute();
        let fee = plan.fare_centimes();
        let cash = world.balance().unwrap().cash;
        world.report_for_work(plan).unwrap();
        assert_eq!(world.balance().unwrap().cash, cash - fee);
        assert!(world.character_location(&player).is_none());
        let mut world = resume(&bootstrap, &world);
        world.advance_migrated_domains(arrival - visit, &BTreeMap::new()).unwrap();
        assert_eq!(world.character_location(&player).unwrap().place, PARIS);
        assert_eq!(world.work.booking(&player), Some(arrival));
        assert!(world.travel_notice().contains("已在工作地登记出勤"));
        let day = arrival / MINUTES_PER_DAY + 1;
        world.advance_migrated_domains(day * MINUTES_PER_DAY - arrival, &BTreeMap::new()).unwrap();
        let world = resume(&bootstrap, &world);
        assert_eq!(world.commute_base(), Some(PARIS));
        assert!(world.completed_firm_work("firm:opening_paris_workshop", day).unwrap()
            .iter().any(|work| work.worker == player));
    }

    #[test]
    fn transport_passenger_and_freight_share_timed_capacity_in_both_directions() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut operations = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
        let limits = operations.service_capacity("rail_paris_rouen", PARIS).unwrap();
        let rider = operations.quote(PARIS, ROUEN, RAIL, limits.seat_limit, 0).unwrap();
        let capacity = limits.cargo_limit;
        let clears = rider.arrival_minute();
        let first = operations.reserve(rider).unwrap();
        let freight = operations.quote_service(ROUEN, PARIS, RAIL, capacity, 0, Traffic::PlayerFreight).unwrap();
        assert_eq!(freight.first_departure_minute(), clears);
        let second = operations.reserve_freight(freight).unwrap();
        assert!(!operations.moving(second));
        operations.advance(clears);
        assert_eq!(operations.completed(first), Some(ROUEN));
        assert!(operations.moving(second));
    }

    #[test]
    fn transport_stop_refund_and_commute_use_work_and_native_save() {
        let bootstrap = WorldBootstrap::load().unwrap();
        // Before official subsistence, this payroll account had no ledger
        // legs. A legacy slot can omit an unused account, not a transfer target.
        let mut world = bootstrap.base_opening("country_fra", None, true).unwrap();
        world.apply_for_work("job:opening_paris_workshop").unwrap();
        let initial_cash = world.balance().unwrap().cash;
        let plan = world.quote_player_travel("place:le_havre", RAIL).unwrap();
        let first = plan.route().legs[0].profile;
        let fare = i64::from(first.cost_units);
        let duration = i64::from(first.travel_minutes);
        world.depart_player(plan).unwrap();
        world.stop_player().unwrap();
        // Earlier French slots had a contract and ticket but no Japanese payroll account.
        let mut slot = world.snapshot();
        let fields = slot["ledger"][1].as_array_mut().unwrap();
        let accounts = &mut fields.iter_mut().find(|field| field[0] == "accounts").unwrap()[1][1];
        let rows = accounts.as_array_mut().unwrap();
        let count = rows.len();
        rows.retain(|row| crate::formal_save::lookup(crate::formal_save::map(row).unwrap(), "owner_id")
            .and_then(serde_json::Value::as_str) != Some("market:legacy_aggregate:empire_of_japan"));
        assert_eq!(rows.len() + 1, count);
        let mut world = bootstrap.restore_native(serde_json::from_value(slot).unwrap()).unwrap();
        world.advance_migrated_domains(duration, &BTreeMap::new()).unwrap();
        assert_eq!(world.player_current_place(), Some(ROUEN));
        assert_eq!(world.player_home(), PARIS);
        assert_eq!(world.balance().unwrap().cash, initial_cash - fare);
        assert!(world.book_work().is_err());
        assert_eq!(world.jobs().count(), 0);
        world.set_commute(true).unwrap();
        let work_at = 360 + duration;
        world.advance_migrated_domains(work_at - duration, &BTreeMap::new()).unwrap();
        assert_eq!(world.player_current_place(), Some(PARIS));
        assert_eq!(world.work.booking(&world.player), Some(work_at));
        let shift_minutes = world.employment().unwrap().0.hours * MINUTES_PER_HOUR;
        world.advance_migrated_domains(shift_minutes + duration, &BTreeMap::new()).unwrap();
        let mut world = resume(&bootstrap, &world);
        assert_eq!(world.player_current_place(), Some(ROUEN));
        assert_eq!(world.balance().unwrap().cash, initial_cash - 3 * fare);
        world.move_player_home().unwrap();
        assert_eq!(resume(&bootstrap, &world).player_home(), ROUEN);
    }

    #[test]
    fn global_population_transport_traveler_keeps_residence_until_registered_move() {
        let bootstrap = WorldBootstrap::load().unwrap();
        // Secure a real vacant Paris job before the world hires other residents,
        // then establish the traveler's London home through normal travel/migration.
        let mut world = bootstrap.create("country_fra").unwrap();
        world.apply_for_work("job:opening_paris_workshop").unwrap();
        let outbound = world.quote_player_travel("place:london", ModeSet::ALL).unwrap();
        let london_arrival = outbound.arrival_minute();
        world.depart_player(outbound).unwrap();
        world.advance_migrated_domains(london_arrival, &BTreeMap::new()).unwrap();
        world.move_player_home().unwrap();
        let player = world.player().id.clone();
        let home = world.player_home().to_owned();
        let plan = world.quote_player_travel(PARIS, ModeSet::ALL).unwrap();
        let visit = plan.arrival_minute();
        world.depart_player(plan).unwrap();
        assert_eq!(world.player_current_place(), None);
        assert_eq!(world.person_home(&player), Some(home.as_str()));
        let mut world = resume(&bootstrap, &world);
        world.advance_migrated_domains(visit - world.clock.snapshot().total_minutes, &BTreeMap::new()).unwrap();
        assert_eq!(world.player_current_place(), Some(PARIS));
        assert_eq!(world.market_unit_for_person(&player), Some("country_fra"));
        assert_eq!(world.population.unit_for_person(&player), Some("uk_ancient_kent_middlesex_surrey"));
        world.consult_local_work(&player).unwrap();
        assert_eq!(world.work.contract(&world.work_opening, &player).unwrap().id,
            "job:opening_paris_workshop");

        let plan = world.quote_player_travel(ROUEN, RAIL).unwrap();
        let arrival = plan.arrival_minute();
        world.depart_player(plan).unwrap();
        world.advance_migrated_domains(arrival - visit, &BTreeMap::new()).unwrap();
        assert!(world.book_work().is_err());
        assert_eq!(world.quote_work_trip().unwrap().route().to, PARIS);
        world.set_commute(true).unwrap();
        let first = world.commute_departure().unwrap();
        world.advance_migrated_domains(first - arrival, &BTreeMap::new()).unwrap();
        let work_arrival = world.travel_plan().unwrap().arrival_minute();
        world.advance_migrated_domains(work_arrival - first, &BTreeMap::new()).unwrap();
        assert_eq!(world.player_current_place(), Some(PARIS));
        assert!(world.employment().unwrap().1);
        let shift = world.employment().unwrap().0.hours * MINUTES_PER_HOUR;
        world.advance_migrated_domains(shift, &BTreeMap::new()).unwrap();
        let return_arrival = world.travel_plan().unwrap().arrival_minute();
        world.advance_migrated_domains(return_arrival - work_arrival - shift, &BTreeMap::new()).unwrap();
        assert_eq!(world.player_current_place(), Some(ROUEN));
        assert_eq!(world.player_home(), home);
        world.move_player_home().unwrap();
        let day = world.clock().current_day() + 1;
        world.advance_migrated_domains(day * MINUTES_PER_DAY - return_arrival, &BTreeMap::new()).unwrap();
        let restored = resume(&bootstrap, &world);
        assert_eq!(restored.player_home(), ROUEN);
        assert_eq!(restored.population.unit_for_person(&player), Some("administrative_region:france_arrondissement_763"));
        assert_eq!(restored.market_unit_for_person(&player), Some("country_fra"));
        assert_eq!(restored.employment().unwrap().0.place, PARIS);
        // Registered residence moves do not rewrite the original citizenship.
        assert_eq!(restored.player().polity_id, "state:country_fra");
        assert!(restored.completed_firm_work("firm:opening_paris_workshop", day).unwrap()
            .iter().any(|work| work.worker == player));
    }

    #[test]
    fn yokohama_port_work_pays_a_visiting_worker_after_a_round_trip_and_restore() {
        const JOB: &str = "job:yokohama_port_handling";
        const PORT: &str = "water:empire_of_japan:yokohama";
        const MARKET: &str = "market:legacy_aggregate:empire_of_japan";
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("qing_empire").unwrap();
        let player = world.player().id.clone();
        let origin = world.player_home().to_owned();
        let city = world.transport().routing_node("place:yokohama").unwrap().to_owned();
        let japan_only = crate::formal_work::WorkOpening::load(|unit, place| {
            (unit == "empire_of_japan").then(|| world.transport().routing_node(place)).flatten().map(str::to_owned)
        }).unwrap();
        assert!(japan_only.entry_job(JOB).is_some());
        assert!(japan_only.entry_job("job:opening_paris_workshop").is_none());
        assert!(world.apply_for_work(JOB).is_err());
        let travel_to = |world: &mut InitialWorld, to: &str| {
            let plan = world.quote_player_travel(to, ModeSet::ALL).unwrap();
            let arrival = plan.arrival_minute();
            world.depart_player(plan).unwrap();
            world.advance_migrated_domains(arrival - world.clock.snapshot().total_minutes, &BTreeMap::new()).unwrap();
        };
        travel_to(&mut world, &city);
        assert!(world.transport_destinations().any(|place| place == PORT));
        assert!(world.apply_for_work(JOB).is_err());
        travel_to(&mut world, PORT);
        let price = world.quote_stock("tea", 100).unwrap().unit_centimes;
        let receipts = world.ledger.market_cash(MARKET);
        world.buy_freight("tea", 100, price).unwrap();
        assert_eq!(world.ledger.market_cash(MARKET), receipts + (price + 9) / 10);
        world.consult_local_work(&player).unwrap();
        assert!(world.jobs().any(|(job, free)| job.id == JOB && free == 2));
        world.apply_for_work(JOB).unwrap();
        travel_to(&mut world, &city);
        assert!(world.book_work().is_err());
        world.set_commute(true).unwrap();
        let start = world.commute_departure().unwrap();
        world.advance_migrated_domains(start - world.clock.snapshot().total_minutes, &BTreeMap::new()).unwrap();
        let arrival = world.travel_plan().unwrap().arrival_minute();
        let mut world = resume(&bootstrap, &world);
        world.advance_migrated_domains(arrival - start, &BTreeMap::new()).unwrap();
        assert_eq!(world.player_current_place(), Some(PORT));
        assert!(world.employment().unwrap().1);
        world.advance_migrated_domains(4 * MINUTES_PER_HOUR, &BTreeMap::new()).unwrap();
        let back = world.travel_plan().unwrap().arrival_minute();
        world.advance_migrated_domains(back - world.clock.snapshot().total_minutes, &BTreeMap::new()).unwrap();
        assert_eq!(world.player_current_place(), Some(city.as_str()));
        let day = world.clock.current_day() + 1;
        let cash_before_wages = world.balance().unwrap().cash;
        world.advance_migrated_domains(day * MINUTES_PER_DAY - back, &BTreeMap::new()).unwrap();
        let restored = resume(&bootstrap, &world);
        let shifts = restored.completed_firm_work(MARKET, day).unwrap();
        let shift = shifts.iter().find(|record| record.worker == player).unwrap();
        assert_eq!((shift.job, shift.hours, shift.accrued_wages, shift.paid_wages, shift.unpaid_wages), (JOB, 4, 24, 24, 0));
        assert_eq!(restored.balance().unwrap().cash, cash_before_wages + 24);
        assert_eq!(restored.player_home(), origin);
        assert_eq!(restored.commute_base(), Some(city.as_str()));
        assert_eq!(restored.employment().unwrap().0.place, PORT);
    }

    #[test]
    fn global_population_transport_admits_each_supported_opening() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut failures = Vec::new();
        let mut reachable_openings = 0;
        let mut reachable_units = BTreeSet::new();
        let mut restored_openings = 0;
        let mut registered_members = 0;
        for polity in bootstrap.opening_people.keys() {
            let world = match bootstrap.create(polity) {
                Ok(world) => world,
                Err(error) => {
                    failures.push(format!("{polity}: {error}"));
                    continue;
                }
            };
            assert!(world.place_coordinates(world.player_home()).is_some());
            assert!(world.macro_economy().markets().contains_key(world.player_market_unit().unwrap()));
            assert_eq!(&world.player().opening_source_id, polity);
            let restored = resume(&bootstrap, &world);
            assert_eq!(restored.population.totals(), world.population.totals(), "{polity}");
            assert_eq!(restored.player().id, world.player().id, "{polity}");
            assert_eq!(restored.player_home(), world.player_home(), "{polity}");
            for org in world.organizations() {
                let before = world.organization_members(&org.id);
                let after = restored.organization_members(&org.id);
                assert_eq!(after.len(), before.len(), "{polity}: {}", org.id);
                for member in before {
                    assert!(after.iter().any(|row| row.person == member.person && row.role == member.role));
                    assert_eq!(restored.current_place(member.person), Some(org.place.as_str()));
                    let pool = restored.residence_unit_at(&org.place).unwrap();
                    assert_eq!(restored.population.unit_for_person(member.person), Some(pool));
                    assert_eq!(restored.market_unit_for_person(member.person), Some(org.unit.as_str()));
                    assert!(restored.ledger.default_account(member.person).is_some());
                    registered_members += 1;
                }
            }
            restored_openings += 1;
            if world.transport().coverage(world.player_home()) == crate::transport::NodeCoverage::Connected {
                reachable_openings += 1;
                reachable_units.insert(world.player_market_unit().unwrap().to_owned());
            }
        }
        println!("formal_openings={} connected_openings={reachable_openings} connected_opening_regions={} restored_openings={restored_openings} organization_members_verified={registered_members}",
            bootstrap.opening_people.len() - failures.len(), reachable_units.len());
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        assert_eq!(restored_openings, bootstrap.opening_people.len());
        assert!(registered_members > 0);
    }

    #[test]
    fn global_population_transport_background_flow_survives_native_slot_and_lands_once() {
        use crate::formal_save::{native_slot_summary, read_native_slot, write_native_slot};
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("cshapes_gw_901").unwrap();
        let source = "administrative_region:france_arrondissement_751";
        let destination = "us_city_new_york_new_york";
        let source_root = "country_fra";
        let destination_root = "united_states_1900";
        let initial_source = world.population().population_total(source).unwrap();
        let initial_destination = world.population().population_total(destination).unwrap();
        let initial_roots = world.population_units().clone();
        let total = |world: &InitialWorld| world.population_units().values()
            .chain(world.population().standalone_totals().values()).sum::<u64>();
        let initial_total = total(&world);
        let members = 3;
        let cohort = world.population().cohorts_in(source)
            .find(|(_, _, count)| *count > u64::from(members)).unwrap().0.clone();
        assert!(!world.macro_economy().markets().contains_key(destination));
        assert_eq!(world.population().resident_pool(destination_root), Some(0));
        assert!(world.dispatch_background_migration(source, destination_root, members, 0).is_err());
        assert!(world.dispatch_background_migration(destination_root, source, members, 0).is_err());
        assert!(world.dispatch_background_migration("ch_canton_zh", destination, members, 0).is_err());
        let origin_node = world.transport().routing_node(world.transport().population_node(source).unwrap()).unwrap();
        let access: Vec<_> = world.transport().segments().filter(|segment| segment.from == origin_node || segment.to == origin_node)
            .map(|segment| segment.id.clone()).collect();
        assert!(!access.is_empty());
        for segment in &access { world.close_transport_segment(segment, true).unwrap(); }
        let blocked = world.dispatch_cohort_migration(source, destination, &cohort, members, 0).unwrap_err();
        println!("blocked_migration {source} -> {destination}: {blocked}");
        assert_eq!(world.population().population_total(source), Some(initial_source));
        for segment in &access { world.close_transport_segment(segment, false).unwrap(); }
        world.fund_test_migration(source,destination,members);
        world.dispatch_cohort_migration(source, destination, &cohort, members, 0).unwrap();
        assert!(world.dispatch_cohort_migration(source, destination, &cohort, members, 0).is_err());
        assert_eq!(world.population().population_total(source), Some(initial_source));
        assert_eq!(world.population().population_total(destination), Some(initial_destination));
        let arrival = world.background_migration(source).unwrap().arrival_minute;
        assert!(arrival > MINUTES_PER_DAY);
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();

        let slot = std::env::temp_dir().join(format!("wwo-global-transport-{}.json", std::process::id()));
        write_native_slot(&slot, &world).unwrap();
        let summary = native_slot_summary(&slot);
        let restored = read_native_slot(&slot, &bootstrap);
        std::fs::remove_file(&slot).unwrap();
        assert_eq!(summary.unwrap().opening, "cshapes_gw_901");
        let mut world = restored.unwrap();
        assert_eq!(world.background_migration(source).unwrap().members, members);
        assert_eq!(world.background_migration(source).unwrap().destination, destination);
        assert_eq!(total(&world), initial_total);
        world.advance_migrated_domains(arrival - MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert!(world.background_migration(source).is_none());
        assert_eq!(world.population().population_total(source), Some(initial_source - u64::from(members)));
        assert_eq!(world.population().population_total(destination), Some(initial_destination + u64::from(members)));
        assert_eq!(world.population_units()[source_root], initial_roots[source_root] - u64::from(members));
        assert_eq!(world.population_units()[destination_root], initial_roots[destination_root] + u64::from(members));
        println!("partition_migration {source} {initial_source} -> {}, {destination} {initial_destination} -> {}, total={initial_total}",
            world.population().population_total(source).unwrap(), world.population().population_total(destination).unwrap());
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.population().population_total(source), Some(initial_source - u64::from(members)));

        let before = 29 * MINUTES_PER_DAY;
        world.advance_migrated_domains(before - world.clock().snapshot().total_minutes, &BTreeMap::new()).unwrap();
        // Weekly hunger reviews may already have dispatched cohorts. Track new
        // monthly batches without assuming the world had no earlier migrations.
        let earlier: std::collections::BTreeSet<_> = world.background_migrations()
            .map(|batch| batch.source.to_owned()).collect();
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let batches = world.background_migrations().count();
        assert!(batches > 0);
        let partition_batches = world.background_migrations().filter(|batch| {
            world.population().parent_unit(batch.source) != Some(batch.source)
                || world.population().parent_unit(batch.destination) != Some(batch.destination)
        }).count();
        assert!(partition_batches > 0);
        assert!(world.background_migrations().any(|batch| !earlier.contains(batch.source)));
        let totals_after_review = world.population_units().clone();
        world.review_background_migration(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        assert_eq!(world.population_units(), &totals_after_review);
        let migration_total = total(&world);
        let first = world.background_migrations().filter(|batch| !earlier.contains(batch.source)
            && !batch.blocked && batch.arrival_minute > 30 * MINUTES_PER_DAY)
            .min_by_key(|batch| batch.arrival_minute).unwrap();
        println!("monthly_migration day=30 batches={batches} partition_batches={partition_batches} first={} -> {} members={} arrival_minute={}",
            first.source, first.destination, first.members, first.arrival_minute);
        let arrived_origin = first.source.to_owned();
        let arrival_minute = first.arrival_minute;
        world.advance_migrated_domains(arrival_minute - 30 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert!(world.background_migration(&arrived_origin).is_none());
        assert_eq!(total(&world), migration_total);
    }

    #[test]
    fn global_population_transport_named_opening_travels_across_north_america() {
        use crate::formal_save::{read_native_slot, write_native_slot};
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("united_states_1900").unwrap();
        let traveler = world.player().id.clone();
        let home = world.player_home().to_owned();
        let destination = world.transport().capital_node("mexican_republic").unwrap().to_owned();
        let plan = world.quote_player_travel(&destination, ModeSet::ALL).unwrap();
        let arrival = plan.arrival_minute();
        let first_stop = plan.route().legs[0].to.clone();
        let first_stop_minute = plan.first_departure_minute() + i64::from(plan.route().legs[0].profile.travel_minutes);
        assert!(arrival > MINUTES_PER_DAY);
        world.depart_player(plan).unwrap();
        world.advance_migrated_domains(first_stop_minute, &BTreeMap::new()).unwrap();
        assert_eq!(world.last_station(), first_stop);
        assert_eq!(world.current_place(&traveler), None);

        let slot = std::env::temp_dir().join(format!("wwo-global-named-travel-{}.json", std::process::id()));
        write_native_slot(&slot, &world).unwrap();
        let restored = read_native_slot(&slot, &bootstrap);
        std::fs::remove_file(&slot).unwrap();
        let mut world = restored.unwrap();
        assert_eq!(world.last_station(), first_stop);
        world.advance_migrated_domains(arrival - first_stop_minute, &BTreeMap::new()).unwrap();
        assert_eq!(world.current_place(&traveler), Some(destination.as_str()));
        assert_eq!(world.market_unit_for_person(&traveler), Some("mexican_republic"));
        assert_eq!(world.person_home(&traveler), Some(home.as_str()));
        assert_eq!(world.population.unit_for_person(&traveler), Some("us_district_of_columbia"));
        assert_eq!(world.residence_unit_at(&destination), Some("mx_distrito_federal"));
        world.move_player_home().unwrap();
        let world = resume(&bootstrap, &world);
        assert_eq!(world.person_home(&traveler), Some(destination.as_str()));
        assert_eq!(world.current_place(&traveler), Some(destination.as_str()));
        assert_eq!(world.population.unit_for_person(&traveler), Some("mx_distrito_federal"));
    }

    #[test]
    fn transport_legacy_native_ticket_arrives_without_new_charge() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let world = bootstrap.create("country_fra").unwrap();
        let player = world.player().id.clone();
        let cash = world.balance().unwrap().cash;
        let rail = "rail_paris_rouen";
        let arrival = world.transport().segment(rail).unwrap().profile.travel_minutes;
        let mut save = world.snapshot();
        save.as_object_mut().unwrap().remove("transport");
        save["travel"] = serde_json::json!({
            "journeys": { player: {
                "route_id": rail, "origin": PARIS, "destination": ROUEN,
                "departure_minute": 0, "arrival_minute": arrival
            }},
            "last_arrivals": {},
            "departures": { rail: { "day": 0, "count": 1 } }
        });
        let restored = bootstrap.restore_native(serde_json::from_value(save).unwrap()).unwrap();
        assert!(restored.passenger_in_transit());
        let mut restored = resume(&bootstrap, &restored);
        restored.advance_migrated_domains(i64::from(arrival), &BTreeMap::new()).unwrap();
        assert_eq!(restored.player_current_place(), Some(ROUEN));
        assert_eq!(restored.balance().unwrap().cash, cash);
    }
}
