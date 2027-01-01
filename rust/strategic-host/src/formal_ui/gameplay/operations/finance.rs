use super::*;
mod still;
use wwo_map_lab::formal_bootstrap::{finance::private_credit::{BankStatus, EnterpriseStatus, LoanPurpose}, organization_registration::OrganizationRole};

pub(super) fn draw(list: &mut List, state: &State, map: &World, w: &InitialWorld, en: bool) {
    list.entries.push(Entry::FinanceTabs(state.tabs[Panel::Finance.index()]));
    if matches!(state.picker, Picker::Fields | Picker::Field(..)) {
        return field_orders(list,state,map,w,en);
    }
    if state.picker == Picker::None && state.selected[Panel::Finance.index()].is_none() && w.may_sign_field_orders() {
        button(list,if en { "Public cereal plots · Spending orders" } else { "公营粮田 · 逐田授权" },Control::Picker(Picker::Fields));
    }
    match state.tabs[Panel::Finance.index()] {
        1 => loans(list, state, w, en),
        2 => estates(list, state, w, en),
        _ => enterprises(list, state, w, en),
    }
}

fn field_orders(list: &mut List, state: &State, map: &World, w: &InitialWorld, en: bool) {
    let selected = match state.picker { Picker::Field(d,cap) => Some((d,cap)), _ => None };
    let plots = w.player_field_plots(selected.map(|(d,_)|d));
    back(list,Control::Picker(if selected.is_some() {Picker::Fields} else {Picker::None}));
    list.heading(if en {"Public cereal plots"} else {"公营粮田"});
    if plots.is_empty() {
        list.note(if en {"No eligible cereal plots under your authority."} else {"当前辖内没有可签署的粮田"});
        return;
    }
    for (owner,d,crop,stage,cap,left,next) in plots {
        let grain = if en {["Wheat","Rye","Rice","Maize"]} else {["小麦","黑麦","水稻","玉米"]};
        let label = format!("{} · {} · {stage}/3",district_name(map,d),grain[usize::from(crop)]);
        let money = w.organization_currency(&owner);
        let Some((_,limit)) = selected else {
            let status = if cap > 0 {money.amount(cap)} else if en {"Unsigned".into()} else {"未授权".into()};
            button(list,format!("{label} · {status}"),Control::Picker(Picker::Field(d,cap.max(100))));
            continue;
        };
        let government = w.organization_display_name(&owner,en);
        list.heading(&label);
        list.text(if en {format!("{government} · Review in {next} days")} else {format!("{government} · 距审查 {next} 天")});
        if let Some(cash) = w.player_field_cash(&owner) {
            list.text(if en {format!("Available after reserves {}",money.amount(cash))}
                else {format!("扣除偿债、战费和官员口粮预留后可用 {}",money.amount(cash))});
        }
        list.note(if en {"Three stages build channels, pump and basin. Later reviews fund pumping and eligible field methods."}
            else {"分三期铺渠、装泵、蓄水。建成后按农时支付抽水、排涝、轮作、测土施肥、机耕挂接、机收和烘干。"});
        if stage==3 && matches!(crop,0|3) {
            list.note(if en {"Two matching orders also fund one shared seed batch, grading and cartage. Both plots must renew to run a trial. Only the selected plot can reuse its delivered seed."}
                else {"两地同作物授权可合购同批原种，分摊种价、检样和运费。试播须两地授权。下季只在优选田用原批留种，停签可暂停。"});
            if let Some(summary)=w.public_seed_status(&owner,d,en) {list.text(summary);}
            list.note(if en {"New orders from 1930 allow paid local comparisons. Only the registered one-tonne strip risks a 10% loss. Two verified local seasons and adoption can save up to 5% of that strip's yield."}
                else {"1930年起，新令可付费做同地两季对照。游戏病损季只扣登记的1吨试条当期剩余产量的10%。两季核验并采用后，同源试条最多保住原量的5%。"});
        }
        if cap > 0 {
            list.text(if en {format!("Current cap {} · {left} days left",money.amount(cap))}
                else {format!("现行上限 {} · 剩余 {left} 天",money.amount(cap))});
            offer(list,state,if en {"Suspend spending"} else {"暂停本田开支"},
                if en {format!("{government} · {label} · Past payments stand.")}
                else {format!("{government} · {label} · 停止后续公款支出，已付款不退。")},
                Request::FieldOrder(owner.clone(),d,crop,0),true);
        }
        list.text(if en {format!("Proposed review cap {}",money.amount(limit))} else {format!("拟定每期上限 {}",money.amount(limit))});
        for values in [[-100,100,1000],[-10000,10000,100000],[-1000000,1000000,10000000]] {
            list.tabs(values.into_iter().map(|delta| {
                let value = (limit+delta).clamp(1,1_000_000_000);
                (money.signed(delta),super::super::Control::Operations(Control::Picker(Picker::Field(d,value))),false)
            }).collect());
        }
        let detail = if en {format!("{government} · {label} · Up to {} per 28 days for 168 days. Replaces prior order. Includes works, eligible operations, seed deliveries and local two-season comparisons. Renew for later work.",money.amount(limit))}
            else {format!("{government} · {label} · 授权168天，替换原令。每28天工程、田务、购运种粮与本地两季对照合计最多{}。按实支付，余额不结转，到期须续签。",money.amount(limit))};
        offer(list,state,if en {"Sign spending order"} else {"签署本田预算"},detail,Request::FieldOrder(owner,d,crop,limit),true);
        return;
    }
}

