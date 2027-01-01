//! Trade ledger. Only the current order draft and menu choices live in the drawer.
use super::{Control, Desk, Drawer, InitialWorld, List};
use std::io;
use wwo_map_lab::{display_names as names, formal_bootstrap::freight::{
    FreightSaleQuote, FreightState, logistics::{DenyReason, ShipmentPreview, ShipmentRequest, StandingRouteStatus},
}};

#[derive(Clone, Copy)]
pub enum Order {
    Home, New, Pick(usize), Destination(usize), Page(usize),
    Quantity(i64), Margin(i64), Preview, Register,
    Pause(u64, bool), ReviewRemoval(u64), Remove(u64),
    Reroute(u64), Quote(u64), Sell(u64, FreightSaleQuote),
}

#[derive(Default)]
pub(super) struct State {
    choices: Vec<(String, String)>,
    destinations: Vec<String>,
    page: usize,
    draft: Option<ShipmentRequest>,
    selecting: bool,
    focused_lot: Option<u64>,
    removing: Option<u64>,
    quote: Option<(u64, FreightSaleQuote)>,
    preview: Option<RouteQuote>,
}

struct RouteQuote {
    minute: i64,
    actor: String,
    shipment: ShipmentPreview,
    schedule: Option<(i64, i64)>,
}

fn reason(r: DenyReason) -> &'static str {
    match r {
        DenyReason::Unauthorized => "无权经办此商号",
        DenyReason::InvalidRoute => "请核对航线、货品和数量，勿重复登记",
        DenyReason::NoCash => "商号资金不足",
        DenyReason::NoStock => "货源不足",
        DenyReason::Blocked => "运输受阻",
        DenyReason::LowMargin => "预计净利低于下限",
        DenyReason::NoPublishedQuote => "市面尚无报价",
        DenyReason::NoFundedDemand => "买方需求或收购资金不足",
    }
}

fn goods(w: &InitialWorld, good: &str, qty: i64) -> String {
    let (name, _, unit) = w.macro_economy().commodity_info(good).unwrap_or(("货品", "", ""));
    let label = names::entity_or("commodities", good, name, false);
    format!("{label} {}", quantity(qty, unit))
}

pub(super) fn quantity(qty: i64, unit: &str) -> String {
    let value = format!("{}.{:03}", qty / 1000, qty % 1000);
    format!("{}{unit}", value.trim_end_matches('0').trim_end_matches('.'))
}

fn sale_volume(q: FreightSaleQuote, unit: &str) -> String {
    format!("本次成交 {} · 余货 {}", quantity(q.quantity_milli, unit), quantity(q.remaining_milli, unit))
}

fn details(list: &mut List, w: &InitialWorld, req: &ShipmentRequest) {
    list.text(w.organization_display_name(&req.organization, false));
    if let Some(org) = w.organization(&req.organization) {
        list.text(format!("{} → {}", w.place_name(&org.place), w.place_name(&req.destination)));
    }
    list.text(format!("每批 {} · 净利下限 {}",
        goods(w, &req.good, req.quantity_milli), w.organization_currency(&req.organization).amount(req.minimum_margin_centimes)));
}

const PAGE: usize = 16;
const DEFAULT_BATCH_MILLI: i64 = 1000;

fn destination_label(w: &InitialWorld, places: &[String], i: usize) -> String {
    use wwo_map_lab::transport::NodeKind;
    let id = &places[i];
    let name = w.place_name(id);
    let mut label = match name.strip_suffix(" (unlocated Table II-A difference)") {
        Some(place) => format!("{place}（表 II-A 差额，未定位）"),
        None => name.to_owned(),
    };
    // The sorted list can split a city and its identically named pier across pages.
    if ![i.checked_sub(1), Some(i + 1)].into_iter().flatten()
        .any(|j| places.get(j).is_some_and(|other| w.place_name(other) == name)) {
        return label;
    }
    if let Some(node) = w.transport().node(id) {
        label.push_str(match node.kind {
            NodeKind::City => " · 城市",
            NodeKind::Port if id.starts_with("landing:") => " · 河运码头",
            NodeKind::Port => " · 港口",
            NodeKind::Junction => " · 枢纽",
            NodeKind::Area => " · 地区",
            NodeKind::Identity if w.transport().population_parent(id).is_some_and(|p| p != id.as_str()) => " · 人口分区",
            NodeKind::Identity => " · 地点",
        });
    }
    if let Some(market) = w.market_unit_at(id)
        .and_then(|unit| names::entity_ref("political_units", unit, false)) {
        label.push_str(&format!(" · {market}市场"));
    }
    label
}

