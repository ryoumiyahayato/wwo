use crate::{formal_ui::Skin, overlay::Mesh, skin1900::palette, ui::Object};
use wwo_map_lab::administrative::AdminId;
use serde_json::Value;
use std::{cell::{Cell, RefCell}, cmp::Reverse, collections::{BTreeMap, VecDeque}, rc::Rc, sync::Arc};
use wwo_map_lab::{
    formal_bootstrap::{
        economy_read::{BankCreditReconciliation, MarketCashPools, MarketDebugCash, MarketDebugIndustry,
            MarketDebugQuote, MarketDebugSnapshot},
        InitialWorld,
    },
    formal_clock::{MINUTES_PER_DAY, MINUTES_PER_HOUR},
    formal_macro::{MacroEconomy, StopReason},
    formal_population::{
        households::{DailyHouseholdUse, HouseholdNeed, HouseholdNeeds, NeedPeriod},
        workforce::LaborSupply,
        CohortSex, PopulationInspection, PopulationStructure, RecordedPopulationDay, SocialDistribution,
    },
};

type Words = (&'static str, &'static str);
type Color = [u8; 4];

mod market_chart;
mod market_dashboard;
mod population_chart;
mod population_views;

// Preserve the series colors used to distinguish unchanged, rising and falling values.
const MUTED: Color = [172, 188, 192, 255];
const GOLD: Color = [222, 189, 123, 255];
const TEAL: Color = [98, 185, 170, 255];
const BALANCED: Color = [111, 212, 142, 255];
const ALERT: Color = [255, 124, 111, 255];
const BLUE: Color = [106, 155, 201, 255];
const ROW_H: f32 = 25.;
const TOP: f32 = 78.;
const FOOTER: f32 = 32.;
const PYRAMID_ROWS: usize = 17;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Page {
    #[default]
    Overview,
    Structure,
    Needs,
    Changes,
    Market,
}

const PAGES: [(Page, Words); 5] = [
    (Page::Overview, ("人口概况", "Population")),
    (Page::Structure, ("人口结构", "Structure")),
    (Page::Needs, ("居民需求", "Needs")),
    (Page::Changes, ("人口变动", "Changes")),
    (Page::Market, ("市场总览", "Markets")),
];

const DIMENSIONS: [(&str, Words); 11] = [
    ("age", ("年龄", "Age")), ("sex", ("性别", "Sex")),
    ("class", ("阶层", "Class")), ("occupation", ("职业", "Occupation")),
    ("religion", ("宗教", "Religion")), ("culture", ("文化", "Culture")),
    ("language", ("语言", "Language")), ("literacy", ("识字", "Literacy")),
    ("residence", ("城乡", "Residence")), ("legal_estate", ("法律身份", "Legal status")),
    ("labour", ("劳动产能", "Labour")),
];

#[derive(Default)]
struct Overview {
    name: String,
    current: Option<u64>,
    named: Option<u64>,
    direct: Option<u64>,
    children: Option<u64>,
    unlocated: Option<u64>,
    dated: Option<(u64, String)>,
    account: Option<String>,
    parent: Option<String>,
    relation: &'static str,
}

struct Group {
    name: String,
    count: u64,
    unknown: bool,
}

impl Group {
    fn label<'a>(&'a self, skin: &Skin) -> &'a str {
        if self.unknown { return skin.choose("无登记资料", "No record"); }
        match self.name.as_str() {
            "male" => skin.choose("男", "Male"),
            "female" => skin.choose("女", "Female"),
            "Urban" => skin.choose("城市", "Urban"),
            "Agriculture" => skin.choose("农业", &self.name),
            "Mining class" => skin.choose("采矿业", &self.name),
            "Manufacturing and mechanical class" => skin.choose("制造与机械业", &self.name),
            "Transport" => skin.choose("运输业", &self.name),
            "Tertiary sector (commerce and services)" => skin.choose("商业与服务业", &self.name),
            "Rural" => skin.choose("农村", "Rural"),
            "Manual and service households" => skin.choose("体力与服务业家庭", "Manual and service households"),
            "Smallholder and self-employed households" => skin.choose("小农与自营家庭", "Smallholder and self-employed households"),
            "Salaried and professional households" => skin.choose("受薪与专业家庭", "Salaried and professional households"),
            "Proprietor and rentier households" => skin.choose("业主与食利家庭", "Proprietor and rentier households"),
            name => name,
        }
    }
}

#[derive(Default)]
struct Structure {
    age: Vec<(String, [u64; 2])>,
    pyramid_max: u64,
    by_dimension: BTreeMap<&'static str, Distribution>,
    labour: Vec<LaborRow>,
}

struct LaborRow {
    label: Words,
    item: String,
    people: Option<u64>,
    hours: Option<u64>,
    output: Option<LaborOutput>,
}

enum LaborOutput {
    Product { units: f64, unit: String, own: Option<f64> },
    Harvest { yield_per_ha: f64, tonnes: f64 },
}

impl LaborOutput {
    fn display(&self, skin: &Skin) -> String {
        match self {
            Self::Product { units, unit, own } => {
                let mut amount = compact(*units, skin, 1);
                if let Some(own) = own { amount.push_str(&format!(" / {}", compact(*own, skin, 1))); }
                format!("{amount} {unit}")
            }
            Self::Harvest { yield_per_ha, tonnes } => {
                format!("{yield_per_ha:.2} t/ha / {} t", compact(*tonnes, skin, 0))
            }
        }
    }
}

impl Structure {
    fn from_report(structure: &PopulationStructure<'_>, social: Option<&SocialDistribution<'_>>,
        labour: Option<&LaborSupply>, market: &MacroEconomy) -> Self {
        let mut result = Self::default();
        let mut sex = [0_u64; 2];
        let mut ages = [[0_u64; 2]; PYRAMID_ROWS];
        for cohort in &structure.cohorts {
            let column = match cohort.sex {
                Some(CohortSex::Male) => 0,
                Some(CohortSex::Female) => 1,
                None => continue,
            };
            sex[column] += cohort.members;
            let Some(age) = cohort.age_years else { continue; };
            let index = usize::from(age.youngest / 5).min(PYRAMID_ROWS - 1);
            // A legacy band spanning multiple bins cannot be split by the UI.
            if index == PYRAMID_ROWS - 1 || age.oldest.is_some_and(|hi| usize::from(hi / 5) == index) {
                ages[index][column] += cohort.members;
            }
        }
        let total = structure.population_total;
        result.pyramid_max = ages.iter().flatten().copied().max().unwrap_or_default();
        result.age = ages.into_iter().enumerate().map(|(index, counts)| {
            let low = index * 5;
            (if index == PYRAMID_ROWS - 1 { format!("{low}+") } else { format!("{low}–{}", low+4) }, counts)
        }).collect();
        let mut sexes = vec![
            Group { name: "male".into(), count: sex[0], unknown: false },
            Group { name: "female".into(), count: sex[1], unknown: false },
        ];
        if let Some(missing) = total.checked_sub(sex.iter().sum()).filter(|&n| n > 0) {
            sexes.push(Group { name: "无登记资料".into(), count: missing, unknown: true });
        }
        result.by_dimension.insert("sex", Distribution::new(sexes, total));
        for (dimension, _) in DIMENSIONS.into_iter().skip(2).filter(|(key,_)| *key != "labour") {
            let distribution = Distribution::new(groups_for(social, dimension, total), total);
            result.by_dimension.insert(dimension, distribution);
        }
        if let Some(labour) = labour {
            for (label, count) in [
                (("劳动人口", "Potential workers"), Some(labour.potential_workers)),
                (("校外未成年人", "Minors out of school"), Some(labour.children)),
                (("学生", "Students"), Some(labour.students)), (("老年人", "Older residents"), Some(labour.older)),
                (("家庭照护者", "Family caregivers"), Some(labour.caregivers)),
                (("活动无记录", "No activity record"), (labour.unresolved_activity > 0).then_some(labour.unresolved_activity)),
                (("失业", "Unemployment"), labour.unemployment),
            ] {
                if count.is_none() { continue; }
                result.labour.push(LaborRow { label, item: String::new(), people: count,
                    hours: (label.1 == "Potential workers").then_some(labour.annual_labor_hours), output: None });
            }
            for sector in &labour.sectors {
                let label = match sector.id {
                    "cultivation" => ("种植业", "Cultivation"), "livestock" => ("畜牧业", "Livestock"),
                    "fisheries" => ("渔业", "Fisheries"), "forestry" => ("林业", "Forestry"),
                    "extraction" => ("采掘", "Extraction"), "manufacturing" => ("制造", "Manufacturing"),
                    "textiles" => ("纺织与制衣", "Textiles & clothing"),
                    "construction" => ("建筑", "Construction"), "commerce" => ("商业", "Commerce"),
                    "education" => ("教育", "Education"), "healthcare" => ("医疗", "Health care"),
                    "transport" => ("运输", "Transport"), _ => ("其他服务业", "Other services"),
                };
                result.labour.push(LaborRow { label, item: String::new(), people: Some(sector.workers),
                    hours: Some(sector.annual_hours), output: None });
                for setup in &sector.alternatives {
                    for output in &setup.output {
                        let Some((name, _, unit)) = market.commodity_info(&output.commodity_id) else { continue; };
                        let own = setup.own_use.iter().find(|own| own.commodity_id == output.commodity_id)
                            .map(|own| own.units);
                        result.labour.push(LaborRow { label: ("", ""), item: name.into(),
                            people: None, hours: None,
                            output: Some(LaborOutput::Product { units: output.units, unit: unit.into(), own }) });
                    }
                    if let Some(history) = &setup.historical_yield {
                        result.labour.push(LaborRow { label: ("单产 / 收成", "Yield / harvest"),
                            item: String::new(), people: None, hours: None,
                            output: Some(LaborOutput::Harvest { yield_per_ha: history.tonnes_per_hectare,
                                tonnes: history.conditional_tonnes_per_harvest }) });
                    }
                }
            }
        }
        result
    }
}

struct Distribution {
    groups: Vec<Group>,
    slices: Vec<population_chart::Slice>,
}

impl Distribution {
    fn new(groups: Vec<Group>, total: u64) -> Self {
        let slices = population_chart::pie_slices(&groups, total);
        Self { groups, slices }
    }
}

fn groups_for(social: Option<&SocialDistribution<'_>>, dimension: &str, total: u64) -> Vec<Group> {
    let mut counts = BTreeMap::<&str, u64>::new();
    let unknown = social.and_then(|social| social.dimensions.get(dimension)).map_or(total, |data| {
        for group in data.by_classification.values() {
            for (&category, &count) in group {
                if count > 0 { *counts.entry(category.trim()).or_default() += count; }
            }
        }
        data.unknown_residents
    });
    let unknown = unknown + counts.remove("").unwrap_or(0);
    if counts.is_empty() { return Vec::new(); }
    let mut groups: Vec<_> = counts.into_iter()
        .map(|(name, count)| Group { name: name.into(), count, unknown: false }).collect();
    groups.sort_by_key(|group| Reverse(group.count));
    if unknown > 0 {
        groups.push(Group { name: "无登记资料".into(), count: unknown, unknown: true });
    }
    groups
}

struct Need {
    category: population_views::NeedCategory,
    mean_centimes: Option<f64>,
    label: String,
    service: Option<Words>,
    unit: String,
    period: NeedPeriod,
    quantity: f64,
    eligible: u64,
    checkout: Option<DailyHouseholdUse>,
}

#[derive(Default)]
struct Needs {
    world_has_checkout: bool,
    checkout_hour: Option<i64>,
    quote_minute: Option<i64>,
    rows: Vec<Need>,
    classes: Vec<Group>,
    by_class: BTreeMap<String, Vec<Need>>,
}

