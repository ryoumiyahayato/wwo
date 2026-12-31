//! Player-facing service and command. A public recruiting desk is not a
//! command grant. Orders retain both actor and unit across confirmation.
use super::*;
use wwo_map_lab::{
    formal_bootstrap::army::{
        ArmyBargain, ArmyComposition, ArmyMandate, ArmyPosture, ArmySupply, StrategicArmy, SupplyPriority,
    },
    formal_negotiation::{BreachLeverage, Decision, NegotiationVerdict},
    formal_service::{DutyCondition, ServiceTarget},
    military_grid::MilitaryCell,
    negotiation_balance::{
        meeting::{Choices, Meeting, Participant},
        Chip, ChipKind, Pan,
    },
    org_core::{DemandKind, Outcome, Side},
};

#[derive(Clone)]
pub(super) struct Action {
    player: String,
    unit: String,
    employer: Option<String>,
    order: Order,
}

#[derive(Clone)]
enum Order {
    Enlist,
    Desert,
    Announce,
    Press(usize),
    Showdown(usize),
    Posture(ArmyPosture),
    Priority(SupplyPriority),
    Formation(ArmyComposition,bool),
    March(MilitaryCell),
    Demobilize,
    ReplacementQuote,
    Reinforce((u64,i64,i64,String,String,Option<String>)),
    Amount(i64),
    Negotiate(ArmyMandate, String),
}

fn serving(w: &InitialWorld, id: &str) -> bool {
    matches!(w.player_service(), Some(ServiceTarget::Strategic(unit)) if unit == id)
}

fn visible(w: &InitialWorld, id: &str) -> bool {
    w.player_commands_army(id) || serving(w, id) || w.army_at_player_station(id)
}

fn employer(w: &InitialWorld, id: &str) -> Option<String> {
    let unit = w.armies().get(id)?;
    let parent = w.military_organization(&unit.organization)?.parent()?;
    Some(parent.as_str().to_owned())
}

fn government_command(w: &InitialWorld, id: &str) -> bool {
    w.armies().get(id).is_some_and(|unit| {
        w.player_commands_government(&unit.government)
            && w.military_organization(&unit.organization)
                .and_then(|o| o.commanded_by())
                .is_some_and(|p| p.as_str() == unit.government)
    })
}

fn available(w: &InitialWorld) -> i64 {
    w.ledger()
        .default_account(actor(w))
        .map_or(0, |account| account.available.max(0))
}

impl Action {
    fn request(w: &InitialWorld, id: &str, order: Order) -> Request {
        Request::Army(Self {
            player: actor(w).into(),
            unit: id.into(),
            employer: employer(w, id),
            order,
        })
    }