fn visible_enterprise(w: &InitialWorld, id: &str) -> bool {
    matches!(w.player_organization_role(id), Some(OrganizationRole::Owner | OrganizationRole::Manager))
        || w.enterprise_equity(id).is_some_and(|e| e.shares.contains_key(actor(w)))
}

// A frozen company can still operate while new debt and asset transfers are blocked.
fn can_finance(w: &InitialWorld, id: &str) -> bool {
    w.player_alive() && w.org_can_borrow_or_transfer_asset(id, actor(w))
}

fn enterprises(list: &mut List, state: &State, w: &InitialWorld, en: bool) {
    let selected = state.selected[Panel::Finance.index()].as_deref();
    let Some((plant, batches)) = selected.and_then(|id| w.industrial_plants().find(|(p, _)|
        p.organization() == id && (visible_enterprise(w, id) || state.audit_enterprise.as_deref() == Some(id)))) else {
        list.heading(if en { "Firms you manage or hold shares in" } else { "本人经营或持股的企业" });
        actions::workshop_status(list, w, en);
        let mut count = 0;
        for (plant, _) in w.industrial_plants().filter(|(p, _)| visible_enterprise(w, &p.organization())) {
            let id = plant.organization();
            offer(list, state, w.organization_display_name(&id, en), "", Request::Select(Panel::Finance, id), false);
            count += 1;
        }
        if count == 0 { list.note(if en { "You do not manage or hold shares in any industrial firms." } else { "当前没有可经营或持股的工业企业" }); }
        list.note(if en { "Shares and factory jobs do not grant equipment signing rights. The current operator must authorize you." }
            else { "持股、受雇都不自动授予经营权。改装设备须获现经营方的经营与研发授权。" });
        button(list, if en { "Personal actions · Trade and factories" } else { "前往个人经商办厂" }, Control::Tab(Panel::Actions, 2));
        list.link(if en { "Market · Buy and sell" } else { "查看市场与购销" }, super::super::super::Command::Market("market_link", 0));
        list.button(if en { "Trade ledger · Stock and transport" } else { "商簿 · 存货与运输" }, super::super::Control::Open(super::super::Drawer::Commerce));
        return;
    };
    let id = plant.organization();
    let can_borrow = can_finance(w, &id);
    if matches!(state.picker, Picker::Loan | Picker::Banks) {
        list.heading(org_name(w, &id));
        if state.picker == Picker::Banks && can_borrow {
            // Keep a direct shortcut to the firm as well as the one-level footer.
            list.entries.push(super::super::Entry::Parent("企业详情".into(),
                super::super::act(super::super::Control::Operations(Control::Picker(Picker::None)))));
        } else {
            back(list, Control::Picker(Picker::None));
        }
        if can_borrow { draw_loan_application(list, state, w, &id); }
        else { list.disabled("申请扩产贷款", "当前无借款权限或企业资产已冻结"); }
        return;
    }
    list.heading(org_name(w, &id));
    back(list, Control::Tab(Panel::Finance, 0));
    let site = w.private_credit().sites().find(|s| s.organization == id);
    let mut capacity = site.map_or(plant.daily_capacity, |s| s.daily_capacity);
    let may_view = w.player_controls_research(&id);
    if let Some(line) = w.player_production_method(&plant.firm()) {
        let method = wwo_map_lab::tech_pm::catalog().method(line.current_id()).unwrap();
        let crews = plant.production_crews(capacity);
        capacity *= i64::from(method.batches_per_day);
        if plant.shared_crew() {
            list.text(format!("生产方式 · {} · 原机组最多 {} 批共用 {} 人", method.name_zh, crews[0].0, crews[0].1));
            if let Some((count, crew)) = crews.get(1) { list.note(format!("扩建 {count} 批 · 每批 {crew} 人")); }
        } else if crews.len() == 1 {
            list.text(format!("生产方式 · {} · 每批 {} 人", method.name_zh, plant.workers_per_batch));
        } else {
            list.text(format!("生产方式 · {}", method.name_zh));
            for (count, crew) in crews { list.note(format!("日排班 {count} 批 · 每批 {crew} 人")); }
        }
        if let Some(job) = line.retrofit() {
            let target = wwo_map_lab::tech_pm::catalog().method(&job.target_id).unwrap();
            list.note(format!("改造为{} · 还需停工 {} 天", target.name_zh, job.remaining_days));
            capacity = 0;
        }
    }
    if may_view { list.text(format!("日产能 {capacity} 批 · 累计完成 {batches} 批")); }
    if may_view {
        for note in w.player_original_shift_notes(&plant.firm()) { list.note(note); }
    }
    for shift in w.production_shift_sections(&plant.firm()).into_iter().flatten() {
        let jobs = shift.jobs().map(|(job, count)| {
            let name = match (job.occupation_id.as_str(), job.skill_id.as_deref()) {
                (_, Some("engineering")) => "工程技能岗",
                ("skilled_worker", _) => "熟练工",
                ("farmer", _) => "农工",
                _ => "普通工",
            };
            format!("{name} {count}")
        }).collect::<Vec<_>>();
        if jobs.is_empty() && plant.shared_crew() { list.note(format!("同班续发 {} 批", shift.batches)); }
        else { list.note(format!("当日 {} 批 · {}", shift.batches, jobs.join(" · "))); }
        for (id, quantity) in shift.losses_milli() {
            let good = if id == "milk" { "鲜奶" } else { id };
            list.note(format!("{good}损耗 {:.3} 吨", quantity as f64 / 1000.));
        }
    }
    if may_view {
        for entry in still::shift(w, &plant.firm()) { list.note(entry); }
    }
    let money = w.organization_currency(&id);
    if let Some(account) = w.ledger().default_account(&plant.firm()) {
        list.text(format!("企业现金 {} · 可用 {}", money.amount(account.cash), money.amount(account.available)));
    } else { list.note("企业结算账户尚不可用"); }
    if let Some(flow) = w.enterprise_operating_cash_flow(&id, (w.clock().current_day() - 27).max(0)) {
        list.text(format!("近二十八天经营净现金流 {}", money.signed(flow)));
    }
    if let Some(site) = site {
        list.text(format!("经营状态：{} · 设备账面值 {}", status(site.status), money.amount(site.equipment_value)));
        list.text(format!("就业 {} 人 · 流动性不足 {} 天", site.employed, site.illiquid_days));
    }
    show_retrofits(list, state, w, &id, &plant.firm());
    for operated in w.private_credit().sites().filter(|s| s.operator == id && s.organization != id) {
        show_retrofits(list, state, w, &operated.organization, &operated.firm);
    }
    if can_borrow {
        button(list, "申请扩产贷款", Control::Picker(Picker::Loan));
    } else { list.disabled("申请扩产贷款", "当前无借款权限或企业资产已冻结"); }
}