impl Needs {
    fn from_report(needs: &HouseholdNeeds, market: &MacroEconomy, quote_minute: Option<i64>) -> Self {
        // Use only published domestic quotes in this same population read.
        // Compute once per commodity, shared by every class, never on hover.
        let markets = market.markets();
        let means: BTreeMap<_, _> = needs.needs.iter().filter_map(|row| {
            let id = row.commodity_id?;
            let (sum, count) = markets.values()
                .filter_map(|m| m.commodities.get(id))
                .filter(|row| row.price_centimes > 0)
                .fold((0., 0usize), |(sum, count), row| (sum + row.price_centimes as f64, count + 1));
            (count > 0).then(|| (id, sum / count as f64))
        }).collect();
        let build = |rows: &[HouseholdNeed]| rows.iter().map(|row| Need {
            category: population_views::NeedCategory::for_item(row.id),
            mean_centimes: row.commodity_id.and_then(|id| means.get(id).copied()),
            label: row.commodity_id.and_then(|id| market.commodity_info(id))
                .map_or(row.id, |(name, _, _)| name).into(),
            service: match row.id {
                "domestic_water" => Some(("生活用水", "Domestic water")),
                "occupied_housing_space" => Some(("居住面积", "Housing area")),
                "occupied_dwellings" => Some(("住房", "Dwellings")),
                "basic_care" => Some(("基础医疗", "Basic care")),
                "primary_school_places" => Some(("小学学位", "Primary places")),
                "local_passenger_trips" => Some(("地方出行", "Local trips")),
                "cultural_visits" => Some(("文娱活动", "Cultural visits")),
                "vegetables" => Some(("蔬菜", "Vegetables")),
                "wood_fuel" => Some(("薪柴", "Fuelwood")),
                "household_furnishings" => Some(("家具", "Furnishings")),
                _ => None,
            },
            unit: row.unit.clone(),
            period: row.period,
            quantity: row.quantity,
            eligible: row.eligible_people,
            checkout: row.last_checkout,
        }).collect::<Vec<_>>();
        // The checkout ledger groups households by wallet. An occupational
        // census category cannot be used as a substitute for that wallet.
        let mut classes = Vec::new();
        let mut by_class = BTreeMap::new();
        for group in needs.by_class.iter().filter(|g| g.residents > 0) {
            classes.push(Group { name: group.class.clone(), count: group.residents, unknown: false });
            by_class.insert(group.class.clone(), build(&group.needs));
        }
        if needs.unclassified_residents > 0 {
            let name = "其他家庭";
            classes.push(Group { name: name.into(), count: needs.unclassified_residents, unknown: false });
            by_class.insert(name.into(), build(&needs.unclassified_needs));
        }
        Self { rows: build(&needs.needs), classes, by_class, world_has_checkout: market.last_settlement_hour() > 0, checkout_hour: needs.last_checkout_hour, quote_minute }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum MarketSection {
    #[default]
    Cash,
    Industry,
    Goods,
    Credit,
    Physical,
    Freight,
    Domestic,
    Local,
    Ranking,
}

impl MarketSection {
    fn global_only(self) -> bool { matches!(self, Self::Cash | Self::Industry | Self::Credit) }
}

const MARKET_SECTIONS: [(MarketSection, Words); 8] = [
    (MarketSection::Cash, ("账户池", "Cash pools")),
    (MarketSection::Industry, ("工业开工", "Industry")),
    (MarketSection::Goods, ("商品行情", "Quotes")),
    (MarketSection::Credit, ("银行信贷", "Credit")),
    (MarketSection::Physical, ("实物交易", "Daily flows")),
    (MarketSection::Freight, ("货运节点", "Freight")),
    (MarketSection::Domestic, ("政体", "Polities")),
    (MarketSection::Local, ("本地市场", "Local")),
];

// The window thread owns these handles. Workers only send immutable replies,
// never a world reference. Loading or leaving a session drops all handles.
#[derive(Default, Clone)]
pub(crate) struct DashboardCache {
    recent: Rc<RefCell<VecDeque<(Object, String)>>>,
    population: Rc<RefCell<VecDeque<PopulationSnapshot>>>,
    market: Rc<RefCell<Option<Arc<MarketReport>>>>,
    trends: Rc<RefCell<market_chart::History>>,
    cash: Rc<Cell<Option<market_dashboard::CashRead>>>,
    pending: Rc<RefCell<Option<PendingRead>>>,
}

impl DashboardCache {
    pub(crate) fn remember(&self, object: Object, name: &str) {
        if matches!(object, Object::Place(_)) { return; }
        let mut recent = self.recent.borrow_mut();
        recent.retain(|(old, _)| *old != object);
        recent.push_front((object, name.to_owned()));
        recent.truncate(5);
    }
}

const POWERS: [(&str, Words); 8] = [
    ("british_isles_1900", ("英", "UK")), ("country_fra", ("法", "FR")),
    ("german_empire", ("德", "DE")), ("united_states_1900", ("美", "US")),
    ("russian_empire", ("俄", "RU")), ("austria_hungary", ("奥匈", "A-H")),
    ("empire_of_japan", ("日", "JP")), ("qing_empire", ("清", "Qing")),
];

pub(crate) enum QuickHit { Pass, Handled, Select(Object) }

#[derive(Clone, PartialEq, Eq)]
struct MarketTarget {
    polity: Option<String>,
    district: Option<AdminId>,
}

// Keep only the selected catchment or country. The session-wide report and
// its cash baseline remain shared across jumps.
#[derive(Default)]
struct MarketArea {
    unit: Option<String>,
    center: Option<String>,
    locals: Vec<(String, String)>,
    goods: Vec<RankedGood>,
    physical: Option<Vec<market_dashboard::PhysicalGood>>,
    congested: Vec<String>,
    blocked: Vec<String>,
}

impl MarketArea {
    fn read(world: &InitialWorld, data: &MarketReport, target: &MarketTarget, physical: bool) -> Self {
        use wwo_map_lab::formal_macro::MarketScope;
        let economy = world.macro_economy();
        let district_market = target.district.and_then(|id| world.administration().get(id))
            .and_then(|row| row.market_id.as_deref());
        let local = district_market.and_then(|id| data.locals.iter().find(|(key, _)| key == id));
        let unit = local.map(|(_, unit)| unit.as_str())
            .or_else(|| district_market.and_then(|id| economy.markets().iter()
                .find(|(_, row)| row.id == id).map(|(key, _)| key.as_str())))
            .or_else(|| target.polity.as_deref().map(|p| {
                let id = p.strip_prefix("state:").unwrap_or(p);
                world.sources().polity_population_bindings().get(id).map_or(id, String::as_str)
            }));
        let Some(unit) = unit.filter(|id| data.domestic.contains_key(*id)) else { return Self::default() };
        let center = local.map(|(id, _)| id.as_str());
        let scope = center.map_or(MarketScope::Domestic(unit), MarketScope::Local);
        let quotes = center.map(|id| world.market_debug_local_quotes(id));
        let goods = ranked_goods(quotes.as_ref().unwrap_or(&data.domestic[unit]), |id|
            market_name(id, economy.commodity_info(id).map_or(id, |row| row.0), false));
        let nodes = |ids: &[String]| ids.iter().filter(|id| match center {
            Some(key) => world.market_center_at(id).as_deref() == Some(key),
            None => world.market_unit_at(id) == Some(unit),
        }).cloned().collect();
        Self {
            unit: Some(unit.into()), center: center.map(str::to_owned), goods,
            locals: data.locals.iter().filter(|(key, owner)| owner == unit && center.is_none_or(|id| key == id))
                .cloned().collect(),
            physical: physical.then(|| market_dashboard::physical_goods(world, &data.global, data.day, scope)),
            congested: nodes(&data.freight.congested_nodes), blocked: nodes(&data.freight.blocked_nodes),
        }
    }
}

struct PendingRead {
    page: Page,
    query: String,
    revision: (i64, usize),
    result: std::sync::mpsc::Receiver<PanelUpdate>,
}

#[derive(Clone)]
struct PopulationSnapshot {
    query: String,
    revision: (i64, usize),
    minute: i64,
    overview: Arc<Overview>,
    structure: Option<Arc<Structure>>,
    needs: Option<Arc<Needs>>,
    days: Arc<Vec<RecordedPopulationDay>>,
}

impl PopulationSnapshot {
    fn covers(&self, page: Page) -> bool {
        match page {
            Page::Structure => self.structure.is_some(),
            Page::Needs => self.needs.is_some(),
            Page::Overview | Page::Changes => true,
            Page::Market => false,
        }
    }
}

#[derive(Default)]
struct MarketMonitor {
    day: Option<i64>,
    attempted: Option<i64>,
    settling: bool,
    notice_height: Cell<f32>,
    baseline: Option<MarketDebugCash>,
    reading: Option<std::io::Result<Arc<MarketReport>>>,
    cached: Option<Arc<MarketReport>>,
    saved_view: Option<MarketView>,
    area: Option<MarketArea>,
    section: MarketSection,
    products: Vec<String>,
    product: usize,
    chart: market_chart::Chart,
}

// Live quote rows borrow the world. Keep their last frame across a visit to
// the population tabs without retaining a copy of every commodity matrix.
struct MarketView {
    frame: crate::overlay::PanelBuffer,
    size: [u32; 2],
    scroll: usize,
    limit: usize,
    details: bool,
}

impl MarketMonitor {
    fn report(&self) -> Option<&MarketReport> {
        self.reading.as_ref().and_then(|result| result.as_ref().ok())
            .or(self.cached.as_ref()).map(Arc::as_ref)
    }

    fn accept(&mut self, day: i64, result: std::io::Result<Arc<MarketReport>>) {
        self.attempted = Some(day);
        if let Ok(report) = &result {
            self.day = Some(day);
            self.baseline.get_or_insert(report.cash);
            self.products = report.global.keys().cloned().collect();
            self.product = self.product.min(self.products.len().saturating_sub(1));
            self.chart.invalidate();
            self.cached = Some(Arc::clone(report));
        }
        self.reading = Some(result);
    }
}

struct MarketReport {
    day: i64,
    physical: Vec<market_dashboard::PhysicalGood>,
    freight: wwo_map_lab::formal_bootstrap::freight::logistics::FreightIndustryMonitor,
    markets: usize,
    cash: MarketDebugCash,
    baseline_minute: i64,
    credit: CreditReport,
    net_change: Option<MarketCashPools>,
    industry: MarketDebugIndustry,
    stops: Vec<(Words, usize)>,
    goods: Vec<RankedGood>,
    global: BTreeMap<String, MarketDebugQuote>,
    domestic: BTreeMap<String, BTreeMap<String, MarketDebugQuote>>,
    locals: Vec<(String, String)>,
}

struct CreditReport {
    banks: usize,
    principal_issued: i128,
    balanced: bool,
    values: [i128; 14],
    rows: [(Words, String); 14],
}

impl CreditReport {
    const RECONCILED: usize = 11;
    const DIFFERENCE: usize = 13;

    fn new(sheet: &BankCreditReconciliation, pools: &MarketCashPools, calculated_credit_net: i128,
        credit_reconciliation_difference: i128) -> Self {
        // Keep the operators on the labels and the source amounts intact.
        // Reserved cash and the memo breakdowns are already included.
        let loans = &sheet.loans;
        let rows = [
            (("业务累计 · 实缴资本（含救助）", "Activity · Capital incl. rescue"), loans.capital_paid),
            (("业务累计 · - 放款（含改造及票据贴现）", "Activity · - Loans incl. retrofits & bills"), loans.principal_issued),
            (("业务累计 · + 收回本金", "Activity · + Principal repaid"), loans.principal_repaid),
            (("业务累计 · + 已收利息（含贴现息和线路债息）", "Activity · + Interest incl. bills & bonds"), loans.interest_received),
            (("余额核对 · + 金银兑换净额", "Reconcile · + Net specie exchange"), sheet.specie_counter_net),
            (("余额核对 · + 客户存取净额", "Reconcile · + Net customer deposits"), sheet.customer_deposits_net),
            (("余额核对 · - 返还股本", "Reconcile · - Capital returned"), sheet.equity_returned),
            (("余额核对 · + 汇款手续费", "Reconcile · + Remittance fees"), sheet.remittance_fees),
            (("余额核对 · - 线路债券未收本金", "Reconcile · - Corridor bonds outstanding"), sheet.corridor_principal_outstanding),
            (("余额核对 · + 其他结算净额", "Reconcile · + Net other settlements"), sheet.other_settlements_net),
            (("余额核对 · - 派生存款负债", "Reconcile · - Derived deposit liabilities"), sheet.derived_deposit_liability),
            (("= 完整对账余额", "= Reconciled balance"), calculated_credit_net),
            (("银行账户净余额（现金 - 派生存款负债）", "Net bank balance (cash - derived deposits)"), pools.banks_and_credit),
            (("差额（完整对账余额 - 银行账户净余额）", "Difference (reconciled - net)"), credit_reconciliation_difference),
        ];
        let values = rows.map(|(_, value)| value);
        let rows = std::array::from_fn(|i| (rows[i].0, cash_number(values[i], i == Self::DIFFERENCE)));
        Self { banks: loans.banks, principal_issued: loans.principal_issued,
            balanced: credit_reconciliation_difference == 0, rows, values }
    }

    fn status_color(&self) -> Color {
        if self.balanced { BALANCED } else { ALERT }
    }

    fn draw_summary(&self, ui: &mut Surface<'_>, area: [f32; 4]) {
        let summary = format!("{} {}  ·  {} {} Fr  ·  {} {} Fr", ui.word(("全球商业银行（自建账起）", "World banks since inception")), self.banks,
            ui.word(("完整对账余额", "Reconciled balance")), self.rows[Self::RECONCILED].1, ui.word(("差额", "Difference")),
            self.rows[Self::DIFFERENCE].1);
        ui.market_note(&summary, area, self.status_color());
    }
}

struct RankedGood {
    id: String,
    metric: f64,
    group: Words,
    name: String,
    price: String,
    change: String,
    days: String,
    gap: String,
}

fn unfilled_share(quote: &MarketDebugQuote) -> Option<f64> {
    (quote.funded_demand > 0.).then(|| quote.unfilled_funded / quote.funded_demand)
}

fn ranked_goods(global: &BTreeMap<String, MarketDebugQuote>, name: impl Fn(&str) -> String) -> Vec<RankedGood> {
    let mut quotes: Vec<_> = global.iter().collect();
    let mut rows = Vec::new();
    let mut add = |group: Words, id: &str, quote: &MarketDebugQuote| {
        rows.push(RankedGood {
            id: id.into(),
            metric: if group.1 == "Gap" { unfilled_share(quote).unwrap_or_default() * 100. }
                else { quote.change_bp as f64 / 100. },
            group, name: name(id),
            price: format!("{:.4}", quote.price_centimes / 100.),
            change: format!("{:+.2}%", quote.change_bp as f64 / 100.),
            days: quote.stock_days.map_or_else(|| "—".into(), |days| format!("{days:.1}")),
            gap: unfilled_share(quote).map_or_else(|| "—".into(), |v| format!("{:.2}%", v * 100.)),
        });
    };
    quotes.sort_by_key(|(_, q)| Reverse(q.change_bp));
    for (id, q) in quotes.iter().filter(|(_, q)| q.change_bp > 0).take(3) {
        add(("涨", "Up"), id, q);
    }
    quotes.sort_by_key(|(_, q)| q.change_bp);
    for (id, q) in quotes.iter().filter(|(_, q)| q.change_bp < 0).take(3) {
        add(("跌", "Down"), id, q);
    }
    // Catalogue units differ across goods. Compare fractions of funded orders.
    let mut gaps: Vec<_> = quotes.into_iter().filter_map(|(id, q)| {
        unfilled_share(q).filter(|&gap| gap > 0.).map(|gap| (id, q, gap))
    }).collect();
    gaps.sort_by(|a, b| b.2.total_cmp(&a.2));
    for (id, q, _) in gaps.into_iter().take(10) {
        add(("缺口", "Gap"), id, q);
    }
    if let Some(q) = global.get("cotton_cloth") {
        add(("关注", "Watch"), "cotton_cloth", q);
    }
    rows
}

pub(crate) fn stop_label(reason: StopReason) -> Words {
    use StopReason::*;
    match reason {
        Retrofit => ("技改停工", "Retrofitting"),
        NoFundedDemand => ("缺有资金需求", "No funded demand"),
        MissingMaterials => ("缺原料", "Missing materials"),
        NegativeMargin => ("负利润", "Negative margin"),
        ZeroMargin => ("零利润", "Zero margin"),
        InsufficientWorkingCash => ("周转金不足", "Low working cash"),
        InsufficientLabor => ("缺劳力", "Labour shortage"),
        NegativeRoundedSurplus => ("取整后亏损", "Loss after rounding"),
        OperatorStopped => ("经营者停产", "Operator stopped"),
        InactiveOperator => ("经营者未活动", "Inactive operator"),
        Removed => ("已移除", "Removed"),
        CreditSuspension => ("信贷暂停", "Credit suspended"),
        SubsidySuspended => ("国库不足，断补限产", "Treasury shortfall, subsidy suspended"),
        InsufficientBacking => ("买方结算余额不足", "Buyer settlement shortfall"),
        Contested => ("争议中", "Contested"),
        CapacityLimit => ("产能受限", "Capacity limit"),
        ResourceLimit => ("资源受限", "Resource limit"),
        Strike => ("罢工", "Strike"),
        MissingMarket => ("缺市场", "Missing market"),
    }
}

fn market_name(id: &str, original: &str, english: bool) -> String {
    if !english {
        let short = match id {
            "glass" => "玻璃",
            "porcelain_fine_glass" => "瓷器与精玻璃",
            "kerosene" => "煤油",
            "leather_goods" => "皮革鞋具",
            "cigars" => "雪茄烟草",
            "perfume_cosmetics" => "香水化妆品",
            "fine_wine_spirits" => "高档酒类",
            "preserved_food" => "罐头与腌食",
            _ => return wwo_map_lab::display_names::entity_or("commodities", id, original, false),
        };
        return short.into();
    }
    wwo_map_lab::display_names::entity_or("commodities", id, original, true)
}

impl MarketReport {
    fn new(sample: MarketDebugSnapshot, world: &InitialWorld) -> Self {
        let economy = world.macro_economy();
        use StopReason::*;
        let industry = sample.industry;
        let primary = [NegativeMargin, MissingMaterials, NoFundedDemand, InsufficientLabor];
        let mut stops: Vec<_> = primary.into_iter().map(|reason| {
            let count = industry.by_reason.iter().find(|(r, _)| *r == reason).map_or(0, |row| row.1);
            (stop_label(reason), count)
        }).collect();
        stops.extend(industry.by_reason.iter().filter(|(r, _)| !primary.contains(r))
            .map(|&(r, count)| (stop_label(r), count)));
        Self {
            day: sample.day,
            physical: market_dashboard::physical_goods(world, &sample.global, sample.day,
                wwo_map_lab::formal_macro::MarketScope::Global),
            freight: world.freight_industry_monitor(),
            markets: sample.markets.len(), cash: sample.cash, net_change: sample.net_change,
            baseline_minute: sample.baseline_minute.unwrap_or(sample.cash.minute),
            credit: CreditReport::new(&sample.credit, &sample.cash.pools,
                sample.calculated_credit_net, sample.credit_reconciliation_difference),
            industry, stops, goods: ranked_goods(&sample.global, |id| {
                market_name(id, economy.commodity_info(id).map_or(id, |(name, _, _)| name), false)
            }),
            global: sample.global, domestic: sample.markets,
            locals: world.observer_local_markets().map(|(id, unit, _)| (id.into(), unit.into())).collect(),
        }
    }
}

fn cash_values(pools: MarketCashPools) -> [i128; 7] {
    [pools.residents, pools.private_business, pools.banks_and_credit,
        pools.treasury_and_public_business, pools.producer_clearing, pools.trade_and_carriers, pools.total()]
}

fn cash_number(value: i128, signed: bool) -> String {
    let sign = if value < 0 { "-" } else if signed && value > 0 { "+" } else { "" };
    let magnitude = value.unsigned_abs();
    format!("{sign}{}.{:02}", grouped_digits(&(magnitude / 100).to_string()), magnitude % 100)
}

fn sample_time(minute: i64) -> String {
    format!("D{} {:02}:{:02}", minute / MINUTES_PER_DAY,
        minute / MINUTES_PER_HOUR % 24, minute % MINUTES_PER_HOUR)
}

fn close_rect(size: [u32; 2]) -> [f32; 4] {
    let [x, y, w, _] = bounds(size);
    [x + w - 46., y + 7., 34., 28.]
}

fn detail_rect(size: [u32; 2]) -> [f32; 4] {
    let [x, y, _, h] = close_rect(size);
    let width = (bounds(size)[2] * 0.17).min(110.);
    [x - width - 7., y, width, h]
}

fn balance_rect(size: [u32; 2]) -> [f32; 4] {
    let [x, y, _, h] = detail_rect(size);
    let width = (bounds(size)[2] * 0.32).min(220.);
    [x - width - 7., y, width, h]
}

fn global_rect(size: [u32; 2]) -> [f32; 4] {
    let [x, y, _, _] = bounds(size);
    let available = (balance_rect(size)[0] - x - 20.).max(0.);
    let width = (available * 0.24).min(68.);
    [x + 12. + (available * 0.35).min(151.), y + 7., width, 28.]
}

fn quick_rect(size: [u32; 2]) -> [f32; 4] {
    let [x,y,w,h] = global_rect(size);
    let left = x+w+4.;
    [left,y,((balance_rect(size)[0]-left-5.)*0.62).clamp(0.,98.),h]
}

// Reserve a line below the tabs when the gap between Jump and Cash is too
// narrow. This is also used by the cached report to place its body and hits.
fn scope_rect(size: [u32; 2], overview: bool) -> ([f32; 4], bool) {
    let [left, top, width, _] = quick_rect(size);
    let x = left + width + 7.;
    let space = balance_rect(size)[0] - x - 5.;
    if space >= 240. {
        ([x, top + 4., space, 19.], false)
    } else if overview && bounds(size)[2] >= 590. {
        // The overview already has a 68px summary. Share its width to keep
        // short windows from losing rows or changing the chart's plot height.
        let [x, y, w, _] = bounds(size);
        ([x + w * 0.5, y + TOP + 19., w * 0.5 - 22., 21.], false)
    } else {
        let [x, y, w, _] = bounds(size);
        ([x + 12., y + TOP, w - 24., 21.], true)
    }
}

struct QuickLayout {
    area: [f32; 4],
    row: f32,
    columns: usize,
}

impl QuickLayout {
    fn new(size: [u32;2]) -> Self {
        let [x,y,w,h] = bounds(size);
        let width = (w-16.).min(530.);
        let left = quick_rect(size)[0].min(x+w-width-8.);
        let columns = if h >= 265. { 1 } else { 3 };
        let height = (h-47.).min(if columns == 1 { 215. } else { 131. });
        let row = (height-49.) / if columns == 1 { 6. } else { 3. };
        Self {area:[left,y+40.,width,height],row,columns}
    }

    fn power(&self, i: usize) -> [f32;4] {
        let [x,y,w,_] = self.area;
        let width = (w-12.) / POWERS.len() as f32;
        [x+6.+width*i as f32,y+24.,width-2.,self.row-2.]
    }

    fn recent(&self, i: usize) -> [f32;4] {
        let [x,y,w,_] = self.area;
        let width = (w-12.) / self.columns as f32;
        [x+6.+width*(i%self.columns) as f32,y+46.+self.row*(1+i/self.columns) as f32,width-2.,self.row-2.]
    }
}

fn page_rect(size: [u32; 2], index: usize) -> [f32; 4] {
    let [x, y, w, _] = bounds(size);
    let width = (w - 24.) / PAGES.len() as f32;
    [x + 12. + index as f32 * width, y + 42., width - 2., 30.]
}

fn section_rect(x: f32, y: f32, w: f32, i: usize, count: usize) -> [f32; 4] {
    let width = w / count as f32;
    [x + width * i as f32, y, width - 2., 27.]
}

fn product_arrows(x: f32, y: f32, w: f32) -> [[f32; 4]; 2] {
    [[x, y + 57., 34., 24.], [x + w - 34., y + 57., 34., 24.]]
}

type MarketRow<'a> = (&'a str, &'a str, &'a BTreeMap<String, wwo_map_lab::formal_macro::CommodityState>);

fn observer_rows(world: &InitialWorld, local: bool) -> Box<dyn ExactSizeIterator<Item = MarketRow<'_>> + '_> {
    if local {
        Box::new(world.observer_local_markets())
    } else {
        Box::new(world.macro_economy().markets().iter().map(|(unit, market)|
            (market.id.as_str(), unit.as_str(), &market.commodities)))
    }
}

type PanelUpdate = Box<dyn FnOnce(&mut Panel) + Send>;

pub struct Panel {
    cache: DashboardCache,
    powers: Vec<(Object, Words)>,
    quick_open: bool,
    target: Option<MarketTarget>,
    observer: bool,
    pub observer_polity: Option<usize>,
    frame: RefCell<crate::overlay::PanelBuffer>,
    frame_size: Cell<Option<[u32; 2]>>,
    pub input: String,
    pub query: String,
    pub scroll: usize,
    pub page: Page,
    reported_page: Option<Page>,
    pub place_name: Option<String>,
    pub revision: Option<(i64, usize)>,
    overview: Arc<Overview>,
    structure: Arc<Structure>,
    needs: Arc<Needs>,
    days: Arc<Vec<RecordedPopulationDay>>,
    published_scope: Option<(String, i64)>,
    population_error: Option<String>,
    pub(crate) chart_cursor: Option<[f64; 2]>,
    pub(crate) ui_press: Option<[f64; 2]>,
    details_open: bool,
    dimension: usize,
    class: usize,
    need_category: population_views::NeedCategory,
    need_order: population_views::NeedOrder,
    mobility_open: bool,
    failed: bool,
    max_scroll: Cell<usize>,
    market: MarketMonitor,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            cache: DashboardCache::default(), observer: false, observer_polity: None, frame: RefCell::default(),
            powers: Vec::new(), quick_open: false, target: None,
            frame_size: Cell::new(None), reported_page: None,
            input: String::new(), query: "world".into(), scroll: 0, page: Page::Overview,
            place_name: None, revision: None, overview: Arc::default(), published_scope: None, population_error: None,
            structure: Arc::default(), needs: Arc::default(), days: Arc::default(),
            chart_cursor: None, ui_press: None, details_open: false,
            dimension: DIMENSIONS.iter().position(|&(key, _)| key == "class").unwrap_or(0),
            class: 0, need_category: Default::default(), need_order: Default::default(),
            mobility_open: false, failed: false, max_scroll: Cell::new(0),
            market: MarketMonitor::default(),
        }
    }
}