    pub(super) fn apply(self, state: &mut State, w: &mut InitialWorld, reduced: bool) -> io::Result<String> {
        let id = self.unit.as_str();
        if actor(w) != self.player
            || state.selected[Panel::Forces.index()].as_deref() != Some(id)
            || !visible(w, id)
            || self.employer != employer(w, id)
        {
            return Err(io::Error::other("人物或军团已变化，请重新选择"));
        }
        let result = match self.order {
            Order::Enlist => {
                w.enlist_player_army(id)?;
                "已入伍，随军行动并按服役日计饷".into()
            }
            Order::Desert => {
                if !serving(w, id) {
                    return Err(io::Error::other("服役单位已变化"));
                }
                let next = w.desert_player_army()?;
                state.selected[Panel::Forces.index()] = Some(next);
                state.army_cash = 0;
                "已脱队，现指挥自己的地下军团。原主将持有逃兵记录。".into()
            }
            Order::Announce => {
                w.announce_army_uprising(id)?;
                "军团已公开，兵牌将在参谋图显影".into()
            }
            Order::Press(slot) => {
                let claim = w.press_army_power(id, slot)?;
                format!("本日资历已登记，权力诉求 {}%", claim.progress.get())
            }
            Order::Showdown(slot) => match w.join_army_showdown(id, slot)? {
                Outcome::Suppression {
                    winner: Side::Challenger,
                } => "挑战方胜出，已接任军团主将",
                Outcome::Suppression { .. } => "挑战未能取得指挥权",
                Outcome::Paralysis => "双方僵持，组织陷入瘫痪",
                Outcome::CivilWar { .. } => "组织已分裂",
            }
            .into(),
            Order::Posture(posture) => {
                let mut directive = w.army_directive(id);
                directive.posture = posture;
                w.issue_player_directive(id, directive)?;
                "军团姿态已更新".into()
            }
            Order::Priority(priority) => {
                let mut directive = w.army_directive(id);
                directive.priority = priority;
                w.issue_player_directive(id, directive)?;
                "补给优先度已更新".into()
            }
            Order::Formation(c,cancel) => {
                if !government_command(w,id){return Err(io::Error::other("军团指挥权已变化"));}
                w.order_player_formation(id,c,cancel)?;
                if cancel {"已撤回编制令".into()} else {"编制令已下达，次日补给前复核".into()}
            }
            Order::March(destination) => {
                w.march_player_army(id, destination)?;
                "行军命令已下达，按世界时钟推进".into()
            }
            Order::ReplacementQuote => {
                if !government_command(w,id){return Err(io::Error::other("军团指挥权已变化"));}
                let quote=w.player_replacement_quote(id)?;
                let (n,fare,kit,from,to,edge)=&quote;
                let route=match edge {
                    None=>format!("常规客运 · {from} 至 {to}。票款 {fare} 分。"),
                    Some(edge)=>format!("临时桥 {edge} · {from} 至 {to}。票款 {fare} 分，桥材 {kit} 分。钢 {} 千克、锯材 {} 千克、机械 1 组。",n*500,n*650),
                };
                state.pending=Some(Offer{title:format!("增援 {n} 人 · 国库合计 {} 分",fare+kit),detail:route,
                    request:Action::request(w,id,Order::Reinforce(quote)),confirm:true});
                "请核对增援报价".into()
            }
            Order::Reinforce(quote) => {
                if !government_command(w,id){return Err(io::Error::other("军团指挥权已变化"));}
                let n=quote.0;
                w.confirm_player_replacements(id,quote)?;
                format!("{n} 名增援已购票，按运输时刻表到队")
            }
            Order::Demobilize => {
                if !government_command(w, id) || serving(w, id) {
                    return Err(io::Error::other("当前军团不可由本人复员"));
                }
                let n = w.demobilize_player_army(id, 10_000)?;
                format!("已复员 {n} 名存活官兵，装备已归库")
            }
            Order::Amount(amount) => {
                state.army_cash = amount.clamp(0, available(w));
                String::new()
            }
            Order::Negotiate(mandate, subject) => {
                let meeting = MilitaryMeeting::new(w, id, mandate, subject, state.army_cash, reduced)?;
                state.military = Some(Box::new(meeting));
                String::new()
            }
        };
        state.picker = Picker::None;
        Ok(result)
    }
}

