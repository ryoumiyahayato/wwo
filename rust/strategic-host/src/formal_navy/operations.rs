use super::*;
use crate::formal_ledger::MAX_AMOUNT;
use crate::transport::operations::Traffic;

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum HarbourDuty {
    Patrol,
    RestrictCommerce,
    EscortCommerce,
    DefendDominion,
}

impl InitialWorld {
    fn fleet_origin_node(&self, id: &str, station: &NavalStation) -> io::Result<(String, u64)> {
        let c = catalogue()?;
        match station {
            NavalStation::Port(p) => {
                let port = c.ports.get(p).ok_or_else(|| naval_reference_error(
                    id, "station", p, "舰队驻港 ID 未登记；无法确定调动起点",
                ).into_io())?;
                Ok((port.transport_node_id.clone(), 0))
            }
            NavalStation::Sea { route_id, .. } => {
                let route = self
                    .transport
                    .network()
                    .segment(route_id)
                    .ok_or_else(|| naval_reference_error(
                        id, "station.route_id", route_id, "舰队所在海路缺少正式交通段；无法确定调动起点",
                    ).into_io())?;
                Ok((
                    route.to.clone(),
                    u64::from(route.profile.travel_minutes) / 2,
                ))
            }
        }
    }
    pub(super) fn fleet_voyage(
        &self,
        id: &str,
        destination: NavalStation,
    ) -> io::Result<FleetVoyage> {
        let f = self.navy.fleets.get(id).ok_or_else(|| naval_reference_error(
            id, "id", id, "待调动舰队 ID 未登记",
        ).into_io())?;
        self.fleet_voyage_from(id, &f.station, destination)
    }

    pub(super) fn fleet_voyage_from(&self, id: &str, station: &NavalStation, destination: NavalStation)
        -> io::Result<FleetVoyage>
    {
        let c = catalogue()?;
        let (from, approach) = self.fleet_origin_node(id, station)?;
        let (targets, extra) = match &destination {
            NavalStation::Port(p) => (
                vec![c
                    .ports
                    .get(p)
                    .ok_or_else(|| invalid("unknown naval port"))?
                    .transport_node_id
                    .clone()],
                None,
            ),
            NavalStation::Sea { route_id, zone } => {
                let r = c
                    .routes
                    .get(route_id)
                    .filter(|r| r.sea_zones.contains(zone))
                    .ok_or_else(|| invalid("route does not cross selected zone"))?;
                if c.zones[zone].open_on.as_str() > "1900-01-01" {
                    return Err(invalid("sea passage is not open at the 1900 start"));
                }
                (
                    vec![
                        c.ports[&r.from_port_id].transport_node_id.clone(),
                        c.ports[&r.to_port_id].transport_node_id.clone(),
                    ],
                    Some(route_id.clone()),
                )
            }
        };
        let mut paths = Vec::new();
        for to in targets {
            if let Ok(r) = self.transport.network().naval_route(&TransportRequest {
                from: from.clone(),
                to,
                allowed_modes: ModeSet::only(TransportMode::Shipping),
                capacity_units: 1,
            }) {
                paths.push(r);
            }
        }
        let r = paths
            .into_iter()
            .min_by_key(|r| r.travel_minutes)
            .ok_or_else(|| invalid("fleet has no navigable sea connection"))?;
        let mut routes: Vec<_> = r.legs.iter().map(|l| l.segment_id.clone()).collect();
        let mut minutes = r.travel_minutes + approach;
        if let Some(edge) = extra {
            if !self.transport.network().availability(&edge).is_some_and(|state|
                state.open && state.capacity_units > 0)
            {
                return Err(invalid("destination has no available sea passage"));
            }
            minutes += u64::from(
                self.transport
                    .network()
                    .segment(&edge)
                    .ok_or_else(|| naval_reference_error(
                        id, "voyage.route_ids", &edge, "目标海路缺少正式交通段；无法计算调动航程",
                    ).into_io())?
                    .profile
                    .travel_minutes,
            ) / 2;
            routes.push(edge);
        }
        if routes.is_empty() {
            if let NavalStation::Sea { route_id, .. } = station {
                routes.push(route_id.clone());
            } else {
                return Err(invalid("fleet is already in this harbour"));
            }
        }
        let voyage=FleetVoyage {
            destination,
            route_ids: routes,
            departure_day: self.clock.current_day(),
            arrival_day: self.clock.current_day() + minutes.div_ceil(1440).max(1) as i64,
        };
        if self.large_hull(id) && !self.capital_passage(&voyage) {
            return Err(invalid("大型舰沿途须有开局同规格战列舰实驻泊位"));
        }
        Ok(voyage)
    }
    pub(super) fn voyage_coal(fleet: &NavalFleet, voyage: &FleetVoyage) -> io::Result<u64> {
        let days = voyage
            .arrival_day
            .checked_sub(voyage.departure_day)
            .filter(|days| *days > 0)
            .and_then(|days| u64::try_from(days).ok())
            .and_then(|days| days.checked_add(1))
            .ok_or_else(|| invalid("invalid fleet passage duration"))?;
        days.checked_mul(fleet.daily_coal_milli())
            .ok_or_else(|| invalid("fleet passage fuel overflow"))
    }