impl Panel {
    pub(crate) fn load_powers(&mut self, world: &crate::world::World, date: &str) {
        self.powers = POWERS.iter().filter_map(|&(id,label)| {
            let i = world.polities.iter().position(|p| !p.display_only && p.active(date)
                && p.id.strip_prefix("state:").unwrap_or(&p.id) == id)?;
            Some((Object::Polity(i),label))
        }).collect();
    }

    pub(crate) fn dismiss_quick(&mut self) -> bool { std::mem::take(&mut self.quick_open) }

    pub(crate) fn quick_hit(&mut self, size: [u32;2], p: [f64;2]) -> QuickHit {
        if inside(quick_rect(size),p) {
            self.quick_open = !self.quick_open;
            self.chart_cursor = None;
            return QuickHit::Handled;
        }
        if !self.dismiss_quick() { return QuickHit::Pass; }
        let layout = QuickLayout::new(size);
        if !inside(layout.area,p) { return QuickHit::Pass; }
        for (i,&(object,_)) in self.powers.iter().enumerate() {
            if inside(layout.power(i),p) { return QuickHit::Select(object); }
        }
        for (i,(object,_)) in self.cache.recent.borrow().iter().enumerate() {
            if inside(layout.recent(i),p) { return QuickHit::Select(*object); }
        }
        QuickHit::Handled
    }

    fn draw_quick(&self, ui: &mut Surface<'_>, size: [u32;2], text_start: usize) {
        ui.button(("快速跳转","Jump to"),quick_rect(size),self.quick_open);
        if !self.quick_open { return; }
        let layout = QuickLayout::new(size);
        let [x,y,w,h] = layout.area;
        // Text is a separate HUD pass. Only mask underlying dashboard glyphs.
        hide_behind(&mut ui.text.vertices[text_start..],layout.area);
        let theme=palette();
        ui.fill.rect(x,y,w,h,theme.edge);
        ui.fill.rect(x+1.,y+1.,w-2.,h-2.,theme.shade);
        ui.label(("1900 年列强","Great powers · 1900"),[x+7.,y+2.,w-14.,19.],theme.gold);
        for (i,&(object,label)) in self.powers.iter().enumerate() {
            ui.button(label,layout.power(i),self.observer_polity.map(Object::Polity)==Some(object));
        }
        ui.label(("最近访问","Recent"),[x+7.,y+24.+layout.row,w-14.,19.],theme.gold);
        let recent = self.cache.recent.borrow();
        if recent.is_empty() {
            ui.label(("尚未访问政区或国家","No recent areas"),layout.recent(0),theme.muted);
        }
        for (i,(_,name)) in recent.iter().enumerate() {
            ui.button_text(name,layout.recent(i),self.place_name.as_ref()==Some(name));
        }
    }

    pub(crate) fn with_cache(observer: bool, cache: DashboardCache) -> Self {
        let mut panel = Self { observer, cache, ..Self::default() };
        panel.restore_population();
        panel
    }

    #[cfg(test)]
    pub fn for_session(observer: bool) -> Self {
        Self::with_cache(observer, DashboardCache::default())
    }