pub(super) fn draw(list: &mut List, state: &State, map: &World, w: &InitialWorld, grid: bool, en: bool) {
    let selected = state.selected[Panel::Forces.index()].as_deref();
    let Some(id) = selected.filter(|id| visible(w, id) && w.armies().contains_key(*id)) else {
        list.heading(if en { "My armies · Garrison in my 5 km cell" } else { "本人军团 · 驻军限人物所在的 5 公里格" });
        let units = w.armies().iter().filter(|(id, _)| visible(w, id));
        let mut count = 0;
        for (id, unit) in units {
            count += 1;
            let label = if w.player_commands_army(id) {
                if en { "Command" } else { "指挥" }
            } else if serving(w, id) {
                if en { "Service" } else { "服役" }
            } else {
                if en { "Garrison" } else { "驻军" }
            };
            let title = if w
                .military_organization(&unit.organization)
                .is_some_and(|o| o.parent().is_none())
            {
                (if en { "Independent army" } else { "独立军团" }).into()
            } else {
                w.organization_display_name(&unit.government, en)
            };
            offer(
                list,
                state,
                if en { format!("{label} {count} · {} troops · {title}", unit.strength) }
                else { format!("{label} {count} · {} 人 · {title}", unit.strength) },
                "",
                Request::Select(Panel::Forces, id.clone()),
                false,
            );
        }
        if count == 0 {
            list.text(if en { "No army command or service on record." } else { "暂无本人指挥或服役的军团记录。" });
            list.text(if en { "No visible garrison here." } else { "所在地暂无可见驻军。" });
            list.note(if en { "Map selection does not change this area." } else { "驻军查询范围不随地图选格改变。" });
            list.note(if en { "Apply to join a public garrison in this cell." } else { "可向同格的公开驻军申请入伍。" });
        }
        let grid_label = match (en, grid) {
            (true, true) => "Hide military grid",
            (true, false) => "Show military grid",
            (false, true) => "关闭军事格网",
            (false, false) => "显示军事格网",
        };
        list.link(grid_label, super::super::super::Command::MilitaryGrid);
        return;
    };
    let unit = &w.armies()[id];
    let direct = w.player_commands_army(id);
    let request = |order| Action::request(w, id, order);
    if state.picker == Picker::ArmyDestination {
        list.heading(if direct {
            "选择行军目的地"
        } else {
            "选择请调目的地 · 交由签约人议价"
        });
        back(list, Control::Cancel);
        for place in w.sources().places().values() {
            let Some(destination) = place
                .lon_lat
                .and_then(|p| w.military_site_grid(p, 5))
                .filter(|c| *c != unit.cell)
            else {
                continue;
            };
            let name = place_name(w, &place.id);
            let (title, order) = if direct {
                (format!("行军至{name}"), Order::March(destination))
            } else {
                let subject = format!("请调至{name}");
                (
                    subject.clone(),
                    Order::Negotiate(ArmyMandate::March(destination), subject),
                )
            };
            offer(list, state, title, "", request(order), false);
        }
        return;
    }
    let home = district_name(map, unit.district);
    list.heading(format!("征募地 · {home}"));
    back(list, Control::Tab(Panel::Forces, 0));
    if let Some(duty) = w.player_field_duty().filter(|_| serving(w, id)) {
        let status = match duty.condition {
            DutyCondition::Active => {
                if direct {
                    "指挥中"
                } else {
                    "在役"
                }
            }
            DutyCondition::Captured => "被俘",
            DutyCondition::Wounded => "负伤",
        };
        list.text(format!("{status} · 已服役 {} 天", duty.completed_days));
        if duty.condition != DutyCondition::Active {
            return;
        }
    }
    if direct {
        command(list, state, w, id);
    } else {
        service(list, state, w, id);
        if !serving(w, id) {
            return;
        }
    }
    details(list, unit, w);
}

fn command(list: &mut List, state: &State, w: &InitialWorld, id: &str) {
    let request = |order| Action::request(w, id, order);
    let directive = w.army_directive(id);
    if directive.posture == ArmyPosture::Defend {
        list.disabled("下达行军命令", "防守中，须先变更姿态");
    } else {
        button(list, "下达行军命令", Control::Picker(Picker::ArmyDestination));
    }
    list.heading("军团姿态");
    for (posture, label) in [
        (ArmyPosture::Attack, "进攻"),
        (ArmyPosture::Defend, "防守 · 停止行军"),
        (ArmyPosture::Guerrilla, "游击 · 转入地下"),
    ] {
        if posture == directive.posture {
            let name = if posture == ArmyPosture::Guerrilla && w.military_counter_public(&w.armies()[id]) {
                "游击 · 已公开"
            } else {
                label
            };
            list.text(format!("当前 · {name}"));
        } else {
            offer(list, state, label, "", request(Order::Posture(posture)), false);
        }
    }
    if !w.military_counter_public(&w.armies()[id]) {
        offer(
            list,
            state,
            "公开起义",
            "军团将公开行动，并显示在参谋图上。章程公开度和查账权限保持不变。",
            request(Order::Announce),
            true,
        );
    }
    list.heading("补给优先度");
    for (priority, label) in [
        (SupplyPriority::Low, "低"),
        (SupplyPriority::Normal, "普通"),
        (SupplyPriority::High, "高"),
    ] {
        if priority == directive.priority {
            list.text(format!("当前 · {label}"));
        } else {
            offer(
                list,
                state,
                format!("优先度 · {label}"),
                "",
                request(Order::Priority(priority)),
                false,
            );
        }
    }
    if government_command(w,id) {
        let roster=|c:ArmyComposition|format!("步兵 {} · 骑兵 {} · 炮兵 {} · 装甲兵 {}",c.infantry,c.cavalry,c.artillery,c.armor);
        list.heading("兵种编制");
        list.text(roster(w.armies()[id].effective_composition()));
        if let Some(target)=w.pending_formation(id) {
            offer(list,state,format!("撤回次日改编 · {}",roster(target)),"",request(Order::Formation(target,true)),false);
        } else {
            for target in w.player_formations(id) {
                let steel=u128::from(target.artillery)*30+u128::from(target.armor)*200;
                let machinery=u128::from(target.artillery)*2+u128::from(target.armor)*10;
                offer(list,state,format!("改编 · {}",roster(target)),
                    format!("次日复核兵员和指挥权。改编撤销原阵地和工兵分队，重核弹药和维修。编制需钢 {steel} 千克、机械 {machinery} 毫组。缺额按原军需预算和配给补购，未到货仍缺装。"),
                    request(Order::Formation(target,false)),true);
            }
        }
        if let Some(n)=w.player_replacement_need(id) {
            offer(list,state,format!("查询跨区增援费用 · 缺额 {n} 人"),"",request(Order::ReplacementQuote),false);
        }
    }
    if government_command(w, id) && !serving(w, id) {
        offer(
            list,
            state,
            "复员此军团",
            "复员全部存活官兵并将装备归库。正在交战、被扣留或已登船的部队不能复员。",
            request(Order::Demobilize),
            true,
        );
    }
}