fn show_retrofits(list: &mut List, state: &State, w: &InitialWorld, site: &str, firm: &str) {
    let books = w.player_factory_operator(firm).is_some();
    if books {
        offer(list, state, format!("{} · 查生产收付与应收", org_name(w, site)), "",
            Request::FactoryStatus(firm.into()), false);
    }
    let Some(operator) = w.player_retrofit_operator(firm) else {
        if books {
            list.note(format!("{} · 本人可查生产账，该厂当前不开放设备改装。", org_name(w, site)));
        } else {
            list.note(format!("{} · 本人当前无可用的工厂签字权。生产账与设备询价须核实现经营方、经营和研发权限。", org_name(w, site)));
        }
        return;
    };
    let Some(line) = w.player_production_method(firm) else {
        list.note(format!("{} · 当前无法查阅生产方式，设备询价不可用。", org_name(w, site)));
        return;
    };
    let catalog = wwo_map_lab::tech_pm::catalog();
    let Ok(active) = catalog.method(line.current_id()) else { return };
    let mut choices = catalog.methods().filter(|m| m.recipe == active.recipe && m.id != active.id
        && !m.equipment_milli.is_empty()).peekable();
    let inquiry = choices.peek().is_some();
    if !inquiry && line.retrofit().is_none() && !(books && !active.equipment_milli.is_empty()) {
        list.note(format!("{} · 本人可签字，当前工艺没有其他设备改装方案。", org_name(w, site)));
        return;
    }
    list.heading(format!("{} · 设备改装", org_name(w, site)));
    if operator != site { list.note(format!("经营及付款方 · {}", org_name(w, &operator))); }
    let title = if books { "查设备进度、付款与安装条件" } else { "查设备进度与安装条件" };
    offer(list, state, title, "", Request::KitStatus(firm.into(), site.into()), false);
    if !inquiry || line.retrofit().is_some() { return; }
    list.note("询价不扣款。每日 00:00 暂停后可确认设备报价。技术、年代和场址须先满足条件。");
    for method in choices {
        offer(list, state, format!("询价 · {}", method.name_zh), "",
            Request::QuoteKit(firm.into(), method.id.clone()), false);
    }
}