    fn market_sections(&self) -> &'static [(MarketSection, Words)] {
        if self.observer { &MARKET_SECTIONS } else { &MARKET_SECTIONS[..6] }
    }

    pub fn switch_page(&mut self, page: Page) {
        self.commit_quote_scroll();
        self.quick_open = false;
        if self.page == page { return; }
        if self.page == Page::Market && matches!(self.market.reading, Some(Ok(_)))
            && matches!(self.market.section, MarketSection::Goods | MarketSection::Local | MarketSection::Domestic)
        {
            self.market.saved_view = self.frame_size.get().map(|size| MarketView {
                frame: self.frame.take(), size, scroll: self.scroll, limit: self.max_scroll.get(),
                details: self.details_open,
            });
        }
        self.revision = None;
        self.frame_size.set(None);
        self.max_scroll.set(0);
        if self.page == Page::Market {
            // A new visit starts a new cash comparison. Keep the last complete
            // snapshot available while the new comparison is being prepared.
            self.market.reading = None;
            self.market.baseline = None;
            self.market.day = None;
            self.market.attempted = None;
            self.market.notice_height.set(0.);
            self.market.chart.invalidate();
        }
        self.page = page;
        self.market.notice_height.set(0.);
        self.details_open = false;
        self.chart_cursor = None;
        self.scroll = 0;
        self.input.clear();
        if page == Page::Market {
            let cached = self.cache.market.borrow().clone();
            if let Some(report) = cached {
                if self.market.cached.as_ref().is_none_or(|last| !Arc::ptr_eq(last, &report)) {
                    self.market.area = None;
                }
                if let Some(view) = self.market.saved_view.take() {
                    if self.market.cached.as_ref().is_some_and(|last| Arc::ptr_eq(last, &report)) {
                        self.frame.replace(view.frame);
                        self.frame_size.set(Some(view.size));
                        self.scroll = view.scroll;
                        self.max_scroll.set(view.limit);
                        self.details_open = view.details;
                    }
                }
                self.market.accept(report.day, Ok(report));
            }
        } else {
            self.restore_population();
        }
    }

    fn pending(&self) -> bool {
        self.cache.pending.borrow().is_some()
    }

    pub fn request_market(&mut self) {
        if self.cache.pending.borrow().as_ref().is_some_and(|p| p.page == Page::Market) { return; }
        if self.market.notice_height.get() > 0. { self.frame_size.set(None); }
        self.market.attempted = None;
        self.market.reading = None;
        self.market.notice_height.set(0.);
    }

    fn restore_population(&mut self) {
        let reports = self.cache.population.borrow();
        let exact = reports.iter().find(|s| s.query == self.query);
        self.revision = exact.filter(|s| s.covers(self.page)).map(|s| s.revision);
        self.failed = false;
        self.population_error = None;
        self.market.notice_height.set(0.);
        self.frame_size.set(None);
        if let Some(report) = exact {
            self.published_scope = Some((report.query.clone(), report.minute));
            self.reported_page = Some(if report.covers(self.page) { self.page } else { Page::Overview });
            self.overview = report.overview.clone();
            self.structure = report.structure.clone().unwrap_or_default();
            self.needs = report.needs.clone().unwrap_or_default();
            self.days = report.days.clone();
            self.class = self.class.min(self.needs.classes.len());
        } else if self.published_scope.as_ref().is_some_and(|(query, _)| query != &self.query) {
            self.published_scope = None;
            self.reported_page = None;
            self.overview = Arc::default();
            self.structure = Arc::default();
            self.needs = Arc::default();
            self.days = Arc::default();
        }
    }

    fn publish_population(&mut self, report: PopulationSnapshot) {
        let active = self.page != Page::Market && self.query == report.query;
        {
            // Keep the global report plus the three most recently used areas.
            // Replacing a query never clones the underlying distributions.
            let mut reports = self.cache.population.borrow_mut();
            reports.retain(|old| old.query != report.query);
            reports.push_front(report);
            if reports.len() > 4 {
                if let Some(index) = reports.iter().rposition(|s| s.query != "world") {
                    reports.remove(index);
                }
            }
        }
        if active || (self.page != Page::Market && self.reported_page.is_none()) { self.restore_population(); }
    }

    pub(crate) fn mark_settling(&mut self, settling: bool) -> bool {
        if self.market.settling == settling { return false; }
        self.market.settling = settling;
        if matches!(self.market.reading, Some(Err(_))) { self.frame_size.set(None); }
        true
    }

    pub(crate) fn read_failed(&mut self, reason: String) {
        let Some(read) = self.cache.pending.borrow_mut().take() else { return };
        if read.page == Page::Market {
            if self.page != Page::Market { return; }
            self.market.accept(read.revision.0, Err(std::io::Error::other(reason)));
        } else if self.page == read.page && self.query == read.query {
            self.revision = Some(read.revision);
            self.set_error(reason);
        }
        self.frame_size.set(None);
    }

    pub fn publish_read(&mut self) -> bool {
        let result = self.cache.pending.borrow().as_ref().map(|read| read.result.try_recv());
        match result {
            None | Some(Err(std::sync::mpsc::TryRecvError::Empty)) => return false,
            Some(Ok(update)) => {
                self.cache.pending.borrow_mut().take();
                update(self);
            }
            Some(Err(_)) => self.read_failed("后台读取通道中断，未收到结果".into()),
        }
        self.frame_size.set(None);
        true
    }

    // Dispatch only after the previous worker has returned ownership. A tab or
    // selection change updates the desired query, never the in-flight receiver.
    pub fn prepare_read(&mut self, world: &InitialWorld) -> Option<impl FnOnce(&InitialWorld) + Send + 'static> {
        if self.pending() { return None; }
        let page = self.page;
        let day = world.clock().current_day();
        let revision = (day, world.population().journal_revision());
        let report_due = self.market_due(world);
        let physical = self.market.section == MarketSection::Physical;
        let scoped = !self.market.section.global_only();
        let due = if page == Page::Market {
            report_due || (scoped && self.target.is_some() && matches!(self.market.reading, Some(Ok(_)))
                && self.market.area.as_ref().is_none_or(|a| physical && a.unit.is_some() && a.physical.is_none()))
        } else { self.revision != Some(revision) };
        if !due { return None; }
        let target = if page == Page::Market && scoped { self.target.clone() } else { None };
        if report_due { self.cache.trends.borrow_mut().advance(day); }
        let reuse = if page == Page::Market && !report_due { self.market.cached.clone() } else { None };
        let query = self.query.clone();
        let place_name = self.place_name.clone();
        let baseline = self.market.baseline;
        let (send, result) = std::sync::mpsc::channel::<PanelUpdate>();
        *self.cache.pending.borrow_mut() = Some(PendingRead { page, query: query.clone(), revision, result });
        let previous = self.cache.population.borrow().iter().find(|s| s.query == query).cloned();
        Some(move |world: &InitialWorld| {
            if page == Page::Market {
                let result = reuse.map_or_else(|| Self::market_read(world, baseline.as_ref()), Ok);
                let area = result.as_ref().ok().and_then(|data| target.as_ref()
                    .map(|target| MarketArea::read(world, data, target, physical)));
                let cash = result.as_ref().ok().filter(|_| report_due).map(|r|
                    market_dashboard::CashRead::capture(world, r.cash.conservation_difference));
                let _ = send.send(Box::new(move |current| {
                    if let (Some(cash), Ok(report)) = (cash, &result) {
                        current.cache.cash.set(Some(cash));
                        current.cache.trends.borrow_mut().record(report);
                        current.cache.market.replace(Some(report.clone()));
                        current.market.saved_view = None;
                    }
                    if current.page == Page::Market {
                        if current.target == target && current.query == query {
                            if let Some(area) = area {
                                let changed = current.market.area.as_ref().is_none_or(|old|
                                    old.unit != area.unit || old.center != area.center);
                                current.market.area = Some(area);
                                if changed { current.apply_market_scope(); }
                            }
                        } else if report_due && result.is_ok() {
                            current.market.area = None;
                        }
                        if report_due { current.market.accept(day, result); }
                    }
                }));
                return;
            }
            let population = world.population();
            let clock = world.clock();
            let report = match world.inspect_population_brief(&query) {
                Ok(report) => report,
                Err(error) => {
                    let reason = error.to_string();
                    let failed_query = query.clone();
                    let _ = send.send(Box::new(move |current| {
                        if current.page == page && current.query == failed_query {
                            current.revision = Some(revision);
                            current.set_error(reason);
                        }
                    }));
                    return;
                }
            };
            // Overview and changes share the same history. After a day boundary
            // refresh previously visited detail tabs in this same worker.
            let structure = page == Page::Structure || previous.as_ref().is_some_and(|p| p.structure.is_some());
            let needs = page == Page::Needs || previous.as_ref().is_some_and(|p| p.needs.is_some());
            let fresh = previous.as_ref().filter(|p| p.revision == revision);
            let prior_structure = fresh.and_then(|p| p.structure.clone());
            let prior_needs = fresh.and_then(|p| p.needs.clone());
            let read_structure = structure && prior_structure.is_none();
            let read_needs = needs && prior_needs.is_none();
            let social = (report.population_total.is_some() && (read_structure || read_needs))
                .then(|| population.social_distribution(report.account_id)).flatten();
            let usage = read_needs.then(|| world.population_household_needs_with_social(&report, social.as_ref())).flatten();
            let labour = read_structure.then(|| report.structure.as_ref().map(|groups|
                population.labor_supply(report.account_id, groups, social.as_ref()))).flatten();
            let days = if report.population_total.is_some() {
                population.recorded_population_days(report.account_id, clock, 14)
            } else { Vec::new() };
            let mut panel = Panel { page: Page::Overview, place_name, ..Default::default() };
            let market = world.macro_economy();
            panel.set_report(&report, None, None, None, market, days);
            let snapshot = PopulationSnapshot {
                query: query.clone(), revision, minute: clock.snapshot().total_minutes,
                overview: panel.overview, days: panel.days,
                structure: prior_structure.or_else(|| read_structure.then(|| Arc::new(
                    report.structure.as_ref().map(|groups|
                        Structure::from_report(groups, social.as_ref(), labour.as_ref(), market)).unwrap_or_default()))),
                needs: prior_needs.or_else(|| read_needs.then(|| Arc::new(
                    usage.as_ref().map(|rows| Needs::from_report(rows, market, Some(clock.snapshot().total_minutes)))
                        .unwrap_or_default()))),
            };
            let cash = market_dashboard::CashRead::capture(world, world.ledger().cash_difference_centimes());
            let _ = send.send(Box::new(move |current| {
                current.cache.cash.set(Some(cash));
                current.publish_population(snapshot);
            }));
        })
    }

    pub fn market_due(&self, world: &InitialWorld) -> bool {
        let day = Some(world.clock().current_day());
        self.page == Page::Market && match self.market.reading {
            Some(Ok(_)) => self.market.day != day,
            _ => self.market.attempted != day,
        }
    }

    fn market_read(world: &InitialWorld, baseline: Option<&MarketDebugCash>) -> std::io::Result<Arc<MarketReport>> {
        world.market_debug_snapshot(baseline).map(|sample| Arc::new(MarketReport::new(sample, world)))
    }

    #[cfg(test)]
    pub fn refresh_market(&mut self, world: &InitialWorld) {
        if self.page != Page::Market { return; }
        let result = Self::market_read(world, self.market.baseline.as_ref());
        self.market.accept(world.clock().current_day(), result);
        self.frame_size.set(None);
    }

    pub fn set_report(
        &mut self, report: &PopulationInspection<'_>, social: Option<&SocialDistribution<'_>>,
        needs: Option<&HouseholdNeeds>, labour: Option<&LaborSupply>, market: &MacroEconomy, days: Vec<RecordedPopulationDay>,
    ) {
        self.frame_size.set(None);
        let city_without_account = report.population_total.is_none() && report.query_id.starts_with("place:");
        self.reported_page = Some(self.page);
        let account = report.account_name.or(report.account_id).map(str::to_owned);
        let dated = report.city_reference.as_ref().or_else(|| report.archive.as_ref()?.dated_population.first());
        self.overview = Arc::new(Overview {
            name: self.place_name.clone().or_else(|| {
                (!city_without_account).then(|| report.account_name.map(str::to_owned)).flatten()
            }).unwrap_or_else(|| report.query_id.to_owned()),
            current: report.population_total,
            named: report.structure.as_ref().map(|structure| structure.named_residents),
            direct: report.direct_residents,
            children: report.child_residents,
            unlocated: report.opening.and_then(|opening| opening.research_unlocated_balance),
            dated: dated.and_then(|row| Some((row["population_value"].as_u64()?,
                row["source_date"].as_str().or(row["date"].as_str()).unwrap_or_default().into()))),
            account,
            parent: report.parent_name.or(report.parent_id).map(str::to_owned),
            relation: report.scope_relation,
        });
        if self.page == Page::Structure {
            self.structure = Arc::new(report.structure.as_ref()
                .map(|structure| Structure::from_report(structure, social, labour, market)).unwrap_or_default());
        }
        if self.page == Page::Needs {
            self.needs = Arc::new(needs.map(|needs| Needs::from_report(needs, market, None)).unwrap_or_default());
            self.class = self.class.min(self.needs.classes.len());
        }
        self.days = Arc::new(days);
        self.failed = false;
    }

    fn set_error(&mut self, reason: String) {
        self.frame_size.set(None);
        self.failed = true;
        self.population_error = Some(reason);
    }

    // Coalesce clicks while the settlement thread owns the world. The published
    // report and rendered frame stay intact until the next successful read.
    pub fn defer_query(&mut self, query: String, clear_input: bool) {
        let changed = self.query != query;
        if changed {
            self.reset_location();
            self.target = None;
            self.market.saved_view = None;
            self.market.area = None;
            self.apply_market_scope();
        }
        self.query = query;
        if changed { self.restore_population(); }
        else if !self.pending() {
            self.revision = None;
            self.failed = false;
            self.population_error = None;
            self.frame_size.set(None);
        }
        if clear_input { self.input.clear(); }
    }

    pub fn contains(&self, size: [u32; 2], point: [f64; 2]) -> bool {
        inside(bounds(size), point)
    }

    pub(crate) fn point_at(&mut self, size: [u32; 2], point: [f64; 2]) {
        let cursor = (!self.quick_open && self.contains(size, point)).then_some(point);
        if self.chart_cursor != cursor {
            self.chart_cursor = cursor;
            // These charts only need published data while the worker owns the world.
            if self.page != Page::Market || matches!(self.market.section, MarketSection::Industry | MarketSection::Credit) {
                self.frame_size.set(None);
            }
        }
    }

    pub(crate) fn invalidate_input(&self) { self.frame_size.set(None); }

    pub fn close_at(&self, size: [u32; 2], point: [f64; 2]) -> bool {
        inside(close_rect(size), point)
    }

    pub(crate) fn title_at(&self, size: [u32; 2], point: [f64; 2]) -> bool {
        let [x, y, w, _] = bounds(size);
        inside([x, y, w, 42.], point)
            && ![global_rect(size), quick_rect(size), detail_rect(size), close_rect(size)].iter().any(|&r| inside(r, point))
    }

    pub(crate) fn jump_to(&mut self, query: &str, name: Option<String>, polity: Option<usize>,
        country: Option<String>, district: Option<AdminId>) {
        self.quick_open = false;
        self.ui_press = None;
        self.target = (query != "world").then_some(MarketTarget { polity: country, district });
        self.market.saved_view = None;
        self.market.area = None;
        self.apply_market_scope();
        self.observer_polity = polity;
        self.place_name = name;
        self.input.clear();
        self.reset_location();
        self.chart_cursor = None;
        self.frame_size.set(None);
        self.query = query.to_owned();
        if self.page != Page::Market { self.restore_population(); }
    }

    pub(crate) fn show_world(&mut self) {
        self.jump_to("world", None, None, None, None);
    }

    pub fn page_at(&self, size: [u32; 2], point: [f64; 2]) -> Option<Page> {
        PAGES.iter().enumerate().find_map(|(i, &(page, _))|
            inside(page_rect(size, i), point).then_some(page))
    }

    pub fn next_page(&self) -> Page {
        let index = PAGES.iter().position(|&(page, _)| page == self.page).unwrap_or(0);
        PAGES[(index + 1) % PAGES.len()].0
    }

    pub fn reset_location(&mut self) {
        self.commit_quote_scroll();
        self.scroll = 0;
        self.max_scroll.set(0);
        self.class = 0;
    }

    pub fn click_control(&mut self, size: [u32; 2], point: [f64; 2]) {
        self.commit_quote_scroll();
        if inside(global_rect(size), point) {
            self.show_world();
            return;
        }
        if inside(detail_rect(size), point) {
            self.chart_cursor = None;
            self.details_open = !self.details_open;
            self.scroll = 0;
            self.max_scroll.set(0);
            self.frame_size.set(None);
            return;
        }
        let [x, y, w, _] = self.body(size);
        if !inside(self.body(size), point) { return; }
        if self.page != Page::Market && self.reported_page != Some(self.page) { return; }
        self.frame_size.set(None);
        match self.page {
            Page::Market => {
                let sections = self.market_sections();
                for (i, &(section, _)) in sections.iter().enumerate() {
                    if inside(section_rect(x, y, w, i, sections.len()), point) {
                        self.chart_cursor = None;
                        self.market.section = section;
                        self.scroll = 0;
                        return;
                    }
                }
                if self.target.is_none() || self.market.area.as_ref().is_some_and(|a|
                    a.unit.is_some() && (self.market.section != MarketSection::Physical || a.physical.is_some())) {
                    let section = self.market.section;
                    self.click_quotes(self.body(size), point);
                    // A column on the old page may coincide with an unrelated quote row.
                    if section != self.market.section { self.chart_cursor = None; }
                }
            }
            Page::Structure => {
                if let Some(index) = (0..DIMENSIONS.len()).find(|&i| inside(dimension_rect(x, y, w, i), point)) {
                    self.dimension = index;
                    self.scroll = 0;
                }
            }
            Page::Needs => self.click_needs(self.body(size), point),
            Page::Changes if inside(population_chart::mobility_button(self.body(size)), point) => {
                self.mobility_open = !self.mobility_open;
                self.scroll = 0;
            }
            _ => {}
        }
    }

    pub(crate) fn scroll_by(&mut self, step: isize) {
        if self.quick_open { return; }
        self.commit_quote_scroll();
        self.scroll = self.scroll.min(self.max_scroll.get()).saturating_add_signed(step).min(self.max_scroll.get());
        self.frame_size.set(None);
    }

    pub(crate) fn status(&self) -> Value {
        serde_json::json!({
            "query": self.query, "input": self.input, "scroll": self.scroll,
            "published_query": self.published_scope.as_ref().map(|(scope,_)| scope),
            "scope_relation": self.overview.relation, "page": format!("{:?}", self.page),
            "population_total": self.overview.current, "dimension": DIMENSIONS[self.dimension].0,
            "class_selection": self.class, "recorded_days": self.days.len(),
        })
    }

    fn body(&self, size: [u32; 2]) -> [f32; 4] {
        let [x, y, w, h] = bounds(size);
        let top = TOP + self.market.notice_height.get();
        [x + 12., y + top, w - 24., (h - top - FOOTER).max(0.)]
    }

    pub(crate) fn draw_placed(&self, size: [u32; 2], skin: &Skin, hud: &crate::formal_ui::Hud,
        background: &mut Mesh, text: &mut Mesh, world: Option<&InitialWorld>) {
        let [_, _, w, h] = bounds(size);
        if w < 240. || h < 150. { return; }
        let (fill_start, text_start) = (background.vertices.len(), text.vertices.len());
        self.draw(size, skin, background, text, world);
        // Move only the copy appended to the HUD. The cached report stays in
        // panel coordinates, even while a worker owns the live world.
        let offset = placement(hud, size).offset;
        crate::ui::floating::shift(&mut background.vertices[fill_start..], offset);
        crate::ui::floating::shift(&mut text.vertices[text_start..], offset);
    }

    pub fn draw(&self, size: [u32; 2], skin: &Skin, background: &mut Mesh, text: &mut Mesh,
        world: Option<&InitialWorld>) {
        // Only retain this panel's two layers. Never borrow the worker's world
        // or cache the map, clock, other HUD layers or the global market matrix.
        let mut frame = self.frame.borrow_mut();
        if self.page == Page::Market && world.is_some() || self.frame_size.get() != Some(size) {
            frame.update(|fill, text| self.draw_live(size, skin, fill, text, world));
            self.frame_size.set(Some(size));
        }
        let text_start = text.vertices.len();
        frame.append(background, text);
        if bounds(size)[2] >= 240. && bounds(size)[3] >= 150. {
            let mut ui = Surface { skin, fill: background, text, market: self.page == Page::Market };
            self.draw_balance(&mut ui, balance_rect(size), world);
            // Keep this outside the cached frame so waiting never evicts the
            // last complete chart, even when quotes need the worker's world.
            let (mut area, _) = scope_rect(size, self.reported_page == Some(Page::Overview));
            if area[1] > bounds(size)[1] + TOP {
                area[1] += self.market.notice_height.get();
            }
            // The clock owns daily progress. A daily re-read of the same
            // report must not replace the scope label with a transient message.
            if self.page != Page::Market {
                let title = match self.overview.name.as_str() {
                    "world" => skin.choose("全球", "World"),
                    "unmapped" | "" => skin.choose("未选地区", "No area selected"),
                    name => name,
                };
                let prior = self.published_scope.as_ref().filter(|(query, _)| {
                    self.failed || query != &self.query
                        || self.reported_page != Some(self.page) || self.revision.is_none()
                });
                if let Some((_, minute)) = prior {
                    let last = ui.word(("上次", "Last"));
                    ui.market_note(&format!("{last} {title} · {}", sample_time(*minute)), area, palette().muted);
                } else if self.reported_page.is_some() && self.overview.relation != "world"
                    && !matches!(self.overview.name.as_str(), "world" | "全球" | "World") {
                    if self.overview.relation == "containing_population_account" {
                        let id = self.overview.account.as_deref().unwrap_or_default();
                        let account = wwo_map_lab::display_names::name_ref(id, skin.english()).unwrap_or(id);
                        let scope = format!("{} {}  ·  {} {}", skin.choose("统计范围", "Scope"), account,
                            skin.choose("地图选区", "Map selection"), title);
                        ui.market_note(&scope, area, palette().ivory);
                    } else { ui.market_note(title, area, palette().ivory); }
                }
            }
            self.draw_quick(&mut ui,size,text_start);
        }
    }

    fn draw_live(&self, size: [u32; 2], skin: &Skin, background: &mut Mesh, text: &mut Mesh,
        world: Option<&InitialWorld>) {
        let [x, y, w, h] = bounds(size);
        if w < 240. || h < 150. { return; }
        self.max_scroll.set(0);
        let mut ui = Surface { skin, fill: background, text, market: self.page == Page::Market };
        crate::skin1900::panel(ui.fill, [x, y, w, h]);
        crate::skin1900::rule(ui.fill, x + 12., y + h - FOOTER, w - 24.);
        let heading = ui.word(("世界运行总控台", "World dashboard"));
        let global = global_rect(size);
        let heading_w = global[0] - x - 18.;
        if heading_w > 0. {
            ui.market_note(heading, [x + 13., y + 11., heading_w, 19.], palette().gold);
        }
        ui.button(("全球", "Global"), global, false);
        crate::skin1900::close(ui.fill, close_rect(size), true);
        ui.button(if self.details_open { ("收起明细", "Hide details") } else { ("展开明细", "Details") },
            detail_rect(size), self.details_open);
        for (index, &(page, label)) in PAGES.iter().enumerate() {
            ui.button(label, page_rect(size, index), page == self.page);
        }
        self.market.notice_height.set(0.);
        if self.page == Page::Market && !self.market.settling && !self.pending() {
            if let Some(Err(error)) = &self.market.reading {
                let report = wwo_map_lab::diagnostics::DiagnosticReport::from_error("market.snapshot", error);
                let cause = report.diagnostics.first().map(|entry| entry.cause.clone())
                    .unwrap_or_else(|| error.to_string());
                let action = ui.word(("市场读取失败 · Enter 重试", "Market read failed · Enter to retry"));
                let lines = skin.wrapped_lines_raw(&format!("{action} · {cause}"), 0, w - 36., 1.);
                let visible = lines.len().min(((h - TOP - FOOTER) / 22.).max(1.) as usize);
                for (i, line) in lines.iter().take(visible).enumerate() {
                    skin.text_raw(ui.text, line, 0, [x + 16., y + TOP + i as f32 * 22.], w - 32., palette().danger);
                }
                self.market.notice_height.set(visible as f32 * 22. + 5.);
            }
        }
        if self.page != Page::Market {
            if scope_rect(size, self.reported_page == Some(Page::Overview)).1 && self.reported_page.is_some() {
                self.market.notice_height.set(25.);
            }
            let target = self.place_name.as_deref().unwrap_or_else(|| match self.query.as_str() {
                "world" => skin.choose("全球", "World"),
                name => name,
            });
            let other_scope = self.published_scope.as_ref().is_some_and(|(scope, _)| scope != &self.query);
            let overview_only = self.reported_page.is_some() && self.reported_page != Some(self.page);
            let mut message = if let Some(error) = &self.population_error {
                let retry = ui.word(("读取失败 · Enter 重试", "Read failed · Enter to retry"));
                format!("{target} · {retry} · {error}")
            } else if other_scope || overview_only || self.reported_page.is_none() {
                let updating = ui.word(("等待更新", "Pending"));
                format!("{target} · {updating}")
            } else { String::new() };
            if overview_only { message.push_str(ui.word((" · 显示上次人口概况", " · Showing last overview"))); }
            if !message.is_empty() {
                let ink = if self.failed { palette().danger } else { palette().muted };
                let reserved = self.market.notice_height.get();
                ui.market_note(&message, [x + 12., y + TOP + reserved, w - 24., 20.], ink);
                self.market.notice_height.set(reserved + 25.);
            }
        }
        if self.page == Page::Market || self.reported_page.is_some() {
            let body = self.body(size);
            let visible = if self.page == Page::Market { Page::Market }
                else { self.reported_page.unwrap_or(Page::Overview) };
            match visible {
                Page::Overview => self.draw_overview(&mut ui, body),
                Page::Structure => self.draw_structure(&mut ui, body),
                Page::Needs => self.draw_needs(&mut ui, body),
                Page::Changes => self.draw_changes(&mut ui, body),
                Page::Market => self.draw_market(&mut ui, body, world),
            }
        }
        let footer = [x + 12., y + h - FOOTER + 3., w - 24., 20.];
        if self.page == Page::Market && self.market.section == MarketSection::Goods
            && market_chart::compact_quotes(self.body(size)) {
            let hint = if self.market.chart.single_or_empty() {
                ("F6 / F7 开关 · 放大窗口对比价格 · 涨跌幅对比目录基价 · Enter 刷新",
                 "F6 / F7 toggle · Enlarge to compare prices · Move vs base · Enter refresh")
            } else {
                ("F6 / F7 开关 · 放大窗口查看量价图 · 涨跌幅对比目录基价 · Enter 刷新",
                 "F6 / F7 toggle · Enlarge for chart · Move vs base · Enter refresh")
            };
            ui.market_note(ui.word(hint), footer, palette().muted);
        } else if self.page == Page::Market && self.market.section == MarketSection::Goods
            && self.market.chart.single_or_empty() {
            ui.market_note(ui.word(("F6 / F7 开关  ·  点表头排序  ·  涨跌幅对比目录基价  ·  成交量与成交额按日结记录  ·  Enter 刷新",
                "F6 / F7 toggle  ·  Sort by header  ·  Move vs base  ·  Volume and turnover from settlements  ·  Enter refresh")),
                footer, palette().muted);
        } else if self.page == Page::Market && self.market.section == MarketSection::Goods {
            ui.market_note(ui.word(("世界运行总控台  ·  F6 / F7 开关  ·  点表头排序  ·  涨跌幅对比目录基价  ·  缺口 = 未成交量 / 有资金需求  ·  点图看量价  ·  Enter 刷新",
                "World dashboard  ·  F6 / F7 toggle  ·  Sort by header  ·  Move vs base  ·  Gap = unfilled / funded  ·  Click chart to inspect  ·  Enter refresh")),
                footer, palette().muted);
        } else if self.page == Page::Market {
            ui.market_note(ui.word(("世界运行总控台  ·  F6 / F7 开关  ·  每日刷新  ·  Enter 刷新",
                "World dashboard  ·  F6 / F7 toggle  ·  Daily update  ·  Enter refresh")), footer, palette().muted);
        } else if self.input.is_empty() {
            ui.market_note(ui.word(("世界运行总控台  ·  F6 / F7 开关  ·  左击选地区  ·  右击选国家  ·  左击海洋返回全球",
                "World dashboard  ·  F6 / F7 toggle  ·  Select an area  ·  Right-click a country  ·  Click ocean for global")), footer, palette().muted);
        } else {
            ui.text(&self.input, footer, palette().gold);
        }
    }

    fn market_rows<'a>(&'a self, world: &'a InitialWorld, local: bool)
        -> (usize, Box<dyn Iterator<Item = MarketRow<'a>> + 'a>) {
        let rows = observer_rows(world, local);
        let Some(area) = &self.market.area else { return (rows.len(), Box::new(rows)); };
        let count = if local { area.locals.len() } else { usize::from(area.unit.is_some()) };
        let rows = rows.filter(move |(id, unit, _)| area.unit.as_deref() == Some(*unit)
            && (!local || area.center.as_deref().is_none_or(|key| key == *id)));
        (count, Box::new(rows))
    }

    fn draw_market(&self, ui: &mut Surface<'_>, [x, y, w, h]: [f32; 4], world: Option<&InitialWorld>) {
        self.max_scroll.set(0);
        if h < 55. { return; }
        let sections = self.market_sections();
        for (i, &(section, label)) in sections.iter().enumerate() {
            let label = match section {
                MarketSection::Credit if self.observer => ("信贷", "Credit"),
                MarketSection::Industry if self.observer => ("工业", "Industry"),
                MarketSection::Goods if self.observer => ("商品", "Goods"),
                MarketSection::Cash if self.observer => ("账户池", "Cash"),
                _ => label,
            };
            let subpage = self.market.section == MarketSection::Ranking
                || !self.observer && matches!(self.market.section, MarketSection::Domestic | MarketSection::Local);
            ui.market_section(label, section_rect(x, y, w, i, sections.len()),
                section == self.market.section || (section == MarketSection::Goods && subpage));
        }
        let selected = self.target.as_ref().map(|_| self.place_name.as_deref().unwrap_or(&self.query));
        let Some(data) = self.market.report() else {
            if self.market.settling || self.pending() || self.market.reading.is_none() {
                let loading = ui.word(("正在读取市场资料", "Loading markets"));
                let message = selected.map_or_else(|| loading.to_owned(), |name| format!("{name} · {loading}"));
                ui.market_note(&message, [x, y + 31., w, 20.], palette().muted);
            }
            return;
        };
        let global_only = self.market.section.global_only();
        let mut ready = true;
        let (summary, scope) = if let Some(name) = selected {
            let label = match &self.market.area {
                _ if global_only => ("统计范围 全球", "Global figures"),
                Some(a) if a.unit.is_none() => { ready = false; ("暂无对应市场", "No corresponding market") }
                Some(a) if self.market.section == MarketSection::Physical && a.physical.is_none() => {
                    ready = false;
                    ("等待更新", "Pending")
                }
                Some(a) if self.market.section == MarketSection::Local && a.locals.is_empty() => {
                    ready = false;
                    ("暂无本地市场", "No local market")
                }
                Some(_) if self.market.section == MarketSection::Domestic => ("所属国内市场", "Domestic market"),
                Some(_) if self.market.section == MarketSection::Goods => self.market.chart.level(),
                Some(a) if a.center.is_some() => ("所属本地市场", "Local market"),
                Some(_) if self.market.section == MarketSection::Local => ("境内本地市场", "Local markets"),
                Some(_) => ("所属国内市场", "Domestic market"),
                None => { ready = false; ("等待更新", "Pending") }
            };
            let summary = if global_only {
                format!("{}  ·  {} {name}", ui.word(label), ui.word(("地图选点", "Map selection")))
            } else {
                format!("{name}  ·  {}", ui.word(label))
            };
            (summary, sample_time(data.cash.minute))
        } else {
            let operations=if data.day==0 {ui.word(("工业尚未日结","Industry awaiting first close")).to_owned()}
                else if data.industry.operating+data.industry.stopped==0 { ui.word(("暂无工厂日记录","No plant reports")).to_owned() }
                else {format!("{} {}  ·  {} {}",ui.word(("开工","Active")), data.industry.operating,
                            ui.word(("停工","Stopped")), data.industry.stopped)};
            (format!("{} {}  ·  {operations}", ui.word(("商品目录","Catalogue")), data.global.len()),
                format!("{} {}  ·  {}", data.markets, ui.word(("国内市场", "domestic")), sample_time(data.cash.minute)))
        };
        ui.fill.rect(x, y + 30., w, 26., palette().shade);
        let split = if selected.is_some() { w * 0.7 } else { w * 0.52 };
        ui.market_note(&summary, [x + 5., y + 34., split - 10., 20.], palette().gold);
        ui.right(&scope, [x + split, y + 34., w - split - 7., 20.], palette().muted);
        if h < 81. || !ready { return; }
        let note = [x + 3., y + 60., w - 6., 20.];
        let table = [x, y + 83., w, (h - 83.).max(0.)];
        let skin = ui.skin;
        if !self.details_open && !matches!(self.market.section,MarketSection::Goods) {
            self.draw_market_dashboard(ui, [x,y,w,h], data, world);
            return;
        }
        match self.market.section {
            MarketSection::Physical | MarketSection::Freight => {
                self.draw_market_dashboard(ui, [x,y,w,h], data, world);
            }
            MarketSection::Domestic | MarketSection::Local | MarketSection::Goods if world.is_none() => {
                ui.label(("正在更新行情", "Updating quotes"), note, palette().muted);
            }
            MarketSection::Domestic | MarketSection::Local => {
                let Some(world) = world else { return; };
                let Some(good) = self.market.products.get(self.market.product) else { return; };
                let local = self.market.section == MarketSection::Local;
                // Borrow only the current product on visible rows. No ledger scan
                // and no per-frame copy of the 230 x catalogue market matrix.
                let (count, markets) = self.market_rows(world, local);
                let (label, _, unit) = world.macro_economy().commodity_info(good).unwrap_or((good, "", ""));
                let item = market_name(good, label, skin.english());
                let area = if local { ("本地市场", "Local") } else { ("政体", "Polities") };
                let caption = format!("{} {count}  ·  {item} ({unit})  ·  {}/{}  ·  {}",
                    ui.word(area), self.market.product + 1, self.market.products.len(),
                    ui.word(("点选市场查看行情", "Select a market for quotes")));
                let [back, next] = product_arrows(x, y, w);
                ui.button(("<", "<"), back, false);
                ui.button((">", ">"), next, false);
                ui.center(&caption, [x + 36., y + 60., w - 72., 20.], palette().gold);
                let rows = markets.enumerate().map(|(index, (center, polity, goods))| {
                    let original = world.sources().polities().get(polity).map_or(polity, |p| p.name_zh.as_str());
                    let country = wwo_map_lab::display_names::entity_or("political_units", polity, original, skin.english());
                    let name = if local {
                        let place = center.strip_prefix("market:center:").map(|id| world.place_display_name(id, skin.english()))
                            .unwrap_or_else(|| skin.choose("本区", "Core"));
                        format!("{place} / {country}")
                    } else { country };
                    let name = format!("{} {name}", index + 1);
                    match goods.get(good) {
                        Some(q) => vec![name, wwo_map_lab::display_currency::currency(polity).localized(q.price_centimes, skin.english()), market_chart::price(q.inventory),
                            market_chart::price(q.produced), market_chart::price(q.demanded)],
                        None => vec![name, "—".into(), "—".into(), "—".into(), "—".into()],
                    }
                });
                self.table(ui, table, &[area, ("本币报价", "Price"), ("库存", "Stock"), ("产量", "Output"), ("需求", "Demand")],
                    &[0.32, 0.20, 0.16, 0.16, 0.16], count, rows);
            }
            MarketSection::Cash => {
                let origin = ui.word(("全球法郎合计 · 净变化基准", "World francs · Net change since"));
                ui.text(&format!("{origin}  {}", sample_time(data.baseline_minute)), note, palette().muted);
                let labels = [
                    ("居民", "Residents"), ("私营企业", "Private firms"), ("银行与信贷（净）", "Banks & credit (net)"),
                    ("国库及公企", "Treasury & public firms"), ("生产者清算", "Producer clearing"),
                    ("贸易与承运", "Trade & carriers"), ("合计", "Total"),
                ];
                let values = cash_values(data.cash.pools);
                let changes = data.net_change.map(cash_values);
                let rows = labels.iter().enumerate().map(|(i, &(zh, en))| vec![
                    skin.choose(zh, en).into(), cash_number(values[i], false),
                    changes.map_or_else(|| "—".into(), |delta| cash_number(delta[i], true)),
                ]);
                self.table(ui, table, &[("账户池", "Pool"), ("合计（法郎）", "Total (Fr)"), ("净变化（法郎）", "Change (Fr)")],
                    &[0.32, 0.35, 0.33], labels.len(), rows);
            }
            MarketSection::Industry => {
                let industry = &data.industry;
                let total = industry.operating + industry.stopped;
                if total==0 {
                    self.max_scroll.set(0);
                    let reason=if data.day==0 {("首日未结算 · 尚无开工率与停工原因","Awaiting the first daily close for operating and stoppage reports")}
                        else {("本期暂无工业批次或停工记录","No production or stoppage reports for this period")};
                    ui.market_note(ui.word(reason),note,palette().gold);
                    return;
                }
                let rate = industrial_share(industry.operating, total);
                let rate = format!("{} {rate}",ui.word(("全球开工率", "Global operating rate")));
                let summary = format!("{rate}   ·   {} {} / {total}   ·   {} {}",
                    ui.word(("开工", "Running")), industry.operating,ui.word(("停工", "Stopped")), industry.stopped);
                let peak=data.stops.iter().map(|r|r.1).max().unwrap_or(0);
                if industry.stopped==0 {
                    ui.market_note(&summary,note,palette().gold);
                } else {
                    let [left,top,width,height]=note;
                    let mut lead=ui.word(("停工原因缺测","Stop reasons unavailable")).to_owned();
                    if peak>0 {
                        let reasons=data.stops.iter().filter(|r|r.1==peak)
                            .map(|r|ui.word(r.0)).collect::<Vec<_>>();
                        let share=industrial_share(peak,industry.stopped);
                        let amount=format!("{peak} / {} · {share}",industry.stopped);
                        if reasons.len()==1 {
                            lead=format!("{} · {} {amount}",ui.word(("停工最多","Top stop")),reasons[0]);
                        } else {
                            let tie=ui.word(("并列最高","Joint top"));
                            let each=ui.word(("各","each"));
                            lead=format!("{tie} · {} · {each} {amount}",reasons.join(" / "));
                            if skin.width(&lead,0)+skin.width(&rate,0)+24.>width {
                                lead=format!("{tie} {} · {each} {amount}",reasons.len());
                            }
                        }
                    }
                    let needed=skin.width(&lead,0)+6.;
                    let text=if skin.width(&summary,0)+needed+18.<=width {&summary} else {&rate};
                    let span=(skin.width(text,0)+6.).min(width*0.56);
                    ui.market_note(text,[left,top,span,height],palette().gold);
                    ui.fitted_right(&lead,[left+span+10.,top,width-span-10.,height],palette().gold);
                }
                self.stop_reasons(ui, table, &data.stops, industry.stopped);
            }
            MarketSection::Goods => {
                if let Some(world) = world { self.draw_quotes(ui, [x, y, w, h], world, data); }
            }
            MarketSection::Ranking => {
                ui.market_note(ui.word(("涨跌各前 3（对比目录基价） · 缺口前 10（未成交量 / 有资金需求）",
                    "Top 3 up/down vs base · Top 10 gaps by % of funded demand unfilled")), note, palette().muted);
                let goods = self.market.area.as_ref().map_or(&data.goods, |a| &a.goods);
                let rows = goods.iter().map(|good| vec![
                    format!("{}  {}", skin.choose(good.group.0, good.group.1), good.name),
                    good.price.clone(), good.change.clone(), good.days.clone(), good.gap.clone(),
                ]);
                let headers = [("商品", "Good"), ("现价/法郎", "Price (Fr)"), ("涨跌", "Change"),
                    ("库存天数", "Days left"), ("未成交", "Unfilled")];
                self.table(ui, table, &headers, &[0.31, 0.19, 0.17, 0.17, 0.16], goods.len(), rows);
            }
            MarketSection::Credit => {
                let credit = &data.credit;
                credit.draw_summary(ui, note);
                let rows = credit.rows.iter().map(|(label, value)| vec![
                    skin.choose(label.0, label.1).into(), value.clone(),
                ]);
                self.table(ui, table, &[("按行加减", "Apply the signs shown"), ("金额（法郎）", "Amount (Fr)")],
                    &[0.64, 0.36], credit.rows.len(), rows);
            }
        }
    }

    fn draw_overview(&self, ui: &mut Surface<'_>, [x, y, w, h]: [f32; 4]) {
        self.max_scroll.set(0);
        let data = &self.overview;
        let present = data.current.is_some();
        let local_label = if data.relation == "world" { ("全球总人口", "World population") }
            else if data.relation == "containing_population_account" { ("上级统计账户总人口", "Parent account population") }
            else { ("当地总人口", "Local population") };
        ui.fill.rect(x, y, w, 68., palette().shade);
        let heading = [x + 11., y + 7., if w >= 566. { w * 0.5 - 17. } else { w - 22. }, 17.];
        if let Some(id) = data.account.as_deref().filter(|_| data.relation == "containing_population_account") {
            let account = wwo_map_lab::display_names::name_ref(id, ui.skin.english()).unwrap_or(id);
            ui.market_note(&format!("{account} · {}", ui.word(local_label)), heading, palette().muted);
        } else {
            ui.label(local_label, heading, palette().muted);
        }
        ui.text(&data.current.map(number).unwrap_or_else(|| ui.word(("未知", "Unknown")).into()),
            [x + 11., y + 28., w - 22., 22.], palette().ivory);
        if !present {
            let mut top = y + 80.;
            if let Some((population, date)) = &data.dated {
                ui.pair(("历史人口", "Historical population"), &number(*population), [x, top, w, 24.]);
                top += 25.;
                ui.pair(("统计日期", "Census date"), date, [x, top, w, 24.]);
                top += 25.;
            }
            if let Some(account) = &data.account {
                ui.label(("所属统计账户", "Containing statistical account"), [x + 4., top, w - 8., 19.], palette().muted);
                ui.text(account, [x + 4., top + 22., w - 8., 20.], palette().ivory);
            }
            return;
        }
        if !self.details_open && !self.days.is_empty() {
            population_chart::draw_trends(ui, [x,y+74.,w,(h-74.).max(0.)], &self.days, self.chart_cursor);
            return;
        }
        let half = w / 2.;
        let rows = [
            (("具名人口", "Named"), data.named),
            (("未具名人口", "Unnamed"), data.current.zip(data.named).map(|(total, named)| total - named)),
            (("直属人口", "Direct residents"), data.direct),
            (("下级地区", "Child accounts"), data.children),
            (("未定位余额", "Unlocated balance"), data.unlocated),
        ];
        for (i, (label, count)) in rows.into_iter().enumerate() {
            let left = x + (i % 2) as f32 * half;
            let top = y + 80. + (i / 2) as f32 * 62.;
            if top + 54. > y + h { break; }
            let width = if i + 1 == rows.len() { w } else { half - 5. };
            ui.fill.rect(left, top, width, 54., palette().shade);
            ui.label(label, [left + 9., top + 5., width - 16., 16.], palette().muted);
            ui.text(&option_number(count), [left + 9., top + 24., width - 16., 19.], palette().ivory);
        }
        if y + 305. <= y + h {
            if let Some(parent) = &data.parent {
                let name = if parent == "world" { ui.word(("世界", "World")) } else { parent.as_str() };
                ui.pair(("上级账户", "Parent account"), name, [x, y + 271., w, 24.]);
            }
        }
    }


    fn stop_reasons(&self, ui: &mut Surface<'_>, [x,y,w,h]: [f32;4], rows: &[(Words,usize)], stopped: usize) {
        let theme=palette();
        let header=ROW_H;
        let step=((h-header)/rows.len().max(1) as f32).floor().clamp(22.,45.);
        let visible=((h-header)/step).max(0.) as usize;
        let limit=rows.len().saturating_sub(visible);
        self.max_scroll.set(limit);
        if h<header {return;}
        let first=self.scroll.min(limit);
        let width=if limit>0 {w-7.} else {w};
        let reason=(width*0.32).min(230.);
        let count=(width*0.17).min(98.);
        let percent=(width*0.25).min(120.);
        let start=x+reason+count+13.;
        let span=(width-reason-count-percent-16.).max(0.);
        ui.fill.rect(x,y,width,header-1.,theme.raised);
        ui.market_note(ui.word(("停工原因","Stop reason")),[x+7.,y+3.,reason-11.,20.],theme.muted);
        ui.fitted_right(ui.word(("工厂数","Plants")),[x+reason,y+3.,count-4.,20.],theme.muted);
        ui.fitted_right(ui.word(("占停工","Of stops")),[x+width-percent,y+3.,percent-6.,20.],theme.muted);
        if stopped>0 && span>=86. {
            ui.market_note("0%",[start-2.,y+3.,span*0.4,20.],theme.muted);
            ui.fitted_right("100%",[start+span*0.5,y+3.,span*0.5,20.],theme.muted);
        }
        // Use the full report for both the denominator and the highlight, even when scrolled.
        let peak=rows.iter().map(|r|r.1).max().unwrap_or(0);
        for (i,&(label,n)) in rows.iter().skip(first).take(visible).enumerate() {
            let top=y+header+i as f32*step;
            let mid=top+step*0.5;
            let lead=stopped>0 && n>0 && n==peak;
            let ink=if lead {theme.gold} else if n==0 {theme.muted} else {theme.ivory};
            ui.fill.rect(x,top,width,step-1.,theme.shade);
            if lead {ui.fill.rect(x,top,3.,step-1.,theme.gold);}
            ui.market_note(ui.word(label),[x+7.,mid-10.,reason-11.,20.],ink);
            ui.fitted_right(&number(n as u64),[x+reason,mid-10.,count-4.,20.],ink);
            if stopped>0 && span>0. {
                let thick=(step*0.28).clamp(6.,11.);
                ui.fill.rect(start,mid-thick*0.5,span,thick,theme.raised);
                if n>0 {
                    let length=span*(n as f64/stopped as f64) as f32;
                    ui.fill.rect(start,mid-thick*0.5,length,thick,if lead {theme.gold} else {theme.muted});
                }
            }
            ui.fitted_right(&industrial_share(n,stopped),[x+width-percent,mid-10.,percent-6.,20.],ink);
        }
        if limit>0 && visible>0 {
            let track=visible as f32*step;
            let thumb=(track*visible as f32/rows.len() as f32).max(13.);
            ui.fill.rect(x+w-4.,y+header,3.,track,theme.line);
            ui.fill.rect(x+w-4.,y+header+(track-thumb)*first as f32/limit as f32,3.,thumb,theme.gold);
        }
    }

    fn table<const N: usize>(
        &self, ui: &mut Surface<'_>, [x, y, w, h]: [f32; 4],
        headers: &[Words; N], widths: &[f32; N], len: usize, rows: impl Iterator<Item = Vec<String>>,
    ) {
        let credit = ui.market && self.market.section == MarketSection::Credit;
        let step = if credit { (h / (len + 1) as f32).floor().clamp(22., ROW_H) } else { ROW_H };
        let visible = ((h - step) / step).floor().max(0.) as usize;
        let limit = len.saturating_sub(visible);
        self.max_scroll.set(limit);
        if h < step { return; }
        let row_w = if limit > 0 { w - 7. } else { w };
        let header = headers.map(|label| ui.word(label).to_owned());
        ui.table_row(&header, widths, [x, y, row_w, step], true, credit);
        let first = self.scroll.min(limit);
        for (i, cells) in rows.skip(first).take(visible).enumerate() {
            ui.table_row(&cells, widths, [x, y + (i + 1) as f32 * step, row_w, step], false, credit);
        }
        if limit > 0 && visible > 0 {
            let track = visible as f32 * step;
            let thumb = (track * visible as f32 / len as f32).max(13.);
            ui.fill.rect(x + w - 4., y + step, 3., track, palette().line);
            ui.fill.rect(x + w - 4., y + step + (track - thumb) * first as f32 / limit as f32, 3., thumb, palette().gold);
        }
    }
}