impl Desk {
    pub(crate) fn commerce_back(&self) -> Control {
        self.commerce.back()
    }

    pub(crate) fn dismiss_commerce_detail(&mut self) -> bool {
        match self.commerce_back() {
            Control::Commerce(Order::Home) => self.commerce = State::default(),
            Control::Commerce(Order::New) => {
                self.commerce.draft = None;
                self.commerce.destinations.clear();
                self.commerce.page = 0;
            }
            Control::Commerce(Order::Page(_)) => {
                if let Some(draft) = &mut self.commerce.draft { draft.destination.clear(); }
            }
            _ => return false,
        }
        true
    }
}

impl State {
    fn back(&self) -> Control {
        use Order::*;
        if self.selecting {
            return Control::Commerce(match &self.draft {
                None => Home,
                Some(req) if req.destination.is_empty() => New,
                Some(_) => Page(self.page),
            });
        }
        if self.removing.is_some() || self.focused_lot.is_some() {
            Control::Commerce(Home)
        } else {
            Control::Open(Drawer::Closed)
        }
    }
}

pub(super) fn draw(list: &mut List, state: &State, w: &InitialWorld) {
    use Order::*;
    list.back(state.back());
    if let Some(id) = state.removing {
        let Some(route) = w.standing_routes().find(|r| r.id == id) else {
            list.note("商路已撤销或已不归你经办");
            return;
        };
        list.heading(format!("删除商路 {id}？"));
        details(list, w, &route.request);
        list.note("删除后不再发运新货批，在途货批照常运送。");
        list.button("确认删除商路", Control::Commerce(Remove(id)));
        list.button("保留商路", Control::Commerce(Home));
        return;
    }
    if state.selecting {
        let Some(req) = &state.draft else {
            let single = state.choices.first().filter(|(org, _)|
                state.choices.iter().all(|(other, _)| other == org)
                && w.org_can_manage_standing_route(org, &w.character().id));
            if let Some((org, _)) = single {
                list.route_summary.push("选定货品 · 新商路计划".into());
                list.route_summary.push(w.organization_display_name(org, false));
            } else {
                list.heading("选定商号与货品 · 新商路计划");
            }
            for (i, (org, good)) in state.choices.iter().enumerate() {
                if w.org_can_manage_standing_route(org, &w.character().id) {
                    let batch = format!("计划每批 {}", goods(w, good, DEFAULT_BATCH_MILLI));
                    let label = if single.is_some() { batch }
                        else { format!("{} · {batch}", w.organization_display_name(org, false)) };
                    list.button(label, Control::Commerce(Pick(i)));
                }
            }
            return;
        };
        let firm = w.organization_display_name(&req.organization, false);
        let cargo = goods(w, &req.good, req.quantity_milli);
        if req.destination.is_empty() {
            let pages = state.destinations.len().div_ceil(PAGE);
            list.route_summary.push(format!("收货地名册 · 第 {} / {pages} 页", state.page + 1));
            list.route_summary.push(firm);
            list.route_summary.push(format!("计划每批 {cargo}"));
            if pages > 1 {
                list.destination_pages = Some((state.page, pages));
            }
            for i in (0..state.destinations.len()).skip(state.page*PAGE).take(PAGE) {
                let name = destination_label(w, &state.destinations, i);
                list.button(format!("{:02}  {name}", i % PAGE + 1), Control::Commerce(Destination(i)));
            }
            return;
        }
        list.route_summary.push(format!("登记长期商路 · {firm}"));
        if let Some(org) = w.organization(&req.organization) {
            let destination = state.destinations.iter().enumerate().skip(state.page*PAGE).take(PAGE)
                .find(|(_, id)| *id == &req.destination)
                .map(|(i, _)| destination_label(w, &state.destinations, i))
                .unwrap_or_else(|| w.place_name(&req.destination).to_owned());
            list.route_summary.push(format!("{} → {destination}", w.place_name(&org.place)));
        }
        list.route_summary.push(format!("计划每批 {cargo} · 净利下限 {}",
            w.organization_currency(&req.organization).amount(req.minimum_margin_centimes)));
        let preview = state.preview.as_ref().filter(|p| p.minute == w.clock().snapshot().total_minutes
            && p.actor == w.character().id && &p.shipment.request == req && w.player_alive()
            && w.org_can_manage_standing_route(&req.organization, &p.actor));
        if let Some((start,end)) = preview.and_then(|p| p.schedule) {
            list.route_summary.push(format!("预览发运 {}",crate::market_ui::shipment_time(start)));
            list.route_summary.push(format!("预计到达 {}",crate::market_ui::shipment_time(end)));
        }
        list.route_summary.push("登记后每日尝试发运一批，次日起办。".into());
        let mut quantities = Vec::new();
        for delta in [-10,-1,1,10] {
            if req.quantity_milli.saturating_add(delta*1000)>0 {
                quantities.push((format!("每批数量 {delta:+}"), Control::Commerce(Quantity(delta*1000))));
            }
        }
        list.route_controls(quantities);
        let mut margins = Vec::new();
        for delta in [-100,-1,1,100] {
            if req.minimum_margin_centimes.saturating_add(delta) >= 0 {
                margins.push((format!("净利下限 {}", w.organization_currency(&req.organization).signed(delta)), Control::Commerce(Margin(delta))));
            }
        }
        list.route_controls(margins);
        list.button("询价", Control::Commerce(Preview));
        if let Some(p) = preview {
            let q = &p.shipment;
            let money = w.organization_currency(&req.organization);
            list.text(format!("进货 {} · 运费 {}",money.amount(q.purchase_centimes),money.amount(q.fare_centimes)));
            if q.premium_centimes > 0 {
                list.text(format!("海险 {} · 已计入签单款",money.amount(q.premium_centimes)));
            } else { list.note("本批无海险费"); }
            list.text(format!("签单支付 {} · 进口税冻结 {}",money.amount(q.payment_centimes),money.amount(q.duty_centimes)));
            list.text(format!("每批需占用 {} · 登记时不扣款",money.amount(q.required_centimes)));
            list.text(format!("电报货值 {} · 毛利 {}",money.amount(q.telegraph_value_centimes),money.amount(q.gross_margin_centimes)));
            list.text(format!("预计损耗 {} · 预计净利 {}",money.amount(q.expected_loss_centimes),money.amount(q.expected_margin_centimes)));
        } else if state.preview.is_some() {
            list.note("原报价已失效，请重新询价。");
        }
        list.button("确认登记", Control::Commerce(Register));
        return;
    }
    if state.focused_lot.is_some() {
        draw_lots(list, state, w);
        return;
    }
    list.heading("个人可用存货");
    if w.goods_held().next().is_none() { list.note("暂无可用存货 · 货批另列"); }
    for (good, qty, _) in w.goods_held() { list.text(goods(w, good, qty)); }
    list.link("持有物 · 查看与消费", super::super::Command::Page(super::super::Page::Property));
    list.link("市场 · 报价与采购", super::super::Command::Market("market_link",0));
    list.button("企业 · 生产与贷款",Control::Open(Drawer::Finance));

    list.heading("长期商路");
    let actor = &w.character().id;
    let mut merchants=w.organizations().filter(|o|o.is_merchant() && w.player_alive()
        && w.org_can_manage_standing_route(&o.id,actor)).peekable();
    if merchants.peek().is_none() {
        list.note("暂无可由本人登记商路的商号");
    } else if merchants.any(|o|!o.goods.is_empty()) {
        list.button("登记商路", Control::Commerce(New));
    } else {
        list.note("可经办商号暂无登记货品");
    }
    if w.standing_routes().next().is_none() { list.note("暂无经办商路"); }
    for route in w.standing_routes() {
        use StandingRouteStatus::*;
        let status = match route.status {
            Ready => "待发运", Dispatched => "已发运",
            PausedNoCash if route.reason == Some(DenyReason::NoFundedDemand) => "买方承接不足",
            PausedNoCash => "资金告急",
            NoStock => "缺货", Blocked => "受阻", LowMargin => "收益告警",
        };
        if route.manually_paused {
            list.heading(format!("商路 {} · 已停用", route.id));
            list.note(format!("停用前 · {status}"));
        } else {
            list.heading(format!("商路 {} · {status}", route.id));
        }
        if let Some(r) = route.reason { list.text(reason(r)); }
        details(list, w, &route.request);
        if let Some(id) = route.latest_lot { list.note(format!("最近发运 · 第 {id} 批")); }
        list.button(if route.manually_paused { "重新启用" } else { "停用商路" },
            Control::Commerce(Pause(route.id, !route.manually_paused)));
        list.button("删除商路", Control::Commerce(ReviewRemoval(route.id)));
    }

    list.heading("在途与待处置货批");
    draw_lots(list, state, w);
}

