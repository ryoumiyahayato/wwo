//! Test-only, opt-in observer. No world fields, saved state, extra simulation steps or commands.
//! wwo-cargo.ps1 test --lib market_stability_soak::autonomous_90_days -- --ignored --nocapture
//! The official wrapper supplies CARGO_TARGET_DIR. Set WWO_SOAK_DIR to use a fresh specific directory.
use super::{
    dynamic_crises::{Decision, Scope},
    events::{Effect, Outcome},
    organization_diplomacy::DiplomaticAction,
    InitialWorld, WorldBootstrap,
};
use crate::{formal_clock::MINUTES_PER_DAY, formal_household::demand::precise_expense, formal_macro::PRICE_SCALE};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::{self, Write},
    path::PathBuf,
    time::{Duration, Instant},
};

const GOODS: usize = 67;
const DAYS: i64 = 90;
const SLOW_30: Duration = Duration::from_secs(600);
const OPENING: &str = "united_states_1900"; // same idle opening as market_health_tests

// Daily sales are not recoverable from a post-clear quote. Observe completed fills before
// repricing instead. No changes to inputs or return values; unrelated tests have no tape.
type Tape = BTreeMap<String, Sales>;

// Reconcile the public tape to the independent invoiced/spot observations
// in the existing formal-map run. Keep the observer out of native state.
pub(crate) fn begin_market_day(world: &InitialWorld, day: i64) {
    let mut tape = Tape::new();
    // Opening purchases can already be pending when the first tick starts.
    if day == 1 {
        let economy = world.macro_economy();
        for (i, id) in economy.trade_catalogue().into_iter().enumerate() {
            let units = economy.local.values().map(|node| node.opening_volume(i)).sum::<f64>();
            if units > 0. { tape.entry(id.to_owned()).or_default().units = units; }
        }
    }
    TAPE.replace(Some(tape));
}