fn hide_behind(vertices: &mut [crate::compact::Vertex], [left,top,width,height]: [f32;4]) {
    for glyph in vertices.chunks_exact_mut(4) {
        if glyph.iter().all(|v| v.position[0] < left) || glyph.iter().all(|v| v.position[0] > left + width)
            || glyph.iter().all(|v| v.position[1] < top) || glyph.iter().all(|v| v.position[1] > top + height) {
            continue;
        }
        for v in glyph { v.color[3] = 0; }
    }
}

// Keep the row under the pointer readable. Prefer the side away from the selection.
fn row_tooltip(ui: &mut Surface<'_>, [x,y,w,h]: [f32;4], top: f32, height: f32,
    selected: Option<f32>, anchor: [f64;2], lines: &[String]) {
    let need = 23. * lines.len() as f32 + 10.;
    let above = [x,y,w,top-y-3.];
    let below = [x,top+height+3.,w,y+h-top-height-3.];
    let prefer_above = selected.filter(|&at| at >= y && at < y+h && at != top)
        .map_or(above[3] >= below[3], |at| at > top);
    let (first, second) = if prefer_above { (above,below) } else { (below,above) };
    let card = if first[3] >= need { first } else if second[3] >= need { second }
        else if above[3].max(below[3]) < 50. { [x,y,w,h] }
        else if above[3] >= below[3] { above } else { below };
    tooltip(ui,card,anchor,lines);
}