pub(super) fn factory_statement(w: &InitialWorld, firm: &str, op: &str) -> io::Result<String> {
    let row = w.player_factory_statement(firm)?;
    let money = w.organization_currency(op);
    let site = w.industrial_plants().find(|(plant, _)| plant.firm() == firm)
        .map(|(plant, _)| org_name(w, &plant.organization())).unwrap_or_else(|| org_name(w, op));
    if let Some(founded) = row.workshop_founded_minute.filter(|&minute| minute > row.minute) {
        return Ok(format!("{site} · {} 开设\n尚未经历首次日结。下次零点可查收付。",
            super::super::pages::instant(founded)));
    }
    if row.minute == 0 {
        return Ok(format!("{site} · 尚未经历首次日结。下次零点可查收付。"));
    }
    let mut lines = vec![
        format!("{site} · {} 结算", super::super::pages::instant(row.minute)),
        format!("收付方 · {}", org_name(w, op)),
        format!("本班实收 {} · 旧款到账 {}", money.amount(row.current_cash), money.amount(row.prior_cash)),
        format!("企业实付材料 {} · 工资及加薪 {}", money.amount(row.materials), money.amount(row.wages)),
        format!("本班新增应收 {} · 前欠余额 {}", money.amount(row.current_due), money.amount(row.prior_due)),
        "已抵扣的料费和工资不重复列支。".into(),
    ];
    if let Some(stop) = w.stopped_plant_attributions().get(firm)
        .filter(|stop| stop.day == w.clock().current_day()) {
        lines.insert(2, format!("本日停工 · {}", crate::pop_debug_ui::stop_label(stop.reason).0));
    }
    lines.extend(still::shift(w, firm));
    if row.machine_minimum_milli > 0 {
        lines.push(format!("本厂当班机组可证供货至少 {} 毫组，已扣货损。货票款由卖仓收取。", row.machine_minimum_milli));
    }
    if row.machine_round_minimum_milli > row.machine_minimum_milli {
        lines.push(format!("本厂售往设备订单 · 整轮至少 {} 毫组，已扣货损，含逐票可证 {} 毫组。合证余量不分配给买家，货款归卖仓。",
            row.machine_round_minimum_milli, row.machine_minimum_milli));
    }
    for (good, (needed, reserve, local, dispatched, status)) in row.input_gaps {
        let name = w.macro_economy().commodity_info(&good).map_or("物料", |g| g.0);
        let gap = (needed - reserve - local).max(0.);
        lines.push(format!("{name} · 开班需 {needed} 千克 · 厂存 {reserve} · 货架 {local} · 缺 {gap}"));
        lines.push(format!("本地市场本日订运 {dispatched:.3} 千克 · {status}"));
        if good == "natural_rubber" {
            if let Some((least, available, days)) = row.rubber_bounds {
                lines.push(format!("单仓按起运费估算至少 {least} 千克 · 需 {days} 天用量 · 本票最多可询 {available} 千克"));
                lines.push("估算未计关税、保险和班期加价。".into());
            }
            if let Some((qty, bill)) = row.rubber_quote {
                lines.push(format!("分摊前市场最小补货报价 {qty} 千克 · 到岸合计 {}", money.amount(bill)));
            }
        }
    }
    if !row.counter_orders.is_empty() {
        lines.push("本地市场设备订单出库 · 混仓收款，不能归到单厂".into());
        for (good, (qty, value)) in row.counter_orders {
            let name = w.macro_economy().commodity_info(&good).map_or("物料", |g| g.0);
            lines.push(format!("{name} {:.3} · 市场实收 {}", qty as f64 / 1000., money.ledger_amount(value)));
        }
    }
    if firm == "firm:paris_clichy_1890" {
        append_meter_statement(w, firm, &mut lines);
    }
    Ok(lines.join("\n"))
}

fn append_meter_statement(w: &InitialWorld, firm: &str, lines: &mut Vec<String>) {
    let current = match w.player_clichy_meter_notes(firm) {
        Ok(Some(notes)) => { lines.extend(notes); true }
        Ok(None) => false,
        Err(_) => {
            lines.push("当前经营方没有可核对的当班电表记录。".into());
            return;
        }
    };
    let Some(circuits) = w.local_power_settlement("market:center:place:paris")
        .and_then(|power| power.circuits.as_deref()) else {
        if !current { lines.extend(w.player_original_shift_notes(firm)); }
        lines.push("逐层工资与分表明细须待下一次日结。".into());
        return;
    };
    let Some(contract) = &circuits.contract else {
        lines.push("当班没有居民电表合同。".into());
        return;
    };
    let Some(r) = &contract.receipt else {
        lines.push("当班电表合同暂无收款明细。".into());
        return;
    };
    let signed = contract.signed_kwh.iter().sum::<u64>();
    lines.push(format!("居民用电分表 · 已签 {signed} 千瓦时 · 有款未签 {} 千瓦时 · 已签未交 {} 千瓦时",
        r.unsigned_kwh, r.undelivered_kwh));
    lines.push("以下单位为生丁。居民电费已计入市场收款，厂方实收见生产账。".into());
    lines.push(format!("居民实付 {} · 计量原值 {:.3} · 实付减原值 {:+.9}",
        r.retail_paid_centimes, r.retail_exact_centimes, r.rounding_centimes));
    lines.push(format!("配电分成 {:.3} · 生产者账户分成 {:.3}",
        r.distributor_centimes, r.producer_pool_centimes));
    if let Some(d) = circuits.generator_dispatch.get(firm) {
        lines.push(format!("工资总额 {:.3} · 其中厂方垫付 {}", r.gross_wage_centimes, d.advanced_payroll_centimes));
    } else if current {
        lines.push(format!("工资总额 {:.3} · 缺厂方垫付明细", r.gross_wage_centimes));
    } else {
        lines.push(format!("工资总额 {:.3} · 其中厂方垫付 0", r.gross_wage_centimes));
    }
    lines.push("市场按该厂归属支付的工资可含前欠。具名工人所得已计入实付。".into());
    if r.prepayment.is_some() {
        lines.push("住宅分表预付只抵本厂同层下次电费，单列于收入和信用之外。".into());
    }
    for (i, class) in ["体力劳动者", "小农", "受薪者", "业主", "未分类"].iter().enumerate() {
        if let Some(p) = &r.prepayment {
            let cents = |ticks: u32| f64::from(ticks) / 1_000_000_000.;
            lines.push(format!("{class} · 电费预付期初 {:.9} · 抵用 {:.9} · 新进位 {:.9} · 期末 {:.9}",
                cents(p.opening_ticks[i]), cents(p.applied_ticks[i]), cents(p.added_ticks[i]), cents(p.closing_ticks[i])));
        }
        lines.push(format!("{class} · 工资净应计 {:.3} · 市场实付 {} · 其中具名 {}",
            r.net_wage_claim_centimes[i], r.factory_wage_paid_centimes[i], r.named_wage_paid_centimes[i]));
        lines.push(format!("未付整分 {} · 期初零头 {:.3} · 混合结清 {:.3} · 期末零头 {:.3}",
            r.unpaid_whole_centimes[i], r.opening_fraction_centimes[i], r.mixed_retired_centimes[i],
            r.fractional_balance_centimes[i]));
    }
}