pub(crate) fn report_market_day(world: &InitialWorld, day: i64, opening: &[i64]) {
    let tape = TAPE.take().unwrap();
    let economy = world.macro_economy();
    let catalogue = economy.trade_catalogue();
    let mut volumes = vec![0.; catalogue.len()];
    let mut gaps = BTreeMap::<&str, f64>::new();
    let mut both = 0;
    let mut drops = 0;
    let mut local_inversions = 0;
    let mut prices = opening.iter();
    for node in economy.local.values() {
        for (i, units) in node.closed_volumes(day).unwrap() { volumes[i] += units; }
        for (id, row) in &node.goods {
            let prior = *prices.next().unwrap() as f64;
            drops += usize::from((row.price_ticks() as f64) < prior * (0.96 - 1e-7));
            let [paid, pending] = node.funded_household_orders(id);
            if matches!(id.as_str(), "wheat" | "rye" | "maize" | "rice" | "potatoes" | "pulses")
                && row.produced > 0. && paid > 0. { both += 1; }
            *gaps.entry(id).or_default() += pending - row.unmet;
            local_inversions += usize::from(pending > row.unmet + 1e-7);
        }
    }
    let inversions = gaps.values().filter(|&&q| q > 1e-7).count();
    let mut internal_only = 0;
    let mut smallholder = 0;
    let mut unmatched = 0;
    let mut leaked = 0;
    let mut sample = [0.; 6];
    for (i, id) in catalogue.into_iter().enumerate() {
        let empty = Sales::default();
        let s = tape.get(id).unwrap_or(&empty);
        if matches!(id, "wheat" | "rye" | "maize" | "rice" | "potatoes" | "pulses") {
            smallholder += s.smallholder;
        }
        let excess = volumes[i] - s.units;
        let internal = if excess > 0.0001 && (excess - s.internal).abs() < 0.0001 { excess } else { 0. };
        leaked += usize::from(internal > 0.);
        unmatched += usize::from(excess.abs() > 0.0001 && internal == 0.);
        internal_only += usize::from(internal > 0. && s.units == 0.);
        if let Some(k) = ["jute", "livestock", "hides"].iter().position(|&key| key == id) {
            sample[2*k] = internal;
            sample[2*k+1] = volumes[i];
        }
    }
    eprintln!("market day={day} both={both} drops={drops} inverted={inversions} local={local_inversions} leaked={leaked} only={internal_only} smallholder={smallholder} unmatched={unmatched} samples={sample:?}");
}
thread_local! {
    static TAPE: RefCell<Option<Tape>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct Sales {
    units: f64,
    notional: f64,
    lowest: Option<f64>,
    highest: Option<f64>,
    invoiced_units: f64,
    invoiced_centimes: i128,
    household: f64,
    household_centimes: i128,
    spot: f64,
    stock_transfer: f64,
    dispatch: f64,
    resale: f64,
    factory: f64,
    internal: f64,
    smallholder: usize,
}

impl Sales {
    fn fill(&mut self, units: f64, price: f64, invoice: Option<i128>) {
        assert!(units.is_finite() && units > 0. && price.is_finite() && price >= 0.);
        self.units += units;
        self.notional += price * units;
        self.lowest = Some(self.lowest.map_or(price, |p| p.min(price)));
        self.highest = Some(self.highest.map_or(price, |p| p.max(price)));
        if let Some(cents) = invoice {
            assert!(cents > 0);
            self.invoiced_units += units;
            self.invoiced_centimes += cents;
        }
    }
    fn vwap(&self) -> Option<f64> {
        ratio(self.notional, self.units)
    }
}

// Physical movements include non-public dispatches and returned lots.
pub(crate) fn stock_transfer(id: &str, signed_units: f64) {
    observe(id, |row| row.stock_transfer += signed_units);
}

pub(crate) fn take_stock_flows(mut record: impl FnMut(&str, f64, f64, f64)) -> BTreeMap<String, f64> {
    TAPE.take().unwrap().into_iter().map(|(id, r)| {
        record(&id, r.dispatch, r.factory, r.internal);
        (id, r.stock_transfer + r.resale - r.spot - r.factory - r.internal)
    }).collect()
}

pub(crate) fn recording() -> bool {
    TAPE.with_borrow(Option::is_some)
}

// A local job only records workshop usage and one checkout per good. Keep
// its observations separate from any enclosing tape on the same worker.
pub(crate) struct LocalTape(Option<Tape>);

impl LocalTape {
    pub(crate) fn begin() -> Self {
        Self(TAPE.replace(Some(Tape::new())))
    }

    pub(crate) fn finish(self) -> Self {
        Self(TAPE.replace(self.0))
    }

    pub(crate) fn publish(self) {
        for (id, local) in self.0.unwrap() {
            observe(&id, |row| {
                row.internal += local.internal;
                row.smallholder += local.smallholder;
                if local.household > 0. {
                    row.fill(local.household, local.lowest.unwrap(), Some(local.household_centimes));
                    row.household += local.household;
                    row.household_centimes += local.household_centimes;
                }
            });
        }
    }
}

fn observe(id: &str, record: impl FnOnce(&mut Sales)) {
    TAPE.with_borrow_mut(|slot| {
        if let Some(rows) = slot {
            record(rows.entry(id.to_owned()).or_default());
        }
    });
}

pub(crate) fn smallholder_purchase(id: &str) {
    observe(id, |row| row.smallholder += 1);
}

pub(crate) fn checkout(id: &str, classes: [u64; 5], ticks: u64, billed: Option<[u64; 5]>) {
    if classes == [0; 5] {
        return;
    }
    observe(id, |row| {
        let units = classes.iter().sum::<u64>() as f64 / 1000.;
        // The two allocation rounds refill one invoice per class, not a single global invoice.
        let cents = billed.unwrap_or_else(|| classes.map(|q| precise_expense(q, ticks)))
            .into_iter().map(i128::from).sum::<i128>();
        row.fill(units, ticks as f64 / PRICE_SCALE as f64, Some(cents));
        row.household += units;
        row.household_centimes += cents;
    });
}
pub(crate) fn spot(id: &str, units: f64, ticks: i64, cents: i64) {
    observe(id, |row| {
        row.fill(units, ticks as f64 / PRICE_SCALE as f64, Some(cents.into()));
        row.spot += units;
    });
}
pub(crate) fn dispatch(id: &str, units: f64, cents: i64) {
    observe(id, |row| {
        row.fill(units, cents as f64 / units, Some(cents.into()));
        row.dispatch += units;
    });
}
pub(crate) fn resale(id: &str, milli: i64, cents: i64) {
    if cents == 0 {
        stock_transfer(id, milli as f64 / 1000.);
        return;
    } // residual dust is transferred, not purchased
    observe(id, |row| {
        let units = milli as f64 / 1000.;
        row.fill(units, cents as f64 / units, Some(cents.into()));
        row.resale += units;
    });
}
pub(crate) fn netted(id: &str, milli: i64, price: f64) {
    if milli > 0 {
        observe(id, |row| {
            let units = milli as f64 / 1000.;
            // Actual input draw netted in a plant's invoice, not a separate cash posting.
            row.fill(units, price, None);
            row.factory += units;
        });
    }
}
pub(crate) fn workshop<'a>(rows: impl Iterator<Item = (&'a str, &'a f64)>) {
    TAPE.with_borrow_mut(|slot| {
        if let Some(book) = slot {
            for (id, &units) in rows {
                if units > 0. {
                    book.entry(id.into()).or_default().internal += units;
                }
            }
        }
    });
}

