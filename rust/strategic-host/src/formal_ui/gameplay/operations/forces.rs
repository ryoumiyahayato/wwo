use super::*;
use wwo_map_lab::formal_bootstrap::{army::ArmySupply, navy::{LandingStatus, NavalStation}, organization_diplomacy::Conflict};

pub(super) fn draw(list: &mut List, state: &State, map: &World, w: &InitialWorld) {
    tabs(list, state, Panel::Forces, &["陆军军团", "海军舰队", "跨海行动"]);
    match state.tabs[Panel::Forces.index()] {
        1 => navy(list, state, w),
        2 => landings(list, w),
        _ => army(list, state, map, w),
    }
}

fn army(list: &mut List, state: &State, map: &World, w: &InitialWorld) {
    let selected = state.selected[Panel::Forces.index()].as_deref();
    let Some((id, unit)) = selected.and_then(|id| w.armies().get(id).filter(|a| w.player_commands_government(&a.organization)).map(|a| (id, a))) else {
        list.heading("可指挥军团");
        let mut count = 0;
        for (i, (id, unit)) in w.armies().iter().enumerate().filter(|(_, (_, a))| w.player_commands_government(&a.organization)) {
            offer(list, state, format!("军团 {} · {} · {} 人", i + 1, district_name(map, unit.district), unit.strength), "", Request::Select(Panel::Forces, id.clone()), false);
            count += 1;
        }
        if count == 0 { list.note("当前人物没有可指挥的军团"); }
        list.link("显示军事格网", super::super::super::Command::MilitaryGrid);
        return;
    };
    if state.picker == Picker::ArmyDestination {
        list.heading("选择行军目的地");
        button(list, "返回军团", Control::Cancel);
        for place in w.sources().places().values().filter(|p| p.lon_lat.is_some()) {
            let Some(destination) = MilitaryCell::at(place.lon_lat.unwrap(), 5).filter(|c| *c != unit.cell) else { continue; };
            offer(list, state, format!("行军至{}", place_name(w, &place.id)), "", Request::March(id.into(), destination), false);
        }
        return;
    }
    list.heading(format!("{} · {}", org_name(w, &unit.organization), district_name(map, unit.district)));
    if unit.strength > 0 {
        list.tabs(vec![
            ("军团列表".into(), super::super::Control::Operations(Control::Tab(Panel::Forces, 0)), false),
            ("下达行军命令".into(), super::super::Control::Operations(Control::Picker(Picker::ArmyDestination)), false),
            ("复员此军团".into(), offer_control(state, "复员此军团", "复员全部存活官兵并将装备归库。正在交战、被扣留或已登船的部队不能复员。", Request::Demobilize(id.into()), true), false),
        ]);
    } else {
        button(list, "返回军团列表", Control::Tab(Panel::Forces, 0));
        list.disabled("下达行军命令", "此军团已无现役官兵");
    }
    let c = unit.effective_composition();
    list.text(format!("四兵种编制：步 {} · 骑 {} · 炮 {} · 装甲 {}", c.infantry, c.cavalry, c.artillery, c.armor));
    list.note("编制按人员统计；炮兵与装甲数字不是装备辆数。");
    progress(list, format!("士气 {}%", unit.morale), u16::from(unit.morale) * 100);
    progress(list, format!("弹药 {:.1}%", unit.ordnance.ammunition_bp as f32 / 100.), unit.ordnance.ammunition_bp);
    progress(list, format!("军工装备 {:.1}%", unit.ordnance.equipment_bp as f32 / 100.), unit.ordnance.equipment_bp);
    progress(list, format!("维护补给 {:.1}%", unit.ordnance.maintenance_bp as f32 / 100.), unit.ordnance.maintenance_bp);
    list.text(format!("补给：{} · 伤员 {} 人", match unit.supply { ArmySupply::CutOff => "中断", ArmySupply::Connected => "连通", _ => "待更新" }, unit.condition.wounded));
    list.text(format!("最近军需支出 {} 生丁 · {}", unit.ordnance.last_spending, if unit.destination.is_some() { "正在行军" } else { "驻屯" }));
}