pub(super) fn kit_payments(w: &InitialWorld, firm: &str, op: &str, lines: &mut Vec<String>) -> io::Result<()> {
    use wwo_map_lab::formal_bootstrap::freight::FreightState;
    use super::super::pages::instant;
    let money = w.organization_currency(op);
    let rows = w.player_kit_payments(firm)?;
    let budget = w.player_kit_budget(firm);
    for order in rows.chunk_by(|a, b| a.order == b.order) {
        let first = &order[0];
        let target = wwo_map_lab::tech_pm::catalog().method(first.target)?.name_zh.as_str();
        let total: i128 = order.iter().map(|row| i128::from(row.lot.purchase_centimes)
            + row.duty + i128::from(row.lot.freight_centimes)).sum();
        if let Some(need) = first.staged_required_milli {
            let signed: i64 = order.iter().map(|r| r.lot.quantity_milli).sum();
            let landed: i64 = order.iter().filter(|r| matches!(r.lot.state, FreightState::Delivered { .. }))
                .map(|r| r.lot.quantity_milli).sum();
            let start = order.iter().map(|r| r.minute).min().unwrap();
            lines.push(format!("{} 首签 · {target} · {}", instant(start), org_name(w, op)));
            lines.push(format!("整套 {:.3} 组 · 已购 {:.3} · 已到 {:.3} · 待购 {:.3}",
                need as f64 / 1000., signed as f64 / 1000., landed as f64 / 1000., (need - signed) as f64 / 1000.));
            if signed < need { lines.push("未购部分没有预留，未齐不能安装。续购须按原工艺重新询价。".into()); }
        } else {
            lines.push(format!("{} 已签 · {target} · {}", instant(first.minute), org_name(w, op)));
        }
        lines.push(format!("货税及净运费合计 {}", money.ledger_amount(total)));
        if let Some((_, cash, fee, week)) = budget.as_ref().filter(|b| b.0 == first.order) {
            let (mut received, mut moving, mut waiting, mut other) = (0_i64, 0_i64, 0_i64, 0_i64);
            for row in order.iter().filter(|r| r.lot.good == "machinery") {
                let qty = row.lot.quantity_milli;
                match &row.lot.state {
                    FreightState::Delivered { .. } => received += qty,
                    FreightState::InTransit { reservation_id, .. } if row.legs.iter().any(|l|
                        l.ticket == *reservation_id && l.awaiting_release) => waiting += qty,
                    FreightState::InTransit { .. } => moving += qty,
                    _ => other += qty,
                }
            }
            if received + moving + waiting + other > 0 {
                lines.push(format!("已付机组 · 已交 {:.3} · 在途 {:.3} · 已抵待验 {:.3} · 其他未交 {:.3}",
                    received as f64 / 1000., moving as f64 / 1000., waiting as f64 / 1000., other as f64 / 1000.));
            }
            lines.push(format!("扣除分红留款后可用 {} · 安装须留 {}（未冻结）", money.amount(*cash), money.amount(*fee)));
            if let Some(week) = week {
                let room = cash.saturating_sub(*fee).saturating_sub(*week).max(0);
                lines.push(format!("另留七日周转 {} · 含税运续购上限 {} · 签购时重核", money.amount(*week), money.amount(room)));
            }
        }
        if let Some((at, paid)) = first.installed {
            lines.push(format!("{} 开工 · 整单另付安装费 {}", instant(at), money.amount(paid)));
            if let Some(days) = first.remaining_days {
                lines.push(format!("改装停产中 · 剩余 {days} 天"));
            }
            if let Some(end) = first.completed_minute {
                lines.push(format!("{} 改装完工 · {target}", instant(end)));
                if let Some((close, batches)) = first.latest_shift {
                    lines.push(format!("{} 最近一班实产 {batches} 批", instant(close)));
                } else if w.clock().current_day() * 1440 == end {
                    lines.push("本次日结完成改装，下一班再核实产。".into());
                }
            }
        }
        let mut last = None;
        for row in order {
            if row.staged_required_milli.is_some() && last != Some(row.minute) {
                lines.push(format!("{} 本批实付", instant(row.minute)));
                last = Some(row.minute);
            }
            let lot = row.lot;
            let good = w.macro_economy().commodity_info(&lot.good).map_or("物料", |g| g.0);
            let status = match &lot.state {
                FreightState::Purchased => "待发运".into(),
                FreightState::InTransit { destination, reservation_id } => {
                    let leg = row.legs.iter().find(|leg| leg.ticket == *reservation_id);
                    if leg.is_some_and(|l| l.awaiting_release) {
                        format!("已抵 {} · 待验收，未计入到厂量", place_name(w, destination))
                    } else {
                        let arrival = leg.and_then(|l| l.expected_arrival)
                            .map_or_else(|| "到达时间未定".to_owned(), |at| format!("预计 {} 到达", instant(at)));
                        format!("在途，运往 {} · {arrival}", place_name(w, destination))
                    }
                }
                FreightState::Interrupted { place } => format!("中断于 {}", place_name(w, place)),
                FreightState::Delivered { destination } => format!("已到 {}", place_name(w, destination)),
                FreightState::Sold { .. } => "已售".into(),
            };
            lines.push(format!("货批 {} · {} · {good} {:.3} · {status}",
                lot.id, place_name(w, &lot.origin), lot.quantity_milli as f64 / 1000.));
            lines.push(format!("货款 {} · 关税 {} · 净运费 {}", money.amount(lot.purchase_centimes),
                money.ledger_amount(row.duty), money.amount(lot.freight_centimes)));
            for (maker, qty) in &row.machine_minima {
                lines.push(format!("{} 原厂可证供货至少 {qty} 毫组，已扣货损。货款付给卖仓。", org_name(w, maker)));
            }
            for leg in &row.legs {
                let landed = leg.landed.map(|p| format!(" · 卸于 {}", place_name(w, p))).unwrap_or_default();
                lines.push(format!("运单 {} · {} → {}{landed} · 付 {} · 退 {}", leg.ticket,
                    place_name(w, leg.from), place_name(w, leg.to), money.amount(leg.paid), money.amount(leg.refunded)));
            }
        }
    }
    Ok(())
}