fn ratio(n: f64, d: f64) -> Option<f64> {
    (d > 0.).then(|| n / d)
}
fn pct(now: f64, old: f64) -> Option<f64> {
    ratio((now - old) * 100., old)
}
fn number(x: Option<f64>) -> String {
    x.map_or("NA".into(), |v| v.to_string())
}

#[derive(Default)]
struct Series {
    min: Option<f64>,
    max: Option<f64>,
    last: Option<f64>,
    days_traded: usize,
    declines: usize,
    peak: Option<(f64, i64)>,
    rise: Option<(f64, i64)>,
    drop: Option<(f64, i64)>,
    red: usize,
    linked: usize,
}

impl Series {
    // Compare adjoining calendar sessions only, never a gap or the catalogue base.
    fn append(&mut self, day: i64, price: Option<f64>) -> (Option<f64>, Option<&'static str>) {
        let prior = std::mem::replace(&mut self.last, price);
        let Some(p) = price else {
            self.declines = 0;
            return (None, None);
        };
        assert!(p.is_finite() && p >= 0.);
        self.days_traded += 1;
        self.min = Some(self.min.map_or(p, |x| x.min(p)));
        self.max = Some(self.max.map_or(p, |x| x.max(p)));
        self.declines = if prior.is_some_and(|old| p < old) {
            self.declines + 1
        } else {
            0
        };
        let Some(change) = prior.and_then(|old| pct(p, old)) else {
            return (None, None);
        };
        if self.peak.is_none_or(|(v, _)| change.abs() > v.abs()) {
            self.peak = Some((change, day));
        }
        if change > 0. && self.rise.is_none_or(|(v, _)| change > v) {
            self.rise = Some((change, day));
        }
        if change < 0. && self.drop.is_none_or(|(v, _)| change < v) {
            self.drop = Some((change, day));
        }
        let kind = if self.declines >= 2 && p == 0. {
            Some("连续下跌至零")
        } else if change.abs() > 35. {
            Some("单日超35%")
        } else {
            None
        };
        (Some(change), kind)
    }
}

// A same-day direct link is evidence of coincidence, NOT proof that an event caused a move.
// Keep non-product shocks visible as context without masking unrelated commodity alerts.
#[derive(Default)]
struct Shocks {
    linked: BTreeMap<String, Vec<String>>,
    historical: usize,
    crises: usize,
    territory: usize,
    diplomacy: usize,
}

fn shocks(world: &InitialWorld, day: i64) -> Shocks {
    let mut out = Shocks::default();
    let today = |minute: i64| (day - 1) * MINUTES_PER_DAY < minute && minute <= day * MINUTES_PER_DAY;
    for entry in world.historical_event_log() {
        let Some(Outcome::Chosen { at, option, .. }) = &entry.outcome else {
            continue;
        };
        if !today(*at) {
            continue;
        }
        let def = world.historical_event_definition(&entry.event).unwrap();
        match &def.options.iter().find(|o| &o.id == option).unwrap().effect {
            Effect::Record => continue,
            Effect::Procurement { good, .. } => {
                out.linked.entry(good.clone()).or_default().push(entry.event.clone())
            }
            _ => {}
        }
        out.historical += 1;
    }
    for event in world.dynamic_crisis_log() {
        let action = event.choice.as_ref().filter(|c| c.day == day);
        if event.opened_day != day && action.is_none() {
            continue;
        }
        out.crises += 1;
        let good = match action.map(|c| &c.decision) {
            Some(Decision::Requisition { good, .. } | Decision::Relief { good, .. }) => Some(good),
            _ => match &event.signal.scope {
                Scope::Commodity { good, .. } => Some(good),
                _ => None,
            },
        };
        if let Some(good) = good {
            out.linked.entry(good.clone()).or_default().push(event.reference());
        }
    }
    out.territory = world
        .territorial_events()
        .iter()
        .filter(|r| !r.rejected && today(r.minute))
        .count();
    out.diplomacy = world
        .diplomatic_events()
        .iter()
        .filter(|r| today(r.minute) && !matches!(&r.order.decision, DiplomaticAction::SetRelation { .. }))
        .count();
    out
}

