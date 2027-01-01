use super::*;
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
        let mut count = 0;
        for (plant, _) in w.industrial_plants().filter(|(p, _)| visible_enterprise(w, &p.organization())) {
            let id = plant.organization();
            offer(list, state, w.organization_display_name(&id, en), "", Request::Select(Panel::Finance, id), false);
            count += 1;
        }
        if count == 0 { list.note(if en { "You do not manage or hold shares in any industrial firms." } else { "当前没有可经营或持股的工业企业" }); }
        list.button(if en { "Personal actions · Trade and factories" } else { "前往个人经商办厂" }, super::super::Control::Open(super::super::Drawer::Actions));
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
        capacity *= i64::from(method.batches_per_day);
        list.text(format!("生产方式 · {} · 每批 {} 人", method.name_zh, plant.workers_per_batch));
        if let Some(job) = line.retrofit() {
            let target = wwo_map_lab::tech_pm::catalog().method(&job.target_id).unwrap();
            list.note(format!("改造为{} · 还需停工 {} 天", target.name_zh, job.remaining_days));
            capacity = 0;
        }
    }
    if may_view { list.text(format!("日产能 {capacity} 批 · 累计完成 {batches} 批")); }
    if let Some(shift) = w.production_shift(&plant.firm()) {
        let jobs = shift.jobs().map(|(job, count)| {
            let name = match (job.occupation_id.as_str(), job.skill_id.as_deref()) {
                (_, Some("engineering")) => "工程技能岗",
                ("skilled_worker", _) => "熟练工",
                ("farmer", _) => "农工",
                _ => "普通工",
            };
            format!("{name} {count}")
        }).collect::<Vec<_>>();
        list.note(format!("当日 {} 批 · {}", shift.batches, jobs.join(" · ")));
        for (id, quantity) in shift.losses_milli() {
            let good = if id == "milk" { "鲜奶" } else { id };
            list.note(format!("{good}损耗 {:.3} 吨", quantity as f64 / 1000.));
        }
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
    if can_borrow {
        button(list, "申请扩产贷款", Control::Picker(Picker::Loan));
    } else { list.disabled("申请扩产贷款", "当前无借款权限或企业资产已冻结"); }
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
