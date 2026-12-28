use super::*;
use std::{cell::OnceCell, cmp::Ordering};
use wwo_map_lab::{
    display_names::entity_or,
    formal_clock::GameClock,
    formal_macro::{MarketScope, TradeBar},
};

const TREND_DAYS: usize = 90;

#[derive(Clone, Copy)]
struct Reading {
    minute: i64,
    operating: usize,
    plants: usize,
    net_cash: i128,
    issued: i128,
}

#[derive(Default)]
pub(super) struct History {
    // One slot per calendar day from the first request. Never retain a report
    // or invent a value when the market was closed or a worker failed.
    days: VecDeque<Option<Reading>>,
    end: i64,
}

#[derive(Clone, Copy)]
pub(super) enum Trend { Operating, Cash, Issued }

impl Trend {
    fn label(self, row: &Reading) -> String {
        match self {
            Self::Operating => industrial_share(row.operating, row.plants),
            Self::Cash => cash_number(row.net_cash, false),
            Self::Issued => cash_number(row.issued, false),
        }
    }
}

impl History {
    pub(super) fn advance(&mut self, day: i64) {
        if self.days.is_empty() || day < self.end {
            self.days.clear();
            self.days.push_back(None);
        } else if day > self.end {
            let gap = (day - self.end).min(TREND_DAYS as i64) as usize;
            let expired = (self.days.len() + gap).saturating_sub(TREND_DAYS);
            self.days.drain(..expired);
            self.days.resize(self.days.len() + gap, None);
        }
        self.end = day;
    }

    pub(super) fn record(&mut self, report: &MarketReport) {
        self.advance(report.day);
        // Enter refreshes the same day. A failed retry leaves that reading intact.
        *self.days.back_mut().unwrap() = Some(Reading {
            minute: report.cash.minute,
            operating: report.industry.operating,
            plants: report.industry.operating + report.industry.stopped,
            net_cash: report.cash.ledger_cash,
            issued: report.credit.principal_issued,
        });
    }

    pub(super) fn draw(&self, ui: &mut Surface<'_>, area @ [x, y, w, h]: [f32; 4],
        kind: Trend, cursor: Option<[f64; 2]>) {
        if h < 68. || w < 86. || self.days.is_empty() { return; }
        let theme = palette();
        let (name, ink) = match kind {
            Trend::Operating => (("工业开工率", "Operating rate"), TEAL),
            Trend::Cash => (("全球净现金", "World net cash"), GOLD),
            Trend::Issued => (("银行累计放款", "Bank loans issued"), BLUE),
        };
        let name = ui.word(name);
        let unit = if matches!(kind, Trend::Operating) { "" } else { " Fr" };
        ui.fill.rect(x, y, w, h, theme.shade);
        ui.market_note(name, [x + 6., y + 1., w * 0.41 - 8., 20.], ink);
        let len = self.days.len();
        let first = self.end + 1 - len as i64;
        let get = |i: usize| self.days[i].as_ref()
            .filter(|row| !matches!(kind, Trend::Operating) || row.plants > 0);
        let readings = (0..len).filter_map(get);
        let count = readings.clone().count();
        // A reported day without plants has no rate. A missing panel sample is different.
        let no_close_label=ui.word(("未日结","No close"));
        let no_report_label=ui.word(("无日记录","No report"));
        let missing_label=ui.word(("缺测","Missing"));
        let absent = |i: usize| {
            if matches!(kind,Trend::Operating) && self.days[i].is_some_and(|r|r.plants==0) {
                if first+i as i64==0 {no_close_label} else {no_report_label}
            } else {missing_label}
        };
        let mut coverage = format!("D{first} – D{}   ·   {} {count}",self.end,ui.word(("面板采样","Panel samples")));
        let mut missing=len-count;
        if matches!(kind,Trend::Operating) {
            let no_close=first==0 && self.days[0].is_some_and(|r|r.plants==0);
            let no_report=self.days.iter().flatten().filter(|r|r.plants==0).count()-usize::from(no_close);
            missing-=no_report+usize::from(no_close);
            if no_close {coverage.push_str(ui.word(("   ·   D0 未日结","   ·   D0 no close")));}
            if no_report>0 {coverage.push_str(&format!("   ·   {no_report_label} {no_report}"));}
        }
        if missing>0 || !matches!(kind,Trend::Operating) {
            coverage.push_str(&format!("   ·   {missing_label} {missing}"));
        }
        ui.market_note(&coverage, [x + 6., y + h - 21., w - 12., 20.], theme.muted);
        let Some(origin) = readings.clone().next() else {
            let message=if len==1 && matches!(kind,Trend::Operating) {absent(0)} else {ui.word(("无有效记录","No readings"))};
            ui.market_note(message, [x + 6., y + h * 0.5 - 10., w - 12., 20.], theme.muted);
            return;
        };
        // Subtract centimes before converting to plot coordinates so even a
        // one-centime change in a large balance remains visible.
        let level = |row: &Reading| match kind {
            Trend::Operating => row.operating as f64 / row.plants as f64,
            Trend::Cash => (row.net_cash - origin.net_cash) as f64,
            Trend::Issued => (row.issued - origin.issued) as f64,
        };
        let order = |a: &&Reading, b: &&Reading| level(a).total_cmp(&level(b));
        let low = readings.clone().min_by(order).unwrap();
        let high = readings.max_by(order).unwrap();
        let span = level(high) - level(low);
        let labels = [kind.label(high), kind.label(low)];
        let axis = labels.iter().map(|v| ui.skin.width(v, 0)).fold(42_f32, f32::max).min(w * 0.34);
        let left = x + axis + 14.;
        let width = w - axis - 24.;
        let top = y + 30.;
        let height = h - 60.;
        let ordinate = |row: &Reading| top + height * if span == 0. { 0.5 }
            else { ((level(high) - level(row)) / span) as f32 };
        let abscissa = |i: usize| left + width * if len == 1 { 0.5 } else { i as f32 / (len - 1) as f32 };
        let hover = cursor.filter(|&p| inside([left - 4., top - 6., width + 8., height + 12.], p));
        let selected = hover.map_or(len - 1, |p| {
            (((p[0] as f32 - left) / width * (len - 1) as f32).round() as usize).min(len - 1)
        });
        let amount = get(selected).map_or_else(|| absent(selected).to_owned(),
            |row| format!("{}{unit}", kind.label(row)));
        ui.market_note(&amount, [x + w * 0.41, y + 1., w * 0.59 - 6., 20.], theme.ivory);
        let single = matches!(kind, Trend::Operating) && count == 1;
        if !single {
            ui.fill.rect(left, top, 1., height, theme.line);
            for (row, label) in [high, low].into_iter().zip(labels) {
                let tick = ordinate(row);
                ui.fill.rect(left, tick, width, 1., theme.line);
                ui.market_note(&label, [x + 5., tick - 9., axis + 3., 18.], theme.muted);
                if span == 0. || height < 19. { break; }
            }
            ui.fill.rect(abscissa(selected) - 0.5, top, 1., height, theme.muted);
        }
        let mut previous = None;
        for i in 0..len {
            let Some(row) = get(i) else { previous = None; continue };
            let point = [abscissa(i), ordinate(row)];
            if single {
                // Keep the actual day on the time axis. A full-width price rule
                // through a lone reading would look like a constant rate.
                let [cx,cy]=point;
                ui.fill.shape(&[[cx,cy-5.],[cx+5.,cy],[cx,cy+5.],[cx-5.,cy]],ink);
                let date=date_label(first+i as i64);
                let caption=format!("{} · {date} · {} {} / {} · {}",ui.word(("仅一个采样点","One sample")),
                    ui.word(("开工","Running")),row.operating,row.plants,kind.label(row));
                let before=cx-x-22.;
                let after=x+w-cx-22.;
                if before>=after {
                    ui.fitted_right(&caption,[x+8.,cy-10.,before,20.],theme.ivory);
                } else {
                    ui.market_note(&caption,[cx+14.,cy-10.,after,20.],theme.ivory);
                }
                continue;
            }
            if let Some(last) = previous { ui.fill.line(last, point, 1.8, ink); }
            let r = if i == selected { 3.5 } else { 1.8 };
            ui.fill.rect(point[0] - r, point[1] - r, 2. * r, 2. * r, ink);
            previous = Some(point);
        }
        if let Some(p) = hover {
            let date = date_label(first + selected as i64);
            let when = self.days[selected].map_or(date.clone(), |row| format!("{date}  {}", sample_time(row.minute)));
            let mut lines = vec![when, format!("{name}  {amount}")];
            if let (Trend::Operating, Some(row)) = (kind, get(selected)) {
                lines.push(format!("{}  {} / {}", ui.word(("开工", "Running")), row.operating, row.plants));
            }
            tooltip(ui, area, p, &lines);
        }
    }
}