#[derive(Default)]
struct Book {
    stock: f64,
    filled: f64,
    open: f64,
    household: f64,
}

// Use F6's exact funded-order scope. In particular, do NOT use tape volume or physical
// needs in this denominator: the order book also sees workshop inputs and carriage units.
fn books(world: &InitialWorld) -> BTreeMap<&str, Book> {
    let economy = world.macro_economy();
    let mut books = BTreeMap::<&str, Book>::new();
    for market in economy.markets().values() {
        assert_eq!(market.commodities.len(), GOODS);
        for (id, stock) in &market.commodities {
            books.entry(id).or_default().stock += stock.inventory;
        }
    }
    for (center, local) in &economy.local {
        assert_eq!(local.goods.len(), GOODS);
        for id in local.goods.keys() {
            let book = books.get_mut(id.as_str()).unwrap();
            let (turnover, unfilled) = economy.commissioned_orders(center, id);
            book.filled += turnover - local.paid_order_rate(id);
            book.open += unfilled;
            book.household += local.funded_household_orders(id)[0];
        }
    }
    assert_eq!(books.len(), GOODS);
    books
}

const DAY_COLS: &str = "day\tboundary\tcash_centimes\tauthorized_centimes\tdelta_centimes\toperating\tall_plants\toperating_pct\thistorical_effects\tcrisis_triggers_or_decisions\tterritory\tdiplomatic\tstep_seconds\telapsed_seconds";
const ROW_COLS: &str = "day\tgood\tname\tunit\tbase\tvwap\tvolume\tday_pct\tunfilled_pct\tstock_days\tstock\tfunded\topen\tf6_filled\tmin_fill\tmax_fill\tinvoice_cents\tinvoice_volume\tinvoice_vwap\thousehold\tspot\tdispatch\tresale\tfactory_net\tworkshop_internal_excluded\tlinked_events";
const EXTREMES: &str = "good\tname\tunit\tbase\tmin_daily_vwap\tmax_daily_vwap\tend_vwap\tend_vs_base_pct\tmax_abs_day_signed_pct\tday\tmax_rise_pct\trise_day\tmax_fall_pct\tfall_day\ttraded_days\tred\tlinked";
const ALERTS: &str = "level\tday\tgood\tname\tkind\tprevious_vwap\tvwap\tchange_pct\tvolume\tlinked_events";

macro_rules! tsv {
    ($out:expr, $first:expr, $($field:expr),+ $(,)?) => {{
        let out = &mut $out;
        write!(out, "{}", $first)?;
        $(write!(out, "\t{}", $field)?;)+
        writeln!(out)?;
    }}
}

struct Report {
    dir: PathBuf,
    daily: File,
    goods: File,
    alerts: File,
    series: BTreeMap<String, Series>,
    bad_cash: usize,
}

impl Report {
    fn start(dir: PathBuf) -> io::Result<Self> {
        fs::create_dir(&dir)?;
        let create = |name: &str, header: &str| -> io::Result<File> {
            let mut file = File::create_new(dir.join(name))?;
            writeln!(file, "{header}")?;
            Ok(file)
        };
        let daily = create("daily.tsv", DAY_COLS)?;
        let goods = create("goods.tsv", ROW_COLS)?;
        let alerts = create("alerts.tsv", ALERTS)?;
        Ok(Self {
            dir,
            daily,
            goods,
            alerts,
            series: BTreeMap::new(),
            bad_cash: 0,
        })
    }

