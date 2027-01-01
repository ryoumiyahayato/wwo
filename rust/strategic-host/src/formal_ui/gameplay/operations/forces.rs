use super::*;
use wwo_map_lab::formal_bootstrap::{navy::{LandingStatus, NavalStation}, organization_diplomacy::Conflict};

pub(super) fn draw(list: &mut List, state: &State, map: &World, w: &InitialWorld, grid: bool, en: bool) {
    tabs(list, state, Panel::Forces, if en { &["Armies", "Naval fleets", "Amphibious operations"] }
        else { &["陆军军团", "海军舰队", "跨海行动"] });
    match state.tabs[Panel::Forces.index()] {
        1 => navy(list, state, w, en),
        2 => landings(list, w, en),
        _ => super::army::draw(list, state, map, w, grid, en),
    }
}

fn navy(list: &mut List, state: &State, w: &InitialWorld, en: bool) {
    let selected = state.selected[Panel::Forces.index()].as_deref();
    let Some((id, fleet)) = selected.and_then(|id| w.naval_fleets().get(id).filter(|f| w.player_commands_government(&f.government)).map(|f| (id, f))) else {
        list.heading(if en { "Fleets under my command" } else { "可指挥舰队" });
        let mut count = 0;
        for (i, (id, fleet)) in w.naval_fleets().iter().enumerate().filter(|(_, (_, f))| w.player_commands_government(&f.government)) {
            let home = localized_port(w, &fleet.home_port_id, en);
            let label = if en { format!("Fleet {} · Home port {home}", i + 1) }
                else { format!("舰队 {} · 母港 {home}", i + 1) };
            offer(list, state, label, "", Request::Select(Panel::Forces, id.clone()), false);
            count += 1;
        }
        if count == 0 { list.note(if en { "No fleets under this character's command." } else { "当前人物没有可指挥的舰队" }); }
        return;
    };
    match state.picker {
        Picker::Patrol => {
            list.heading("选择巡弋航路与海区");
            back(list, Control::Cancel);
            match w.naval_patrol_choices() {
                Ok(choices) => for (route, zone) in choices.filter(|(_, zone)| w.naval_zone_open(zone)) {
                    let route_name = names::entity("shipping_routes", route, false);
                    offer(list, state, format!("{} · {}", route_name, sea_name(w, zone)), "", Request::Patrol(id.into(), route.into(), zone.into()), false);
                },
                Err(_) => list.note("海军航线资料暂不可用"),
            }
            return;
        }
        Picker::Blockade => {
            list.heading("选择封锁对象");
            back(list, Control::Cancel);
            let mut count = 0;
            for government in w.player_naval_blockade_targets(id) {
                offer(list, state, format!("封锁{}", org_name(w, government)), "封锁只有在舰队已出海、具有有效战力并取得海区控制时才会限制敌方航运。", Request::Blockade(id.into(), Some(government.into())), true);
                count += 1;
            }
            if count == 0 { list.disabled("设定封锁", "没有已经宣战的敌方政府"); }
            return;
        }
        Picker::LandingArmy => {
            list.heading("选择搭载军团");
            back(list, Control::Cancel);
            let mut count = 0;
            for (i, (army_id, army)) in w.armies().iter().enumerate().filter(|(_, (_, a))| a.government == fleet.government && a.strength > 0
                && w.military_organization(&a.organization).and_then(|o| o.parent())
                    .is_some_and(|parent| parent.as_str() == fleet.government)) {
                offer(list, state, format!("搭载军团 {} · {} 人", i + 1, army.strength), "", Request::LandingArmy(army_id.clone()), false);
                count += 1;
            }
            if count == 0 { list.disabled("搭载军团", "没有同一政府指挥的现役军团"); }
            return;
        }
        Picker::LandingPort => {
            list.heading("选择登陆敌方港口");
            back(list, Control::Picker(Picker::None));
            if let (Some(army), NavalStation::Port(origin)) = (&state.landing_army, &fleet.station) {
                if let Ok(ports) = w.naval_port_choices() {
                    let mut count = 0;
                    for (destination, _, _) in ports.filter(|(p, _, _)| *p != origin
                        && w.naval_port_government(p).is_some_and(|owner| w.bilateral_relation(&fleet.government, &owner).is_some_and(|r| r.conflict == Conflict::War))) {
                        offer(list, state, format!("登陆{}", port_name(w, destination)), "搭载军团须先到达当前港口；目标必须属于已宣战敌国。提交时校验运输船、燃煤、真实补给与海路。", Request::Landing { army: army.clone(), fleet: id.into(), origin: origin.clone(), destination: destination.into() }, true);
                        count += 1;
                    }
                    if count == 0 { list.disabled("登陆港口", "没有属于已宣战敌国的登记港口"); }
                }
            } else { list.disabled("跨海登陆", "舰队须先驻港并选择军团"); }
            return;
        }
        _ => (),
    }
    let home = localized_port(w, &fleet.home_port_id, en);
    // Use the same unfiltered ordinal as the visible list above. The
    // selected fleet has already passed the command permission check.
    list.fleet_heading = w.naval_fleets().keys().position(|key|key==id)
        .map(|index|(index+1,home.to_owned()));
    let government = w.organization_display_name(&fleet.government, en);
    list.heading(if en { format!("{government} fleet · Home port {home}") }
        else { format!("{government}舰队 · 母港 {home}") });
    list.text(match &fleet.station {
        NavalStation::Port(p) => format!("{} {}", if en { "In port at" } else { "驻港" }, localized_port(w, p, en)),
        NavalStation::Sea { zone, .. } if en => w.naval_zone_position(zone)
            .map(|[lon, lat]| format!("Patrolling {:.0}°{} {:.0}°{}", lat.abs(), if lat < 0. {"S"} else {"N"},
                lon.abs(), if lon < 0. {"W"} else {"E"}))
            .unwrap_or_else(|| "Patrolling a registered sea zone".into()),
        NavalStation::Sea { zone, .. } => format!("巡弋 {}", sea_name(w, zone)),
    });
    let ships=&fleet.ships;
    if let Some((deck,wing))=w.carrier_capacity(id){
        let loaded=w.planes_aboard(id);
        list.text(if en {format!("Aircraft carrier · {deck} deck spots · {loaded}/{wing} aboard")}
            else {format!("航母 · 甲板 {deck} 位 · 实装 {loaded}/{wing} 架")});
        list.note(if en {"Aircraft purchased separately. No troop lift or surface fire. A documented battleship berth is required."}
            else {"舰载机另购。无运兵位和水面炮火。沿途须有开局战列舰泊位记录。"});
    }
    if let Some((other,port,zone,sailed,days,oil))=w.fast_at_sea(id){
        let port=localized_port(w,port,en);
        let zone=sea_name(w,zone);
        list.text(if en {format!("Fast wing · {other} · {port} → {zone} · {sailed}/{days} days · {oil} kg oil left")}
            else {format!("同航舰 {other} · {port} → {zone} · 已航 {sailed}/{days} 日 · 编队余油 {oil} 公斤")});
    }
    if w.commissioned_dreadnought(id) {
        for (partner,edge,cap,label) in w.fast_options(id) {
            offer(list,state,label,
                if en {"Both ships sail at the lower speed. Each keeps coal for its normal return and two extra days. One paid service per sortie."}
                else {"同向同段，以较慢舰为准。各留常速返航及两日储煤。首班改装，以后每航次另付维护费。次日核工料，缺项失效。"},
                Request::FastWing(id.into(),partner,edge,cap),true);
        }
        let issues=w.capital_issues(id);
        list.text(if en {format!("Dreadnought · 12,000 t · {issues}/4 concentrated salvos")}
            else {format!("无畏舰 · 12000 吨 · 主炮集中齐射余 {issues}/4 次")});
        list.note(if en {"Requires documented opening battleship berths along the route. Depth data are unavailable. At 75% readiness and 50% integrity, one salvo per day adds 20% damage against battleships, capped at 4,000 bp."}
            else {"各港须有开局同规格战列舰实驻记录。无水深数据。战备达75%、完好度达50%时，每日可对战列舰集中齐射一次，本次伤害增加20%，上限4000基点。"});
    }
    if w.commissioned_cruiser(id) {
        list.text(if en {"Ocean cruiser · 4,000 t"} else {"远洋巡洋舰 · 4000 吨"});
        list.note(if en {"At 75% readiness and 50% integrity on ocean lanes, the first lookout per sortie burns 1 t of spare coal to evade 1/8 of incoming damage. A return reserve is required."}
            else {"远洋航段战备达75%、完好度达50%且留足返航煤时，每次出航首次有效侦察耗煤1吨，减免本次来袭损伤的八分之一。"});
        if let Some((day,zone,enemy,avoided))=w.cruiser_contact(id) {
            list.note(if en {format!("Day {day} · {zone} · {enemy} · avoided {avoided} bp of damage")}
                else {format!("第{day}日 · {zone} · 接敌 {enemy} · 避免损伤{avoided}基点")});
        }
        if let Some(ticket)=w.convoy_ticket(id) {
            list.text(if en {format!("Escorting booking {ticket}")}else{format!("护航中 · 订舱号 {ticket}")});
        }
    }
    if w.serial_escort(id) {
        list.text(if en {"Standard escort · 500 t · Convoy only"}else{"批量护航舰 · 500 吨 · 仅护航"});
        if let Some(t)=w.convoy_ticket(id){
            list.text(if en {format!("Escorting booking {t}")}else{format!("护航中 · 订舱号 {t}")});
        }
    }
    if w.commissioned_destroyer(id) {
        list.text(if en {"Destroyer · 500 t"} else {"驱逐舰 · 500 吨"});
        if let Some((tested,contact))=w.sonar_report(id) {
            list.text(match (tested,en) {
                (true,true)=>"Active sonar ready", (true,false)=>"主动声呐可用",
                (false,true)=>"Sonar awaiting harbour trials · 20% readiness and one day of coal",
                (false,false)=>"声呐待驻港试机 · 战备至少两成，另耗一日用煤",
            });
            if let Some((day,ticket))=contact {
                list.note(if en {format!("Last sonar contact on day {day} · booking {ticket}")}
                    else {format!("上次声呐接触在第 {day} 日 · 护航订舱号 {ticket}")});
            }
        }
        if let Some(ticket)=w.convoy_ticket(id) {
            list.text(if en {format!("Escorting booking {ticket}")}else{format!("护航中 · 订舱号 {ticket}")});
        }
    }
    for order in w.naval_shipyard_orders().values().filter(|o|o.fleet==id && !o.completed) {
        let due=order.completes_day;
        list.text(if en {format!("Dockyard · due day {due}")}else{format!("船坞在建 · 第 {due} 日到期")});
    }
    list.text(if en { format!("Battleships {} · Cruisers {} · Escorts {} · Transports {}", ships.battleships, ships.cruisers, ships.escorts, ships.transports) }
        else { format!("战列舰 {} · 巡洋舰 {} · 护航舰 {} · 运输舰 {}", ships.battleships, ships.cruisers, ships.escorts, ships.transports) });
    progress(list, format!("{} {:.1}%", if en {"Integrity"} else {"完好度"}, fleet.integrity_bp as f32 / 100.), fleet.integrity_bp);
    progress(list, format!("{} {:.1}%", if en {"Readiness"} else {"战备度"}, fleet.readiness_bp as f32 / 100.), fleet.readiness_bp);
    let ready = fleet.voyage.is_none() && !fleet.repairing && fleet.embarked_army.is_none()
        && !(w.convoy_ticket(id).is_some() && matches!(fleet.station,NavalStation::Port(_)));
    back(list, Control::Tab(Panel::Forces, 1));
    for (key,port,oil,readiness,route,contact) in w.fleet_submarines(id) {
        let home=localized_port(w,&port,en);
        let ocean=w.ocean_boat(&key);
        let class=match (ocean,en){(true,true)=>"Ocean submarine",(true,false)=>"远洋潜艇",
            (false,true)=>"Coastal submarine",(false,false)=>"近海潜艇"};
        list.text(if en {format!("{class} {key} · {home} · {oil} kg oil · {}% ready",readiness/100)}
            else {format!("{class} {key} · {home} · 船用油 {oil} 千克 · 战备 {}%",readiness/100)});
        if let Some(([lon,lat],state,met))=w.coastal_fix(&key){
            list.note(if en {format!("Lon {lon:.4} · Lat {lat:.4} · Simulated sea state {state}/5")}
                else {format!("经度 {lon:.4} · 纬度 {lat:.4} · 游戏模拟海况 {state}/5")});
            if let Some((at,ticket))=met{
                let time=format!("{} {:02}:{:02}",at/1440,at/60%24,at%60);
                list.note(if en {format!("Contact · day {time} · booking {ticket}")}
                    else {format!("接触 · 日序与时刻 {time} · 订舱号 {ticket}")});
            }
        }
        if let Some((sailed,out,total))=w.ocean_progress(&key){
            list.note(if en {format!("Days sailed {sailed}/{total} · search after {out} sailing days")}
                else {format!("已航行 {sailed}/{total} 日 · 第 {out} 个航行日搜索，航道受阻顺延")});
        }
        if let Some((day,ticket))=contact {
            list.note(if en {format!("Last interception on day {day} · booking {ticket}")}
                else {format!("上次拦截在第 {day} 日 · 商船订舱号 {ticket}")});
        }
        if let Some(edge)=route {
            let line=names::entity("shipping_routes",&edge,en);
            list.note(if en {format!("At sea · {line}")}else{format!("出海中 · {line}")});
        }
        if let Ok(price)=w.player_oil_price(&key) {
            offer(list,state,if en {format!("Fill oil tank · {price} centimes")}else{format!("补满油舱 · {price} 分")},
                if ocean && en {"48 t tank. The game uses crude petroleum for diesel engines. Each drill burns 1 t."}
                else if ocean {"油舱 48 吨。游戏未单列柴油，压燃机使用原油商品。每日训练耗油 1 吨。"}
                else if en {"6 t tank. The game uses crude petroleum for diesel engines. Each drill burns 500 kg."}
                else {"油舱 6 吨。游戏未单列柴油，压燃机使用原油商品。每日训练耗油 500 千克。"},
                Request::BunkerOil(key.clone(),price),true);
        }
        for (edge,_) in w.player_coastal_orders(&key) {
            let line=names::entity("shipping_routes",&edge,en);
            offer(list,state,if en {format!("Coastal patrol · {line}")}else{format!("近岸巡逻 · {line}")},
                if en {"One search off the home port, then return. Requires 50% readiness and 1,500 kg oil including reserve."}
                else {"母港附近搜索一次后返航。战备至少五成，含余量需油 1500 千克。"},
                Request::CoastalPatrol(key.clone(),edge),true);
        }
        for (edge,out,total,burn) in w.player_ocean_routes(&key){
            let line=names::entity("shipping_routes",&edge,en);
            let fast=burn>1000*total;
            let mode=match (fast,en){(true,true)=>"Boost · 1.25×",(true,false)=>"增压 · 日航程1.25倍",
                (false,true)=>"Cruise",(false,false)=>"常速"};
            let service=match (fast,en){(true,true)=>" Service requires 0.009 machinery sets (31.5 kg) and 8 work hours.",
                (true,false)=>"再增压前须另付机械0.009套（31.5公斤）及8工时。",_=>""};
            offer(list,state,if en {format!("Ocean patrol · {mode} · {line} · {total} days")}else{format!("远洋巡逻 · {mode} · {line} · 往返 {total} 日")},
                if en {format!("Search after {out} sailing days. Round trip burns {burn} kg of crude equivalent plus 1 t held in reserve. No contact without passing enemy traffic.{service}")}
                else {format!("航行 {out} 日至搜索点，按游戏原油折算往返耗油 {burn} 千克，另留 1 吨。没有敌方商船经过就没有战果。{service}")},
                Request::OceanPatrol(key.clone(),edge,out,total),true);
        }
    }
    if ready {
        let mut choices = vec![
            ((if en {"Choose a patrol route"} else {"选择航路出航"}).into(), super::super::Control::Operations(Control::Picker(Picker::Patrol)), false),
            ((if en {"Return to home port"} else {"返回母港"}).into(), offer_control(state, "返回母港", "", Request::ReturnFleet(id.into()), false), false),
        ];
        if matches!(fleet.station, NavalStation::Port(_)) && fleet.ships.transports > 0 {
            choices.push(((if en {"Amphibious landing"} else {"跨海登陆"}).into(), super::super::Control::Operations(Control::Picker(Picker::LandingArmy)), false));
        }
        if w.serial_escort(id){choices.remove(0);}
        list.tabs(choices);
        if matches!(fleet.station, NavalStation::Port(_)) {
            if let Ok(price)=w.player_carrier_price(id) {
                offer(list,state,if en {format!("Order aircraft carrier · {price} centimes")} else {format!("订造航母 · {price} 分")},
                    if en {"Game rates · 12,000 t hull, 360 days, 8,400 t steel, 2,400 t coal and 120 machinery sets. No aircraft included. Requires opening battleship berths. Depth data unavailable."}
                    else {"按游戏同类舰核算，12000吨，360日。钢8400吨、煤2400吨、机械120组。空舰交付。沿途须有开局战列舰泊位记录，无水深数据。"},
                    Request::Carrier(id.into(),price),true);
            }
            if let Ok(price)=w.player_dreadnought_price(id) {
                offer(list,state,if en {format!("Order dreadnought · {price} centimes")} else {format!("订造无畏舰 · {price} 分")},
                    if en {"360 days · 8,400 t steel, 2,400 t coal and 120 machinery sets. Fuel, drills and salvos cost extra. All ports require opening battleship records. Depth data are unavailable."}
                    else {"占坞360日。钢8400吨、煤2400吨、机械120组。煤训和齐射用弹另购。沿途须有开局战列舰泊位记录。无水深数据。"},
                    Request::Dreadnought(id.into(),price),true);
            }
            if let Ok(price)=w.player_magazine_price(id) {
                offer(list,state,if en {format!("Load main battery · {price} centimes")} else {format!("主炮装弹 · {price} 分")},
                    if en {"One unit of mixed ammunition equivalent (22 t). Return to a qualified yard after four salvos to reload."}
                    else {"购入一单位混合弹药折算量，共22吨。用完四次齐射后须回合格船坞再装。"},
                    Request::Magazine(id.into(),price),true);
            }
            if let Ok(price)=w.player_cruiser_price(id) {
                offer(list,state,if en {format!("Order ocean cruiser · {price} centimes")}else{format!("订造远洋巡洋舰 · {price} 分")},
                    if en {"180 days · 2,800 t steel, 800 t coal and 40 machinery sets. Bunker and train after delivery. Convoy duty requires escort doctrine."}
                    else {"工期180日。钢2800吨、煤800吨、机械40组。交付后另行补煤训练。集结护航另需掌握商船护航。"},
                    Request::Cruiser(id.into(),price),true);
            }
            if let Ok(price)=w.player_series_price(id){
                offer(list,state,if en {format!("Order two escorts · {price} centimes")}else{format!("订造两艘护航舰 · {price} 分")},
                    if en {"100 days on one slip. 700 t steel, 180 t coal and 9 machinery sets. Each ship buys fuel separately. Convoy only."}
                    else {"同一船台100日。钢700吨、煤180吨、机械9组。第二艘复用首舰工装。两舰分别购煤训练，仅护航。"},
                    Request::EscortSeries(id.into(),price),true);
            }
            if w.can_retire_serial(id){
                offer(list,state,if en {"Retire this escort"}else{"本舰退役"},
                    if en {"Permanent. No refund for the hull or remaining coal. The sister ship keeps its own orders."}
                    else {"永久除籍。舰体与余煤不退款。同批另一艘保留原任务。"},Request::RetireEscort(id.into()),true);
            }
            if let Ok(price)=w.player_destroyer_price(id) {
                offer(list,state,if en {format!("Order destroyer · {price} centimes")}else{format!("订造驱逐舰 · {price} 分")},
                    if en {"60 days · 350 t steel, 100 t coal and 5 machinery sets. Bunker and train after delivery."}
                    else {"工期 60 日。钢 350 吨、煤 100 吨、机械 5 组。交付后另行补煤训练。"},
                    Request::Destroyer(id.into(),price),true);
            }
            if let Ok(price)=w.player_submarine_price(id) {
                offer(list,state,if en {format!("Order coastal submarine · {price} centimes")}else{format!("订造近海潜艇 · {price} 分")},
                    if en {"60 days · 350 t steel, 8 machinery sets and 3 t copper. Buy oil for drills after delivery."}
                    else {"工期 60 日。钢 350 吨、机械 8 组、铜 3 吨。交付后另购船用油训练。"},
                    Request::Submarine(id.into(),price),true);
            }
            if let Ok(price)=w.player_ocean_price(id){
                offer(list,state,if en {format!("Order ocean submarine · {price} centimes")}else{format!("订造远洋潜艇 · {price} 分")},
                    if en {"120 days · 700 t steel, 18 machinery sets and 8 t copper. Radio and larger tanks included. Train to 75% before sailing."}
                    else {"工期 120 日。钢 700 吨、机械 18 组、铜 8 吨。含无线电和远航油舱。战备达七成五后可出航。"},
                    Request::OceanBoat(id.into(),price),true);
            }
            if let Ok(price)=w.player_sonar_price(id) {
                offer(list,state,if en {format!("Fit active sonar · {price} centimes")}else{format!("加装主动声呐 · {price} 分")},
                    if en {"500 kg copper and one machinery set. Harbour trial uses a day of coal. Active search burns a quarter day on an unrestricted escort leg."}
                    else {"铜 500 千克，机械 1 组。驻港试机耗一日煤。航道未减容时，护航主动搜索另耗四分之一日煤。"},
                    Request::Sonar(id.into(),price),true);
            }
            if (w.serial_escort(id) || w.commissioned_destroyer(id) || w.commissioned_cruiser(id) || w.commissioned_dreadnought(id) || w.commissioned_carrier(id)) && fleet.fuel_milli<60*fleet.daily_coal_milli() {
                offer(list,state,if en {"Bunker for 60 days"} else {"补足 60 日用煤"},
                    if en {"Buy local coal with treasury cash. Harbour drills burn one day's supply daily."}
                    else {"按本港现价由国库购买。驻港训练每日消耗一日用煤。"},Request::BunkerDestroyer(id.into()),true);
            }
            for (ticket,edge,slots,day) in w.player_convoys(id) {
                let route=names::entity("shipping_routes",&edge,en);
                offer(list,state,if en {format!("Escort {ticket} · {route} · {slots} slots")}
                    else {format!("护航 {ticket} · {route} · {slots} 货位")},
                    if en {format!("One day to assemble. Rendezvous on day {day}. Blockade still forces return.")}
                    else {format!("集结一日，第 {day} 日会合。只保护本航次，遇封锁仍须返航。")},
                    Request::Convoy(id.into(),ticket,edge),true);
            }
        }
    } else {
        list.disabled(if en {"Sailing and landing"} else {"出航与登陆"},
            if en {"Fleet under way, under repair or carrying troops"} else {"舰队正在航行、维修或搭载部队"});
    }
    if w.serial_escort(id){
        list.note(if en {"May escort a specific booking or return to port. No patrol or blockade."}else{"只可接指定货单护航或返港，不能巡逻或封锁。"});
    } else if w.convoy_ticket(id).is_some() {
        list.note(if en {"Redeploying or returning ends escort duty."}else{"调离或返航将终止护航。"});
    } else if let Some(target) = &fleet.blockade_target {
        offer(list, state, format!("解除对{}的封锁", org_name(w, target)), "", Request::Blockade(id.into(), None), false);
    } else { button(list, if en {"Blockade a sea zone or strait"} else {"设定海区／海峡封锁"}, Control::Picker(Picker::Blockade)); }
    let coal = fleet.fuel_milli as f64 / 1000.;
    let capacity = fleet.ships.transport_capacity();
    list.text(if en { format!("Coal {coal:.3} units · Capacity {capacity} people") }
        else { format!("燃煤 {coal:.3} 单位 · 运输容量 {capacity} 人") });
    if let Some(voyage) = &fleet.voyage {
        let eta = super::super::pages::instant(voyage.arrival_day * 1440);
        list.note(if en { format!("Under way · ETA {eta}") } else { format!("航行中 · 预计 {eta} 抵达") });
    }
    if ready && (!matches!(fleet.station, NavalStation::Port(_)) || fleet.ships.transports == 0) {
        list.disabled(if en {"Amphibious landing"} else {"跨海登陆"},
            if en {"Requires a fleet in port with transports"} else {"须驻港且拥有运输舰"});
    }
}