fn draw_lots(list: &mut List, state: &State, w: &InitialWorld) {
    use Order::*;
    let actor = &w.character().id;
    let mut any = false;
    for lot in w.freight_lots().rev() {
        if state.focused_lot.is_some_and(|id| id != lot.id) { continue; }
        use FreightState::*;
        let (name, _, unit) = w.macro_economy().commodity_info(&lot.good).unwrap_or(("货品", "", ""));
        let product = names::entity_or("commodities", &lot.good, name, false);
        // Both totals are ledger centimes. Present the whole lot in one explicit
        // denomination, including after forwarding or a partial sale.
        let costs = |list: &mut List| {
            if lot.purchase_centimes > 0 && w.market_unit_at(&lot.origin).is_some() {
                let money = w.currency_at(&lot.origin);
                list.text(format!("整批采购 {} · 净运费 {}",
                    money.amount(lot.purchase_centimes), money.amount(lot.freight_centimes)));
                if let Ok(c) = w.freight_charges(lot.id) {
                    if c.refunded_centimes > 0 {
                        list.text(format!("运费已退 {} · 已从净运费中扣除",money.ledger_amount(c.refunded_centimes)));
                    }
                    if c.premium_centimes > 0 { list.text(format!("海险实付 {}",money.amount(c.premium_centimes))); }
                    if c.held_duty_centimes > 0 { list.text(format!("进口税冻结 {}",money.amount(c.held_duty_centimes))); }
                    if c.paid_duty_centimes > 0 { list.text(format!("进口税实付 {}",money.amount(c.paid_duty_centimes))); }
                }
                list.note("以上费用按始发地币种折算。");
            }
        };
        let (status, place) = match &lot.state {
            InTransit { reservation_id, destination } => {
                if w.transport_return_arrival_minute(*reservation_id).is_some() {
                    ("返航", w.freight_progress(*reservation_id).0.unwrap_or(&lot.origin))
                } else { ("运往", destination.as_str()) }
            }
            Interrupted { place } => ("运输中断", place.as_str()),
            Delivered { destination } => ("已抵达", destination.as_str()),
            Purchased => ("待发运 · 始发地", lot.origin.as_str()),
            Sold { destination, revenue_centimes, net_centimes, .. } => {
                if state.focused_lot == Some(lot.id) {
                    any = true;
                    // Sold lots retain the original purchase quantity, not the unsold balance.
                    list.heading(format!("第 {} 批 · {product} · 已售完",lot.id));
                    list.text(format!("成交地 {} · 可售余量 {}",w.place_name(destination),quantity(0,unit)));
                    list.text(format!("累计货款入账 {}",w.currency_at(destination).amount(*revenue_centimes)));
                    costs(list);
                    if let Some((result,pending))=w.merchant_train_margin(lot.id){
                        let money=w.currency_at(destination);
                        let label=if pending{"待返空，已计返程票或冻结额"}else{"往返已结"};
                        list.text(format!("原货单差额 {} · 自营经营净利 {}（{label}）",money.signed(*net_centimes),
                            result.map_or_else(||"待核账".to_owned(),|v|money.signed(v))));
                    }else{list.text(format!("结算净利 {}",w.currency_at(destination).signed(*net_centimes)));}
                    list.link("市场采购 · 查看报价后选采购货批",super::super::Command::Market("local_market",0));
                }
                continue;
            }
        };
        any = true;
        let owner = if lot.owner()==actor { "个人".to_owned() } else {
            let org = w.organizations().find(|o| o.firm.as_deref()==Some(lot.owner()));
            w.organization_display_name(org.map_or(lot.owner(), |o| &o.id), false)
        };
        let batch = format!("第 {} 批 · {product} · {}",lot.id,w.place_name(place));
        list.heading(format!("第 {} 批 · {product} · {status} {}", lot.id, w.place_name(place)));
        list.text(format!("{} · {owner}", quantity(lot.quantity_milli,unit)));
        costs(list);
        if matches!(lot.state, Delivered { .. } | Interrupted { .. }) {
            if let Some((sent,loss,arrival)) = lot.last_dispatch_quantities() {
                list.text(format!("本段发运 {} · 登记损耗 {}",quantity(sent,unit),quantity(loss,unit)));
                if let Some(total) = arrival {
                    list.text(format!("到站 {} · 现余 {}",quantity(total,unit),quantity(lot.quantity_milli,unit)));
                } else if lot.quantity_milli == 0 {
                    list.note("站内过期也计入损耗，抵达时数量未单列。");
                }
            }
            if lot.quantity_milli == 0 {
                list.note(format!("第 {} 批已无余货，无法出售或改道。",lot.id));
                continue;
            }
            if let Some((id, q)) = state.quote.filter(|q| q.0==lot.id) {
                list.text(format!("报价可售 {} · 成交后预计余量 {}",quantity(q.quantity_milli,unit),quantity(q.remaining_milli,unit)));
                list.text(format!("收购价 {} / {unit} · 报价收入 {}", w.currency_at(place).amount(q.unit_centimes), w.currency_at(place).amount(q.amount_centimes)));
                list.button(format!("确认出售 · {batch}"), Control::Commerce(Sell(id,q)));
            } else {
                list.button(format!("询收购价 · {batch}"), Control::Commerce(Quote(lot.id)));
            }
            list.button(format!("选点改道 · {batch}"), Control::Commerce(Reroute(lot.id)));
        }
    }
    if !any {
        list.note(if state.focused_lot.is_some() { "当前经办记录中查不到该批" } else { "暂无经办中的货批" });
        list.link("市场采购 · 查看报价后选采购货批",super::super::Command::Market("local_market",0));
    }
}