    fn record(&mut self, world: &InitialWorld, mut tape: Tape, step: f64, elapsed: f64) -> io::Result<()> {
        let day = world.clock().current_day();
        let date = world.clock().current_date();
        let boundary = format!("{:04}-{:02}-{:02}", date.year, date.month, date.day);
        let (cash, authorized) = world.ledger().cash_conservation();
        let delta = cash - authorized;
        self.bad_cash += usize::from(delta != 0);
        let operating = world.enterprises.industry_daily_batches.len();
        let all = world.industrial_plants().count();
        assert!(all > 0 && operating <= all);
        let rate = 100. * operating as f64 / all as f64;
        let events = shocks(world, day);
        tsv!(
            self.daily,
            day,
            boundary,
            cash,
            authorized,
            delta,
            operating,
            all,
            rate,
            events.historical,
            events.crises,
            events.territory,
            events.diplomacy,
            step,
            elapsed
        );
        let economy = world.macro_economy();
        let mut invoices = 0i128;
        let mut daily = Vec::new();
        for (id, book) in books(world) {
            let sale = tape.remove(id).unwrap_or_default();
            let (name, _, unit) = economy.commodity_info(id).unwrap();
            let base = economy.crisis_base_price(id).unwrap();
            let funded = book.filled + book.open;
            assert!(
                base > 0
                    && [book.stock, book.filled, book.open]
                        .iter()
                        .all(|v| v.is_finite() && *v >= 0.)
            );
            // Independent counts: closed retail wallets + materials in the original test API.
            assert!((book.household - sale.household).abs() < 1e-6, "{id}: retail units");
            let inputs = sale.household + sale.factory + sale.internal;
            assert!(
                (inputs * 1000. - economy.settled_good_milli(id).0 as f64).abs() < 0.501,
                "{id}: input units"
            );
            invoices += sale.household_centimes;
            let state = self.series.entry(id.into()).or_default();
            let prior = state.last;
            let price = sale.vwap();
            let (change, warning) = state.append(day, price);
            let links = events.linked.get(id).map(|ids| ids.join(",")).unwrap_or_default();
            if let Some(reason) = warning {
                let level = if links.is_empty() {
                    state.red += 1;
                    "RED"
                } else {
                    state.linked += 1;
                    "REVIEW"
                };
                tsv!(
                    self.alerts,
                    level,
                    day,
                    id,
                    name,
                    reason,
                    number(prior),
                    number(price),
                    number(change),
                    sale.units,
                    links
                );
            }
            tsv!(
                daily,
                day,
                id,
                name,
                unit,
                base,
                number(price),
                sale.units,
                number(change),
                number(ratio(book.open * 100., funded)),
                number(ratio(book.stock, funded)),
                book.stock,
                funded,
                book.open,
                book.filled,
                number(sale.lowest),
                number(sale.highest),
                sale.invoiced_centimes,
                sale.invoiced_units,
                number(ratio(sale.invoiced_centimes as f64, sale.invoiced_units)),
                sale.household,
                sale.spot,
                sale.dispatch,
                sale.resale,
                sale.factory,
                sale.internal,
                links
            );
        }
        assert!(tape.is_empty(), "fill outside commodity catalogue");
        let paid = economy
            .local
            .values()
            .filter_map(|m| m.class_accounts)
            .flatten()
            .map(|a| a.spending as i128)
            .sum::<i128>();
        assert_eq!(invoices, paid, "day {day} retail invoices vs wallets");
        self.goods.write_all(&daily)?;
        println!("D{day:02} cash_delta={delta} active={operating}/{all} ({rate:.2}%) step={step:.2}s elapsed={elapsed:.2}s");
        Ok(())
    }

