use super::*;
use wwo_map_lab::formal_bootstrap::regime::{CentralDecision, GovernmentProposal, HeadOfState, LocalGovernance, PropertySystem};

pub(super) fn draw(list: &mut List, state: &State, map: &World, w: &InitialWorld,
                   affairs: &crate::formal_ui::country_affairs::Cache) {
    tabs(list, state, Panel::Government, &["政务概览", "政体修正", "意志继承"]);
    if state.tabs[Panel::Government.index()] == 2 { succession(list, state, w); return; }
    let id = w.appointed_government().map(str::to_owned).unwrap_or_else(|| super::super::owner(w));
    let Some(government) = w.regime_government(&id) else {
        list.note("暂无记录");
        return;
    };
    list.heading(org_name(w, &id));
    if state.tabs[Panel::Government.index()] != 0 {
        list.text(format!("当前政体：{}", government.clauses().regime_name().label()));
    }
    if let Some(leader) = &government.cabinet().leader { list.text(format!("政府首长：{}", person_name(w, leader))); }
    let authorized = w.player_commands_government(&id);
    if !authorized { list.note("当前人物未任职本政府，可查看公开状态。"); }
    if state.tabs[Panel::Government.index()] == 0 {
        let polity = w.regime_legal_polity(&id).unwrap_or("").trim_start_matches("state:");
        for (label, value) in affairs.rows(w, polity, Some(&id), None).iter() {
            if value == "暂无记录" { list.note(format!("{label} · {value}")); }
            else { list.text(format!("{label} · {value}")); }
        }
        let exhaustion = w.war_exhaustion(&id).map_or(0, |war| war.war_exhaustion);
        progress(list, format!("战争疲惫 {:.1}%", exhaustion as f32 / 100.), exhaustion);
        if let Some(district) = local_district(w) {
            list.heading(format!("所在政区：{}", district_name(map, district)));
            if let Some(unrest) = w.regime_district_unrest(district) { list.text(format!("动荡信号：{unrest} / 3 项")); }
            if let Some(area) = w.administration().get(district) {
                progress(list, format!("政区动荡度 {:.1}%", area.unrest_bp as f32 / 100.), area.unrest_bp);
            }
            if let Ok(values) = w.district_ideology_bps(district) {
                for (label, value) in IDEOLOGY_LABELS.into_iter().zip(values) {
                    progress(list, format!("{label} {:.1}%", value as f32 / 100.), value);
                }
            } else { list.note("本政区尚无有效思潮资料"); }
        } else { list.note("人物在途，抵达后展示所在地思潮与动荡。"); }
        list.button("地区危机与决策", super::super::Control::Open(super::super::Drawer::Crises));
        return;
    }
    let clauses = government.clauses();
    if let Some(motion) = &government.motion {
        list.heading("正在审议");
        list.text(match &motion.proposal {
            GovernmentProposal::Amend(a) => format!("修正条款：{}", amendment_label(*a)),
            GovernmentProposal::Transfer { .. } => "政府权力交接提案".into(),
        });
        list.text(format!("赞成 {} · 反对 {} · 表决人数 {}", motion.approvals.len(), motion.rejections.len(), motion.electorate.len()));
        if motion.electorate.contains(actor(w)) {
            offer(list, state, if motion.approvals.contains(actor(w)) { "已投赞成 · 可重投" } else { "投赞成票" }, "", Request::Vote(id.clone(), true), false);
            offer(list, state, if motion.rejections.contains(actor(w)) { "已投反对 · 可重投" } else { "投反对票" }, "", Request::Vote(id.clone(), false), false);
        } else { list.disabled("参与表决", "当前人物不在本案法定选民中"); }
        if authorized && motion.approvals.len() > motion.electorate.len() / 2 {
            offer(list, state, "颁布已通过提案", "将依据当前条款与法定多数正式颁布。", Request::Enact(id.clone()), true);
        } else { list.disabled("颁布提案", if authorized { "尚未获得法定多数赞成" } else { "须以本政府任职人物办理" }); }
        if authorized && (motion.proposer == actor(w) || government.cabinet().leader.as_deref() == Some(actor(w))) {
            offer(list, state, "撤回提案", "撤回当前议案，已有表决随之结束。", Request::Withdraw(id.clone()), true);
        }
        return;
    }
    list.note("以下各方向均可提案；须依现行制度表决，不会直接切换政体。");
    for (heading, choices) in [
        ("地方治理", vec![Amendment::Local(LocalGovernance::Gentry), Amendment::Local(LocalGovernance::ElectedCouncils), Amendment::Local(LocalGovernance::WorkersPeasantsSoldiers)]),
        ("财产制度", vec![Amendment::Property(PropertySystem::PrivateMarket), Amendment::Property(PropertySystem::StateControl), Amendment::Property(PropertySystem::PublicRationing)]),
        ("中央决策", vec![Amendment::Central(CentralDecision::Monarch), Amendment::Central(CentralDecision::ParliamentaryMajority), Amendment::Central(CentralDecision::VanguardParty)]),
        ("国家元首", vec![Amendment::Head(HeadOfState::Hereditary), Amendment::Head(HeadOfState::PeriodicallyElected), Amendment::Head(HeadOfState::CommitteeNominee)]),
    ] {
        list.heading(heading);
        for amendment in choices {
            let current = match amendment {
                Amendment::Local(value) => clauses.local == value,
                Amendment::Property(value) => clauses.property == value,
                Amendment::Central(value) => clauses.central == value,
                Amendment::Head(value) => clauses.head == value,
            };
            let label = amendment_label(amendment);
            if current { list.text(format!("现行 · {label}")); }
            else if authorized {
                offer(list, state, format!("提案改为{label}"), format!("拟将{heading}条款修正为{label}。提交后进入正式审议，现行制度在颁布前保持有效。"), Request::Amend(id.clone(), amendment), true);
            } else { list.disabled(format!("提案改为{label}"), "须以本政府任职人物办理"); }
        }
    }
}