    pub(super) fn check_fleet_voyage_fuel(&self, id: &str, voyage: &FleetVoyage) -> io::Result<()> {
        let fleet = self.navy.fleets.get(id).ok_or_else(|| invalid("unknown fleet"))?;
        if self.large_hull(id) && !self.capital_passage(voyage) {
            return Err(invalid("航程缺少战列舰泊位"));
        }
        if (self.commissioned_cruiser(id) || self.large_hull(id)) && voyage.route_ids.iter().any(|edge|!self.passage_open(&fleet.government,edge)) {
            return Err(invalid("军舰航段不可通行"));
        }
        if fleet.fuel_milli < Self::voyage_coal(fleet, voyage)? {
            return Err(invalid("insufficient coal for ordered passage"));
        }
        Ok(())
    }
    /// Every departure, including docking and amphibious returns, keeps enough
    /// existing coal for the whole passage before changing the fleet's orders.
    /// Daily settlement remains the only place that burns passage fuel.
    pub(super) fn commit_fleet_voyage(
        &mut self,
        id: &str,
        voyage: FleetVoyage,
    ) -> io::Result<()> {
        self.check_fleet_voyage_fuel(id, &voyage)?;
        if self.deck_locked(id){return Err(invalid("转场、吊运或甲板工班尚未结束，暂不能离泊"));}
        self.new_station_pass(id,&voyage);
        self.navy.fleets.get_mut(id).unwrap().voyage = Some(voyage);
        Ok(())
    }
    pub fn deploy_naval_fleet(
        &mut self,
        owner: &str,
        id: &str,
        route_id: &str,
        zone: &str,
    ) -> io::Result<()> {
        self.begin_naval_deployment(owner, id, route_id, zone)?;
        self.navy.convoys.remove(id);
        self.navy.ai_patrols.remove(id);
        self.refresh_naval_access()
    }

    fn begin_naval_deployment(&mut self, owner: &str, id: &str, route_id: &str, zone: &str) -> io::Result<()> {
        if self.commissioned_carrier(id) && !self.carrier_paid(id){return Err(invalid("航母原合约付款争议中"));}
        if self.serial_escort(id){return Err(invalid("须指定实际在途商船护航"));}
        if self.section_aboard(id) {return Err(invalid("运输舰已装运船段，须先交货"));}
        if self.navy.convoys.contains_key(id) && matches!(self.navy.fleets[id].station,NavalStation::Port(_)) {
            return Err(invalid("护航集结中"));
        }
        let f = self
            .navy
            .fleets
            .get(id)
            .filter(|f| {
                f.government == owner
                    && f.voyage.is_none()
                    && !f.repairing
                    && f.embarked_army.is_none()
            })
            .ok_or_else(|| invalid("fleet unavailable or command denied"))?;
        if !self.diplomatic_actor(owner) || f.integrity_bp < 3500 || f.readiness_bp < 2000 {
            return Err(invalid("fleet is not fit for deployment"));
        }
        let voyage = self.fleet_voyage(
            id,
            NavalStation::Sea {
                route_id: route_id.into(),
                zone: zone.into(),
            },
        )?;
        if self.commissioned_carrier(id){
            let back=self.fleet_voyage_from(id,&voyage.destination,NavalStation::Port(f.home_port_id.clone()))?;
            if voyage.route_ids.iter().chain(&back.route_ids).any(|edge|
                !self.passage_open(owner,edge) || self.transport.network().segment(edge).is_none_or(|s|s.prototype_only))
                || f.fuel_milli<Self::voyage_coal(f,&voyage)?.saturating_add(Self::voyage_coal(f,&back)?){
                return Err(invalid("航母须有正式往返航路及全程燃煤"));
            }
        }
        self.commit_fleet_voyage(id, voyage)
    }
    pub fn return_naval_fleet(&mut self, owner: &str, id: &str) -> io::Result<()> {
        let home = self
            .navy
            .fleets
            .get(id)
            .ok_or_else(|| invalid("unknown fleet"))?
            .home_port_id
            .clone();
        self.dock_naval_fleet(owner, id, &home)
    }
    pub fn dock_naval_fleet(&mut self, owner: &str, id: &str, port: &str) -> io::Result<()> {
        let changed = self.begin_naval_docking(owner, id, port)?;
        self.navy.ai_patrols.remove(id);
        if changed { self.refresh_naval_access()?; }
        Ok(())
    }