pub(crate) fn apply(order: Order, desk: &mut Desk, w: &mut InitialWorld) -> io::Result<()> {
    use Order::*;
    let actor = w.character().id.clone();
    let stale = || io::Error::other("商簿内容有变，请重新选择");
    let state = &mut desk.commerce;
    desk.message.clear();
    state.preview = None;
    match order {
        Home => *state = State::default(),
        New => {
            let mut choices = Vec::new();
            for org in w.organizations().filter(|org| org.is_merchant() && w.org_can_manage_standing_route(&org.id, &actor)) {
                choices.extend(org.goods.iter().map(|good| (org.id.clone(),good.clone())));
            }
            if choices.is_empty() || !w.player_alive() { return Err(stale()); }
            *state = State { selecting: true, choices, ..State::default() };
        }
        Pick(i) => {
            let (organization, good) = state.choices.get(i).cloned().ok_or_else(stale)?;
            let org = w.organization(&organization).ok_or_else(stale)?;
            if !w.org_can_manage_standing_route(&organization, &actor) { return Err(stale()); }
            // Gather destinations once on selection. Rendering only reads the current page.
            let net = w.transport();
            let origin = net.routing_node(&org.place);
            let mut destinations: Vec<_> = net.nodes().filter(|node| {
                let id = node.id.as_str();
                Some(id) != origin && net.routing_node(id) == Some(id)
                    && w.market_unit_at(id).is_some()
            }).map(|node| node.id.clone()).collect();
            destinations.sort_by_cached_key(|id| w.place_name(id).to_owned());
            if destinations.is_empty() { return Err(io::Error::other("暂无可查的收货地")); }
            state.destinations = destinations;
            state.page = 0;
            state.draft = Some(ShipmentRequest { organization, good, destination: String::new(),
                quantity_milli: DEFAULT_BATCH_MILLI, minimum_margin_centimes: 0 });
        }
        Page(page) => {
            if page > state.destinations.len().saturating_sub(1)/PAGE { return Err(stale()); }
            state.draft.as_mut().ok_or_else(stale)?.destination.clear();
            state.page = page;
        }
        Destination(i) => {
            let id = state.destinations.get(i).ok_or_else(stale)?;
            state.draft.as_mut().ok_or_else(stale)?.destination = id.clone();
        }
        Quantity(delta) | Margin(delta) => {
            let req = state.draft.as_mut().ok_or_else(stale)?;
            if matches!(order, Quantity(_)) {
                req.quantity_milli = req.quantity_milli.saturating_add(delta).max(1);
            } else {
                req.minimum_margin_centimes = req.minimum_margin_centimes.saturating_add(delta).max(0);
            }
            return Ok(());
        }
        Preview => {
            let req = state.draft.as_ref().ok_or_else(stale)?;
            desk.message = match w.preview_shipment_schedule(&actor, req) {
                Ok((q, times)) => {
                    state.preview = Some(RouteQuote { minute: w.clock().snapshot().total_minutes,
                        actor, shipment: q, schedule: times });
                    String::new()
                }
                Err(r) => reason(r).into(),
            };
            return Ok(());
        }
        Register => {
            let req = state.draft.as_ref().ok_or_else(stale)?;
            let id = w.add_standing_route(&actor, req.clone()).map_err(|r| io::Error::other(reason(r)))?;
            *state = State::default();
            desk.message = format!("商路 {id} 已登记，次日起办");
        }
        Pause(id, paused) => {
            w.set_standing_route_paused(&actor, id, paused).map_err(|r| io::Error::other(reason(r)))?;
            desk.message = if paused { format!("商路 {id} 已停用，在途货批照常运送") }
                else { format!("商路 {id} 已启用，下次结算办理") };
            return Ok(());
        }
        ReviewRemoval(id) => {
            if !w.standing_routes().any(|r| r.id == id) { return Err(stale()); }
            *state = State { removing: Some(id), ..State::default() };
        }
        Remove(id) => {
            if state.removing != Some(id) || !w.cancel_standing_route(&actor, id) {
                return Err(stale());
            }
            *state = State::default();
            desk.message = format!("商路 {id} 已删除，在途货批照常运送");
        }
        Quote(id) => {
            *state = State { focused_lot: Some(id), ..State::default() };
            desk.offset = 0;
            state.quote = Some((id, w.freight_sale_details(id)?));
            return Ok(());
        }
        Sell(id, q) => {
            if state.quote.take() != Some((id, q)) || w.freight_sale_details(id)? != q {
                return Err(io::Error::other("收购价或货量已变，请重新询价"));
            }
            let lot = w.freight_lots().find(|lot| lot.id==id).ok_or_else(stale)?;
            let unit = w.macro_economy().commodity_info(&lot.good).map_or("", |v| v.2);
            let volume = sale_volume(q, unit);
            let money = match &lot.state {
                FreightState::Delivered { destination } => w.currency_at(destination),
                FreightState::Interrupted { place } => w.currency_at(place),
                _ => w.local_currency(),
            };
            w.sell_freight(id, q.unit_centimes)?;
            desk.message = format!("第 {id} 批 · {volume} · 货款 {}", money.amount(q.amount_centimes));
            desk.offset = 0;
            return Ok(());
        }
        Reroute(_) => return Err(stale()),
    }
    desk.offset = 0;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{Action, Command, Entry};
    use wwo_map_lab::formal_bootstrap::WorldBootstrap;

    #[test]
    fn commerce_partial_sale_volume_includes_remaining_stock() {
        let quote = FreightSaleQuote { unit_centimes: 500, amount_centimes: 6,
            quantity_milli: 12, remaining_milli: 8 };
        assert_eq!(sale_volume(quote, "吨"), "本次成交 0.012吨 · 余货 0.008吨");
        assert_eq!(sale_volume(FreightSaleQuote { remaining_milli: 0, ..quote }, "吨"),
            "本次成交 0.012吨 · 余货 0吨");
    }

    #[test]
    fn commerce_escape_follows_back_through_draft_and_lot_views() {
        let mut desk = Desk::default();
        desk.open(Drawer::Commerce);
        assert!(matches!(desk.commerce_back(), Control::Open(Drawer::Closed)));
        desk.commerce.focused_lot = Some(1);
        assert!(matches!(desk.commerce_back(), Control::Commerce(Order::Home)));
        desk.commerce = State { removing: Some(1), ..State::default() };
        assert!(matches!(desk.commerce_back(), Control::Commerce(Order::Home)));
        desk.commerce = State { selecting: true, page: 2, ..State::default() };
        assert!(matches!(desk.commerce_back(), Control::Commerce(Order::Home)));
        desk.commerce.draft = Some(ShipmentRequest {
            organization: "organization:opening_london_merchant".into(), destination: String::new(),
            good: "kerosene".into(), quantity_milli: 1000, minimum_margin_centimes: 1,
        });
        assert!(matches!(desk.commerce_back(), Control::Commerce(Order::New)));
        desk.commerce.draft.as_mut().unwrap().destination = "place:berlin".into();
        assert!(matches!(desk.commerce_back(), Control::Commerce(Order::Page(2))));
    }

    #[test]
    fn commerce_route_requires_confirmation_and_keeps_pause_separate() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let bootstrap = WorldBootstrap::load_from(&data).unwrap();
        let mut world = bootstrap.create("british_isles_1900").unwrap();
        let shop = "organization:opening_london_merchant";
        world.accept_organization_partnership(shop).unwrap();
        world.contribute_to_business(shop, 500).unwrap();
        world.advance_migrated_domains(1440, &std::collections::BTreeMap::new()).unwrap();
        let mut desk = Desk::default();
        desk.open(Drawer::Commerce);
        desk.commerce.draft = Some(ShipmentRequest {
            organization: shop.into(), destination: "place:berlin".into(),
            good: "kerosene".into(), quantity_milli: 1000, minimum_margin_centimes: 1,
        });
        apply(Order::Register, &mut desk, &mut world).unwrap();
        let id = world.standing_routes().next().unwrap().id;
        let mut list = List::default();
        draw(&mut list, &desk.commerce, &world);
        assert!(list.entries.iter().any(|row| matches!(row,
            Entry::Button(_, Action::Hud(Command::Page(crate::formal_ui::Page::Property))))));
        assert!(list.entries.iter().any(|row| matches!(row,
            Entry::Button(_, Action::Hud(Command::Gameplay(Control::Commerce(Order::ReviewRemoval(key))))) if *key == id)));
        for paused in [true, false] {
            apply(Order::Pause(id, paused), &mut desk, &mut world).unwrap();
            assert_eq!(world.standing_routes().find(|r| r.id == id).unwrap().manually_paused, paused);
        }
        assert!(apply(Order::Remove(id), &mut desk, &mut world).is_err());
        apply(Order::ReviewRemoval(id), &mut desk, &mut world).unwrap();
        apply(Order::Home, &mut desk, &mut world).unwrap();
        assert!(apply(Order::Remove(id), &mut desk, &mut world).is_err());
        apply(Order::ReviewRemoval(id), &mut desk, &mut world).unwrap();
        apply(Order::Remove(id), &mut desk, &mut world).unwrap();
        assert!(world.standing_routes().all(|route| route.id != id));
    }
}