    fn finish(&self, world: &InitialWorld, elapsed: Duration) -> io::Result<()> {
        let economy = world.macro_economy();
        let days = world.clock().current_day();
        let mut summary = Vec::new();
        writeln!(summary, "{EXTREMES}")?;
        let pair = |point: Option<(f64, i64)>| point.map_or("NA\tNA".into(), |(p, day)| format!("{p}\t{day}"));
        for (id, state) in &self.series {
            let (name, _, unit) = economy.commodity_info(id).unwrap();
            let base = economy.crisis_base_price(id).unwrap();
            tsv!(
                summary,
                id,
                name,
                unit,
                base,
                number(state.min),
                number(state.max),
                number(state.last),
                number(state.last.and_then(|p| pct(p, base as f64))),
                pair(state.peak),
                pair(state.rise),
                pair(state.drop),
                state.days_traded,
                state.red,
                state.linked
            );
        }
        let summary = String::from_utf8(summary).unwrap();
        let alerts = fs::read_to_string(self.dir.join("alerts.tsv"))?;
        let trend = fs::read_to_string(self.dir.join("daily.tsv"))?;
        let markets = economy.markets().len();
        let local = economy.local.len();
        let seconds = elapsed.as_secs_f64();
        let status = if days == DAYS {
            "完整"
        } else {
            "阶段记录，不代表 90 天通过"
        };
        let report = format!(
            r#"<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<title>WWO | 市场体检 · {days} 天</title>
<style>body{{font:15px/1.6 system-ui;margin:3vw;color:#203044}}p{{max-width:88em}}
section{{overflow:auto;max-height:75vh}}table{{border-collapse:collapse;font:13px/1.6 monospace;white-space:nowrap}}
td,th{{text-align:right;padding:4px 10px;border-bottom:1px solid #dde2e7}}th{{position:sticky;top:0;background:#e2edf1}}
tr:nth-child(even){{background:#f5f8fa}}tr.red{{background:#ffe6e3;color:#a2150f;font-weight:bold}}
tr.review{{background:#fff3d6;color:#78420a}}</style>
<h1>1900 · 自主市场体检 | {days} 天 · {status}</h1>
<p>默认历史开局（{OPENING}），无玩家指令。{markets} 个国内市场，{local} 个本地市场，每天 {GOODS} 种商品。
用时 {seconds:.2} 秒（不含编译与开局）。现金差额非零 {} 天。日号为自 1900-01-01 起经过的整天数，日期标记结算边界。</p>
<h2>价格告警</h2>
<p>相邻有成交日严格涨跌超过 35%，或至少连续两日下跌至零。红色：未查到当日直接关联该商品的冲击；
琥珀色：有同商品历史采购落地、动态危机触发或处置，需复核，并非已证因果。其他已执行历史效果、领土及外交事件另计，不据此豁免全市场。空表表示无告警。</p>{}
<h2>全品种极值 · 生丁 / 目录单位</h2>
<p>VWAP ＝ 实际撮合价 × 各笔数量的总和 / 成交总量。钱包零售与现货按成交时的精确价，跨区货款按发运计一次；
含具名工厂实际净结算的原料，不含作坊内部耗用、无偿划拨、未成交委托、票价倒算的虚拟货量或到货重复计量。
最低、最高基于各日 VWAP；最大单日波动保留正负号。NA＝当日无成交、无连续样本或无有效分母，不补价、不跨停市算单日涨跌。</p>{}
<h2>现金与开工</h2>
<p>现金差额＝账本现金（扣派生存款负债）减授权发行额，单位生丁。开工率以当日实际完成批次的厂数除以当天全部注册厂数。</p>{}
<h2>逐日明细</h2><p>同目录 goods.tsv 收录所有商品日。另列单笔最低/最高、可逐项分出的发票生丁实付和实付均价（不把净额结算重复入账）。
未成交率＝F6 未满足有资订单量 / 总有资需求；库存天数＝全国合并后库存总量 / 总有资需求。分母沿用 F6：
有资需求＝成交周转（含中间投入、发运及运力，剔除滚动预测）＋未满足有资订单，不以票据成交量代替。</p></html>"#,
            self.bad_cash,
            html_table(&alerts),
            html_table(&summary),
            html_table(&trend)
        );
        fs::write(self.dir.join(format!("extremes-{days}.tsv")), &summary)?;
        fs::write(self.dir.join(format!("report-{days}.html")), report)?;
        println!(
            "REPORT D{days} elapsed={seconds:.2}s {} markets={markets} local={local} cash_failures={}",
            self.dir.display(),
            self.bad_cash
        );
        if days == DAYS || elapsed > SLOW_30 {
            println!("{summary}\n{alerts}");
        }
        Ok(())
    }
}

fn html_table(tsv: &str) -> String {
    let mut html = String::from("<section><table>");
    let mut lines = tsv.lines();
    let header = lines.next().unwrap();
    let columns: Vec<_> = header.split('\t').collect();
    for (n, line) in std::iter::once(header).chain(lines).enumerate() {
        let cells: Vec<_> = line.split('\t').collect();
        assert_eq!(cells.len(), columns.len());
        let has = |name: &str| {
            columns
                .iter()
                .position(|&s| s == name)
                .is_some_and(|i| cells[i].parse::<i128>().is_ok_and(|v| v != 0))
        };
        let class = if cells[0] == "RED" || has("red") || has("delta_centimes") {
            "red"
        } else if cells[0] == "REVIEW" || has("linked") {
            "review"
        } else {
            ""
        };
        html.push_str(&format!("<tr class=\"{class}\">"));
        let tag = if n == 0 { "th" } else { "td" };
        for cell in cells {
            let value = if cell.contains('.') && cell.parse::<f64>().is_ok() {
                format!("{:.5}", cell.parse::<f64>().unwrap())
            } else {
                cell.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
            };
            html.push_str(&format!("<{tag}>{value}</{tag}>"));
        }
        html.push_str("</tr>");
    }
    html.push_str("</table></section>");
    html
}

#[test]
#[ignore = "explicit single-pass 90-day world audit; writes only to its own report directory"]
fn autonomous_90_days() -> io::Result<()> {
    let out = env::var_os("WWO_SOAK_DIR").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env::var_os("CARGO_TARGET_DIR").expect("run with wwo-cargo.ps1"))
            .join(format!("market-soak-{}", std::process::id()))
    });
    let mut report = Report::start(out)?;
    let mut world = WorldBootstrap::load()?.create(OPENING)?;
    assert_eq!(world.clock().current_day(), 0);
    assert_eq!(world.macro_economy().markets().len(), 151);
    let start = Instant::now();
    for day in 1..=DAYS {
        let tick = Instant::now();
        TAPE.set(Some(Tape::new()));
        let advance = world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new());
        let tape = TAPE.take().unwrap();
        advance?;
        let step = tick.elapsed();
        assert_eq!(world.clock().snapshot().total_minutes, day * MINUTES_PER_DAY);
        assert_eq!(world.macro_economy().last_settlement_hour(), day * 24);
        report.record(&world, tape, step.as_secs_f64(), start.elapsed().as_secs_f64())?;
        if day == 30 || day == DAYS {
            let elapsed = start.elapsed();
            report.finish(&world, elapsed)?;
            if day == 30 && elapsed > SLOW_30 {
                println!("PARTIAL: 30 days exceeded {SLOW_30:?}; 90-day result unavailable");
                break;
            }
        }
    }
    assert_eq!(report.bad_cash, 0, "see daily.tsv for affected days");
    Ok(())
}

#[test]
fn gaps_are_not_zero_and_alerts_require_strict_threshold() {
    let mut s = Series::default();
    assert_eq!(s.append(1, Some(100.)), (None, None));
    assert_eq!(s.append(2, Some(135.)), (Some(35.), None));
    assert_eq!(s.append(3, None), (None, None));
    assert_eq!(s.append(4, Some(20.)), (None, None));
    assert_eq!(s.append(5, Some(13.)), (Some(-35.), None));
    assert_eq!(s.append(6, Some(0.)), (Some(-100.), Some("连续下跌至零")));
    assert_eq!(s.append(7, Some(100.)), (None, None));
    assert_eq!(s.append(8, Some(136.)), (Some(36.), Some("单日超35%")));
    assert_eq!(s.peak, Some((-100., 6)));
    assert_eq!(s.rise, Some((36., 8)));
    assert_eq!(s.days_traded, 7);
    assert_eq!(ratio(0., 0.), None);
}

#[test]
fn bill_rounding_netting_and_nontrade_inputs_stay_separate() {
    TAPE.set(Some(Tape::new()));
    checkout("fruit", [1, 1, 0, 0, 0], 2 * PRICE_SCALE as u64, None);
    netted("fruit", 998, 2.);
    dispatch("fruit", 3., 30);
    resale("fruit", 1, 0);
    workshop([("fruit", &8.)].into_iter());
    let tape = TAPE.take().unwrap();
    let sales = &tape["fruit"];
    assert_eq!(sales.household_centimes, 2);
    assert_eq!(sales.invoiced_centimes, 32);
    assert_eq!(sales.units, 4.);
    assert_eq!(sales.internal, 8.);
    assert_eq!(sales.vwap(), Some(8.));
    assert_eq!((sales.lowest, sales.highest), (Some(2.), Some(10.)));
    assert_eq!(Sales::default().vwap(), None);
}