    fn begin_naval_docking(&mut self, owner: &str, id: &str, port: &str) -> io::Result<bool> {
        if !self.section_destination(id,port) {return Err(invalid("运输舰须前往原合拢船坞"));}
        if self.navy.convoys.contains_key(id) && matches!(self.navy.fleets[id].station,NavalStation::Port(_)) {
            return Err(invalid("护航集结中"));
        }
        let f = self
            .navy
            .fleets
            .get(id)
            .filter(|f| {
                f.government == owner
                    && f.voyage.is_none()
                    && f.embarked_army.is_none()
            })
            .ok_or_else(|| invalid("fleet cannot dock while sailing or carrying an army"))?;
        if !self.diplomatic_actor(owner) || !self.naval_harbour_access(owner, port) {
            return Err(invalid("harbour access denied"));
        }
        if f.station == NavalStation::Port(port.into()) {
            return Ok(false);
        }
        let voyage = self.fleet_voyage(id, NavalStation::Port(port.into()))?;
        self.commit_fleet_voyage(id, voyage)?;
        self.navy.convoys.remove(id);
        self.navy.fleets.get_mut(id).unwrap().blockade_target = None;
        Ok(true)
    }
    /// Buy all inputs only after stock, quotes and treasury can cover the entire job.
    /// Units use the existing commodity catalogue: coal/steel are milli-tonnes.
    pub(in crate::formal_bootstrap) fn naval_purchase(
        &mut self,
        owner: &str,
        port: &str,
        reference: &str,
        goods: &[(&str, i64)],
    ) -> io::Result<bool> {
        let c = catalogue()?;
        let p = c
            .ports
            .get(port)
            .ok_or_else(|| invalid("unknown naval port"))?;
        if !self.naval_harbour_access(owner, port) {
            return Ok(false);
        }
        let unit = self
            .market_unit_at(&p.transport_node_id)
            .unwrap_or(&p.market_unit)
            .to_owned();
        let center = self.stock_center(&unit, &p.transport_node_id);
        let market = self
            .macro_economy
            .markets()
            .get(&unit)
            .ok_or_else(|| invalid("port has no formal market"))?
            .id
            .clone();
        let payer = self.ledger.treasury_account(owner)?;
        let mut orders = Vec::new();
        let mut total = 0i64;
        for &(good, n) in goods {
            if n <= 0 {
                continue;
            }
            let Some(stock) = self.macro_economy.local_good(&center, good) else {
                return Ok(false);
            };
            if stock.inventory * 1000. + 1e-6 < n as f64 {
                return Ok(false);
            }
            let price = self.local_market_quote(&unit, &center, good)?.unit_centimes;
            if price <= 0 || n > (MAX_AMOUNT - 999) / price {
                return Err(invalid("naval purchase exceeds ledger bounds"));
            }
            let cost = (n * price + 999) / 1000;
            total = total
                .checked_add(cost)
                .filter(|n| *n <= MAX_AMOUNT)
                .ok_or_else(|| invalid("naval purchase overflow"))?;
            orders.push((good, self.retail_quote_at(&unit, &center, good, n)?, price));
        }
        if reference.starts_with("repair:fleet:carrier:") || reference.starts_with("coal:fleet:carrier:"){
            let a=self.ledger.default_account(owner).ok_or_else(||invalid("无航母国库账户"))?;
            if self.military_pay_overdue(owner) || !self.public_works_authorized(owner,self.player_directs(owner).then_some(self.player.as_str()))
                || i128::from(total)+i128::from(self.wages.unpaid_for(a.account_id))>i128::from(self.discretionary_cash(owner)){
                return Ok(false);
            }
        }else{self.finance_shortfall(owner, total, self.clock.snapshot().total_minutes, reference, true)?;}
        if self.ledger.default_account(owner).unwrap().available < total {
            return Ok(false);
        }
        self.ledger.ensure_market_seller(&market)?;
        for (good, quote, price) in orders {
            let to = format!("account:market_receipts:{market}");
            let ledger = &mut self.ledger;
            let minute = self.clock.snapshot().total_minutes;
            self.macro_economy
                .sell_existing_stock(&unit, &market, quote, price, |amount| {
                    ledger.transfer(
                        &format!("navy:{reference}:{good}"),
                        &payer,
                        &to,
                        amount,
                        minute,
                        "purchase",
                        reference,
                    )
                })?;
        }
        Ok(true)
    }
    pub fn refuel_naval_fleet(&mut self, owner: &str, id: &str, coal_milli: u64) -> io::Result<()> {
        if self.navy.convoys.contains_key(id) {return Err(invalid("舰队正在护航"));}
        let f = self
            .navy
            .fleets
            .get(id)
            .filter(|f| f.government == owner && f.voyage.is_none())
            .ok_or_else(|| invalid("fleet unavailable"))?;
        let NavalStation::Port(port) = &f.station else {
            return Err(invalid("coaling requires a friendly port"));
        };
        if coal_milli == 0
            || coal_milli > 100_000_000
            || (self.commissioned_cruiser(id) || self.large_hull(id)) && f.fuel_milli+coal_milli>60*f.daily_coal_milli()
            || self.large_hull(id) && !self.capital_port(port)
            || f.fuel_milli + coal_milli > 1_000_000_000_000
        {
            return Err(invalid("invalid coal load"));
        }
        let port = port.clone();
        let reference = format!(
            "coal:{id}:{}:{}",
            self.clock.snapshot().total_minutes,
            f.fuel_milli
        );
        if !self.naval_purchase(owner, &port, &reference, &[("coal", coal_milli as i64)])? {
            return Err(invalid("insufficient treasury or local coal"));
        }
        self.navy.fleets.get_mut(id).unwrap().fuel_milli += coal_milli;
        if !self.serial_escort(id){self.log_naval_bunker(id,&port,&reference,coal_milli);}
        Ok(())
    }
    pub fn build_naval_ships(
        &mut self,
        owner: &str,
        order_id: &str,
        id: &str,
        ships: ShipComposition,
    ) -> io::Result<()> {
        let f = self
            .navy
            .fleets
            .get(id)
            .filter(|f| {
                f.government == owner
                    && f.voyage.is_none()
                    && f.embarked_army.is_none()
            })
            .ok_or_else(|| invalid("fleet unavailable"))?;
        let NavalStation::Port(port) = &f.station else {
            return Err(invalid("shipbuilding requires a dockyard"));
        };
        if ships.carriers!=0 || self.surface_escort(id) || self.large_hull(id) || !self.diplomatic_actor(owner)
            || !catalogue()?.ports[port].dockyard
            || !ships.valid()
            || ships.count() > 1000
            || ships.count() + f.ships.count() > 100_000
            || self.navy.shipyards.contains_key(order_id)
            || self.yard_occupied(port)
            || order_id.is_empty()
            || order_id.len() > 128
            || self
                .navy
                .shipyards
                .values()
                .any(|o| o.port_id == *port && !o.completed)
        {
            return Err(invalid("invalid or occupied dockyard order"));
        }
        let port = port.clone();
        let tonnes = ships.tonnage() as i64;
        self.review_budget_bill(owner, crate::org_core::parliament::Bill::Navy(tonnes as u64))?;
        if !self.naval_purchase(
            owner,
            &port,
            order_id,
            &[
                ("steel", tonnes * 700),
                ("coal", tonnes * 200),
                ("machinery", tonnes * 10),
            ],
        )? {
            return Err(invalid("insufficient shipbuilding funds or material"));
        }
        let days = if ships.battleships > 0 {
            360
        } else if ships.cruisers > 0 {
            180
        } else {
            60
        };
        self.navy.shipyards.insert(
            order_id.into(),
            ShipyardOrder {
                id: order_id.into(),
                fleet: id.into(),
                port_id: port,
                ships,
                completes_day: self.clock.current_day() + days,
                completed: false,
            },
        );
        Ok(())
    }
    pub fn repair_naval_fleet(&mut self, owner: &str, id: &str) -> io::Result<()> {
        if self.deck_locked(id){return Err(invalid("转场、吊运或甲板工班尚未结束，暂不能进坞"));}
        if self.navy.convoys.contains_key(id) {return Err(invalid("舰队正在护航"));}
        let f = self
            .navy
            .fleets
            .get(id)
            .filter(|f| {
                f.government == owner
                    && f.voyage.is_none()
                    && f.embarked_army.is_none()
            })
            .ok_or_else(|| invalid("fleet unavailable"))?;
        let NavalStation::Port(port) = &f.station else {
            return Err(invalid("repair requires a dockyard"));
        };
        if !self.diplomatic_actor(owner)
            || self.large_hull(id) && !self.capital_port(port)
            || !catalogue()?.ports[port].dockyard
            || !self.naval_harbour_access(owner, port)
        {
            return Err(invalid("dockyard access denied"));
        }
        self.navy.fleets.get_mut(id).unwrap().repairing = true;
        Ok(())
    }