fn service(list: &mut List, state: &State, w: &InitialWorld, id: &str) {
    let request = |order| Action::request(w, id, order);
    let duty = w.player_field_duty().filter(|_| serving(w, id));
    if duty.is_none() {
        if w.check_player_enlistment(id).is_ok() {
            offer(
                list,
                state,
                "自愿入伍",
                "以本人身份入伍并随军行动，不再接取原来的工作。",
                request(Order::Enlist),
                true,
            );
        } else {
            list.disabled("自愿入伍", "须满足年龄、工作、行程和驻军状态要求");
        }
    }
    let signer = w.army_signatory(id).filter(|p| *p != actor(w));
    if let Some(peer) = signer.filter(|_| w.military_counter_public(&w.armies()[id])) {
        list.heading("与军团签约人议价");
        list.person(person_name(w, peer), super::super::palette().ivory);
        let cash = available(w);
        let bid = state.army_cash.min(cash);
        list.note(format!(
            "可用 {} · 筹码 {}。放入左盘且成交才会支付。", w.local_currency().amount(cash), w.local_currency().amount(bid)
        ));
        let mut prior = None;
        for delta in [-25_i64, -5, 5, 25] {
            let amount = bid.saturating_add(delta).clamp(0, cash);
            if amount != bid && prior != Some(amount) {
                prior = Some(amount);
                offer(
                    list,
                    state,
                    format!("调整至 {}", w.local_currency().amount(amount)),
                    "",
                    request(Order::Amount(amount)),
                    false,
                );
            }
        }
        button(list, "交涉行军", Control::Picker(Picker::ArmyDestination));
        if let Some(duty) = duty {
            if duty.completed_days > 0 {
                offer(
                    list,
                    state,
                    "交涉接任主将",
                    "",
                    request(Order::Negotiate(
                        ArmyMandate::Appoint,
                        "接任主将 · 任命置于右盘".into(),
                    )),
                    false,
                );
            } else {
                list.disabled("交涉接任主将", "须先完成一日服役");
            }
        }
    } else {
        list.note("没有可公开交涉的签约人");
    }
    let Some(duty) = duty else { return };
    for (slot, demand) in w.army_power_claims(id) {
        if demand.is_some_and(|d| d.kind != DemandKind::Power) {
            list.note("当前派系已有其他诉求");
            continue;
        }
        let percent = demand.map_or(0, |d| d.progress.get());
        list.text(format!("上级派系 {} · 权力诉求 {percent}%", slot + 1));
        if percent == 100 && duty.last_claim_day.is_some() {
            offer(
                list,
                state,
                "参与权力对决",
                "依组织的实际站队结算，不能保证取得指挥权。",
                request(Order::Showdown(slot)),
                true,
            );
        } else if duty.completed_days > 0
            && duty.through_day == w.clock().current_day()
            && duty.last_claim_day != Some(duty.through_day)
        {
            offer(
                list,
                state,
                "支持此派系",
                "使用本日服役资历，今日不能再次支持。",
                request(Order::Press(slot)),
                true,
            );
        } else {
            list.note("完成下一日服役后可支持");
        }
    }
    if signer.is_some() {
        offer(
            list,
            state,
            "脱队组建地下军团",
            "仅本人脱队，不携走原军团的钱款、装备或其他官兵。原主将将掌握逃兵记录。",
            request(Order::Desert),
            true,
        );
    }
}