fn tooltip(ui: &mut Surface<'_>, [x, y, w, h]: [f32; 4], anchor: [f64; 2], lines: &[String]) {
    if w < 40. || h < 26. || lines.is_empty() { return; }
    let width = (lines.iter().map(|s| ui.skin.width(s, 0)).fold(80_f32, f32::max) + 26.).min(w);
    let line = 23_f32.min((h - 10.) / lines.len() as f32);
    let height = (line * lines.len() as f32 + 10.).min(h);
    let [px, py] = anchor.map(|v| v as f32);
    let left = if px + width + 13. < x + w { px + 13. } else { px - width - 13. };
    let left = left.clamp(x, x + (w - width));
    let top = (py - height * 0.5).clamp(y, y + (h - height));
    // The HUD paints all glyphs after all fills. Cull only glyphs behind
    // this callout in the panel's private text layer.
    hide_behind(&mut ui.text.vertices,[left,top,width,height]);
    let theme = palette();
    ui.fill.rect(left, top, width, height, theme.gold);
    ui.fill.rect(left + 1., top + 1., width - 2., height - 2., theme.shade);
    for (i, text) in lines.iter().enumerate() {
        let scale = ((width - 21.) / ui.skin.width(text, 0).max(1.)).min(line / 22.).min(1.);
        ui.skin.text_scaled(ui.text, text, 0,
            [left + 10., top + 5. + i as f32 * line, width - 20.],
            if i == 0 { theme.gold } else { theme.ivory }, scale, false);
    }
}