    pub(super) fn funded_patrol_coaling(&mut self, owner: &str, id: &str, port: &PortRecord, need: u64)
        -> io::Result<bool>
    {
        let missing = need.saturating_sub(self.navy.fleets[id].fuel_milli);
        if missing == 0 { return Ok(true); }
        if missing > 100_000_000 || need > 1_000_000_000_000 || self.military_pay_overdue(owner) {
            return Ok(false);
        }
        let unit = self.market_unit_at(&port.transport_node_id).unwrap_or(&port.market_unit);
        let Some(market) = self.macro_economy.markets().get(unit) else { return Ok(false) };
        let center = self.stock_center(unit, &port.transport_node_id);
        let Some(stock) = self.macro_economy.local_good(&center, "coal") else { return Ok(false) };
        if !stock.inventory.is_finite() || stock.inventory * 1_000. < missing as f64 { return Ok(false); }
        let Ok(local) = self.local_market_quote(unit, &center, "coal") else { return Ok(false) };
        let Ok(quote) = self.retail_quote_at(unit, &center, "coal", missing as i64) else { return Ok(false) };
        let estimate = (i128::from(missing) * i128::from(local.unit_centimes) + 999) / 1000;
        let due = i128::from(quote.amount_centimes).max(estimate);
        let Some(treasury) = self.ledger.default_account(owner) else { return Ok(false) };
        let payroll = i128::from(self.wages.unpaid_for(treasury.account_id));
        let seller = format!("account:market_receipts:{}", market.id);
        if local.unit_centimes <= 0 || (missing as i64) > (MAX_AMOUNT - 999) / local.unit_centimes
            || due <= 0 || due > i128::from(MAX_AMOUNT)
            || due + payroll > i128::from(self.discretionary_cash(owner))
            || self.ledger.room_for_receipt(&seller).is_some_and(|n| i128::from(n) < due)
        {
            return Ok(false);
        }
        // Same stock deduction, government/seller ledger transfer and onboard
        // fuel as ordinary refuelling. The cash gate cannot draw on reserves.
        self.refuel_naval_fleet(owner, id, missing)?;
        Ok(true)
    }