fn details(list: &mut List, unit: &StrategicArmy, w: &InitialWorld) {
    let c = unit.effective_composition();
    list.text(format!(
        "四兵种编制：步 {} · 骑 {} · 炮 {} · 装甲 {}",
        c.infantry, c.cavalry, c.artillery, c.armor
    ));
    list.note("编制按人员统计；炮兵与装甲数字不是装备辆数。");
    progress(
        list,
        format!("士气 {}%", unit.morale),
        u16::from(unit.morale) * 100,
    );
    progress(
        list,
        format!("弹药 {:.1}%", unit.ordnance.ammunition_bp as f32 / 100.),
        unit.ordnance.ammunition_bp,
    );
    progress(
        list,
        format!("军工装备 {:.1}%", unit.ordnance.equipment_bp as f32 / 100.),
        unit.ordnance.equipment_bp,
    );
    progress(
        list,
        format!("维护补给 {:.1}%", unit.ordnance.maintenance_bp as f32 / 100.),
        unit.ordnance.maintenance_bp,
    );
    list.text(format!(
        "补给：{} · 伤员 {} 人",
        match unit.supply {
            ArmySupply::CutOff => "中断",
            ArmySupply::Connected => "连通",
            _ => "待更新",
        },
        unit.condition.wounded
    ));
    list.text(format!(
        "最近军需支出 {} · {}",
        w.organization_currency(&unit.government).amount(unit.ordnance.last_spending),
        if unit.destination.is_some() {
            "正在行军"
        } else {
            "驻屯"
        }
    ));
}

/// A transient session on the existing four-pan-choice editor. The government
/// treaty form is deliberately not used to dispatch personal agreements.
pub(crate) struct MilitaryMeeting {
    pub(crate) editor: Meeting,
    player: String,
    peer: String,
    unit: String,
    terms: ArmyBargain,
    proof: Option<BreachLeverage>,
    scores: [Option<i64>; 4],
}

fn new_deal(w: &InitialWorld) -> io::Result<u64> {
    let mut id = u64::try_from(w.clock().snapshot().total_minutes)
        .unwrap_or(0)
        .max(1);
    while w.negotiation_agreement(id).is_some() || w.negotiation_promise(id).is_some() {
        id = id
            .checked_add(1)
            .ok_or_else(|| io::Error::other("谈判编号已用完"))?;
    }
    Ok(id)
}

fn scores(verdict: &NegotiationVerdict) -> [Option<i64>; 4] {
    let mut items = [None; 4];
    for item in &verdict.items {
        if item.blocked_by.is_none() {
            items[item.kind.index()] = Some(item.points);
        }
    }
    items
}

fn selected_terms(
    mut terms: ArmyBargain,
    scores: &[Option<i64>; 4],
    choices: Choices,
) -> Result<(ArmyBargain, i64), &'static str> {
    let mut total = 0_i64;
    for kind in ChipKind::ALL {
        let i = kind.index();
        let Some(pan) = choices[i] else {
            match kind {
                ChipKind::PowerPromissory if terms.mandate == ArmyMandate::Appoint => {
                    return Err("接任主将须把任命放入右盘")
                }
                ChipKind::PowerPromissory => (),
                ChipKind::Material => terms.cash = 0,
                ChipKind::IdeologyResonance => terms.endorse = false,
                ChipKind::LeverageThreat => terms.use_arrears = false,
            }
            continue;
        };
        let points = scores[i].ok_or("所选筹码不可用，请移出")?;
        if pan != if points < 0 { Pan::Right } else { Pan::Left } {
            return Err(if points < 0 {
                "此项为对方代价，须放右盘"
            } else {
                "我方筹码须放左盘"
            });
        }
        total = total.checked_add(points).ok_or("报价过大")?;
    }
    Ok((terms, total))
}

