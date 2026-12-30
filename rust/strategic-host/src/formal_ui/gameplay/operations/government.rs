use super::*;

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
    if !authorized { list.note("当前人物无权代政府签署命令。表决资格另按宪制确认。"); }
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
    let Ok(key) = OrgId::new(&id) else { return };
    for line in w.constitution_summary(&key) { list.text(line); }
    let commands = w.constitution_options(&key);
    if commands.is_empty() {
        list.note("当前没有可以办理的议程。可在组织页争取派系代表资格。");
    }
    for cmd in commands {
        offer(list, state, cmd.label(), "提案由派系发起。两日后审议，第六日锁案，交接次日执行，修宪七日后公布。",
            Request::Constitution(key.clone(), cmd), true);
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