    fn review_ai_naval_departures(&mut self, day: i64, ids: &[String]) -> io::Result<()> {
        let c = catalogue()?;
        let mut committed: BTreeSet<_> = self.navy.ai_patrols.keys()
            .filter_map(|id| self.navy.fleets.get(id).map(|fleet| fleet.government.clone())).collect();
        for id in ids {
            let f = &self.navy.fleets[id];
            let owner = f.government.clone();
            if self.serial_escort(id){continue;}
            if (self.surface_escort(id) || self.commissioned_dreadnought(id))
                && (self.commissioned_destroyer(id) && self.license_research_stopped(&owner)
                    || self.navy.convoys.contains_key(id) || !self.public_works_authorized(&owner,None)) {continue;}
            let slot = owner.bytes().fold(0u64, |hash, byte|
                hash.wrapping_mul(131).wrapping_add(u64::from(byte))) % 7;
            let routine = day.rem_euclid(7) as u64 == slot;
            let blockaded = self.naval_blockade_pressure(&owner);
            if !routine && !blockaded || committed.contains(&owner) || self.player_directs(&owner) || self.section_aboard(id)
                || f.voyage.is_some() || f.repairing || f.embarked_army.is_some() || f.blockade_target.is_some()
                || f.integrity_bp < 3500 || f.readiness_bp < 2000 || f.ships.combat_power() == 0
            { continue; }
            let NavalStation::Port(port_id) = &f.station else { continue };
            if &f.home_port_id != port_id || self.port_owner(port_id).as_deref() != Some(owner.as_str())
                || !self.naval_harbour_access(&owner, port_id) { continue; }
            let Some(opponent) = self.declared_opponent(&owner).map(str::to_owned) else { continue };
            let Some(port) = c.ports.get(port_id) else { continue };
            let net = self.transport.network();
            let controller = |place: &str| self.administrative_opening.station_district(net, place)
                .and_then(|district| self.jurisdiction_controller(district));
            let mut options = Vec::new();
            // Only an already enforced restriction on our own traffic can
            // trigger relief. No enemy sailing plans or cargo are consulted.
            // The naval graph, unlike merchant routing, permits contesting a
            // blockade. The fleet must still fund the complete round trip.
            if blockaded {
                for route in c.routes.values().filter(|r| !self.naval_segment_open(&owner, &r.id)) {
                    if ![&route.from_port_id, &route.to_port_id].into_iter().any(|p|
                        c.ports.get(p).and_then(|port| self.naval_port_district(port))
                            .and_then(|d| self.dominion_protector(d)) == Some(owner.as_str()))
                    { continue; }
                    for zone in &route.sea_zones {
                        if !self.naval_zone_open(zone) || self.sea_control(&owner, zone) != SeaControl::EnemyControl
                            || self.navy.fleets.values().any(|other| other.government == owner
                                && other.embarked_army.is_none() && other.ships.combat_power() > 0
                                && matches!(other.voyage.as_ref().map_or(&other.station, |v| &v.destination),
                                    NavalStation::Sea { zone: z, .. } if z == zone))
                        { continue; }
                        let Some(blockader) = self.navy.fleets.values().find(|hostile|
                            hostile.blockade_target.as_deref() == Some(owner.as_str())
                            && matches!(&hostile.station, NavalStation::Sea { zone: z, .. } if z == zone)
                            && hostile.effective_power() > 0 && self.naval_war(&owner, &hostile.government))
                        else { continue };
                        options.push((std::cmp::Reverse(HarbourDuty::DefendDominion), route.id.as_str(),
                            zone.as_str(), blockader.government.clone()));
                    }
                }
            }
            // Routine weekly patrols use adjacent services and live traffic.
            for route in c.routes.values().filter(|r| routine && (r.from_port_id == *port_id || r.to_port_id == *port_id)) {
                if self.commissioned_cruiser(id) && (!self.cruiser_lane(&route.id) || !self.passage_open(&owner,&route.id)) {continue;}
                if !self.naval_segment_open(&owner, &route.id) || !net.availability(&route.id)
                    .is_some_and(|access| access.open && access.capacity_units > 0) { continue; }
                let mut own_trade = false;
                let mut opposing_trade = false;
                for leg in self.transport.reserved_legs(&route.id).filter(|leg| leg.moving
                    && matches!(leg.traffic, Traffic::Trade | Traffic::PlayerFreight))
                {
                    let Some(plan) = self.transport.plan(leg.id) else { continue };
                    for party in [controller(plan.naval_origin()), controller(&plan.route().to)].into_iter().flatten() {
                        own_trade |= party == owner;
                        opposing_trade |= party == opponent;
                    }
                }
                let duty = if own_trade && f.ships.escorts > 0 { HarbourDuty::EscortCommerce }
                    else if opposing_trade && !own_trade { HarbourDuty::RestrictCommerce }
                    else { HarbourDuty::Patrol };
                if let Some(zone) = route.sea_zones.iter().find(|zone| self.naval_zone_open(zone)) {
                    options.push((std::cmp::Reverse(duty), route.id.as_str(), zone.as_str(), opponent.clone()));
                }
            }
            options.sort_unstable();
            let chosen = options.into_iter().find_map(|(std::cmp::Reverse(duty), route, zone, opponent)| {
                let station = NavalStation::Sea { route_id: route.into(), zone: zone.into() };
                let outbound = self.fleet_voyage(id, station.clone()).ok()?;
                let home = self.fleet_voyage_from(id, &station, NavalStation::Port(port.id.clone())).ok()?;
                if outbound.route_ids.iter().chain(&home.route_ids).any(|id| !c.routes.contains_key(id)) {
                    return None; // A native voyage must use registered sea-route references.
                }
                let need = Self::voyage_coal(f, &outbound).ok()?.checked_add(Self::voyage_coal(f, &home).ok()?)?
                    .checked_add(f.daily_coal_milli())?;
                if (self.commissioned_cruiser(id) || self.commissioned_dreadnought(id)) && (need>60*f.daily_coal_milli()
                    || outbound.route_ids.iter().chain(&home.route_ids).any(|e|!self.passage_open(&owner,e))) {return None;}
                let return_day = outbound.arrival_day.checked_add(1)?;
                Some((duty, route, zone, opponent, need, return_day))
            });
            let Some((duty, route, zone, opponent, need, return_day)) = chosen else { continue };
            if !self.funded_patrol_coaling(&owner, id, port, need)? { continue; }
            self.begin_naval_deployment(&owner, id, route, zone)?;
            if duty == HarbourDuty::RestrictCommerce {
                // This order does not itself close a lane: the existing
                // physical-access calculation checks arrival and control.
                self.navy.fleets.get_mut(id).unwrap().blockade_target = Some(opponent.clone());
            }
            self.navy.ai_patrols.insert(id.clone(), AiNavalPatrol { opponent, return_day });
            committed.insert(owner);
        }
        Ok(())
    }