impl MilitaryMeeting {
    fn new(
        w: &InitialWorld,
        id: &str,
        mandate: ArmyMandate,
        subject: String,
        cash: i64,
        reduced: bool,
    ) -> io::Result<Self> {
        let peer = w
            .army_signatory(id)
            .ok_or_else(|| io::Error::other("没有有效签约人"))?;
        let proof = w.soldier_wage_breach(id);
        let mut terms = ArmyBargain {
            deal: new_deal(w)?,
            mandate,
            cash: cash.min(available(w)),
            endorse: true,
            use_arrears: proof.is_some(),
        };
        // Missing written ideology observations disable that chip, never
        // substitute a different ideology. All other validation still applies.
        let (threshold, verdict) = w.preview_army_command(id, terms).or_else(|_| {
            terms.endorse = false;
            w.preview_army_command(id, terms)
        })?;
        let scores = scores(&verdict);
        let chips = ChipKind::ALL.map(|kind| {
            let value = scores[kind.index()];
            let label = match (kind, value) {
                (ChipKind::Material, Some(_)) => format!("左 · {}", w.local_currency().amount(terms.cash)),
                (ChipKind::Material, None) => "未设置现金".into(),
                (ChipKind::PowerPromissory, Some(_)) => "右 · 任命主将".into(),
                (ChipKind::PowerPromissory, None) => "行军不含任命".into(),
                (ChipKind::IdeologyResonance, Some(v)) if v < 0 => "右 · 政见相左".into(),
                (ChipKind::IdeologyResonance, Some(_)) => "左 · 政见支持".into(),
                (ChipKind::IdeologyResonance, None) => "无政见资料".into(),
                (ChipKind::LeverageThreat, Some(_)) => "左 · 欠饷凭据".into(),
                (ChipKind::LeverageThreat, None) => "无欠饷凭据".into(),
            };
            Chip {
                kind,
                label,
                weight: value.unwrap_or(0).unsigned_abs() as f64,
            }
        });
        let people = [
            Participant {
                name: w.character_for_player().name,
                office: "提议人".into(),
                polity: format!(
                    "服役 {} 天",
                    w.player_field_duty().map_or(0, |d| d.completed_days)
                ),
            },
            Participant {
                name: person_name(w, peer),
                office: "军团签约人".into(),
                polity: org_name(w, &w.armies()[id].government),
            },
        ];
        Ok(Self {
            editor: Meeting::new(chips, threshold as f64, people, subject, reduced),
            player: actor(w).to_owned(),
            peer: peer.into(),
            unit: id.into(),
            terms,
            proof,
            scores,
        })
    }

    pub(crate) fn status(&self) -> (bool, &'static str) {
        match selected_terms(self.terms, &self.scores, self.editor.choices()) {
            Ok((_, total)) => (total as f64 >= self.editor.threshold, ""),
            Err(reason) => (false, reason),
        }
    }

    fn submit(&self, w: &mut InitialWorld) -> io::Result<String> {
        let id = self.unit.as_str();
        let (terms, _) =
            selected_terms(self.terms, &self.scores, self.editor.choices()).map_err(io::Error::other)?;
        if self.player != actor(w)
            || !visible(w, id)
            || w.army_signatory(id) != Some(self.peer.as_str())
            || terms.use_arrears && self.proof != w.soldier_wage_breach(id)
        {
            return Err(io::Error::other("人物、签约人或欠饷凭据已变化，请重新交涉"));
        }
        let (threshold, preview) = w.preview_army_command(id, terms)?;
        let current = scores(&preview);
        if threshold as f64 != self.editor.threshold
            || self
                .editor
                .choices()
                .iter()
                .enumerate()
                .any(|(i, pan)| pan.is_some() && current[i] != self.scores[i])
        {
            return Err(io::Error::other("筹码价值或资历已变化，请重新交涉"));
        }
        let verdict = w.negotiate_army_command(id, terms)?;
        Ok(match verdict.decision {
            Decision::Accepted => match terms.mandate {
                ArmyMandate::Appoint => format!("接任主将，已支付 {}", w.local_currency().amount(terms.cash)),
                ArmyMandate::March(_) => format!("行军获准，已支付 {}", w.local_currency().amount(terms.cash)),
            },
            Decision::Counteroffer { additional_points } => {
                format!("对方要求加码 {additional_points} 点，未付款")
            }
            Decision::Rejected => "签约人拒绝，未付款".into(),
            Decision::Blocked(_) => "条件不满足，未付款".into(),
        })
    }
}