fn succession(list: &mut List, state: &State, w: &InitialWorld) {
    list.heading("人物意志继承");
    list.text(format!("指定继承人：{}", w.designated_heir().map(|p| person_name(w, p)).unwrap_or_else(|| "未指定".into())));
    list.text(format!("副手：{}", w.will_deputy().map(|p| person_name(w, p)).unwrap_or_else(|| "暂无".into())));
    list.text(format!("政治威望 {} · 已继承 {} 次", w.political_prestige(actor(w)), w.will_succession_history().len()));
    list.note("只能指定同组织或同派系的在世成员；继承不等于自动继任公职。");
    if w.designated_heir().is_some() { offer(list, state, "取消指定继承人", "", Request::Heir(None), false); }
    let candidates = w.will_heir_candidates();
    if candidates.is_empty() { list.disabled("指定继承人", "尚无符合条件的在世同道"); }
    for person in candidates {
        if w.designated_heir() == Some(person.as_str()) { continue; }
        offer(list, state, format!("指定 {}", person_name(w, &person)), "", Request::Heir(Some(person)), false);
    }
    for record in w.will_succession_history().iter().rev().take(3) {
        list.text(format!("{} → {}", person_name(w, &record.predecessor), person_name(w, &record.successor)));
        list.note(super::super::pages::instant(record.minute));
    }
}

fn amendment_label(value: Amendment) -> &'static str {
    match value {
        Amendment::Local(LocalGovernance::Gentry) => "乡绅治理",
        Amendment::Local(LocalGovernance::ElectedCouncils) => "民选议会",
        Amendment::Local(LocalGovernance::WorkersPeasantsSoldiers) => "工农兵代表",
        Amendment::Property(PropertySystem::PrivateMarket) => "私人市场",
        Amendment::Property(PropertySystem::StateControl) => "国家统制",
        Amendment::Property(PropertySystem::PublicRationing) => "公共配给",
        Amendment::Central(CentralDecision::Monarch) => "君主决策",
        Amendment::Central(CentralDecision::ParliamentaryMajority) => "议会多数",
        Amendment::Central(CentralDecision::VanguardParty) => "先锋政党",
        Amendment::Head(HeadOfState::Hereditary) => "世袭元首",
        Amendment::Head(HeadOfState::PeriodicallyElected) => "定期民选元首",
        Amendment::Head(HeadOfState::CommitteeNominee) => "委员会推举元首",
    }
}