    fn review_ai_naval_returns(&mut self, day: i64) -> io::Result<()> {
        let c = catalogue()?;
        let ids: Vec<_> = self.navy.ai_patrols.keys().cloned().collect();
        for id in ids {
            let Some(f) = self.navy.fleets.get(&id) else {
                self.navy.ai_patrols.remove(&id);
                continue;
            };
            let order = &self.navy.ai_patrols[&id];
            let owner = f.government.clone();
            if self.player_directs(&owner) || (f.voyage.is_none() && matches!(f.station, NavalStation::Port(_))) {
                self.navy.ai_patrols.remove(&id);
                continue;
            }
            if day < order.return_day && self.naval_war(&owner, &order.opponent) && f.integrity_bp >= 3500 {
                continue;
            }
            // An in-progress outbound voyage still has to reach its recorded
            // end. If access changed, keep the fleet at sea unless it can pay
            // the fuel for a physical return to an authorized berth.
            self.navy.fleets.get_mut(&id).unwrap().blockade_target = None;
            let f = &self.navy.fleets[&id];
            let NavalStation::Sea { route_id, .. } = &f.station else { continue };
            if f.voyage.is_some() || f.embarked_army.is_some() || !self.diplomatic_actor(&owner) { continue; }
            let endpoints = c.routes.get(route_id).into_iter().flat_map(|r| [&r.from_port_id, &r.to_port_id]);
            let port = std::iter::once(&f.home_port_id).chain(endpoints).find(|port|
                self.naval_harbour_access(&owner, port) && self.fleet_voyage(&id, NavalStation::Port((*port).to_string()))
                    .is_ok_and(|voyage| voyage.route_ids.iter().all(|id| c.routes.contains_key(id))
                        && self.check_fleet_voyage_fuel(&id, &voyage).is_ok())).cloned();
            if let Some(port) = port { self.begin_naval_docking(&owner, &id, &port)?; }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn advance_navy_day(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        if self.navy.last_day == Some(day) {
            return Ok(());
        }
        let ids: Vec<_> = self.navy.fleets.keys().cloned().collect();
        let held=self.advance_fast(day)?;
        for id in &ids {
            if held.contains(id){continue;}
            self.log_naval_departure(id);
            if self.serial_escort(id) {
                let f=&self.navy.fleets[id];
                if matches!(f.station,NavalStation::Port(_)) && f.voyage.is_some() && f.fuel_milli>=f.daily_coal_milli(){
                    self.navy.series_departure(id,day);
                }
            }
            let f = self.navy.fleets.get_mut(id).unwrap();
            if matches!(f.station,NavalStation::Port(_)) && f.voyage.is_some()
                && f.fuel_milli>=f.daily_coal_milli() {
                if let Some(d)=id.strip_prefix("fleet:destroyer:").and_then(|k|self.navy.destroyers.get_mut(k)) {
                    d.service.sailed=Some(day);
                }
                if let Some(c)=id.strip_prefix("fleet:ocean-cruiser:").and_then(|k|self.navy.cruisers.get_mut(k)) {
                    c.service.sailed=Some(day);
                }
                if let Some(c)=id.strip_prefix("fleet:dreadnought:").and_then(|k|self.navy.dreadnoughts.get_mut(k)) {
                    c.service.sailed=Some(day);
                    self.navy.fast.trials.entry(id.clone()).or_insert(day);
                }
                if let Some(c)=id.strip_prefix("fleet:carrier:").and_then(|k|self.navy.carriers.get_mut(k)){
                    c.service.sailed=Some(day);
                }
            }
            if f.voyage.is_some() || matches!(f.station, NavalStation::Sea { .. }) {
                f.fuel_milli = f.fuel_milli.saturating_sub(f.daily_coal_milli());
                if f.fuel_milli == 0 {
                    f.readiness_bp = f.readiness_bp.saturating_sub(500);
                }
            }
            if f.voyage.as_ref().is_some_and(|v| v.arrival_day <= day) {
                // Only the assault procedure can put an army ashore on an
                // enemy coast. Docking and evacuation require current access.
                let f = &self.navy.fleets[id];
                let voyage = f.voyage.as_ref().unwrap();
                let mut station = voyage.destination.clone();
                if let NavalStation::Port(port) = &station {
                    let authorized = if let Some(army) = &f.embarked_army {
                        self.navy.landings.values().any(|l| l.fleet == *id && l.army == *army
                            && (l.status == LandingStatus::Sailing
                                || l.returning && self.landing_return_access(l, port)))
                    } else { self.naval_harbour_access(&f.government, port) };
                    if !authorized {
                        let c = catalogue()?;
                        let leg = voyage.route_ids.last().and_then(|r| c.routes.get(r))
                            .ok_or_else(|| invalid("return voyage lacks a final sea leg"))?;
                        station = NavalStation::Sea {
                            route_id: leg.id.clone(),
                            zone: leg.sea_zones.last().ok_or_else(|| invalid("missing arrival sea zone"))?.clone(),
                        };
                    }
                }
                let f = self.navy.fleets.get_mut(id).unwrap();
                f.voyage = None;
                f.station = station;
                if matches!(f.station, NavalStation::Port(_)) && f.integrity_bp < 7000 {
                    f.repairing = true;
                }
            }
        }
        self.retire_convoys();
        self.dispatch_assembled_convoys(day);
        self.follow_convoys();
        self.record_convoy_service();
        for id in &ids {self.log_naval_station(id);}
        self.review_ai_naval_returns(day)?;
        // Simultaneous damage from snapshots avoids fleet-ID initiative advantages.
        let mut damage = BTreeMap::<String, u16>::new();
        for (i, a) in ids.iter().enumerate() {
            for b in &ids[i + 1..] {
                if self.navy.convoys.contains_key(a) || self.navy.convoys.contains_key(b) {continue;}
                let (fa, fb) = (&self.navy.fleets[a], &self.navy.fleets[b]);
                let (NavalStation::Sea { zone: za, .. }, NavalStation::Sea { zone: zb, .. }) =
                    (&fa.station, &fb.station)
                else {
                    continue;
                };
                let (pa, pb) = (fa.effective_power(), fb.effective_power());
                // A carrier is vulnerable on the same station. Its hull
                // resists damage but contributes neither fire nor control.
                if fa.ships.carriers>0 || fb.ships.carriers>0 {
                    if fa.station!=fb.station || fa.voyage.is_some() || fb.voyage.is_some()
                        || !self.naval_war(&fa.government,&fb.government){continue;}
                    let (target,hull,fire)=if fa.ships.carriers>0{(a,fa,pb)}else{(b,fb,pa)};
                    if fire==0 || hull.integrity_bp==0{continue;}
                    let loss=(fire*1200/(hull.ships.tonnage()/120).max(1)).clamp(100,4000) as u16;
                    let zone=za.clone();
                    let loss=self.cover_loss(target,if target==a{b}else{a},day,loss);
                    let n=damage.entry(target.clone()).or_default();
                    *n=n.saturating_add(loss);
                    self.navy.encounters.push(NavalEncounter{day,zone,fleets:[a.clone(),b.clone()],
                        damage_bp:if target==a{[loss,0]}else{[0,loss]}});
                    self.navy.trim_encounters();
                    continue;
                }
                if za != zb || pa == 0 || pb == 0 || !self.naval_war(&fa.government, &fb.government)
                {
                    continue;
                }
                let da = (pb * 1200 / pa.max(1)).clamp(100, 4000) as u16;
                let db = (pa * 1200 / pb.max(1)).clamp(100, 4000) as u16;
                let zone=za.clone();
                let da=self.capital_salvo(b,a,day,da);
                let db=self.capital_salvo(a,b,day,db);
                let da=self.cruiser_evasion(a,b,day,da);
                let db=self.cruiser_evasion(b,a,day,db);
                *damage.entry(a.clone()).or_default() =
                    damage.get(a).copied().unwrap_or(0).saturating_add(da);
                *damage.entry(b.clone()).or_default() =
                    damage.get(b).copied().unwrap_or(0).saturating_add(db);
                self.navy.encounters.push(NavalEncounter {
                    day,
                    zone,
                    fleets: [a.clone(), b.clone()],
                    damage_bp: [da, db],
                });
                self.navy.trim_encounters();
            }
        }
        for (id, loss) in damage {
            let f = self.navy.fleets.get_mut(&id).unwrap();
            f.integrity_bp = f.integrity_bp.saturating_sub(loss);
            f.readiness_bp = f.readiness_bp.saturating_sub(loss / 4);
        }
        for id in &ids {
            let f = &self.navy.fleets[id];
            let owner = f.government.clone();
            if !self.navy.ai_patrols.contains_key(id) && f.voyage.is_none()
                && f.embarked_army.is_none()
                && matches!(f.station, NavalStation::Sea { .. })
                && (f.integrity_bp < 3500 || f.fuel_milli < f.daily_coal_milli() * 5)
            {
                // Retreat consumes time on the same sea graph; no instant dock repair.
                let _ = self.return_naval_fleet(&owner, id);
            }
            let f = &self.navy.fleets[id];
            if f.repairing && f.voyage.is_none() {
                if let NavalStation::Port(port) = &f.station {
                    let port = port.clone();
                    let gain = (10000 - f.integrity_bp).min(250);
                    let amount = (f.ships.tonnage() * u64::from(gain) / 10).max(1) as i64;
                    if gain > 0
                        && catalogue()?.ports[&port].dockyard
                        && self.naval_purchase(
                            &owner,
                            &port,
                            &format!("repair:{id}:{day}"),
                            &[("steel", amount), ("coal", amount / 2 + 1)],
                        )?
                    {
                        let f = self.navy.fleets.get_mut(id).unwrap();
                        f.integrity_bp += gain;
                    }
                    let f = self.navy.fleets.get_mut(id).unwrap();
                    if f.integrity_bp == 10000 {
                        f.repairing = false;
                    }
                }
            }
            // Harbour training uses a normal day's existing onboard coal. It
            // does not require hull damage, steel or a shipyard repair order.
            let f = &self.navy.fleets[id];
            if f.voyage.is_none()
                && !self.navy.convoys.contains_key(id)
                && f.readiness_bp < 10000
                && f.fuel_milli >= f.daily_coal_milli()
            {
                if let NavalStation::Port(port) = &f.station {
                    if self.naval_harbour_access(&owner, port) {
                        let f = self.navy.fleets.get_mut(id).unwrap();
                        f.fuel_milli -= f.daily_coal_milli();
                        f.readiness_bp = (f.readiness_bp + 250).min(10000);
                    }
                }
            }
        }
        let completed: Vec<_> = self
            .navy
            .shipyards
            .iter()
            .filter(|(_, o)| !o.completed && o.completes_day <= day)
            .map(|(id, _)| id.clone())
            .collect();
        for id in completed {
            if self.navy.series.contains_key(&id) {
                self.deliver_series(&id);
                continue;
            }
            if self.navy.submarines.contains_key(&id) {
                self.deliver_submarine(&id);
                continue;
            }
            if self.navy.destroyers.contains_key(&id) || self.navy.cruisers.contains_key(&id)
                || self.navy.dreadnoughts.contains_key(&id) || self.navy.carriers.contains_key(&id) {
                self.deliver_destroyer(&id);
                continue;
            }
            let o = &self.navy.shipyards[&id];
            let f = &self.navy.fleets[&o.fleet];
            if f.voyage.is_none()
                && f.station == NavalStation::Port(o.port_id.clone())
                && self.naval_harbour_access(&f.government, &o.port_id)
            {
                let (fleet, ships) = (o.fleet.clone(), o.ships.clone());
                self.navy.fleets.get_mut(&fleet).unwrap().ships.add(&ships);
                self.navy.shipyards.get_mut(&id).unwrap().completed = true;
            }
        }
        self.receive_sections(day);
        self.return_groups(day)?;
        self.review_sections(day)?;
        self.review_series(&ids,day)?;
        self.review_destroyers(day,&ids)?;
        self.review_cruisers(day,&ids)?;
        self.review_capital_ships(day,&ids)?;
        self.review_carriers(day,&ids)?;
        self.advance_submarines(day,&ids)?;
        self.review_sonar(day,&ids)?;
        self.review_convoys(&ids)?;
        self.review_ai_naval_departures(day, &ids)?;
        self.plan_fast_coal(day)?;
        self.settle_series_contacts(day);
        self.navy.last_day = Some(day);
        self.refresh_naval_access()?;
        self.advance_landings()?;
        self.arrive_station_passes(day);
        self.trim_archived_landings();
        Ok(())
    }
}

#[cfg(test)]
#[path = "operations_tests.rs"]
mod tests;