impl State {
    pub(crate) fn submit_military(&mut self, w: &mut InitialWorld) -> io::Result<String> {
        let draft = self
            .military
            .as_deref()
            .ok_or_else(|| io::Error::other("军团交涉已关闭"))?;
        if self.selected[Panel::Forces.index()].as_deref() != Some(draft.unit.as_str()) {
            return Err(io::Error::other("军团选择已变化，请重新交涉"));
        }
        let message = draft.submit(w).map_err(|e| io::Error::other(reason(&e)))?;
        self.military = None;
        self.army_cash = 0;
        Ok(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_ui::gameplay::Drawer;

    fn appointment() -> ArmyBargain {
        ArmyBargain {
            deal: 73,
            mandate: ArmyMandate::Appoint,
            cash: 50,
            endorse: true,
            use_arrears: true,
        }
    }

    #[test]
    fn p75_desk_personal_chips_cannot_flip_cost_or_claim_unavailable_evidence() {
        let terms = appointment();
        let scores = [Some(50), Some(-25), Some(-5), None];
        let mut choices = [None; 4];
        choices[ChipKind::Material.index()] = Some(Pan::Left);
        assert!(selected_terms(terms, &scores, choices).is_err());
        choices[ChipKind::PowerPromissory.index()] = Some(Pan::Left);
        assert!(selected_terms(terms, &scores, choices).is_err());
        choices[ChipKind::PowerPromissory.index()] = Some(Pan::Right);
        choices[ChipKind::LeverageThreat.index()] = Some(Pan::Left);
        assert!(selected_terms(terms, &scores, choices).is_err());
        choices[ChipKind::LeverageThreat.index()] = None;
        choices[ChipKind::IdeologyResonance.index()] = Some(Pan::Left);
        assert!(selected_terms(terms, &scores, choices).is_err());
        choices[ChipKind::IdeologyResonance.index()] = Some(Pan::Right);
        let (signed, total) = selected_terms(terms, &scores, choices).unwrap();
        assert_eq!(total, 20);
        assert_eq!(signed.cash, 50);
        assert!(signed.endorse && !signed.use_arrears);
        choices[ChipKind::Material.index()] = None;
        assert_eq!(selected_terms(terms, &scores, choices).unwrap().0.cash, 0);
    }

    #[test]
    fn p75_desk_click_two_pans_then_close_clears_offer() {
        let scores: [Option<i64>; 4] = [Some(50), Some(-25), None, None];
        let chips = ChipKind::ALL.map(|kind| Chip {
            kind,
            label: format!("{kind:?}"),
            weight: scores[kind.index()].unwrap_or(0).unsigned_abs() as f64,
        });
        let mut desk = Desk::default();
        desk.open(Drawer::Forces);
        desk.operations.army_cash = 50;
        desk.operations.military = Some(Box::new(MilitaryMeeting {
            editor: Meeting::new(chips, 12., Default::default(), "接任主将".into(), true),
            player: "actor".into(),
            peer: "signer".into(),
            unit: "army:local".into(),
            terms: appointment(),
            proof: None,
            scores,
        }));
        let draft = desk.operations.military.as_mut().unwrap();
        assert!(!draft.status().0);
        let size = [1280, 720];
        for (kind, side) in [
            (ChipKind::Material, Pan::Left),
            (ChipKind::PowerPromissory, Pan::Right),
        ] {
            let [x, y, w, h] = draft.editor.card_rect(size, side, kind);
            let at = [x + w * 0.5, y + h * 0.5];
            draft.editor.press(size, at);
            assert!(draft.editor.release(size, at).unwrap().is_none());
            assert_eq!(draft.editor.choices()[kind.index()], Some(side));
        }
        assert!(draft.status().0);
        let (active, total) = selected_terms(draft.terms, &scores, draft.editor.choices()).unwrap();
        assert_eq!(total, 25);
        assert!(!active.endorse && !active.use_arrears);
        desk.open(Drawer::Closed);
        assert!(desk.operations.military.is_none());
        assert_eq!(desk.operations.army_cash, 0);
        assert!(desk.proposal.is_none());
    }
}