fn kit_limit(reason: &str) -> &'static str {
    match reason {
        "no_destination_terminal" | "no_source_terminal" | "source_terminal_mismatch"
            | "no_located_counter" => "缺有效装卸站或本地柜台",
        "no_transport_route" => "未找到可通行线路",
        "no_steam_service" => "未确认可承运的轮船班次",
        "no_transport_slot" | "no_load_capacity" | "deadline" => "运力或班期不符",
        "no_bunker_market" => "装煤港没有接通燃料仓",
        "no_bunker_quote" => "装煤港未能报出燃料价",
        "coal_shortfall" => "装煤港现煤不足",
        "equipment_shelf_shortfall" | "national_stock_limit" => "设备库存不足",
        "startup_material_shortfall" => "开工材料不足",
        "protected_or_capped" => "本地留存或交易上限限制供货",
        "trade_restricted" => "贸易限制",
        "landed_over_budget" | "budget" => "采购预算不足",
        "seller_receipts" => "卖方收款空间不足",
        "source_price" | "local_price" | "landed_price" | "no_freight_terms" | "no_carrier_fare" => "缺有效货价或运费报价",
        "incomplete_kit" => "整套未配齐",
        _ => "未确认可成交的报价",
    }
}

pub(super) fn show_quote(list: &mut List, w: &InitialWorld,
    quote: &wwo_map_lab::formal_bootstrap::freight::RetrofitCashQuote, operator: &str, minute: i64) {
    let money = w.organization_currency(operator);
    list.text(format!("付款方 · {}", org_name(w, operator)));
    list.text(format!("询价时刻 · {}", super::super::pages::instant(minute)));
    list.text(format!("标准机组 {:.3} 组 · 采购预算 {}", quote.machinery_milli as f64 / 1000.,
        money.amount(quote.budget_centimes.max(0))));
    let staged = quote.installment_milli.is_some();
    if let Some(prior) = quote.previously_paid_milli {
        let batch = quote.installment_milli.unwrap_or(0);
        let left = quote.machinery_milli - prior - batch;
        list.text(format!("已购 {:.3} 组 · 本次拟购 {:.3} · 成交后待购 {:.3}",
            prior as f64 / 1000., batch as f64 / 1000., left as f64 / 1000.));
        list.note("分批付现。采购预算已扣一周周转款。未购部分不留货、不订舱。到齐前不能安装。");
    }
    list.note(format!("安装费 {} 另付，未冻结。设备到齐后最早在签购次日结算时复核收益和余款。",
        money.amount(quote.installation_centimes)));
    list.note(format!("安装开工后停产 {} 整天。完工后下一班仍需备齐人手和原料。", quote.downtime_days));
    if let Some((supply, need)) = quote.power_kwh {
        list.text(format!("本厂可核实工业供电 {supply} 千瓦时 · 新工艺全厂每日需 {need} 千瓦时"));
        if supply < need {
            list.note(if supply == 0 { "本厂尚无可核实的工业供电。购入设备后仍须等接线和供电条件满足才能安装。" }
                else { "本厂供电不足。购入设备后仍须等供电量达标才能安装。" });
        }
    }
    let Some(total) = quote.delivered_cost_centimes else {
        let good = quote.incomplete_good.as_deref().and_then(|id| w.macro_economy().commodity_info(id))
            .map_or("设备", |g| g.0);
        list.text(format!("{good} · {}", kit_limit(quote.outcome)));
        let limits = quote.limits.iter().map(|s| kit_limit(s)).filter(|s| *s != kit_limit(quote.outcome))
            .collect::<std::collections::BTreeSet<_>>();
        for limit in limits { list.note(limit); }
        if quote.incomplete_good.as_deref() == Some("machinery") {
            list.note("各仓分开询价。受阻原因可来自不同货源或批次，未报价的货源和班期未知。");
        }
        return;
    };
    list.text(format!("货款 {} · 运费 {} · 关税 {}", money.amount(quote.goods_centimes),
        money.amount(quote.fare_centimes), money.amount(quote.duty_centimes)));
    let scope = if staged { "本批" } else { "整套" };
    list.text(format!("{scope}到厂合计 {}", money.amount(total)));
    if !quote.selected_sources_milli.is_empty() {
        list.note("本次拟购中已有公开报价的柜台，尚未签购。");
        for (source, goods) in &quote.selected_sources_milli {
            let counter = source.strip_prefix("market:center:")
                .map(|place| w.place_display_name(place, false))
                .unwrap_or("公开总仓");
            for (good, &amount) in goods {
                let (name, _, unit) = w.macro_economy().commodity_info(good)
                    .unwrap_or(("物料", "", "单位"));
                list.text(format!("{counter} · {name} {:.3} {unit}", amount as f64 / 1000.));
            }
        }
    }
    if let Some(at) = quote.arrival_minute {
        list.note(format!("{scope}预计到货 · {}", super::super::pages::instant(at)));
    }
    if let Some(reason) = quote.signing_block {
        list.disabled(format!("签购{scope}设备"), reason);
    } else if !quote.can_sign() || minute != w.clock().snapshot().total_minutes {
        list.disabled(format!("签购{scope}设备"), "报价已失效，请重新询价");
    } else {
        list.note("确认后实付企业现金并订舱。货源、价格、班次或经营条件变化须重报。");
        button(list, format!("确认签购{scope}并支付 {}", money.amount(total)), Control::Confirm);
    }
}