fn navy(list: &mut List, state: &State, w: &InitialWorld) {
    let selected = state.selected[Panel::Forces.index()].as_deref();
    let Some((id, fleet)) = selected.and_then(|id| w.naval_fleets().get(id).filter(|f| w.player_commands_government(&f.government)).map(|f| (id, f))) else {
        list.heading("可指挥舰队");
        let mut count = 0;
        for (i, (id, fleet)) in w.naval_fleets().iter().enumerate().filter(|(_, (_, f))| w.player_commands_government(&f.government)) {
            offer(list, state, format!("舰队 {} · 母港{}", i + 1, port_name(w, &fleet.home_port_id)), "", Request::Select(Panel::Forces, id.clone()), false);
            count += 1;
        }
        if count == 0 { list.note("当前人物没有可指挥的舰队"); }
        return;
    };
    match state.picker {
        Picker::Patrol => {
            list.heading("选择巡弋航路与海区");
            button(list, "返回舰队", Control::Cancel);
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
            button(list, "返回舰队", Control::Cancel);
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
            button(list, "返回舰队", Control::Cancel);
            let mut count = 0;
            for (i, (army_id, army)) in w.armies().iter().enumerate().filter(|(_, (_, a))| a.organization == fleet.government && a.strength > 0) {
                offer(list, state, format!("搭载军团 {} · {} 人", i + 1, army.strength), "", Request::LandingArmy(army_id.clone()), false);
                count += 1;
            }
            if count == 0 { list.disabled("搭载军团", "没有同一政府指挥的现役军团"); }
            return;
        }
        Picker::LandingPort => {
            list.heading("选择登陆敌方港口");
            button(list, "返回舰队", Control::Picker(Picker::None));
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
    list.heading(format!("{}舰队 · 母港{}", org_name(w, &fleet.government), port_name(w, &fleet.home_port_id)));
    let ready = fleet.voyage.is_none() && !fleet.repairing && fleet.embarked_army.is_none();
    if ready {
        let mut choices = vec![
            ("舰队列表".into(), super::super::Control::Operations(Control::Tab(Panel::Forces, 1)), false),
            ("选择航路出航".into(), super::super::Control::Operations(Control::Picker(Picker::Patrol)), false),
            ("返回母港".into(), offer_control(state, "返回母港", "", Request::ReturnFleet(id.into()), false), false),
        ];
        if matches!(fleet.station, NavalStation::Port(_)) && fleet.ships.transports > 0 {
            choices.push(("跨海登陆".into(), super::super::Control::Operations(Control::Picker(Picker::LandingArmy)), false));
        }
        list.tabs(choices);
    } else {
        button(list, "返回舰队列表", Control::Tab(Panel::Forces, 1));
        list.disabled("出航与登陆", "舰队正在航行、维修或搭载部队");
    }
    if let Some(target) = &fleet.blockade_target {
        offer(list, state, format!("解除对{}的封锁", org_name(w, target)), "", Request::Blockade(id.into(), None), false);
    } else { button(list, "设定海区／海峡封锁", Control::Picker(Picker::Blockade)); }
    list.text(match &fleet.station { NavalStation::Port(p) => format!("驻港：{}", port_name(w, p)), NavalStation::Sea { zone, .. } => format!("巡弋：{}", sea_name(w, zone)) });
    list.text(format!("战列舰 {} · 巡洋舰 {} · 护航舰 {} · 运输舰 {}", fleet.ships.battleships, fleet.ships.cruisers, fleet.ships.escorts, fleet.ships.transports));
    progress(list, format!("完好度 {:.1}%", fleet.integrity_bp as f32 / 100.), fleet.integrity_bp);
    progress(list, format!("战备度 {:.1}%", fleet.readiness_bp as f32 / 100.), fleet.readiness_bp);
    list.text(format!("燃煤 {:.3} 单位 · 运输容量 {} 人", fleet.fuel_milli as f64 / 1000., fleet.ships.transport_capacity()));
    if let Some(voyage) = &fleet.voyage { list.note(format!("航行中 · 预计 {} 抵达", super::super::pages::instant(voyage.arrival_day * 1440))); }
    if ready && (!matches!(fleet.station, NavalStation::Port(_)) || fleet.ships.transports == 0) {
        list.disabled("跨海登陆", "须驻港且拥有运输舰");
    }
}

fn landings(list: &mut List, w: &InitialWorld) {
    let rows = w.amphibious_landings().values().filter(|r| w.player_commands_government(&r.government));
    let mut count = 0;
    for r in rows {
        list.heading(format!("从{}出发的登陆行动", port_name(w, &r.origin_port_id)));
        list.text(match r.status { LandingStatus::Sailing => "海上航渡", LandingStatus::Assault => "正在登陆作战", LandingStatus::Withdrawing => "撤回海上",
            LandingStatus::Landed => "已建立登陆场", LandingStatus::Repelled => "进攻被击退", LandingStatus::Intercepted => "海上遭到拦截",
            LandingStatus::Captured => "部队被俘", LandingStatus::Interned => "部队被扣留" });
        list.text(format!("人员损失 {} · 运输损失 {} · 剩余补给 {} 人日", r.personnel_losses, r.transport_losses, r.provisions));
        count += 1;
    }
    if count == 0 { list.note("当前没有跨海行动。可在海军舰队页选择驻港运输舰队与军团。"); }
}

fn port_name(w: &InitialWorld, id: &str) -> String {
    let original = w.naval_port_choices().ok().and_then(|mut ports| ports.find(|(key, _, _)| *key == id).map(|(_, name, _)| name)).unwrap_or("");
    names::entity_or("ports", id, original, false)
}
fn sea_name(w: &InitialWorld, id: &str) -> String {
    w.naval_zone_position(id).map(|[lon, lat]| format!("{}纬{:.0}°{}经{:.0}°海区", if lat < 0. { "南" } else { "北" }, lat.abs(), if lon < 0. { "西" } else { "东" }, lon.abs()))
        .unwrap_or_else(|| "登记海区".into())
}