struct Surface<'a> {
    skin: &'a Skin,
    fill: &'a mut Mesh,
    text: &'a mut Mesh,
    market: bool,
}

impl Surface<'_> {
    fn word(&self, label: Words) -> &'static str { self.skin.choose(label.0, label.1) }

    fn text(&mut self, text: &str, [x, y, w, _]: [f32; 4], color: Color) {
        if w > 0. { self.skin.text(self.text, text, 0, [x + 2., y], w - 2., color); }
    }

    fn label(&mut self, label: Words, area: [f32; 4], color: Color) {
        self.text(self.word(label), area, color);
    }

    fn market_note(&mut self, text: &str, [x, y, w, _]: [f32; 4], color: Color) {
        let scale = ((w - 3.) / self.skin.width(text, 0).max(1.)).clamp(0., 1.);
        self.skin.text_scaled(self.text, text, 0, [x + 2., y + 8. * (1. - scale), w - 2.], color, scale, false);
    }

    fn right(&mut self, value: &str, [x, y, w, h]: [f32; 4], color: Color) {
        let offset = (w - self.skin.width(value, 0)).max(0.);
        self.text(value, [x + offset, y, w - offset + 2., h], color);
    }

    fn center(&mut self, value: &str, [x, y, w, h]: [f32; 4], color: Color) {
        let offset = ((w - self.skin.width(value, 0)) / 2.).max(0.);
        self.text(value, [x + offset, y, w - offset, h], color);
    }

    fn button(&mut self, label: Words, [x, y, w, h]: [f32; 4], active: bool) {
        self.button_text(self.word(label), [x, y, w, h], active);
    }

    fn button_text(&mut self, label: &str, area: [f32; 4], active: bool) {
        crate::skin1900::button(self.fill, area, active, true);
        self.skin.tab_label(self.text, label, area, if active { palette().gold } else { palette().ivory });
    }

    fn market_section(&mut self, label: Words, area @ [x, y, w, h]: [f32; 4], active: bool) {
        let p = palette();
        self.fill.rect(x, y, w, h, if active { p.raised } else { p.shade });
        self.fill.rect(x, y+h-2., w, 1., p.line);
        if active {
            match p.style {
                crate::skin1900::Style::Staff => self.fill.rect(x+2., y+3., 3., h-6., p.gold),
                crate::skin1900::Style::Walnut => {
                    let cy = y + h * 0.5;
                    self.fill.shape(&[[x+6.,cy-4.],[x+9.,cy],[x+6.,cy+4.],[x+3.,cy]],p.gold);
                }
                crate::skin1900::Style::Enamel => self.fill.rect(x+w*0.2, y+h-3., w*0.6, 2., p.gold),
            }
        }
        let text = self.word(label);
        self.skin.tab_label(self.text, text, area, if active { p.gold } else { p.muted });
    }

    fn pair(&mut self, label: Words, value: &str, [x, y, w, h]: [f32; 4]) {
        self.label(label, [x + 4., y, w * 0.45, h], palette().muted);
        self.right(value, [x + w * 0.45, y, w * 0.55 - 5., h], palette().ivory);
    }

    fn fitted_right(&mut self, value: &str, [x, y, w, _]: [f32; 4], color: Color) {
        let scale = ((w - 1.) / self.skin.width(value, 0).max(1.)).clamp(0., 1.);
        self.skin.text_scaled(self.text, value, 0, [x + w, y + 8. * (1. - scale), w], color, scale, true);
    }

    fn row(&mut self, cells: &[String], widths: &[f32], area: [f32; 4], header: bool) {
        self.table_row(cells, widths, area, header, false);
    }

    fn table_row(&mut self, cells: &[String], widths: &[f32], [x, y, w, h]: [f32; 4], header: bool, credit: bool) {
        let theme = palette();
        self.fill.rect(x, y, w, h - 1., if header { theme.raised } else { theme.shade });
        let mut left = x;
        for (i, (value, fraction)) in cells.iter().zip(widths).enumerate() {
            let width = w * fraction;
            let area = [left + 5., y + 3., width - 10., h];
            let color = if header || value == "—" { theme.muted } else { theme.ivory };
            if i == 0 || (header && !self.market && !credit) { self.market_note(value, area, color); }
            else { self.fitted_right(value, area, color); }
            left += width;
        }
    }
}

pub(crate) struct Placement {
    pub rect: [f32; 4],
    offset: [f32; 2],
}

impl Placement {
    pub fn local(&self, p: [f64; 2]) -> [f64; 2] {
        [p[0] - f64::from(self.offset[0]), p[1] - f64::from(self.offset[1])]
    }

    pub fn contains(&self, p: [f64; 2]) -> bool {
        self.rect[2] >= 240. && self.rect[3] >= 150. && inside(self.rect, p)
    }
}

pub(crate) fn placement(hud: &crate::formal_ui::Hud, size: [u32; 2]) -> Placement {
    let base = bounds(size);
    // Expose the upper title bars and a strip of the right-hand key and messages.
    // Keep the report's cached local coordinates and content dimensions unchanged.
    let [x,y,w,h]=base;
    let anchor=[(x-54.).max(x.min(18.)),y+38.,w,h];
    let rect = hud.floating.bounds(crate::ui::floating::Kind::Dashboard, size, anchor);
    Placement { rect, offset: [rect[0] - base[0], rect[1] - base[1]] }
}

pub(crate) fn bounds([w, h]: [u32; 2]) -> [f32; 4] {
    let (w, h) = (w as f32, h as f32);
    let width = (w * 0.80).clamp(720., 1140.).min((w - 36.).max(0.));
    let top = if h >= 800. { 100. } else { 83. };
    [(w - width - 18.).max(0.), top, width, (h - top - 96.).max(0.)]
}

fn inside([x, y, w, h]: [f32; 4], [px, py]: [f64; 2]) -> bool {
    w > 0. && h > 0. && px >= f64::from(x) && px < f64::from(x + w)
        && py >= f64::from(y) && py < f64::from(y + h)
}

fn dimension_rect(x: f32, y: f32, w: f32, index: usize) -> [f32; 4] {
    let cols = if w >= 850. { DIMENSIONS.len() } else { 6 };
    let width = w / cols as f32;
    [x + (index % cols) as f32 * width, y + (index / cols) as f32 * 27., width - 3., 25.]
}

#[cfg(test)]
fn structure_start(y: f32) -> f32 {
    structure_top(y, 0.)
}

fn structure_top(y: f32, w: f32) -> f32 {
    let [_, top, _, height] = dimension_rect(0., y, w, DIMENSIONS.len() - 1);
    top + height + 6.
}

#[test]
fn map_population_structure_content_clears_every_dimension() {
    let y = 78.;
    for i in 0..DIMENSIONS.len() {
        let [_, top, _, height] = dimension_rect(12., y, 460., i);
        assert!(top + height < structure_start(y));
    }
}

fn short_date(day: &RecordedPopulationDay) -> String {
    format!("{:02}-{:02}", day.date.month, day.date.day)
}

fn number(value: u64) -> String {
    grouped_digits(&value.to_string())
}