fn draw_loan_application(list: &mut List, state: &State, w: &InitialWorld, borrower: &str) {
    if state.picker == Picker::Banks {
        list.heading("选择贷款银行");
        back(list, Control::Picker(Picker::Loan));
        let mut count = 0;
        for bank in w.private_credit().banks().filter(|b| b.organization != borrower) {
            let name = org_name(w, &bank.organization);
            if bank.status == BankStatus::Operating {
                offer(list, state, format!("{name} · 可办理信贷"), "", Request::Bank(bank.organization.clone()), false);
            } else { list.disabled(name, bank_status(bank.status)); }
            count += 1;
        }
        if count == 0 { list.note("当前世界尚未登记可提供贷款的民间银行"); }
        return;
    }
    let money = w.organization_currency(borrower);
    list.heading("扩产贷款申请");
    let bank = state.bank.as_deref().and_then(|id| w.private_credit().banks().find(|b| b.organization == id && b.organization != borrower));
    button(list, bank.map(|b| format!("贷款银行：{} · 更换", org_name(w, &b.organization))).unwrap_or_else(|| "选择贷款银行".into()), Control::Picker(Picker::Banks));
    list.text(format!("拟申请 {} · 年息 {:.1}% · {} 期", money.amount(state.amount), state.annual_rate_bp as f32 / 100., state.periods));
    if let Some(bank) = bank.filter(|b| b.status == BankStatus::Operating) {
        let detail = format!("向{}申请扩产贷款：本金 {}，年息 {:.1}%，共 {} 期，每期三十天。贷款只增加可用资金；购买并安装机器后才增加产能。", org_name(w, &bank.organization), money.amount(state.amount), state.annual_rate_bp as f32 / 100., state.periods);
        offer(list, state, "提交扩产贷款申请", detail, Request::Loan(LoanOrder { id: String::new(), lender: bank.organization.clone(), borrower: borrower.into(), principal: state.amount, annual_rate_bp: state.annual_rate_bp, period_days: 30, periods: state.periods, purpose: LoanPurpose::Expansion }), true);
    } else { list.disabled("提交扩产贷款申请", "请先选择可营业的银行"); }
    list.tabs(vec![
        (format!("本金 {}", money.signed(-100)), super::super::Control::Operations(Control::Amount(-100)), false),
        (format!("本金 {}", money.signed(100)), super::super::Control::Operations(Control::Amount(100)), false),
        (format!("本金 {}", money.signed(1000)), super::super::Control::Operations(Control::Amount(1000)), false),
    ]);
    list.tabs(vec![
        ("年息 −1%".into(), super::super::Control::Operations(Control::Interest(-100)), false),
        ("年息 +1%".into(), super::super::Control::Operations(Control::Interest(100)), false),
        ("期数 −1".into(), super::super::Control::Operations(Control::Term(-1)), false),
        ("期数 +1".into(), super::super::Control::Operations(Control::Term(1)), false),
    ]);
    list.note(format!("每期三十天，到期日 {}。银行核验真实资金与抵押额度。", super::super::pages::instant((w.clock().current_day() + i64::from(state.periods) * 30) * 1440)));
}