fn landings(list: &mut List, w: &InitialWorld, en: bool) {
    let rows = w.amphibious_landings().values().filter(|r| w.player_commands_government(&r.government));
    let mut count = 0;
    for r in rows {
        let origin = localized_port(w, &r.origin_port_id, en);
        if en {
            list.heading(format!("Landing operation from {origin}"));
            list.text(match r.status {
                LandingStatus::Sailing => "At sea", LandingStatus::Assault => "Landing assault",
                LandingStatus::Withdrawing => "Withdrawing to sea", LandingStatus::Landed => "Beachhead established",
                LandingStatus::Repelled => "Assault repelled", LandingStatus::Intercepted => "Intercepted at sea",
                LandingStatus::Captured => "Troops captured", LandingStatus::Interned => "Troops interned",
            });
            list.text(format!("Personnel lost {} · Transport losses {} · Supplies left {} person-days",
                r.personnel_losses, r.transport_losses, r.provisions));
        } else {
            list.heading(format!("从{origin}出发的登陆行动"));
            list.text(match r.status { LandingStatus::Sailing => "海上航渡", LandingStatus::Assault => "正在登陆作战", LandingStatus::Withdrawing => "撤回海上",
                LandingStatus::Landed => "已建立登陆场", LandingStatus::Repelled => "进攻被击退", LandingStatus::Intercepted => "海上遭到拦截",
                LandingStatus::Captured => "部队被俘", LandingStatus::Interned => "部队被扣留" });
            list.text(format!("人员损失 {} · 运输损失 {} · 剩余补给 {} 人日", r.personnel_losses, r.transport_losses, r.provisions));
        }
        count += 1;
    }
    if count == 0 { list.note(if en { "No amphibious operations. Select a transport fleet in port and an army under Naval fleets." }
        else { "当前没有跨海行动。可在海军舰队页选择驻港运输舰队与军团。" }); }
}

fn port_name(w: &InitialWorld, id: &str) -> String {
    localized_port(w, id, false)
}
fn localized_port(w: &InitialWorld, id: &str, en: bool) -> String {
    let original = w.naval_port_choices().ok().and_then(|mut ports| ports.find(|(key, _, _)| *key == id).map(|(_, name, _)| name)).unwrap_or("");
    names::entity_or("ports", id, original, en)
}
fn sea_name(w: &InitialWorld, id: &str) -> String {
    w.naval_zone_position(id).map(|[lon, lat]| format!("{}纬{:.0}°{}经{:.0}°海区", if lat < 0. { "南" } else { "北" }, lat.abs(), if lon < 0. { "西" } else { "东" }, lon.abs()))
        .unwrap_or_else(|| "登记海区".into())
}