fn compact(value: f64, skin: &Skin, decimals: usize) -> String {
    let units: &[(f64, &str)] = if skin.english() {
        &[(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")]
    } else {
        &[(1e12, "万亿"), (1e8, "亿"), (1e4, "万")]
    };
    for &(factor, unit) in units {
        if value.abs() >= factor {
            return format!("{:.2} {unit}", value / factor);
        }
    }
    format!("{value:.decimals$}")
}

fn grouped_digits(raw: &str) -> String {
    let mut result = String::with_capacity(raw.len() + raw.len() / 3);
    for (i, digit) in raw.chars().enumerate() {
        if i > 0 && (raw.len() - i) % 3 == 0 { result.push(','); }
        result.push(digit);
    }
    result
}

fn option_number(count: Option<u64>) -> String { count.map(number).unwrap_or_else(|| "—".into()) }

fn event_count(count: u64, observed_zero: bool) -> String {
    option_number((count > 0 || observed_zero).then_some(count))
}

fn industrial_share(count: usize, total: usize) -> String {
    if total == 0 { return "—".into(); }
    let raw = format!("{:.4}", count as f64 / total as f64 * 100.);
    let pct = raw.trim_end_matches('0').trim_end_matches('.');
    if count > 0 && pct == "0" { return "<0.0001%".into(); }
    if count < total && pct == "100" { return ">99.9999%".into(); }
    format!("{pct}%")
}

fn share(count: u64, total: u64) -> String {
    if total == 0 { "—".into() } else { format!("{:.1}%", count as f64 / total as f64 * 100.) }
}

fn magnitude(value: f64, skin: &Skin) -> String {
    if value == 0. { "0".into() }
        else if value >= 1_000_000_000. { skin.choose(
            &format!("{}万", number((value / 10_000.).round() as u64)),
            &format!("{:.2}B", value / 1_000_000_000.),
        ).to_owned() }
        else if value >= 100_000. { skin.choose(
            &format!("{:.2}万", value / 10_000.),
            &format!("{:.2}M", value / 1_000_000.),
        ).to_owned() }
        else if value >= 100. { format!("{:.1}", value) }
        else if value >= 0.01 { format!("{:.3}", value) }
        else { format!("{:.2e}", value) }
}

#[cfg(all(test, windows))]
pub(crate) fn verify_observer_monitor(panel: &mut Panel, world: &InitialWorld, data: &std::path::Path) {
    panel.switch_page(Page::Market);
    panel.refresh_market(world);
    let sample = panel.market.reading.as_ref().unwrap().as_ref().unwrap();
    let local = observer_rows(world, true);
    let count = local.len();
    assert_eq!(sample.cash.conservation_difference, 0);
    assert_eq!(sample.markets, 151);
    assert_eq!(observer_rows(world, false).len(), sample.markets);
    // The previous headless roster had 151 domestic addresses plus 79
    // census-backed centers. The v45 colonial census bindings added six
    // distinct Australian centers, and the formal Wave 1 layout registered
    // fourteen commercial addresses. Pin their identities and ownership, not
    // just a larger aggregate count. The installed atlas may add other anchors.
    const LEGACY_CENSUS_CENTERS: [(&str, &str); 79] = [
        ("hub:argentina_1900:rosario", "argentina_1900"),
        ("hub:brazil_1900:rio_de_janeiro", "brazil_1900"),
        ("hub:country_fra:dunkirk", "country_fra"),
        ("hub:country_fra:reims", "country_fra"),
        ("hub:cshapes_gw_590:port_louis", "cshapes_gw_590"),
        ("hub:cshapes_gw_750:allahabad", "cshapes_gw_750"),
        ("hub:cshapes_gw_750:benares", "cshapes_gw_750"),
        ("hub:cshapes_gw_750:bombay", "cshapes_gw_750"),
        ("hub:cshapes_gw_750:karachi", "cshapes_gw_750"),
        ("hub:cshapes_gw_750:lucknow", "cshapes_gw_750"),
        ("hub:dominion_of_canada:halifax", "dominion_of_canada"),
        ("hub:dominion_of_canada:montreal", "dominion_of_canada"),
        ("hub:dominion_of_canada:ottawa", "dominion_of_canada"),
        ("hub:dominion_of_canada:vancouver", "dominion_of_canada"),
        ("hub:empire_of_japan:hiroshima", "empire_of_japan"),
        ("hub:empire_of_japan:kobe", "empire_of_japan"),
        ("hub:empire_of_japan:kyoto", "empire_of_japan"),
        ("hub:empire_of_japan:nagoya", "empire_of_japan"),
        ("hub:empire_of_japan:osaka", "empire_of_japan"),
        ("hub:empire_of_japan:yokohama", "empire_of_japan"),
        ("hub:german_empire:bremen", "german_empire"),
        ("hub:german_empire:hamburg", "german_empire"),
        ("hub:khedivate_of_egypt:cairo", "khedivate_of_egypt"),
        ("hub:kingdom_of_denmark:copenhagen", "kingdom_of_denmark"),
        ("hub:kingdom_of_italy:milan", "kingdom_of_italy"),
        ("hub:kingdom_of_italy:rome", "kingdom_of_italy"),
        ("hub:kingdom_of_italy:turin", "kingdom_of_italy"),
        ("hub:kingdom_of_netherlands:amsterdam", "kingdom_of_netherlands"),
        ("hub:kingdom_of_portugal:lisbon", "kingdom_of_portugal"),
        ("hub:kingdom_of_romania:bucharest", "kingdom_of_romania"),
        ("hub:kingdom_of_spain:madrid", "kingdom_of_spain"),
        ("hub:mexican_republic:mexico_city", "mexican_republic"),
        ("hub:mexican_republic:veracruz", "mexican_republic"),
        ("hub:republic_of_colombia_1900:bogota", "republic_of_colombia_1900"),
        ("hub:sultanate_of_zanzibar:zanzibar_city", "sultanate_of_zanzibar"),
        ("hub:sweden_norway_union:stockholm", "sweden_norway_union"),
        ("hub:swiss_confederation:basel", "swiss_confederation"),
        ("hub:swiss_confederation:bern", "swiss_confederation"),
        ("hub:united_states_1900:baltimore", "united_states_1900"),
        ("hub:united_states_1900:boston", "united_states_1900"),
        ("hub:united_states_1900:buffalo", "united_states_1900"),
        ("hub:united_states_1900:chicago", "united_states_1900"),
        ("hub:united_states_1900:denver", "united_states_1900"),
        ("hub:united_states_1900:detroit", "united_states_1900"),
        ("hub:united_states_1900:memphis", "united_states_1900"),
        ("hub:united_states_1900:new_orleans", "united_states_1900"),
        ("hub:united_states_1900:omaha", "united_states_1900"),
        ("hub:united_states_1900:philadelphia", "united_states_1900"),
        ("hub:united_states_1900:salt_lake_city", "united_states_1900"),
        ("hub:united_states_1900:san_francisco", "united_states_1900"),
        ("hub:united_states_1900:st_louis", "united_states_1900"),
        ("place:alexandria", "khedivate_of_egypt"),
        ("place:antwerp", "kingdom_of_belgium"),
        ("place:berlin", "german_empire"),
        ("place:bordeaux", "country_fra"),
        ("place:brest", "country_fra"),
        ("place:brussels", "kingdom_of_belgium"),
        ("place:buenos_aires", "argentina_1900"),
        ("place:calais", "country_fra"),
        ("place:dover", "british_isles_1900"),
        ("place:ghent", "kingdom_of_belgium"),
        ("place:istanbul", "ottoman_empire"),
        ("place:kolkata", "cshapes_gw_750"),
        ("place:kortrijk", "kingdom_of_belgium"),
        ("place:le_havre", "country_fra"),
        ("place:lyon", "country_fra"),
        ("place:marseille", "country_fra"),
        ("place:moscow", "russian_empire"),
        ("place:nantes", "country_fra"),
        ("place:new_york", "united_states_1900"),
        ("place:paris", "country_fra"),
        ("place:rouen", "country_fra"),
        ("place:st_petersburg", "russian_empire"),
        ("place:strasbourg", "german_empire"),
        ("place:tokyo", "empire_of_japan"),
        ("place:toulouse", "country_fra"),
        ("place:tournai", "kingdom_of_belgium"),
        ("place:vienna", "austria_hungary"),
        ("place:washington", "united_states_1900"),
    ];
    const AUSTRALIAN_CENSUS_CENTERS: [(&str, &str); 6] = [
        ("hub:cshapes_gw_901:sydney", "cshapes_gw_901"),
        ("hub:cshapes_gw_902:perth", "cshapes_gw_902"),
        ("hub:cshapes_gw_903:adelaide", "cshapes_gw_903"),
        ("hub:cshapes_gw_904:melbourne", "cshapes_gw_904"),
        ("hub:cshapes_gw_905:brisbane", "cshapes_gw_905"),
        ("hub:cshapes_gw_906:hobart", "cshapes_gw_906"),
    ];
    // The released commercial place address for San Francisco is separate
    // from its original hub census address; older layout/save identities stay
    // intact (transport_v2_commercial_wave1.md).
    const COMMERCIAL_CENTERS: [(&str, &str); 14] = [
        ("hub:cshapes_gw_780:colombo", "cshapes_gw_780"),
        ("hub:cshapes_gw_827:singapore_city", "cshapes_gw_827"),
        ("place:baku", "russian_empire"),
        ("place:barcelona", "kingdom_of_spain"),
        ("place:chongqing", "qing_empire"),
        ("place:genoa", "kingdom_of_italy"),
        ("place:havana", "cuba_occupation_1900"),
        ("place:hong_kong", "british_isles_1900"),
        ("place:manila", "cshapes_gw_840"),
        ("place:pittsburgh", "united_states_1900"),
        ("place:rangoon", "cshapes_gw_750"),
        ("place:rotterdam", "kingdom_of_netherlands"),
        ("place:san_francisco", "united_states_1900"),
        ("place:sao_paulo", "brazil_1900"),
    ];
    let observed: BTreeMap<_, _> = observer_rows(world, true)
        .map(|(id, unit, _)| (id.to_owned(), unit)).collect();
    assert_eq!(observed.len(), count, "duplicate local market address");
    let mut expected: BTreeMap<String, &str> = world.macro_economy().markets().iter()
        .map(|(unit, market)| (market.id.clone(), unit.as_str())).collect();
    assert_eq!(expected.len(), 151);
    for (place, unit) in COMMERCIAL_CENTERS {
        let id = format!("market:center:{place}");
        assert_eq!(observed.get(&id).copied(), Some(unit), "{id}");
        assert!(expected.insert(id, unit).is_none());
    }
    let atlas = crate::map_release::root(data).join("world.json").is_file();
    if atlas {
        assert!(count >= 230, "atlas: {count}");
        assert!(expected.iter().all(|(id, unit)| observed.get(id) == Some(unit)));
    } else {
        for (place, unit) in LEGACY_CENSUS_CENTERS.into_iter().chain(AUSTRALIAN_CENSUS_CENTERS) {
            assert!(expected.insert(format!("market:center:{place}"), unit).is_none());
        }
        assert_eq!(expected.len(), 250);
        assert_eq!(observed, expected, "headless opening market address roster or ownership changed");
    }
    assert_eq!(panel.market.products.len(), 67);
    assert!(local.chain(observer_rows(world, false)).all(|(_, unit, goods)|
        world.macro_economy().markets().contains_key(unit)
            && panel.market.products.iter().all(|id| goods.contains_key(id))));
    println!("observer atlas={atlas} polities={} local={count} goods={} cash_diff={} F7=world+foreign",
        sample.markets, panel.market.products.len(), sample.cash.conservation_difference);
    if data.join("hud-type.json").is_file() {
        let skin = Skin::open(data).unwrap();
        let size = [1280, 720];
        let [x, y, w, _] = panel.body(size);
        panel.click_control(size, [(x + w * 0.92).into(), (y + 9.).into()]);
        assert!(panel.market.section == MarketSection::Local);
        let (mut fill, mut text) = (Mesh::default(), Mesh::default());
        panel.draw(size, &skin, &mut fill, &mut text, Some(world));
        assert!(!text.vertices.is_empty() && panel.max_scroll.get() > 0);
        panel.scroll_by(count as isize);
        assert_eq!(panel.scroll, panel.max_scroll.get());
        panel.draw(size, &skin, &mut fill, &mut text, Some(world));
    }
}

#[cfg(test)]
mod market_debug_tests {
    use super::*;
    use wwo_map_lab::formal_bootstrap::WorldBootstrap;

    #[test]
    fn short_names_are_display_only() {
        for (id, label) in [("glass", "玻璃"), ("porcelain_fine_glass", "瓷器与精玻璃"),
            ("kerosene", "煤油"), ("leather_goods", "皮革鞋具"), ("cigars", "雪茄烟草")] {
            assert_eq!(market_name(id, "", false), label);
            assert_eq!(market_name(id, "", true), wwo_map_lab::display_names::entity_or("commodities", id, "", true));
        }
    }

    #[test]
    #[ignore = "requires an installed HUD atlas in WWO_DATA_DIR"]
    fn settlement_replays_complete_panel_layers_and_retains_last_query() {
        let data = std::path::PathBuf::from(std::env::var_os("WWO_DATA_DIR").unwrap());
        let skin = Skin::open(&data).unwrap();
        let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
        world.advance_migrated_domains(MINUTES_PER_DAY, &Default::default()).unwrap();
        let mut panel = Panel::for_session(true);
        let draw = |panel: &Panel, world: Option<&InitialWorld>| {
            let mut meshes = [Mesh::default(), Mesh::default()];
            let [fill, text] = &mut meshes;
            panel.draw([1280, 720], &skin, fill, text, world);
            meshes
        };
        let replay = |panel: &Panel, live: [Mesh; 2]| {
            for (a, b) in live.iter().zip(draw(panel, None)) {
                assert!(!a.indices.is_empty());
                assert_eq!(a.indices, b.indices);
                assert!(bytemuck::cast_slice::<_, u8>(&a.vertices) == bytemuck::cast_slice::<_, u8>(&b.vertices));
            }
        };
        panel.switch_page(Page::Market);
        panel.refresh_market(&world);
        for section in MARKET_SECTIONS.iter().map(|s| s.0).chain([MarketSection::Ranking]) {
            panel.market.section = section;
            replay(&panel, draw(&panel, Some(&world)));
        }
        panel.switch_page(Page::Overview);
        let report = world.inspect_population_brief("world").unwrap();
        panel.set_report(&report, None, None, None, world.macro_economy(), vec![]);
        panel.revision = Some((world.clock().current_day(), world.population().journal_revision()));
        let live = draw(&panel, Some(&world));
        panel.defer_query("united_states_1900".into(), true);
        panel.defer_query("russian_empire".into(), true);
        replay(&panel, live);
        assert_eq!(panel.overview.current, report.population_total);
        assert!(panel.revision.is_none() && !panel.failed);
        assert_eq!(panel.query, "russian_empire");
        let query = panel.query.clone();
        let region = world.inspect_population_brief(&query).unwrap();
        panel.set_report(&region, None, None, None, world.macro_economy(), vec![]);
        assert!(panel.overview.current.is_some() && panel.overview.current != report.population_total);
        replay(&panel, draw(&panel, Some(&world)));
    }

    #[test]
    fn observer_f6_directory_navigation_and_f7_tabs_do_not_leak_into_play() {
        let size = [1280, 720];
        let mut panel = Panel::for_session(true);
        for &(page, _) in &PAGES {
            assert_eq!(panel.page, page);
            panel.switch_page(panel.next_page());
        }
        assert_eq!(panel.page, Page::Overview);
        panel.switch_page(Page::Market);
        panel.market.products = vec!["a".into(), "b".into()];
        let [x, y, w, _] = panel.body(size);
        use MarketSection::*;
        let play = [Cash, Industry, Goods, Credit, Physical, Freight];
        let observer: Vec<_> = play.into_iter().chain([Domestic, Local]).collect();
        assert!(panel.market_sections().iter().map(|&(s, _)| s).eq(observer.iter().copied()));
        for (i, &section) in observer.iter().enumerate() {
            panel.click_control(size, [(x + w * (i as f32 + 0.5) / observer.len() as f32).into(), (y + 11.).into()]);
            assert!(panel.market.section == section);
        }
        let [left, right] = product_arrows(x, y, w);
        for ([x, y, _, _], expected) in [(left, 1), (right, 0)] {
            panel.click_control(size, [(x + 1.).into(), (y + 1.).into()]);
            assert_eq!(panel.market.product, expected);
        }
        assert!(Panel::for_session(false).market_sections().iter().map(|&(s, _)| s).eq(play));
    }

    fn quote(change_bp: i64, traded: f64, open: f64) -> MarketDebugQuote {
        MarketDebugQuote {
            price_centimes: 100. + change_bp as f64 / 100., base_price_centimes: 100,
            change_bp, inventory: 0., stock_days: (traded + open > 0.).then_some(0.),
            funded_demand: traded + open, unfilled_funded: open, traded, produced: 0.,
        }
    }

    #[test]
    fn movers_and_gaps_use_distinct_rankings() {
        let goods = BTreeMap::from([
            ("coal".into(), quote(125, 90., 10.)),
            ("rice".into(), quote(-250, 1., 3.)),
            ("wheat".into(), quote(400, 1., 0.)),
            ("cotton_cloth".into(), quote(0, 0., 0.)),
        ]);
        let rows = ranked_goods(&goods, str::to_owned);
        let order: Vec<_> = rows.iter().map(|row| (row.group.1, row.name.as_str())).collect();
        assert_eq!(order, [("Up", "wheat"), ("Up", "coal"), ("Down", "rice"),
            ("Gap", "rice"), ("Gap", "coal"), ("Watch", "cotton_cloth")]);
        assert_eq!(rows[2].change, "-2.50%");
        assert_eq!(rows[3].gap, "75.00%");
        assert_eq!(rows[5].gap, "—");
        assert_eq!(rows[5].days, "—");
    }

    #[test]
    fn top_ten_gaps_keep_three_movers_each_and_cotton_watch() {
        // Larger unfilled quantities here have smaller shares of funded demand.
        let mut goods: BTreeMap<_, _> = (1..=12).map(|i| {
            (format!("good{i}"), quote(i - 6, (i * i) as f64, i as f64))
        }).collect();
        goods.insert("cotton_cloth".into(), quote(0, 0., 0.));
        let rows = ranked_goods(&goods, str::to_owned);
        let names = |group: &str| rows.iter().filter(|row| row.group.1 == group)
            .map(|row| row.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names("Up"), ["good12", "good11", "good10"]);
        assert_eq!(names("Down"), ["good1", "good2", "good3"]);
        assert_eq!(names("Gap"), ["good1", "good2", "good3", "good4", "good5",
            "good6", "good7", "good8", "good9", "good10"]);
        assert_eq!(names("Watch"), ["cotton_cloth"]);
    }

    #[test]
    fn credit_reconciliation_keeps_the_independent_net_balance() {
        let credit = BankCreditReconciliation {
            loans: wwo_map_lab::formal_bootstrap::economy_read::MarketDebugCredit {
                banks: 12, capital_paid: 10_000, principal_issued: 4_000, principal_repaid: 750, interest_received: 30,
            },
            ..Default::default()
        };
        let pools = MarketCashPools { banks_and_credit: 6_780, ..Default::default() };
        let report = CreditReport::new(&credit, &pools, 6_780, 0);
        assert_eq!(report.banks, 12);
        assert!(report.balanced);
        assert_eq!(report.rows.each_ref().map(|(_, value)| value.as_str()),
            ["100.00", "40.00", "7.50", "0.30", "0.00", "0.00", "0.00", "0.00", "0.00", "0.00", "0.00",
             "67.80", "67.80", "0.00"]);

        let other = MarketCashPools { banks_and_credit: 6_781, ..pools };
        let mismatch = CreditReport::new(&credit, &other, 6_780, -1);
        assert!(!mismatch.balanced);
        assert_eq!(mismatch.rows[12].1, "67.81");
        assert_eq!(mismatch.rows[CreditReport::DIFFERENCE].1, "-0.01");
    }

    #[test]
    fn daily_monitor_is_read_only_and_resets_on_exit() {
        let mut world = crate::load_binary_test_bootstrap().unwrap().create("united_states_1900").unwrap();
        let mut panel = Panel::default();
        assert!(!panel.market_due(&world));
        panel.switch_page(Page::Market);
        assert!(panel.market_due(&world));
        panel.refresh_market(&world);
        let opening = panel.market.reading.as_ref().unwrap().as_ref().unwrap();
        assert!(opening.net_change.is_none());
        assert_eq!(opening.cash.conservation_difference, 0);
        let baseline = opening.cash;
        assert!(!panel.market_due(&world));
        let size = [1280, 720];
        let [x, y, w, _] = panel.body(size);
        panel.scroll = 3;
        let sections = panel.market_sections();
        let credit = sections.iter().position(|&(s, _)| s == MarketSection::Credit).unwrap();
        let [tx, ty, tw, th] = section_rect(x, y, w, credit, sections.len());
        panel.click_control(size, [f64::from(tx + tw * 0.5), f64::from(ty + th * 0.5)]);
        assert!(panel.market.section == MarketSection::Credit);
        assert_eq!(panel.scroll, 0);
        assert!(!panel.market_due(&world));

        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert!(panel.market_due(&world));
        let before = world.ledger().snapshot();
        panel.refresh_market(&world);
        assert!(!panel.market_due(&world));
        let report = panel.market.reading.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(report.credit.banks, world.private_credit().banks().count());
        assert!(report.credit.balanced);
        assert_eq!(report.markets, world.macro_economy().markets().len());
        assert_eq!(report.cash.conservation_difference, 0);
        assert_eq!(report.cash.pools.total(), report.cash.authorized_budget);
        let delta = cash_values(report.net_change.unwrap());
        let balances = cash_values(report.cash.pools);
        let previous = cash_values(baseline.pools);
        for i in 0..balances.len() {
            assert_eq!(delta[i], balances[i] - previous[i]);
        }
        assert_eq!(report.stops.iter().map(|row| row.1).sum::<usize>(), report.industry.stopped);
        assert_eq!(report.industry.operating + report.industry.stopped, world.industrial_plants().count());
        assert!(report.goods.iter().any(|row| row.group.1 == "Watch"));
        println!("markets={} cash difference={} operating={} stopped={}", report.markets,
            report.cash.conservation_difference, report.industry.operating, report.industry.stopped);
        panel.refresh_market(&world);
        assert_eq!(panel.market.baseline.unwrap().minute, baseline.minute);
        assert!(world.ledger().snapshot() == before);
        panel.switch_page(Page::Overview);
        assert!(panel.market.baseline.is_none() && panel.market.reading.is_none());
        assert!(!panel.market_due(&world));
    }
}