fn loans(list: &mut List, state: &State, w: &InitialWorld, en: bool) {
    let day = w.clock().current_day();
    list.heading(if en { "Business loans" } else { "企业贷款" });
    let mut count = 0;
    for loan in w.private_credit().loans().filter(|l| visible_enterprise(w, &l.order.borrower)) {
        list.heading(format!("{} ← {}", w.organization_display_name(&loan.order.borrower, en), w.organization_display_name(&loan.order.lender, en)));
        let money = w.organization_currency(&loan.order.borrower);
        let principal = money.localized(loan.remaining_principal, en);
        let interest = money.localized(loan.accrued_interest, en);
        let rate = loan.order.annual_rate_bp as f32 / 100.;
        let due = super::super::pages::instant(loan.maturity_day * 1440);
        list.text(if en { format!("Outstanding principal {principal} · Accrued interest {interest}") }
            else { format!("未偿本金 {principal} · 应计利息 {interest}") });
        list.text(if en { format!("Annual rate {rate:.1}% · Due {due}") } else { format!("年息 {rate:.1}% · 到期 {due}") });
        let (zh, english) = if loan.closed { ("贷款已结清或清算关闭", "Repaid or closed in liquidation") }
            else if loan.overdue(day) { ("违约警示：已逾期，须补充企业偿债现金", "Overdue · The firm needs more cash to repay the loan.") }
            else if loan.maturity_day - day <= 7 { ("到期警示：七天内到期", "Due within seven days") }
            else { ("按约分期，日结从企业真实现金自动偿还", "Scheduled instalments are paid from the firm's cash at daily close.") };
        list.note(if en { english } else { zh });
        if !loan.closed && loan.order.purpose == LoanPurpose::Expansion {
            if can_finance(w, &loan.order.borrower) {
                offer(list, state, "购买并安装一单位机器", "按本地市场当前报价购买一单位机器。必须有可用库存与企业现金；交割后日产能增加一批。", Request::Invest(loan.order.id.clone()), true);
            } else { list.disabled("安装机器", "当前无资产转移权限或企业资产已冻结"); }
        }
        count += 1;
    }
    if count == 0 { list.note(if en { "No visible loans for firms you manage or hold shares in." } else { "本人经营或持股的企业暂无可见贷款记录" }); }
    list.heading(if en { "Private bank register · Name / Status" } else { "民间银行登记 · 组织名称 / 营业状态" });
    let mut banks = 0;
    for bank in w.private_credit().banks() {
        let status = if en { match bank.status {
            BankStatus::Operating => "Operating",
            BankStatus::CreditRestricted => "Lending restricted",
            BankStatus::LiquidityCrisis => "Liquidity crisis",
            BankStatus::Insolvent => "Insolvent",
            BankStatus::WindingDown => "Winding down",
            BankStatus::Closed => "Closed",
        }} else { bank_status(bank.status) };
        list.entries.push(Entry::LedgerRow(w.organization_display_name(&bank.organization, en), status.into(), false));
        banks += 1;
    }
    if banks == 0 { list.note(if en { "No private banks are registered." } else { "当前世界尚未登记民间银行" }); }
}

fn estates(list: &mut List, state: &State, w: &InitialWorld, en: bool) {
    list.heading(if en { "Bankruptcy, liquidation and takeovers" } else { "破产清算与收购兼并" });
    let mut count = 0;
    for case in w.private_credit().bankruptcies() {
        let site = w.private_credit().sites().find(|s| s.organization == case.organization);
        list.heading(w.organization_display_name(&case.organization, en));
        let recovered = w.organization_currency(&case.organization).localized(case.principal_recovered, en);
        if en {
            let state = site.map_or("Pending review", |s| match s.status {
                EnterpriseStatus::Operating => "Operating", EnterpriseStatus::Administration => "In administration",
                EnterpriseStatus::Acquired => "Acquired", EnterpriseStatus::Liquidating => "In liquidation",
                EnterpriseStatus::Closed => "Closed",
            });
            list.text(format!("{state} · Principal recovered {recovered}"));
            list.text(format!("Workers retained {} · Released {}", case.workers_retained, case.workers_released));
        } else {
            list.text(format!("状态：{} · 已收回本金 {recovered}", site.map_or("待核定", |s| status(s.status))));
            list.text(format!("保留员工 {} · 释放员工 {}", case.workers_retained, case.workers_released));
        }
        if let Some(acquirer) = &case.acquirer {
            let name = w.organization_display_name(acquirer, en);
            list.text(if en { format!("Acquirer · {name}") } else { format!("收购方：{name}") });
        }
        else if case.resolved_day.is_some() { list.note(if en { "Liquidation complete. Repayments used the proceeds from asset sales." } else { "清算已结束，按实际变现款清偿" }); }
        else if site.is_some_and(|s| s.status == EnterpriseStatus::Administration) {
            let recipe = w.industrial_plants().find(|(p, _)| p.organization() == case.organization).map(|(p, _)| &p.recipe);
            let mut candidates = 0;
            for org in w.organizations().filter(|o| o.id != case.organization && can_finance(w, &o.id)) {
                let peer = recipe.is_some_and(|recipe| w.industrial_plants().any(|(p, _)| p.organization() == org.id && &p.recipe == recipe));
                let creditor = w.private_credit().creditor_of(&org.id, &case.organization);
                if !(peer || creditor) { continue; }
                offer(list, state, format!("由{}收购", org_name(w, &org.id)), "按既有破产估值规则从收购方运营现金支付，接管资产与可保留岗位。不得使用存款或虚构资金。", Request::Acquire(case.organization.clone(), org.id.clone()), true);
                candidates += 1;
            }
            if candidates == 0 { list.disabled("收购此企业", "本人没有合资格的同行或债权企业"); }
        }
        count += 1;
    }
    if count == 0 { list.note(if en { "No firms are in bankruptcy proceedings." } else { "当前没有进入破产程序的企业" }); }
    list.note(if en { "Cash, debt and operating status determine when proceedings begin. Liquidation advances at daily close." }
        else { "破产程序由真实现金、债务及经营状态触发，清算按既有日结推进。" });
}

fn status(value: EnterpriseStatus) -> &'static str {
    match value { EnterpriseStatus::Operating => "正常经营", EnterpriseStatus::Administration => "破产管理", EnterpriseStatus::Acquired => "已被收购", EnterpriseStatus::Liquidating => "清算中", EnterpriseStatus::Closed => "已关闭" }
}
fn bank_status(value: BankStatus) -> &'static str {
    match value { BankStatus::Operating => "正常营业", BankStatus::CreditRestricted => "限制放贷", BankStatus::LiquidityCrisis => "流动性危机", BankStatus::Insolvent => "资不抵债", BankStatus::WindingDown => "有序清退", BankStatus::Closed => "已经关闭" }
}