#[derive(Default)]
enum Scope {
    #[default]
    World,
    Polity(String),
    Center(String, String),
}

impl Scope {
    fn key(&self) -> MarketScope<'_> {
        match self {
            Self::World => MarketScope::Global,
            Self::Polity(unit) => MarketScope::Domestic(unit),
            Self::Center(id, _) => MarketScope::Local(id),
        }
    }

    fn label(&self, world: &InitialWorld, english: bool) -> String {
        let polity = |unit: &str| {
            let original = world.sources().polities().get(unit).map_or(unit, |p| &p.name_zh);
            entity_or("political_units", unit, original, english)
        };
        match self {
            Self::World => if english { "Global" } else { "全球" }.into(),
            Self::Polity(unit) => polity(unit),
            Self::Center(id, unit) => {
                let place = id.strip_prefix("market:center:")
                    .map(|id| world.place_display_name(id, english))
                    .unwrap_or(if english { "Core" } else { "本区" });
                format!("{} / {place}", polity(unit))
            }
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Sort { #[default] Name, Move, Gap }

#[derive(Clone, Copy, Default, PartialEq)]
enum Period { #[default] Day, Week, Month }

const PERIODS: [(Period, Words); 3] = [
    (Period::Day, ("日线", "Day")), (Period::Week, ("周线", "Week")), (Period::Month, ("月线", "Month")),
];

fn vs_base(change: i64) -> String {
    if change == 0 { "0.00%".into() } else { format!("{:+.2}%", change as f64 / 100.) }
}

struct Quote {
    product: usize,
    name: String,
    price: f64,
    change: i64,
    gap: Option<f64>,
    base: i64,
}

#[derive(Default)]
pub(super) struct Chart {
    reveal_product: bool,
    revealed_scroll: Cell<Option<usize>>,
    last_list: Cell<Option<(usize, usize, bool)>>,
    scope: Scope,
    sort: Sort,
    descending: bool,
    period: Period,
    offset: usize,
    selected_day: Option<i64>,
    rows: OnceCell<Vec<Quote>>,
    bars: OnceCell<Vec<Candle>>,
}

impl Chart {
    pub(super) fn single_or_empty(&self) -> bool {
        self.bars.get().is_some_and(|bars| bars.len() <= 1)
    }

    pub(super) fn level(&self) -> Words {
        match self.scope {
            Scope::World => ("全球", "Global"),
            Scope::Polity(_) => ("所属国内市场", "Domestic market"),
            Scope::Center(..) => ("所属本地市场", "Local market"),
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.rows.take();
        self.bars.take();
    }

    fn reset_window(&mut self) {
        self.offset = 0;
        self.selected_day = None;
        self.bars.take();
    }

    fn sort_rows(&self, rows: &mut [Quote]) {
        rows.sort_by(|a, b| {
            let order = match self.sort {
                Sort::Name => a.name.cmp(&b.name),
                Sort::Move => a.change.cmp(&b.change),
                Sort::Gap => match (a.gap, b.gap) {
                    (Some(a), Some(b)) => a.total_cmp(&b),
                    (None, Some(_)) => return Ordering::Greater,
                    (Some(_), None) => return Ordering::Less,
                    _ => Ordering::Equal,
                },
            };
            (if self.descending { order.reverse() } else { order })
                .then_with(|| a.name.cmp(&b.name)).then(a.product.cmp(&b.product))
        });
    }

    fn quotes(&self, data: &MarketReport, products: &[String], world: &InitialWorld, english: bool) -> &[Quote] {
        self.rows.get_or_init(|| {
            let local;
            let book = match &self.scope {
                Scope::World => &data.global,
                Scope::Polity(unit) => &data.domestic[unit],
                Scope::Center(id, _) => {
                    local = world.market_debug_local_quotes(id);
                    &local
                }
            };
            let mut rows = products.iter().enumerate().filter_map(|(product, id)| {
                let q = book.get(id)?;
                let label = world.macro_economy().commodity_info(id).map_or(id.as_str(), |v| v.0);
                Some(Quote { product, name: market_name(id, label, english),
                    price: q.price_centimes, change: q.change_bp, gap: unfilled_share(q),
                    base: q.base_price_centimes })
            }).collect::<Vec<_>>();
            self.sort_rows(&mut rows);
            rows
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Prices {
    open: f64,
    high: f64,
    low: f64,
    close: f64,
}

fn session_prices(trade: TradeBar, scope: MarketScope<'_>) -> Option<Prices> {
    if matches!(scope, MarketScope::Local(_)) {
        let TradeBar { open, high, low, close, .. } = trade;
        return Some(Prices { open, high, low, close });
    }
    let price = trade.vwap()?;
    Some(Prices { open: price, high: price, low: price, close: price })
}

struct Candle {
    start: i64,
    end: i64,
    bar: Option<Prices>,
    volume: f64,
    turnover: Option<f64>,
    vwap: Option<f64>,
    color: Color,
}

fn movement(before: f64, after: f64) -> Color {
    if after > before { ALERT } else if after < before { BALANCED } else { MUTED }
}

fn candles(days: &[(i64, Option<TradeBar>)], period: Period, scope: MarketScope<'_>) -> Vec<Candle> {
    let mut result = Vec::<Candle>::new();
    let mut last = None;
    let aggregate = !matches!(scope, MarketScope::Local(_));
    for &(day, trade) in days {
        let key = match period {
            Period::Day => day,
            Period::Week => day / 7, // Epoch is Monday.
            Period::Month => {
                let mut clock = GameClock::default();
                clock.advance_minutes(day * MINUTES_PER_DAY).unwrap();
                let date = clock.current_date();
                date.year * 12 + i64::from(date.month)
            }
        };
        if last != Some(key) {
            result.push(Candle { start: day, end: day, bar: None, volume: 0., turnover: Some(0.), vwap: None, color: MUTED });
            last = Some(key);
        }
        let candle = result.last_mut().unwrap();
        candle.end = day;
        let Some(trade) = trade else { continue; };
        let first = candle.volume == 0.;
        candle.volume += trade.volume;
        candle.turnover=candle.turnover.zip(trade.turnover_centimes()).map(|(a,b)|a+b);
        // An unknown legacy VWAP invalidates the period's prices, never its volume.
        let Some(next) = session_prices(trade, scope) else {
            candle.bar = None;
            candle.vwap = None;
            continue;
        };
        if first {
            candle.bar = Some(next);
            if aggregate { candle.vwap = Some(next.close); }
        } else if let Some(b) = &mut candle.bar {
            b.high = b.high.max(next.high);
            b.low = b.low.min(next.low);
            b.close = next.close;
            // Period VWAP weights daily executions by volume. Only daily VWAPs set the range.
            if let Some(mean) = &mut candle.vwap {
                *mean += (next.close - *mean) * (trade.volume / candle.volume);
            }
        }
    }
    // Compare before clipping the visible window, and break the series at unknown prices.
    let mut previous = None;
    for candle in &mut result {
        candle.color = if aggregate {
            previous.zip(candle.vwap).map_or(MUTED, |(a, b)| movement(a, b))
        } else {
            candle.bar.map_or(MUTED, |b| movement(b.open, b.close))
        };
        previous = candle.vwap;
    }
    result
}

const COLUMNS: [f32; 4] = [0.34, 0.20, 0.23, 0.23];
const SCOPES: [Words; 4] = [("全球", "Global"), ("国内", "Domestic"), ("本地", "Local"), ("排行", "Top")];

struct Layout {
    list: [f32; 4],
    plot: [f32; 4],
    tools: [[f32; 4]; 4],
    periods: [[f32; 4]; 3],
    arrows: [[f32; 4]; 2],
}

impl Layout {
    // Reserve a separate line for the price basis; input uses this same chart origin.
    fn chart(&self) -> [f32; 4] {
        let [x, y, w, h] = self.plot;
        let extra = if h >= 250. { 69. } else if h >= 200. { 23. } else { 0. };
        [x, y + extra, w, h - extra]
    }

    fn new([x, y, w, h]: [f32; 4]) -> Self {
        let left = (w * 0.40).floor();
        let right = x + left + 12.;
        let width = w - left - 12.;
        let toolbar = y + 60.;
        let top = toolbar + 31.;
        let height = (y + h - top).max(0.);
        Self {
            list: [x, top, left, height],
            plot: [right, top, width, height],
            tools: std::array::from_fn(|i| section_rect(x, toolbar, left, i, 4)),
            periods: std::array::from_fn(|i| section_rect(right, toolbar, (width - 76.).min(270.), i, 3)),
            arrows: [[x + w - 70., toolbar, 33., 27.], [x + w - 35., toolbar, 33., 27.]],
        }
    }

    fn window(&self, count: usize, offset: usize) -> std::ops::Range<usize> {
        let capacity = ((self.plot[2] - 90.) / 9.).floor().max(1.) as usize;
        let end = count - offset.min(count.saturating_sub(capacity));
        end.saturating_sub(capacity)..end
    }
}

pub(super) fn compact_quotes(area: [f32; 4]) -> bool {
    area[2] < 400. || Layout::new(area).plot[3] < 112.
}

pub(super) fn turnover_plot([x,y,w,h]: [f32;4]) -> [f32;4] {
    let axis=(w*0.18).min(110.);
    [x+axis,y+107.,w-axis,(h-136.).max(0.)]
}

fn row_at([x, y, w, h]: [f32; 4], p: [f64; 2], scroll: usize, len: usize) -> Option<usize> {
    let visible = ((h - ROW_H) / ROW_H).floor().max(0.) as usize;
    if !inside([x, y + ROW_H, w, visible as f32 * ROW_H], p) { return None; }
    let i = scroll.min(len.saturating_sub(visible)) + ((p[1] as f32 - y - ROW_H) / ROW_H) as usize;
    (i < len).then_some(i)
}

impl Panel {
    // The sorted rows and visible height are available only when drawing.
    // Adopt that first visible row before processing the next input.
    pub(super) fn commit_quote_scroll(&mut self) {
        let chart = &mut self.market.chart;
        if let Some(first) = chart.revealed_scroll.take() {
            self.scroll = first;
        }
        chart.reveal_product = false;
    }

    pub(super) fn apply_market_scope(&mut self) {
        self.market.chart.scope = match self.market.area.as_ref() {
            Some(MarketArea { unit: Some(unit), center: Some(id), .. }) => Scope::Center(id.clone(), unit.clone()),
            Some(MarketArea { unit: Some(unit), .. }) => Scope::Polity(unit.clone()),
            _ => Scope::World,
        };
        self.market.chart.invalidate();
        self.market.chart.reset_window();
    }

    fn open_scope(&mut self, scope: Scope) {
        self.market.chart.scope = scope;
        self.market.chart.reveal_product = true;
        self.market.chart.rows.take();
        self.market.chart.reset_window();
        self.market.section = MarketSection::Goods;
        self.scroll = 0;
    }

    pub(super) fn click_quotes(&mut self, area: [f32; 4], p: [f64; 2]) {
        let [x, y, w, h] = area;
        let table = [x, y + 83., w, h - 83.];
        let market = &mut self.market;
        let count = market.products.len();
        if count == 0 { return; }
        match market.section {
            MarketSection::Physical => {
                let plot=turnover_plot(area);
                let index=if self.details_open {
                    row_at(table,p,self.scroll,count)
                } else if plot[3]>=35. && inside(plot,p) {
                    Some(((p[0] as f32-plot[0])*count as f32/plot[2]) as usize)
                } else {None};
                if let Some(i)=index.filter(|&i|i<count) {
                    market.product=i;
                    market.chart.reveal_product = true;
                    market.section = MarketSection::Goods;
                    self.scroll = 0;
                    self.apply_market_scope();
                }
            }
            MarketSection::Local | MarketSection::Domestic => {
                let [back, next] = product_arrows(x, y, w);
                if inside(back, p) || inside(next, p) {
                    let step = if inside(back, p) { count - 1 } else { 1 };
                    market.product = (market.product + step) % count;
                    market.chart.reset_window();
                    return;
                }
                let Some(data) = market.report() else { return; };
                let scope = if market.section == MarketSection::Local {
                    let locals = market.area.as_ref().map_or(&data.locals, |a| &a.locals);
                    let Some(i) = row_at(table, p, self.scroll, locals.len()) else { return; };
                    let (id, unit) = &locals[i];
                    Scope::Center(id.clone(), unit.clone())
                } else if let Some(unit) = market.area.as_ref().and_then(|a| a.unit.as_ref()) {
                    if row_at(table, p, self.scroll, 1).is_none() { return; }
                    Scope::Polity(unit.clone())
                } else {
                    let Some(i) = row_at(table, p, self.scroll, data.domestic.len()) else { return; };
                    Scope::Polity(data.domestic.keys().nth(i).unwrap().clone())
                };
                self.open_scope(scope);
            }
            MarketSection::Ranking => {
                let Some(data) = market.report() else { return; };
                let goods = market.area.as_ref().map_or(&data.goods, |a| &a.goods);
                if let Some(i) = row_at(table, p, self.scroll, goods.len()) {
                    if let Ok(product) = market.products.binary_search(&goods[i].id) {
                        market.product = product;
                        market.chart.reveal_product = true;
                        market.section = MarketSection::Goods;
                        self.scroll = 0;
                        self.apply_market_scope();
                    }
                }
            }
            MarketSection::Goods => {
                let layout = Layout::new(area);
                if let Some(i) = layout.tools.iter().position(|&rect| inside(rect, p)) {
                    if i == 0 {
                        self.show_world();
                        self.market.chart.reveal_product = true;
                        return;
                    }
                    market.section = [MarketSection::Goods, MarketSection::Domestic,
                        MarketSection::Local, MarketSection::Ranking][i];
                    self.scroll = 0;
                    return;
                }
                let chart = &mut market.chart;
                if let Some(i) = layout.periods.iter().position(|&rect| inside(rect, p)) {
                    chart.period = PERIODS[i].0;
                    chart.reset_window();
                    return;
                }
                let [x, y, width, _] = layout.list;
                if inside([x, y, width, ROW_H], p) {
                    let frac = (p[0] as f32 - x) / (width - 7.);
                    let key = if frac < COLUMNS[0] { Sort::Name }
                        else if frac < COLUMNS[0] + COLUMNS[1] { return; }
                        else if frac < 1. - COLUMNS[3] { Sort::Move } else { Sort::Gap };
                    chart.descending = if chart.sort == key { !chart.descending } else { key != Sort::Name };
                    chart.sort = key;
                    chart.rows.take();
                    chart.reveal_product = true;
                    self.scroll = 0;
                    return;
                }
                if let Some(rows) = chart.rows.get() {
                    if let Some(i) = row_at(layout.list, p, self.scroll, rows.len()) {
                        market.product = rows[i].product;
                        chart.reset_window();
                        return;
                    }
                }
                let Some(bars) = chart.bars.get() else { return; };
                let range = layout.window(bars.len(), chart.offset);
                if range.is_empty() { return; }
                let stride = range.len().saturating_sub(1).max(1);
                if inside(layout.arrows[0], p) || inside(layout.arrows[1], p) {
                    chart.offset = if inside(layout.arrows[0], p) {
                        (bars.len() - range.end + stride).min(bars.len() - range.len())
                    } else { (bars.len() - range.end).saturating_sub(stride) };
                    chart.selected_day = None;
                } else {
                    let [x, y, w, h] = layout.chart();
                    if inside([x + 6., y + 50., w - 90., h - 50.], p) {
                        let i = ((p[0] as f32 - x - 6.) / (w - 90.) * range.len() as f32) as usize;
                        chart.selected_day = bars[range].get(i).map(|b| b.start);
                    }
                }
            }
            _ => {}
        }
    }
}

impl Panel {
    pub(super) fn draw_quotes(&self, ui: &mut Surface<'_>, area: [f32; 4], world: &InitialWorld,
        data: &MarketReport) {
        let theme = palette();
        if area[2] < 400. || area[3] < 175. {
            ui.label(("请放大窗口", "Enlarge window"), [area[0], area[1] + 60., area[2], 22.], theme.muted);
            return;
        }
        let layout = Layout::new(area);
        let market = &self.market;
        let chart = &market.chart;
        let money = wwo_map_lab::display_currency::currency(match &chart.scope {
            Scope::World => "country_fra",
            Scope::Polity(unit) | Scope::Center(_, unit) => unit,
        });
        let denomination = if ui.skin.english() { money.symbol } else { money.name };
        let active_scope = match chart.scope { Scope::World => 0, Scope::Polity(_) => 1, Scope::Center(..) => 2 };
        for (i, label) in SCOPES.into_iter().enumerate() {
            ui.button(label, layout.tools[i], active_scope == i);
        }
        for (i, (period, label)) in PERIODS.into_iter().enumerate() {
            ui.button(label, layout.periods[i], chart.period == period);
        }

        let rows = chart.quotes(data, &market.products, world, ui.skin.english());
        let [x, y, w, h] = layout.list;
        let visible = ((h - ROW_H) / ROW_H).floor() as usize;
        let limit = rows.len().saturating_sub(visible);
        let selected = rows.iter().position(|r| r.product == market.product);
        let resized = chart.last_list.get().is_some_and(|(first, count, details)| {
            details != self.details_open || (visible < count && selected.is_some_and(|i|
                (first..first + count).contains(&i) && i >= first + visible))
        });
        let first = if chart.reveal_product || resized {
            let first = selected.map_or(0, |i| i.saturating_sub(visible / 2)).min(limit);
            chart.revealed_scroll.set(Some(first));
            first
        } else { chart.revealed_scroll.get().unwrap_or(self.scroll).min(limit) };
        chart.last_list.set(Some((first, visible, self.details_open)));
        self.max_scroll.set(limit);
        let labels = [
            format!("{} {}", ui.word(("商品", "Name")), rows.len()),
            denomination.to_owned(),
            ui.word(("较基价", "vs base")).into(),
            ui.word(("缺口", "Gap")).into(),
        ];
        if self.details_open {
            ui.row(&labels, &COLUMNS, [x, y, w - 7., ROW_H], true);
        } else {
            let basis = if matches!(chart.scope, Scope::World) {
                ("服务人口加权行情较目录基价", "Pop.-weighted quote vs catalogue")
            } else {
                ("行情价较目录基价", "Quote vs catalogue")
            };
            let order = match chart.sort {
                Sort::Name => ui.word(("品名","Name")),
                Sort::Move => ui.word(("涨跌幅","Change")),
                Sort::Gap => ui.word(("缺口","Gap")),
            };
            let span = (ui.skin.width(order, 0) + 8.).min(w * 0.27);
            ui.market_note(ui.word(basis),[x,y+3.,w-span-28.,ROW_H],theme.gold);
            ui.fitted_right(order,[x+w-span-23.,y+3.,span,ROW_H],theme.muted);
        }
        let column = match chart.sort { Sort::Name => 0, Sort::Move => 2, Sort::Gap => 3 };
        let arrow_x = if !self.details_open { x+w-14. }
            else if column==0 {x+(w-7.)*COLUMNS[0]-10.}
            else {x+(w-7.)*COLUMNS[..column].iter().sum::<f32>()+7.};
        let arrow_y = y + ROW_H * 0.5;
        let d = if chart.descending { 3. } else { -3. };
        ui.fill.shape(&[[arrow_x - 4., arrow_y - d], [arrow_x + 4., arrow_y - d], [arrow_x, arrow_y + d]], theme.gold);
        let scale=rows.iter().map(|r|r.change.unsigned_abs()).max().unwrap_or(0).max(1) as f32;
        // Keep both signs on the same scale and reserve the full percentage column.
        let english = ui.skin.english();
        let half_bar = w * if english { 0.10 } else { 0.16 };
        let origin = x + w * 0.71 - half_bar;
        let name_width = w * 0.69 - 2. * half_bar - 6.;
        let mut tip=None;
        for (i, row) in rows.iter().skip(first).take(visible).enumerate() {
            let top = y + (i + 1) as f32 * ROW_H;
            let cells = [row.name.clone(), price(money.average(row.price)),
                vs_base(row.change),
                row.gap.map_or_else(|| "—".to_owned(), |gap| format!("{:.2}%", gap * 100.))];
            if self.details_open {
                ui.row(&cells, &COLUMNS, [x, top, w - 7., ROW_H], false);
            } else {
                let length=row.change.unsigned_abs() as f32/scale*half_bar;
                let ink=if row.change<0 {BALANCED}else if row.change>0 {ALERT}else{MUTED};
                ui.fill.rect(x,top,w-7.,ROW_H-1.,theme.shade);
                let name_color=if row.product==market.product {theme.gold} else {theme.ivory};
                ui.market_note(&row.name,[x+5.,top+3.,name_width,20.],name_color);
                ui.fill.rect(origin,top+2.,1.,ROW_H-4.,theme.line);
                ui.fill.rect(if row.change<0 {origin-length}else{origin},top+8.,length,8.,ink);
                ui.fitted_right(&cells[2],[x+w*0.73,top+3.,w*0.27-9.,20.],ink);
                if let Some(p)=self.chart_cursor.filter(|&p|inside([x,top,w-7.,ROW_H],p)) {
                    let unit = world.macro_economy().commodity_info(&market.products[row.product]).map_or("", |v| v.2);
                    let unit = crate::market_ui::market_unit(unit, english);
                    tip=Some((p,top,vec![row.name.clone(),
                        format!("{} {} {denomination}/{unit}",ui.word(("行情价","Quote")),price(money.average(row.price))),
                        format!("{} {}   ·   {} {}",ui.word(("较目录基价","vs catalogue")),cells[2],ui.word(("缺口","Gap")),cells[3])]));
                }
            }
            if row.product == market.product {
                ui.fill.rect(x, top, 3., ROW_H - 1., theme.gold);
                let [r, g, b, _] = theme.gold;
                ui.fill.rect(x + 3., top, w - 10., ROW_H - 1., [r, g, b, 28]);
            }
        }
        if limit > 0 {
            let track = visible as f32 * ROW_H;
            let thumb = (track * visible as f32 / rows.len() as f32).max(13.);
            ui.fill.rect(x + w - 4., y + ROW_H, 3., track, theme.line);
            ui.fill.rect(x + w - 4., y + ROW_H + (track - thumb) * first as f32 / limit as f32, 3., thumb, theme.gold);
        }
        if let Some((p,top,lines)) = tip {
            let selected_top = selected.and_then(|i| i.checked_sub(first)).filter(|&i| i < visible)
                .map(|i| y + (i + 1) as f32 * ROW_H);
            // A short list can use the space over its own toolbar, never the price chart.
            let start = if h < 210. { area[1] } else { y + ROW_H };
            row_tooltip(ui,[x,start,w-7.,y+h-start],top,ROW_H,selected_top,p,&lines);
        }
        let Some(row) = selected.map(|i| &rows[i]) else { return; };
        let id = &market.products[row.product];
        let economy = world.macro_economy();
        let unit = crate::market_ui::market_unit(economy.commodity_info(id).map_or("", |v| v.2), english);
        let scope = chart.scope.key();
        let aggregate = !matches!(scope, MarketScope::Local(_));
        let bars = chart.bars.get_or_init(|| candles(&economy.daily_trades(scope, id), chart.period, scope));
        let window = layout.window(bars.len(), chart.offset);
        ui.button(("<", "<"), layout.arrows[0], window.start > 0);
        ui.button((">", ">"), layout.arrows[1], window.end < bars.len());
        let [x, y, w, h] = layout.plot;
        let days=&bars[window.clone()];
        let current = days.iter().find(|c| Some(c.start) == chart.selected_day).or_else(|| days.last());
        let quote_label = if matches!(chart.scope, Scope::World) {
            ui.word(("当前行情价（服务人口加权）","Current quote · population weighted"))
        } else { ui.word(("当前行情价","Current quote")) };
        let quote_price = price(money.average(row.price));
        let period_label = |c: &Candle| if c.start == c.end { date_label(c.start) }
            else { format!("{} – {}", date_label(c.start), date_label(c.end)) };
        let missing = if data.day==0 && bars.is_empty() {ui.word(("未日结","No close"))}
            else {ui.word(("缺测","Unavailable"))};
        let turnover = |amount: Option<f64>| amount.map_or_else(
            || missing.to_owned(),
            |n| format!("{} {denomination}", displayed_amount(Some(money.average(n)))));
        let period = ui.word(match chart.period {
            Period::Day => PERIODS[0].1, Period::Week => PERIODS[1].1, Period::Month => PERIODS[2].1,
        });
        if compact_quotes(area) || (bars.len() <= 1 && h < 182.) {
            let mut lines = vec![format!("{} · {} · {period} · {} {} {denomination}/{unit}",
                chart.scope.label(world, ui.skin.english()), row.name,
                ui.word(("目录基价","Base")), money.number(row.base))];
            lines.push(format!("{quote_label} {quote_price} · {} {}",ui.word(("较基价","vs base")),vs_base(row.change)));
            if let Some(c) = current {
                let date = period_label(c);
                let reading = if c.volume == 0. {
                    ui.word(("无成交","No trades")).to_owned()
                } else if let Some(v) = c.vwap {
                    format!("{} {} {denomination}/{unit}",ui.word(("成交均价 VWAP","VWAP")),price(money.average(v)))
                } else if let Some(b) = c.bar {
                    format!("{} {} {denomination}/{unit}", ui.word(("收盘价","Close")), price(money.average(b.close)))
                } else {
                    ui.word(("缺成交额 · 均价未知","Missing turnover · VWAP unknown")).to_owned()
                };
                let prior = if bars.len()==1 {ui.word((" · 无上期记录"," · No prior period"))} else {""};
                lines.push(format!("{date} · {reading}{prior}"));
                lines.push(format!("{} {} {unit} · {} {}",
                    ui.word(("成交量","Volume")), price(c.volume), ui.word(("成交额","Turnover")), turnover(c.turnover)));
                if let (false, Some(b)) = (aggregate, c.bar) {
                    lines.push(format!("{} {} / {} / {}", ui.word(("开高低","O/H/L")),
                        price(money.average(b.open)), price(money.average(b.high)), price(money.average(b.low))));
                }
            } else {
                lines.push(ui.word(("尚无日结记录 · 暂无成交价","No settlements · no traded price")).into());
            }
            let step = ((h-6.) / lines.len() as f32).min(30.);
            for (i, line) in lines.iter().enumerate() {
                let ink=if i==0 {theme.gold} else {theme.ivory};
                let scale=(step/20.).min((w-12.)/ui.skin.width(line,0).max(1.)).min(1.);
                ui.skin.text_scaled(ui.text,line,0,[x+2.,y+i as f32*step,w-11.],ink,scale,false);
            }
            return;
        }
        let basis = if aggregate && chart.period == Period::Day {
            ui.word(("日均价 VWAP（成交额 ÷ 成交量）", "Daily VWAP (turnover / volume)"))
        } else if aggregate {
            ui.word(("成交量加权均价 VWAP", "Volume-weighted price (VWAP)"))
        } else { "OHLC" };
        let name = format!("{}  ·  {}  ·  {period}  ·  {denomination}/{unit}",
            row.name, chart.scope.label(world, ui.skin.english()));
        if bars.len() <= 1 {
            // One observation has no time axis. Keep the three prices on a common
            // zero-based scale and the settlement inputs visible without a tooltip.
            let close = current.filter(|c| c.volume > 0.).and_then(|c| c.vwap.or_else(||c.bar.map(|b|b.close)));
            let status = match current {
                None => ui.word(("尚无日结记录","No settlements")).to_owned(),
                Some(c) => format!("{}  ·  {}",period_label(c),ui.word(("无上期记录","No prior period"))),
            };
            let trade_label = if aggregate {ui.word(("成交均价 VWAP","Settled VWAP"))}
                else {ui.word(("收盘价","Close"))};
            let reading = if current.is_some_and(|c| c.volume==0.) {
                ui.word(("无成交","No trades")).to_owned()
            } else { close.map_or_else(||missing.to_owned(), |v|price(money.average(v))) };
            let basis_label = ui.word(("目录基价","Catalogue"));
            let delta = format!("{} {}",ui.word(("较目录基价","vs catalogue")),vs_base(row.change));
            let peak = row.price.max(row.base as f64).max(close.unwrap_or_default());
            let step = (h / 8.).min(72.);
            let row_y = |i:usize| y + step*(i as f32+0.5)-10.;
            ui.market_note(&name,[x,row_y(0),w,20.],theme.gold);
            ui.fill.rect(x,y+step,w,1.,theme.line);
            ui.market_note(&status,[x,row_y(1),w*0.58,20.],theme.ivory);
            ui.fitted_right(&delta,[x+w*0.59,row_y(1),w*0.41-3.,20.],theme.muted);
            let track = x+w*0.37;
            let span = w*0.36;
            for (i,(label,value,shown,ink)) in [
                (basis_label,Some(row.base as f64),money.number(row.base),theme.muted),
                (quote_label,Some(row.price),quote_price,theme.ivory),
                (trade_label,close,reading,theme.gold),
            ].into_iter().enumerate() {
                let top = row_y(i+2);
                let thick = (step*0.27).clamp(6.,14.);
                ui.fill.rect(x,y+step*(i+2) as f32+1.,w,step-2.,theme.shade);
                ui.market_note(label,[x+4.,top,w*0.37-10.,20.],ink);
                ui.fitted_right(&shown,[track+span+5.,top,w*0.27-12.,20.],ink);
                if let Some(n)=value {
                    ui.fill.rect(track,top+10.-thick*0.5,span,thick,theme.line);
                    if peak>0. && n>0. {
                        ui.fill.rect(track,top+10.-thick*0.5,span*(n/peak) as f32,thick,ink);
                    }
                }
            }
            let quantity = current.map_or_else(||missing.to_owned(),|c|format!("{} {unit}",price(c.volume)));
            let amount = turnover(current.and_then(|c| c.turnover));
            let half = (w-5.)*0.5;
            for (left,label,value) in [
                (x,ui.word(("成交额","Turnover")),amount),
                (x+half+5.,ui.word(("成交量","Volume")),quantity),
            ] {
                ui.fill.rect(left,y+step*5.+2.,half,step*2.-4.,theme.shade);
                ui.fill.rect(left,y+step*5.+2.,half,1.,theme.line);
                ui.market_note(label,[left+6.,row_y(5)+2.,half-12.,20.],theme.muted);
                ui.market_note(&value,[left+6.,row_y(6)-2.,half-12.,20.],theme.ivory);
            }
            let note = if aggregate {
                ui.word(("日结记录 · 成交均价 VWAP = 成交额 ÷ 成交量", "Settlements · VWAP = turnover / volume")).to_owned()
            } else if let Some(b) = current.and_then(|c|c.bar) {
                format!("{}  {} / {} / {}",ui.word(("开高低","O/H/L")),price(money.average(b.open)),
                    price(money.average(b.high)),price(money.average(b.low)))
            } else {ui.word(("暂无成交价","No traded price")).to_owned()};
            ui.market_note(&note,[x,row_y(7),w,20.],theme.muted);
            return;
        }
        let base = format!("{} {}", ui.word(("目录基价", "Base")), money.number(row.base));
        let plot = layout.chart();
        if h >= 250. {
            let half = (w - 5.) * 0.5;
            let right = x + half + 5.;
            ui.market_note(&name, [x,y+2.,w,21.],theme.gold);
            for left in [x,right] {
                ui.fill.rect(left,y+25.,half,68.,theme.shade);
                ui.fill.rect(left,y+25.,half,1.,theme.line);
            }
            let quote = format!("{quote_price} {denomination}/{unit}");
            let reference = format!("{base}  ·  {} {}",ui.word(("较基价","vs base")),vs_base(row.change));
            let date = current.map_or_else(||ui.word(("尚无日结记录","No settlements")).to_owned(),period_label);
            let kind = if aggregate {ui.word(("成交均价","VWAP"))} else {ui.word(("收盘价","Close"))};
            let traded = match current {
                None => missing.to_owned(),
                Some(c) if c.volume == 0. => ui.word(("无成交","No trades")).to_owned(),
                Some(c) => c.vwap.or_else(||c.bar.map(|b|b.close)).map_or_else(||missing.to_owned(),
                    |v|format!("{} {denomination}/{unit}",price(money.average(v)))),
            };
            for (left, label, reading, note, ink) in [
                (x,quote_label.to_owned(),quote,reference,theme.ivory),
                (right,format!("{kind} · {date}"),traded,basis.to_owned(),theme.gold)
            ] {
                ui.market_note(&label,[left+6.,y+27.,half-12.,20.],theme.muted);
                ui.market_note(&reading,[left+6.,y+49.,half-12.,20.],ink);
                ui.market_note(&note,[left+6.,y+71.,half-12.,20.],theme.muted);
            }
        } else if plot[1] > y {
            ui.market_note(&name, [x, y + 3., w, 21.], theme.gold);
            let span = (ui.skin.width(&base, 0) + 8.).min(w * 0.4);
            ui.market_note(&format!("{quote_label} {quote_price}"), [x, y + 26., w - span - 5., 21.], theme.muted);
            ui.fitted_right(&base, [x + w - span, y + 26., span, 21.], theme.muted);
        } else {
            ui.market_note(&format!("{name} · {quote_label} {quote_price} · {base}"), [x, y + 3., w, 21.], theme.gold);
        }
        let [x, y, w, h] = plot;
        if (bars.is_empty() || days.iter().all(|c|c.volume==0.)) && layout.plot[3] < 250. {
            let detail=format!("{} {}   ·   {} —",
                ui.word(("较基价","vs base")),vs_base(row.change),if aggregate {"VWAP"} else {"OHLC"});
            ui.market_note(&detail,[x,y+26.,w,21.],theme.ivory);
        }
        draw_candles(ui, plot, days, chart.selected_day, unit, aggregate && chart.period == Period::Day, money);
        if let Some(p)=self.chart_cursor.filter(|&p|inside([x+6.,y+53.,w-90.,h-77.],p)) {
            let index=((p[0] as f32-x-6.)/(w-90.)*days.len() as f32) as usize;
            if let Some(c)=days.get(index) {
                let date=period_label(c);
                let value=|v:Option<f64>|v.map_or_else(||"—".to_string(),|n|price(money.average(n)));
                let previous=(window.start+index).checked_sub(1).and_then(|i|bars.get(i));
                let close=|bar:&Candle|bar.vwap.or_else(||bar.bar.map(|b|b.close));
                let change=close(c).zip(previous.and_then(close)).map(|(a,b)|a-b);
                let comparison = match (previous,change) {
                    (None,_) => ui.word(("无上期记录","No prior period")).to_owned(),
                    (_,None) => ui.word(("无可比价格","No comparable price")).to_owned(),
                    (_,Some(_)) => format!("{} {} {denomination}/{unit}",ui.word(("较上期","vs prior")),value(change)),
                };
                let mut lines=vec![date,format!("{} {} {unit}",ui.word(("成交量","Volume")),price(c.volume)),
                    format!("{} {}",ui.word(("成交额","Value")),turnover(c.turnover)),
                    format!("{} {}   ·   {comparison}",if aggregate {"VWAP"}else{ui.word(("收","C"))},value(close(c)))];
                if !aggregate {
                    if let Some(b)=c.bar {lines.push(format!("{} {} / {} / {}",ui.word(("开高低","O/H/L")),value(Some(b.open)),value(Some(b.high)),value(Some(b.low))));}
                }
                let card = if h-77. >= 20.*lines.len() as f32 + 10. {
                    [x+6., y+53., w-12., h-77.]
                } else { layout.plot };
                tooltip(ui, card, p, &lines);
                return;
            }
        }
    }
}

// Amounts already in major currency units. Match Currency::number below 0.1.
pub(super) fn displayed_amount(amount: Option<f64>) -> String {
    match amount {
        None => "—".into(),
        Some(n) if n != 0. && n.abs() < 0.0001 =>
            (if n < 0. { ">-0.0001" } else { "<0.0001" }).into(),
        Some(n) if n != 0. && n.abs() < 0.1 => format!("{n:.4}"),
        Some(n) => {
            let raw = format!("{:.2}", n.abs());
            let Some((whole, decimals)) = raw.split_once('.') else { return format!("{n:.2}"); };
            let sign = if n < 0. { "-" } else { "" };
            format!("{sign}{}.{decimals}", grouped_digits(whole))
        },
    }
}

pub(super) fn price(v: f64) -> String {
    if v != 0. && v.abs() < 0.000001 {
        return (if v < 0. { ">-0.000001" } else { "<0.000001" }).into();
    }
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn date_label(day: i64) -> String {
    let mut clock = GameClock::default();
    clock.advance_minutes(day * MINUTES_PER_DAY).unwrap();
    let date = clock.current_date();
    format!("{}-{:02}-{:02}", date.year, date.month, date.day)
}

fn draw_candles(ui: &mut Surface<'_>, [x, y, w, h]: [f32; 4], candles: &[Candle],
    selected: Option<i64>, unit: &str, vwap_line: bool, money: wwo_map_lab::display_currency::Currency) {
    let display_price = |v| price(money.average(v));
    let theme = palette();
    let left = x + 6.;
    let width = w - 90.;
    let top = y + 53.;
    let bottom = y + h - 24.;
    let height = bottom - top;
    let split = top + height * 0.72;
    let volume = candles.iter().map(|c| c.volume).fold(0., f64::max);
    ui.fill.rect(x, top, w, height, theme.shade);
    if volume == 0. {
        let message = if candles.is_empty() { ("尚无日结记录 · 暂无成交价", "No settlement records · no traded price") }
            else { ("所选区间无成交 · 暂无成交价", "No trades in this window · no traded price") };
        ui.center(ui.word(message), [x, top + height * 0.45, w, 20.], theme.muted);
        return;
    };
    let current = candles.iter().find(|c| Some(c.start) == selected).unwrap_or_else(|| candles.last().unwrap());
    let mut label = if candles.len() == 1 && current.start == current.end {
        String::new()
    } else { date_label(current.start) };
    if current.end > current.start { label += &format!(" - {}", date_label(current.end)); }
    if candles.len() > 1 && current.start == current.end {
        let which = if current.start == candles.last().unwrap().start {
            ui.word(("窗口末日", "Window end"))
        } else {
            ui.word(("选中日", "Selected"))
        };
        label = format!("{which} {label}");
    }
    let mut prices = candles.iter().enumerate().filter_map(|(i, c)| c.vwap.map(|v| (i, v)));
    let single = prices.next().filter(|_| vwap_line && prices.next().is_none());
    let detail = match (current.bar, current.vwap) {
        (_, Some(_)) if single.is_some() && candles.len() == 1 && split - top >= 62. => {
            let denomination = if ui.skin.english() { money.symbol } else { money.name };
            let amount = current.turnover.map_or_else(||ui.word(("缺测","Unavailable")).to_owned(),
                |n|format!("{} {denomination}",displayed_amount(Some(money.average(n)))));
            format!("{} {} {unit}   ·   {} {amount}",ui.word(("成交量","Volume")),price(current.volume),
                ui.word(("成交额","Value")))
        }
        (_, Some(_)) if single.is_some() && split - top >= 62. =>
            format!("{label}   {} {} {unit}", ui.word(("成交量", "Volume")), magnitude(current.volume, ui.skin)),
        (_, Some(vwap)) => format!("{label}   VWAP {}   {} {} {unit}", display_price(vwap),
            ui.word(("成交量", "Volume")), magnitude(current.volume, ui.skin)),
        (Some(bar), None) => format!("{label}   {} {}   {} {}   {} {}   {} {}   {} {} {unit}",
            ui.word(("开", "O")), display_price(bar.open), ui.word(("高", "H")), display_price(bar.high),
            ui.word(("低", "L")), display_price(bar.low), ui.word(("收", "C")), display_price(bar.close),
            ui.word(("量", "V")), magnitude(current.volume, ui.skin)),
        (None, None) if current.volume > 0. => format!("{label}   {}   {} {} {unit}",
            ui.word(("缺成交额", "Turnover unavailable")), ui.word(("量", "V")), magnitude(current.volume, ui.skin)),
        (None, None) => format!("{label}   {}", ui.word(("无成交", "No trade"))),
    };
    ui.market_note(&detail, [x, y + 26., w, 21.], theme.ivory);

    let step = width / candles.len() as f32;
    let body = (step * 0.62).clamp(2., 19.);
    let axis = left + width + 4.;
    if bottom - split >= 39. {
        ui.market_note(ui.word(("量轴峰值", "Peak vol.")), [axis, split + 2., 76., 18.], theme.muted);
        ui.market_note(&magnitude(volume, ui.skin), [axis, bottom - 18., 76., 18.], theme.ivory);
    }
    for (i, candle) in candles.iter().enumerate() {
        let cx = left + (i as f32 + 0.5) * step;
        if candle.start == current.start && single.is_none() {
            let [r, g, b, _] = theme.gold;
            ui.fill.rect(cx - 0.5, top, 1., height, [r, g, b, 130]);
        }
        if candle.volume > 0. {
            let bar = (bottom - split - 5.) * (candle.volume / volume) as f32;
            ui.fill.rect(cx - body * 0.5, bottom - bar, body, bar, candle.color);
        }
    }
    let start = candles[0].start;
    let end = candles.last().unwrap().end;
    if start == end {
        ui.center(&date_label(start), [left, bottom + 3., step, 20.], theme.muted);
    } else {
        ui.text(&date_label(start), [x, bottom + 3., w / 2., 20.], theme.muted);
        ui.right(&date_label(end), [x + w / 2., bottom + 3., w / 2. - 3., 20.], theme.muted);
    }
    // A single published daily average has no high/low range or trend.
    if let Some((i, value)) = single {
        let cx = left + (i as f32 + 0.5) * step;
        let cy = (top + split) * 0.5;
        ui.fill.shape(&[[cx,cy-6.],[cx+6.,cy],[cx,cy+6.],[cx-6.,cy]],theme.gold);
        if split - top >= 62. {
            let point = if start != end && candles[i].start != current.start {
                format!("{}   VWAP {}", date_label(candles[i].start), display_price(value))
            } else {
                format!("{} {}", ui.word(("成交均价 VWAP","VWAP")), display_price(value))
            };
            let span = (ui.skin.width(&point, 0) + 8.).min(width);
            let tx = (cx - span * 0.5).clamp(left, (left + width - span).max(left));
            ui.market_note(&point, [tx, cy - 30., span, 21.], theme.gold);
            if candles.len() == 1 && split - top >= 62. {
                ui.center(ui.word(("仅一期成交均价", "One daily average")), [left, cy + 9., width, 21.], theme.muted);
            }
        }
        return;
    }
    let mut traded = candles.iter().filter_map(|c| c.bar);
    let Some(first) = traded.next() else {
        ui.center(ui.word(("缺成交额", "Turnover unavailable")), [x, top + height * 0.35, w, 20.], theme.muted);
        return;
    };
    let (mut high, mut low) = (first.high, first.low);
    for b in traded {
        high = high.max(b.high);
        low = low.min(b.low);
    }
    // A minimum 2% price range prevents tick rounding from looking like a crash.
    let first_vwap = candles.iter().find_map(|c| c.vwap);
    let reference = first_vwap.unwrap_or(first.open);
    let span = (high - low).max(reference * 0.02);
    let center = (high + low) / 2.;
    let price_y = |p: f64| top + (split - top) * (0.5 - ((p - center) / span) as f32 * 0.84);
    for i in 0..=4 {
        ui.fill.rect(left, top + (split - top) * i as f32 / 4., width, 1., theme.line);
    }
    let axis_label = |ui: &mut Surface<'_>, label, value, at, color| {
        ui.market_note(&format!("{} {}", ui.word(label), display_price(value)), [axis, at, 76., 18.], color);
    };
    axis_label(ui, ("高", "H"), high, top + 1., theme.ivory);
    axis_label(ui, if first_vwap.is_some() { ("首期", "First") } else { ("首开", "O") }, reference, (top + split) * 0.5 - 9., theme.gold);
    axis_label(ui, ("低", "L"), low, split - 19., theme.ivory);
    let mut dash = left;
    while dash < left + width {
        ui.fill.rect(dash, price_y(reference), (left + width - dash).min(5.), 1., theme.gold);
        dash += 9.;
    }

    let mut last_close = None;
    let (mut mark_high, mut mark_low) = (true, true);
    for (i, candle) in candles.iter().enumerate() {
        let cx = left + (i as f32 + 0.5) * step;
        let Some(b) = candle.bar else { last_close = None; continue; };
        let (open, close) = (price_y(b.open), price_y(b.close));
        let wick = price_y(b.high);
        if !vwap_line {
            let color = candle.color;
            ui.fill.rect(cx - 0.65, wick, 1.3, (price_y(b.low) - wick).max(1.), color);
            ui.fill.rect(cx - body * 0.5, open.min(close), body, (open - close).abs().max(1.8), color);
        }
        if mark_high && b.high == high {
            ui.fill.shape(&[[cx - 3., wick - 7.], [cx + 3., wick - 7.], [cx, wick - 2.]], theme.ivory);
            mark_high = false;
        }
        if mark_low && b.low == low {
            let end = price_y(low);
            ui.fill.shape(&[[cx - 3., end + 7.], [cx + 3., end + 7.], [cx, end + 3.]], theme.ivory);
            mark_low = false;
        }
        let point = [cx, price_y(candle.vwap.unwrap_or(b.close))];
        if let Some(prev) = last_close { ui.fill.line(prev, point, 1.6, BLUE); }
        let (size, ink) = if candle.vwap.is_some() { (body.min(6.), candle.color) } else { (3.2, theme.ivory) };
        ui.fill.rect(cx - size * 0.5, point[1] - size * 0.5, size, size, ink);
        last_close = Some(point);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wwo_map_lab::formal_bootstrap::WorldBootstrap;

    #[test]
    fn calendar_buckets_keep_wicks_gaps_and_volume() {
        // Jan 28 (Sunday) through Feb 1, including a session with no trades.
        let bar = |price: f64, units: f64| -> Option<TradeBar> {
            Some(serde_json::from_value(serde_json::json!([1, price, units, null])).unwrap())
        };
        let days = [(27, bar(15., 2.)), (28, bar(20., 3.)), (29, None),
            (30, bar(4., 7.)), (31, bar(16., 11.))];
        let scope = MarketScope::Local("center");
        let daily = candles(&days, Period::Day, scope);
        assert_eq!(daily.len(), 5);
        assert!(daily[2].bar.is_none());
        let weeks = candles(&days, Period::Week, scope);
        assert_eq!(weeks.len(), 2);
        assert_eq!((weeks[1].start, weeks[1].end), (28, 31));
        let b = weeks[1].bar.unwrap();
        assert_eq!([b.open, b.high, b.low, b.close, weeks[1].volume], [20., 20., 4., 16., 21.]);
        let months = candles(&days, Period::Month, scope);
        assert_eq!(months.len(), 2);
        let b = months[0].bar.unwrap();
        assert_eq!([b.open, b.high, b.low, b.close, months[0].volume], [15., 20., 4., 4., 12.]);
        assert_eq!(date_label(months[1].start), "1900-02-01");
        assert_eq!(months[1].bar, daily[4].bar);
        assert!(candles(&days[2..3], Period::Week, scope)[0].bar.is_none());
    }

    #[test]
    fn aggregate_color_tracks_adjacent_volume_weighted_periods() {
        let bar = |p, v| Some(serde_json::from_value::<TradeBar>(serde_json::json!([1, p, v, null])).unwrap());
        let days = [(0, bar(20, 1)), (31, bar(30, 9)), (32, bar(10, 1)),
            (59, bar(25, 1)), (60, bar(25, 1)), (61, None), (62, bar(40, 1))];
        for scope in [MarketScope::Global, MarketScope::Domestic("unit")] {
            let daily = candles(&days, Period::Day, scope);
            assert_eq!(daily.iter().map(|c| c.color).collect::<Vec<_>>(),
                [MUTED, ALERT, BALANCED, ALERT, MUTED, MUTED, MUTED]);
            for period in [Period::Week, Period::Month] {
                let bars = candles(&days[..4], period, scope);
                assert_eq!(bars[1].vwap, Some(28.));
                assert_eq!(bars[1].color, ALERT);
                assert_eq!(bars[2].color, BALANCED);
            }
        }
        let local = candles(&days[..4], Period::Month, MarketScope::Local("center"));
        assert_eq!(local[1].color, BALANCED);
        assert_eq!(local[1].vwap, None);
    }

    #[test]
    fn regional_spread_never_becomes_an_aggregate_wick() {
        let bar = |s| Some(serde_json::from_str::<TradeBar>(s).unwrap());
        let days = [(1, bar("[1,10,10,[2,100,10,100],190]")), (2, None),
            (3, bar("[1,100,3,[2,100,10,10],210]")), (4, bar("[1,30,1,null]"))];
        let local = candles(&days, Period::Day, MarketScope::Local("center"));
        assert_eq!(local[0].bar, Some(Prices { open: 10., high: 100., low: 10., close: 100. }));
        for scope in [MarketScope::Global, MarketScope::Domestic("unit")] {
            let daily = candles(&days, Period::Day, scope);
            assert_eq!(daily[0].bar, Some(Prices { open: 19., high: 19., low: 19., close: 19. }));
            assert!(daily[1].bar.is_none() && daily[1].volume == 0.);
            for period in [Period::Week, Period::Month] {
                let bars = candles(&days, period, scope);
                assert_eq!(bars[0].bar, Some(Prices { open: 19., high: 70., low: 19., close: 30. }));
                assert_eq!(bars[0].volume, 14.);
                let old = [(1, bar("[1,10,10,[2,100,10,100]]")), days[3]];
                let missing = candles(&old, period, scope);
                assert!(missing[0].bar.is_none() && missing[0].volume == 11.);
            }
        }
    }

    #[test]
    #[ignore = "requires an installed HUD atlas in WWO_DATA_DIR"]
    fn settled_directory_selects_all_goods_and_draws_real_bars() {
        let data = std::path::PathBuf::from(std::env::var_os("WWO_DATA_DIR").unwrap());
        let skin = Skin::open(&data).unwrap();
        let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let mut panel = Panel::for_session(false);
        panel.switch_page(Page::Market);
        panel.refresh_market(&world);
        let size = [1280, 720];
        let area @ [x, y, w, _] = panel.body(size);
        let layout = Layout::new(area);
        let draw = |panel: &Panel| {
            let (mut fill, mut text) = (Mesh::default(), Mesh::default());
            panel.draw(size, &skin, &mut fill, &mut text, Some(&world));
            assert!(!text.vertices.is_empty());
            assert!(fill.vertices.iter().all(|v| v.position.iter().all(|p| p.is_finite())));
            fill
        };
        let midpoint = |[x, y, w, h]: [f32; 4]| [(x + w * 0.5) as f64, (y + h * 0.5) as f64];
        panel.click_control(size, midpoint(section_rect(x, y, w, 2, 4)));
        draw(&panel);
        let rows = panel.market.chart.rows.get().unwrap();
        assert_eq!(rows.len(), 67);
        assert!(rows.windows(2).all(|w| w[0].name <= w[1].name));
        let products: Vec<_> = rows.iter().map(|r| r.product).collect();
        let [left, top, width, _] = layout.list;
        for (i, &product) in products.iter().enumerate() {
            panel.scroll = i.min(panel.max_scroll.get());
            let row = top + ROW_H * (1 + i - panel.scroll) as f32;
            panel.click_control(size, midpoint([left, row, width, ROW_H]));
            assert_eq!(panel.market.product, product);
        }
        for (col, key) in [(0.65, Sort::Move), (0.88, Sort::Gap), (0.1, Sort::Name)] {
            panel.click_control(size, [(left + col * width) as f64, (top + 5.) as f64]);
            draw(&panel);
            assert!(panel.market.chart.sort == key);
            assert!(panel.market.chart.rows.get().unwrap().windows(2).all(|w| match key {
                Sort::Move => w[0].change >= w[1].change,
                Sort::Gap => w[0].gap >= w[1].gap,
                Sort::Name => w[0].name <= w[1].name,
            }));
        }
        let product = panel.market.products.iter().position(|id| id == "milk").unwrap();
        let i = products.iter().position(|&p| p == product).unwrap();
        panel.scroll = i.min(panel.max_scroll.get());
        let row = top + ROW_H * (1 + i - panel.scroll) as f32;
        panel.click_control(size, midpoint([left, row, width, ROW_H]));
        let expected = world.macro_economy().daily_trades(MarketScope::Global, "milk")[0].1.unwrap();
        for (i, (period, _)) in PERIODS.iter().enumerate() {
            panel.click_control(size, midpoint(layout.periods[i]));
            let mesh = draw(&panel);
            assert!(panel.market.chart.period == *period);
            let candle = &panel.market.chart.bars.get().unwrap()[0];
            assert_eq!(candle.bar.unwrap().close, expected.vwap().unwrap());
            assert_eq!(candle.volume, expected.volume);
            // Each period has a volume column and a VWAP node. Daily VWAP has no wick or body.
            let [px, py, pw, ph] = layout.plot;
            let cx = px + 6. + (pw - 90.) * 0.5;
            let marks: Vec<_> = mesh.vertices.windows(4)
                .filter(|quad| [ALERT, BALANCED, MUTED].contains(&quad[0].color)
                    && quad.iter().all(|v| v.color == quad[0].color)
                    && quad[0].position[0] < quad[1].position[0]
                    && quad[0].position[1] == quad[1].position[1]
                    && (quad[0].position[0] + quad[2].position[0] - 2. * cx).abs() < 0.01)
                .collect();
            assert_eq!(marks.len(), if *period == Period::Day { 2 } else { 4 });
            assert!((marks[0][2].position[1] - (py + ph - 24.)).abs() < 0.01);
            panel.click_control(size, [cx as f64, (py + 75.) as f64]);
            assert_eq!(panel.market.chart.selected_day, Some(1));
        }
        for i in [1, 2] {
            panel.click_control(size, midpoint(layout.tools[i]));
            draw(&panel);
            panel.scroll_by(isize::MAX);
            let local = i == 2;
            let (id, unit, _) = observer_rows(&world, local).last().unwrap();
            let visible = ((area[3] - 83. - ROW_H) / ROW_H).floor();
            panel.click_control(size, midpoint([x, y + 83. + visible * ROW_H, w, ROW_H]));
            draw(&panel);
            let key = if local { MarketScope::Local(id) } else { MarketScope::Domestic(unit) };
            assert_eq!(panel.market.chart.scope.key(), key);
            assert_eq!(panel.market.chart.rows.get().unwrap().len(), 67);
            let trade = world.macro_economy().daily_trades(key, "milk")[0].1;
            assert_eq!(panel.market.chart.bars.get().unwrap()[0].bar, trade.and_then(|b| session_prices(b, key)));
        }
    }
}
