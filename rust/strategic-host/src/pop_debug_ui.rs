use crate::{formal_ui::Skin, overlay::Mesh, skin1900::palette};
use serde_json::Value;
use std::{cell::{Cell, RefCell}, cmp::Reverse, collections::BTreeMap};
use wwo_map_lab::{
    formal_bootstrap::{
        economy_read::{MarketCashPools, MarketDebugCash, MarketDebugCredit, MarketDebugIndustry,
            MarketDebugQuote, MarketDebugSnapshot},
        InitialWorld,
    },
    formal_clock::{MINUTES_PER_DAY, MINUTES_PER_HOUR},
    formal_macro::{MacroEconomy, StopReason},
    formal_population::{
        households::{HouseholdNeed, HouseholdNeeds, NeedPeriod},
        workforce::LaborSupply,
        CohortSex, PopulationInspection, PopulationStructure, RecordedPopulationDay, SocialDistribution,
    },
};

type Words = (&'static str, &'static str);
type Color = [u8; 4];

mod market_chart;
mod population_chart;

// Preserve the series colors used to distinguish unchanged, rising and falling values.
const MUTED: Color = [172, 188, 192, 255];
const GOLD: Color = [222, 189, 123, 255];
const TEAL: Color = [98, 185, 170, 255];
const BALANCED: Color = [111, 212, 142, 255];
const ALERT: Color = [255, 124, 111, 255];
const BLUE: Color = [106, 155, 201, 255];
const ROW_H: f32 = 25.;
const TOP: f32 = 78.;
const FOOTER: f32 = 27.;
const PYRAMID_ROWS: usize = 6;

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
        if self.unknown { return skin.choose("未分配", "Unassigned"); }
        match self.name.as_str() {
            "male" => skin.choose("男性", "Male"),
            "female" => skin.choose("女性", "Female"),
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
    // Sex columns are male, female and unassigned.
    age: Vec<(String, [u64; 3])>,
    pyramid: Vec<usize>,
    pyramid_max: u64,
    age_unassigned: [u64; 3],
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
        let mut age_groups = BTreeMap::<(u16, Option<u16>), [u64; 3]>::new();
        for cohort in &structure.cohorts {
            let column = match cohort.sex {
                Some(CohortSex::Male) => 0,
                Some(CohortSex::Female) => 1,
                None => 2,
            };
            if column < 2 { sex[column] += cohort.members; }
            let Some(age) = cohort.age_years else { continue; };
            age_groups.entry((age.youngest, age.oldest)).or_default()[column] += cohort.members;
        }
        result.age = age_groups.into_iter().map(|((youngest, oldest), counts)| {
            let label = match oldest {
                Some(oldest) if youngest == oldest => youngest.to_string(),
                Some(oldest) => format!("{youngest}–{oldest}"),
                None => format!("{youngest}+"),
            };
            (label, counts)
        }).collect();
        result.pyramid = (0..result.age.len()).collect();
        result.pyramid.sort_by_key(|&i| Reverse(result.age[i].1.iter().sum::<u64>()));
        result.pyramid.truncate(PYRAMID_ROWS);
        result.pyramid.sort_unstable();
        result.pyramid_max = result.pyramid.iter().flat_map(|&i| &result.age[i].1[..2]).copied().max().unwrap_or(0);
        let total = structure.population_total;
        let sex_totals = [sex[0], sex[1], total - sex[0] - sex[1]];
        result.age_unassigned = std::array::from_fn(|column| {
            sex_totals[column] - result.age.iter().map(|(_, counts)| counts[column]).sum::<u64>()
        });
        result.by_dimension.insert("sex", Distribution::new(vec![
            Group { name: "male".into(), count: sex[0], unknown: false },
            Group { name: "female".into(), count: sex[1], unknown: false },
            Group { name: String::new(), count: total - sex[0] - sex[1], unknown: true },
        ], total));
        for (dimension, _) in DIMENSIONS.into_iter().skip(2) {
            let distribution = Distribution::new(groups_for(social, dimension, total), total);
            result.by_dimension.insert(dimension, distribution);
        }
        if let Some(labour) = labour {
            for (label, count) in [
                (("劳动人口", "Potential workers"), Some(labour.potential_workers)),
                (("校外未成年人", "Minors out of school"), Some(labour.children)),
                (("学生", "Students"), Some(labour.students)), (("老年人", "Older residents"), Some(labour.older)),
                (("家庭照护者", "Family caregivers"), Some(labour.caregivers)),
                (("状态未知", "Unclassified"), Some(labour.unresolved_activity)),
                (("失业", "Unemployment"), labour.unemployment),
            ] {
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
                *counts.entry(category).or_default() += count;
            }
        }
        data.unknown_residents
    });
    let mut groups: Vec<_> = counts.into_iter()
        .map(|(name, count)| Group { name: name.into(), count, unknown: false }).collect();
    groups.sort_by_key(|group| Reverse(group.count));
    if unknown > 0 {
        groups.push(Group { name: String::new(), count: unknown, unknown: true });
    }
    groups
}

struct Need {
    label: String,
    service: Option<Words>,
    unit: String,
    period: NeedPeriod,
    quantity: f64,
    eligible: u64,
}

#[derive(Default)]
struct Needs {
    rows: Vec<Need>,
    classes: Vec<Group>,
    by_class: BTreeMap<String, Vec<Need>>,
}

impl Needs {
    fn from_report(needs: &HouseholdNeeds, social: Option<&SocialDistribution<'_>>, market: &MacroEconomy) -> Self {
        let build = |rows: &[HouseholdNeed]| rows.iter().map(|row| Need {
            label: row.commodity_id.and_then(|id| market.commodity_info(id))
                .map_or(row.id, |(name, _, _)| name).into(),
            service: match row.id {
                "domestic_water" => Some(("生活用水", "Domestic water")),
                "occupied_housing_space" => Some(("居住面积", "Housing area")),
                "occupied_dwellings" => Some(("住房", "Dwellings")),
                "basic_care" => Some(("基础医疗", "Basic care")),
                "primary_school_places" => Some(("小学学位", "Primary places")),
                "local_passenger_trips" => Some(("地方出行", "Local trips")),
                "vegetables" => Some(("蔬菜", "Vegetables")),
                "wood_fuel" => Some(("薪柴", "Fuelwood")),
                "household_furnishings" => Some(("家具", "Furnishings")),
                _ => None,
            },
            unit: row.unit.clone(),
            period: row.period,
            quantity: row.quantity,
            eligible: row.eligible_people,
        }).collect::<Vec<_>>();
        let mut classes = groups_for(social, "class", needs.residents);
        let by_class = needs.by_class.iter().map(|group| (group.class.clone(), build(&group.needs))).collect();
        // Sources reporting an industrial position may not define household classes.
        classes.retain(|group| group.count != 0);
        Self { rows: build(&needs.needs), classes, by_class }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum MarketSection {
    #[default]
    Cash,
    Industry,
    Goods,
    Credit,
    Domestic,
    Local,
    Ranking,
}

const MARKET_SECTIONS: [(MarketSection, Words); 6] = [
    (MarketSection::Cash, ("账户池", "Cash pools")),
    (MarketSection::Industry, ("工业开工", "Industry")),
    (MarketSection::Goods, ("商品行情", "Quotes")),
    (MarketSection::Credit, ("银行信贷", "Credit")),
    (MarketSection::Domestic, ("政体", "Polities")),
    (MarketSection::Local, ("本地市场", "Local")),
];

#[derive(Default)]
struct MarketMonitor {
    day: Option<i64>,
    baseline: Option<MarketDebugCash>,
    reading: Option<std::io::Result<MarketReport>>,
    section: MarketSection,
    products: Vec<String>,
    product: usize,
    chart: market_chart::Chart,
}

struct MarketReport {
    markets: usize,
    cash: MarketDebugCash,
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
    balanced: bool,
    rows: [(Words, String); 7],
}

impl CreditReport {
    fn new(credit: &MarketDebugCredit, pools: &MarketCashPools) -> Self {
        let balance = pools.banks_and_credit;
        let calculated = credit.calculated_balance();
        let difference = calculated - balance;
        let rows = [
            (("实缴资本", "Paid-in capital"), credit.capital_paid),
            (("累计放款", "Total loans issued"), credit.principal_issued),
            (("累计收回本金", "Principal repaid"), credit.principal_repaid),
            (("累计已收利息", "Interest received"), credit.interest_received),
            (("计算余额", "Calculated balance"), calculated),
            (("银行与信贷净余额", "Banks & credit (net)"), balance),
            (("差额（计算值 - 净余额）", "Difference (calc. - net)"), difference),
        ].map(|(label, value)| (label, cash_number(value, false)));
        Self { banks: credit.banks, balanced: difference == 0, rows }
    }
}

struct RankedGood {
    id: String,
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
    let mut add = |group, id: &str, quote: &MarketDebugQuote| {
        rows.push(RankedGood {
            id: id.into(),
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

fn stop_label(reason: StopReason) -> Words {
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
            markets: sample.markets.len(), cash: sample.cash, net_change: sample.net_change,
            credit: CreditReport::new(&sample.credit, &sample.cash.pools),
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
    pending: Option<std::sync::mpsc::Receiver<PanelUpdate>>,
    observer: bool,
    pub observer_polity: Option<usize>,
    frame: RefCell<crate::overlay::PanelBuffer>,
    frame_size: Cell<Option<[u32; 2]>>,
    pub input: String,
    pub query: String,
    pub scroll: usize,
    pub page: Page,
    last_population_page: Page,
    reported_page: Option<Page>,
    pub place_name: Option<String>,
    pub revision: Option<(i64, usize)>,
    overview: Overview,
    structure: Structure,
    needs: Needs,
    days: Vec<RecordedPopulationDay>,
    pub(crate) chart_cursor: Option<[f64; 2]>,
    dimension: usize,
    class: usize,
    mobility_open: bool,
    failed: bool,
    max_scroll: Cell<usize>,
    market: MarketMonitor,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            pending: None, observer: false, observer_polity: None, frame: RefCell::default(),
            frame_size: Cell::new(None), last_population_page: Page::Overview, reported_page: None,
            input: String::new(), query: "world".into(), scroll: 0, page: Page::Overview,
            place_name: None, revision: None, overview: Overview::default(),
            structure: Structure::default(), needs: Needs::default(), days: Vec::new(),
            chart_cursor: None,
            dimension: DIMENSIONS.iter().position(|&(key, _)| key == "class").unwrap_or(0),
            class: 0, mobility_open: false, failed: false, max_scroll: Cell::new(0),
            market: MarketMonitor::default(),
        }
    }
}

impl Panel {
    pub fn for_session(observer: bool) -> Self {
        Self { observer, ..Self::default() }
    }

    fn market_sections(&self) -> &'static [(MarketSection, Words)] {
        if self.observer { &MARKET_SECTIONS } else { &MARKET_SECTIONS[..4] }
    }

    pub fn population_page(&self) -> Page { self.last_population_page }

    pub fn switch_page(&mut self, page: Page) {
        self.pending = None;
        self.revision = None;
        self.frame_size.set(None);
        self.max_scroll.set(0);
        if self.page == Page::Market {
            // Keep the selected section and chart settings, but start a new
            // cash comparison on the next visit and release the old report.
            self.market.reading = None;
            self.market.baseline = None;
            self.market.day = None;
            self.market.chart.invalidate();
        }
        if page != Page::Market { self.last_population_page = page; }
        self.page = page;
        self.chart_cursor = None;
        self.scroll = 0;
        self.input.clear();
    }

    pub fn request_market(&mut self) {
        self.pending = None;
        self.market.day = None;
    }

    pub fn publish_read(&mut self) -> bool {
        let Some(rx) = &self.pending else { return false };
        let result = rx.try_recv();
        if matches!(result, Err(std::sync::mpsc::TryRecvError::Empty)) { return false; }
        self.pending = None;
        if let Ok(update) = result {
            update(self);
        } else if self.page == Page::Market {
            self.market.reading = Some(Err(std::io::Error::other("Market read interrupted")));
        } else {
            self.set_error();
        }
        self.frame_size.set(None);
        true
    }

    // Keep the last published report responsive. Changing location or page
    // drops its receiver, so an old reply cannot replace a newer selection.
    pub fn prepare_read(&mut self, world: &InitialWorld) -> Option<impl FnOnce(&InitialWorld) + Send + 'static> {
        let page = self.page;
        if self.pending.is_some() || if page == Page::Market { !self.market_due(world) }
            else { self.revision == Some((world.clock().current_day(), world.population().journal_revision())) }
        { return None; }
        let (send, recv) = std::sync::mpsc::channel::<PanelUpdate>();
        self.pending = Some(recv);
        let query = self.query.clone();
        let place_name = self.place_name.clone();
        let baseline = self.market.baseline;
        Some(move |world: &InitialWorld| {
            let mut panel = Panel { page, place_name, ..Default::default() };
            if page == Page::Market {
                panel.market.baseline = baseline;
                panel.refresh_market(world);
                let MarketMonitor { day, reading, baseline, products, .. } = panel.market;
                let _ = send.send(Box::new(move |current| {
                    current.market.day = day;
                    current.market.baseline = baseline;
                    current.market.reading = reading;
                    if current.market.products.is_empty() { current.market.products = products; }
                    current.market.chart.invalidate();
                }));
                return;
            }
            let population = world.population();
            let clock = world.clock();
            panel.revision = Some((clock.current_day(), population.journal_revision()));
            match world.inspect_population_brief(&query) {
                Ok(report) => {
                    let social = (report.population_total.is_some() && matches!(panel.page,
                        Page::Structure | Page::Needs))
                        .then(|| population.social_distribution(report.account_id)).flatten();
                    let needs = (panel.page == Page::Needs)
                        .then(|| world.population_household_needs_with_social(&report, social.as_ref())).flatten();
                    let labour = (panel.page == Page::Structure).then(|| {
                        report.structure.as_ref().map(|structure| {
                            population.labor_supply(report.account_id, structure, social.as_ref())
                        })
                    }).flatten();
                    let days = if panel.page == Page::Changes && report.population_total.is_some() {
                        population.recorded_population_days(report.account_id, clock, 14)
                    } else {
                        Vec::new()
                    };
                    panel.set_report(&report, social.as_ref(), needs.as_ref(), labour.as_ref(), world.macro_economy(), days);
                }
                Err(_) => panel.set_error(),
            }
            let Panel { overview, revision, structure, needs, days, failed, .. } = panel;
            let _ = send.send(Box::new(move |current| {
                current.overview = overview;
                current.reported_page = Some(page);
                current.revision = revision;
                current.structure = structure;
                current.needs = needs;
                current.days = days;
                current.failed = failed;
                if page == Page::Needs { current.class = current.class.min(current.needs.classes.len()); }
            }));
        })
    }

    pub fn market_due(&self, world: &InitialWorld) -> bool {
        self.page == Page::Market && self.market.day != Some(world.clock().current_day())
    }

    pub fn refresh_market(&mut self, world: &InitialWorld) {
        if self.page != Page::Market { return; }
        // Cache failures too. Only Enter or a new day may retry a failed scan.
        self.market.day = Some(world.clock().current_day());
        self.market.chart.invalidate();
        self.market.reading = Some(world.market_debug_snapshot(self.market.baseline.as_ref()).map(|sample| {
            self.market.baseline.get_or_insert(sample.cash);
            if self.market.products.is_empty() {
                self.market.products.extend(sample.global.keys().cloned());
            }
            MarketReport::new(sample, world)
        }));
    }

    pub fn set_report(
        &mut self, report: &PopulationInspection<'_>, social: Option<&SocialDistribution<'_>>,
        needs: Option<&HouseholdNeeds>, labour: Option<&LaborSupply>, market: &MacroEconomy, days: Vec<RecordedPopulationDay>,
    ) {
        let city_without_account = report.population_total.is_none() && report.query_id.starts_with("place:");
        self.reported_page = Some(self.page);
        let account = report.account_name.or(report.account_id).map(str::to_owned);
        let dated = report.city_reference.as_ref().or_else(|| report.archive.as_ref()?.dated_population.first());
        self.overview = Overview {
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
        };
        if self.page == Page::Structure {
            self.structure = report.structure.as_ref()
                .map(|structure| Structure::from_report(structure, social, labour, market)).unwrap_or_default();
        }
        if self.page == Page::Needs {
            self.needs = needs.map(|needs| Needs::from_report(needs, social, market)).unwrap_or_default();
            self.class = self.class.min(self.needs.classes.len());
        }
        self.days = days;
        self.failed = false;
    }

    pub fn set_error(&mut self) {
        self.reported_page = Some(self.page);
        self.failed = true;
        self.overview = Overview::default();
        self.scroll = 0;
    }

    // Coalesce clicks while the settlement thread owns the world. The published
    // report and rendered frame stay intact until the next successful read.
    pub fn defer_query(&mut self, query: String, clear_input: bool) {
        self.pending = None;
        if self.query != query { self.reset_location(); }
        self.query = query;
        self.revision = None;
        if clear_input { self.input.clear(); }
    }

    pub fn contains(&self, size: [u32; 2], point: [f64; 2]) -> bool {
        inside(bounds(size), point)
    }

    pub fn close_at(&self, size: [u32; 2], point: [f64; 2]) -> bool {
        inside(close_rect(size), point)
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
        self.scroll = 0;
        self.class = 0;
    }

    pub fn click_control(&mut self, size: [u32; 2], point: [f64; 2]) {
        let [x, y, w, _] = self.body(size);
        if !inside(self.body(size), point) { return; }
        self.frame_size.set(None);
        match self.page {
            Page::Market => {
                let sections = self.market_sections();
                for (i, &(section, _)) in sections.iter().enumerate() {
                    if inside(section_rect(x, y, w, i, sections.len()), point) {
                        self.market.section = section;
                        self.scroll = 0;
                        return;
                    }
                }
                self.click_quotes(self.body(size), point);
            }
            Page::Structure => {
                if let Some(index) = (0..DIMENSIONS.len()).find(|&i| inside(dimension_rect(x, y, w, i), point)) {
                    self.dimension = index;
                    self.scroll = 0;
                }
            }
            Page::Needs if !self.needs.classes.is_empty() => {
                let count = self.needs.classes.len() + 1;
                if inside([x + w - 63., y, 30., 28.], point) {
                    self.class = (self.class + count - 1) % count;
                    self.scroll = 0;
                } else if inside([x + w - 30., y, 30., 28.], point) {
                    self.class = (self.class + 1) % count;
                    self.scroll = 0;
                }
            }
            Page::Changes if inside(population_chart::mobility_button(self.body(size)), point) => {
                self.mobility_open = !self.mobility_open;
                self.scroll = 0;
            }
            _ => {}
        }
    }

    pub(crate) fn scroll_by(&mut self, step: isize) {
        self.scroll = self.scroll.min(self.max_scroll.get()).saturating_add_signed(step).min(self.max_scroll.get());
        self.frame_size.set(None);
    }

    pub(crate) fn status(&self) -> Value {
        serde_json::json!({
            "query": self.query, "input": self.input, "scroll": self.scroll,
            "scope_relation": self.overview.relation, "page": format!("{:?}", self.page),
            "population_total": self.overview.current, "dimension": DIMENSIONS[self.dimension].0,
            "class_selection": self.class, "recorded_days": self.days.len(),
        })
    }

    fn body(&self, size: [u32; 2]) -> [f32; 4] {
        let [x, y, w, h] = bounds(size);
        [x + 12., y + TOP, w - 24., (h - TOP - FOOTER).max(0.)]
    }

    pub fn draw(&self, size: [u32; 2], skin: &Skin, background: &mut Mesh, text: &mut Mesh,
        world: Option<&InitialWorld>) {
        // Only retain this panel's two layers. Never borrow the worker's world
        // or cache the map, clock, other HUD layers or the global market matrix.
        let mut frame = self.frame.borrow_mut();
        if world.is_some() || self.frame_size.get() != Some(size) {
            frame.update(|fill, text| self.draw_live(size, skin, fill, text, world));
            self.frame_size.set(Some(size));
        }
        frame.append(background, text);
    }

    fn draw_live(&self, size: [u32; 2], skin: &Skin, background: &mut Mesh, text: &mut Mesh,
        world: Option<&InitialWorld>) {
        let [x, y, w, h] = bounds(size);
        if w < 240. || h < 150. { return; }
        self.max_scroll.set(0);
        let mut ui = Surface { skin, fill: background, text, market: self.page == Page::Market };
        crate::skin1900::panel(ui.fill, [x, y, w, h]);
        crate::skin1900::rule(ui.fill, x + 12., y + h - FOOTER, w - 24.);
        let title = match self.overview.name.as_str() {
            "world" => skin.choose("全球", "World"),
            "unmapped" | "" => skin.choose("未选地区", "No area selected"),
            name => name,
        };
        let heading = ui.word(("经济与人口总览", "Economy & Population"));
        let heading_w = (skin.width(heading, 0) + 14.).min(w - 65.);
        ui.market_note(heading, [x + 13., y + 11., heading_w, 19.], palette().gold);
        crate::skin1900::close(ui.fill, close_rect(size), true);
        if self.page != Page::Market && self.reported_page.is_some() {
            let scope;
            let title = if self.overview.relation == "containing_population_account" {
                let id = self.overview.account.as_deref().unwrap_or_default();
                let account = wwo_map_lab::display_names::name_ref(id, skin.english()).unwrap_or(id);
                scope = format!("{} {}  ·  {}", skin.choose("上级统计范围", "Parent scope"), account, title);
                &scope
            } else { title };
            ui.text(title, [x + 13. + heading_w, y + 11., w - 65. - heading_w, 19.], palette().ivory);
        }
        for (index, &(page, label)) in PAGES.iter().enumerate() {
            ui.button(label, page_rect(size, index), page == self.page);
        }
        if self.page != Page::Market && self.reported_page != Some(self.page) {
            ui.label(("正在读取人口资料", "Loading population"), self.body(size), palette().muted);
        } else if self.failed && self.page != Page::Market {
            ui.label(("查询失败", "Query failed"), self.body(size), palette().muted);
        } else {
            let body = self.body(size);
            match self.page {
                Page::Overview => self.draw_overview(&mut ui, body),
                Page::Structure => self.draw_structure(&mut ui, body),
                Page::Needs => self.draw_needs(&mut ui, body),
                Page::Changes => self.draw_changes(&mut ui, body),
                Page::Market => self.draw_market(&mut ui, body, world),
            }
        }
        let footer = [x + 12., y + h - FOOTER + 3., w - 24., 20.];
        if self.page == Page::Market && self.market.section == MarketSection::Goods {
            ui.market_note(ui.word(("点表头排序  ·  涨跌幅对比目录基价  ·  缺口 = 未成交量 / 有资金需求  ·  点图看量价  ·  Enter 刷新  ·  F6 关闭",
                "Sort by header  ·  Move vs base  ·  Gap = unfilled / funded  ·  Click chart to inspect  ·  Enter refresh  ·  F6 close")),
                footer, palette().muted);
        } else if self.page == Page::Market {
            ui.market_note(ui.word(("每日刷新  ·  Enter 刷新  ·  F7 人口  ·  F6 关闭",
                "Daily update  ·  Enter refresh  ·  F7 population  ·  F6 close")), footer, palette().muted);
        } else if self.input.is_empty() {
            ui.market_note(ui.word(("左击地图选地区  ·  右击选国家  ·  F6 市场  ·  F7 关闭",
                "Select an area  ·  Right-click a country  ·  F6 markets  ·  F7 close")), footer, palette().muted);
        } else {
            ui.text(&self.input, footer, palette().gold);
        }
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
            ui.button(label, section_rect(x, y, w, i, sections.len()),
                section == self.market.section || (section == MarketSection::Goods && subpage));
        }
        let data = match &self.market.reading {
            Some(Ok(report)) => report,
            Some(Err(_)) => {
                ui.label(("市场资料读取失败 · Enter 重试", "Market unavailable · Enter to retry"), [x, y + 31., w, 20.], ALERT);
                return;
            }
            None => {
                ui.label(("正在读取市场资料", "Loading markets"), [x, y + 31., w, 20.], palette().muted);
                return;
            }
        };
        let diff = data.cash.conservation_difference;
        let scope = format!("{} {}  ·  {}", data.markets, ui.word(("国内市场", "domestic")), sample_time(data.cash.minute));
        let balance = format!("{} {}", ui.word(("现金差额（法郎）", "Cash difference (Fr)")), cash_number(diff, false));
        ui.fill.rect(x, y + 30., w, 26., palette().shade);
        ui.text(&balance, [x + 5., y + 34., w * 0.52, 20.], if diff == 0 { BALANCED } else { ALERT });
        ui.right(&scope, [x + w * 0.52, y + 34., w * 0.48 - 7., 20.], palette().muted);
        if h < 81. { return; }
        let note = [x + 3., y + 60., w - 6., 20.];
        let table = [x, y + 83., w, (h - 83.).max(0.)];
        let skin = ui.skin;
        match self.market.section {
            MarketSection::Domestic | MarketSection::Local | MarketSection::Goods if world.is_none() => {
                ui.label(("正在更新行情", "Updating quotes"), note, palette().muted);
            }
            MarketSection::Domestic | MarketSection::Local => {
                let Some(world) = world else { return; };
                let Some(good) = self.market.products.get(self.market.product) else { return; };
                let local = self.market.section == MarketSection::Local;
                // Borrow only the current product on visible rows. No ledger scan
                // and no per-frame copy of the 230 x catalogue market matrix.
                let markets = observer_rows(world, local);
                let count = markets.len();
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
                        Some(q) => vec![name, wwo_map_lab::display_currency::currency(polity).localized(q.price_centimes, skin.english()), format!("{:.2}", q.inventory),
                            format!("{:.2}", q.produced), format!("{:.2}", q.demanded)],
                        None => vec![name, "—".into(), "—".into(), "—".into(), "—".into()],
                    }
                });
                self.table(ui, table, &[area, ("本币报价", "Price"), ("库存", "Stock"), ("产量", "Output"), ("需求", "Demand")],
                    &[0.32, 0.20, 0.16, 0.16, 0.16], count, rows);
            }
            MarketSection::Cash => {
                if let Some(baseline) = self.market.baseline {
                    let origin = ui.word(("全球法郎合计 · 净变化基准", "World francs · Net change since"));
                    ui.text(&format!("{origin}  {}", sample_time(baseline.minute)), note, palette().muted);
                }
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
                let rate = share(industry.operating as u64, total as u64);
                let summary = format!("{} {rate}   ·   {} {} / {total}   ·   {} {}",
                    ui.word(("全球开工率", "Operating rate")), ui.word(("开工", "Running")), industry.operating,
                    ui.word(("停工", "Stopped")), industry.stopped);
                ui.text(&summary, note, palette().gold);
                let rows = data.stops.iter().map(|&((zh, en), count)| vec![
                    skin.choose(zh, en).into(), number(count as u64), share(count as u64, industry.stopped as u64),
                ]);
                self.table(ui, table, &[("停工原因", "Stop reason"), ("工厂数", "Plants"), ("占停工", "Of stops")],
                    &[0.52, 0.23, 0.25], data.stops.len(), rows);
            }
            MarketSection::Goods => {
                if let Some(world) = world { self.draw_quotes(ui, [x, y, w, h], world, data); }
            }
            MarketSection::Ranking => {
                ui.market_note(ui.word(("涨跌各前 3（对比目录基价） · 缺口前 10（未成交量 / 有资金需求）",
                    "Top 3 up/down vs base · Top 10 gaps by % of funded demand unfilled")), note, palette().muted);
                let rows = data.goods.iter().map(|good| vec![
                    format!("{}  {}", skin.choose(good.group.0, good.group.1), good.name),
                    good.price.clone(), good.change.clone(), good.days.clone(), good.gap.clone(),
                ]);
                let headers = [("商品", "Good"), ("现价/法郎", "Price (Fr)"), ("涨跌", "Change"),
                    ("库存天数", "Days left"), ("未成交", "Unfilled")];
                self.table(ui, table, &headers, &[0.31, 0.19, 0.17, 0.17, 0.16], data.goods.len(), rows);
            }
            MarketSection::Credit => {
                let credit = &data.credit;
                let (symbol, color) = if credit.balanced { ("=", BALANCED) } else { ("≠", ALERT) };
                let summary = format!("{} {}  ·  {} {symbol} {}", ui.word(("商业银行", "Banks")), credit.banks,
                    ui.word(("实缴资本 - 放款 + 还本 + 利息", "Capital - loans + repayments + interest")),
                    ui.word(("余额", "balance")));
                ui.market_note(&summary, note, color);
                let rows = credit.rows.iter().map(|(label, value)| vec![
                    skin.choose(label.0, label.1).into(), value.clone(),
                ]);
                self.table(ui, table, &[("信贷核对", "Credit reconciliation"), ("合计（法郎）", "Total (Fr)")],
                    &[0.52, 0.48], credit.rows.len(), rows);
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
        ui.label(local_label, [x + 11., y + 7., w - 22., 17.], palette().muted);
        ui.text(&data.current.map(number).unwrap_or_else(|| ui.word(("未知", "Unknown")).into()),
            [x + 11., y + 28., w - 22., 22.], palette().ivory);
        if !present {
            let mut top = y + 80.;
            if let Some((population, date)) = &data.dated {
                ui.pair(("历史人口 · 未分配", "Dated population · unallocated"), &number(*population), [x, top, w, 24.]);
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
                ui.pair(("上级账户", "Parent account"), parent, [x, y + 271., w, 24.]);
            }
        }
    }

    fn draw_structure(&self, ui: &mut Surface<'_>, [x, y, w, h]: [f32; 4]) {
        for (i, &(_, label)) in DIMENSIONS.iter().enumerate() {
            ui.button(label, dimension_rect(x, y, w, i), self.dimension == i);
        }
        let start = structure_start(y);
        let Some(total) = self.overview.current else {
            self.max_scroll.set(0);
            ui.label(("当地人口未分配", "Local population unallocated"), [x, start, w, 22.], palette().muted);
            return;
        };
        let skin = ui.skin;
        if DIMENSIONS[self.dimension].0 == "labour" {
            let headers = [("类别", "Category"), ("人数", "People"), ("年工时", "Hours/year"),
                ("产能 / 自用", "Capacity / own use")];
            let count = |value: Option<u64>| value.map_or_else(|| "—".into(), |v| compact(v as f64, skin, 0));
            let rows = self.structure.labour.iter().map(|row| vec![
                if row.item.is_empty() { skin.choose(row.label.0, row.label.1).into() } else { row.item.clone() },
                count(row.people),
                count(row.hours),
                row.output.as_ref().map_or_else(String::new, |output| output.display(skin)),
            ]);
            self.table(ui, [x, start, w, (y + h - start).max(0.)], &headers,
                &[0.27, 0.16, 0.19, 0.38], self.structure.labour.len(), rows);
            return;
        }
        let chart = if self.dimension == 0 { (h - 180.).clamp(72., 150.) }
            else { (h - 180.).clamp(116., 158.).min((y + h - start).max(0.)) };
        let table_y = start + chart + 6.;
        let table_h = (y + h - table_y).max(0.);
        if self.dimension == 0 {
            self.draw_pyramid(ui, [x, start, w, chart]);
            let widths = [0.18, 0.205, 0.205, 0.205, 0.205];
            let headers = [("年龄", "Age"), ("男性", "Male"), ("女性", "Female"),
                ("未知性别", "Sex unknown"), ("人口比例", "Share")];
            let rows = std::iter::once((skin.choose("年龄未分组", "Unclassified age"), &self.structure.age_unassigned))
                .chain(self.structure.age.iter().map(|(label, counts)| (label.as_str(), counts)))
                .map(|(label, counts)| vec![label.into(), number(counts[0]), number(counts[1]),
                    number(counts[2]), share(counts.iter().sum(), total)]);
            self.table(ui, [x, table_y, w, table_h], &headers, &widths, self.structure.age.len() + 1, rows);
        } else if let Some(distribution) = self.structure.by_dimension.get(DIMENSIONS[self.dimension].0) {
            population_chart::draw_pie(ui, [x, start, w, chart], distribution, total);
            let headers = [("类别", "Category"), ("人数", "Residents"), ("比例", "Share")];
            let widths = [0.58, 0.25, 0.17];
            let groups = &distribution.groups;
            let rows = groups.iter().map(|group| vec![group.label(skin).into(), number(group.count), share(group.count, total)]);
            self.table(ui, [x, table_y, w, table_h], &headers, &widths, groups.len(), rows);
        }
    }

    fn draw_pyramid(&self, ui: &mut Surface<'_>, [x, y, w, h]: [f32; 4]) {
        ui.fill.rect(x, y, w, h, palette().shade);
        let axis = x + w / 2.;
        let pad = 28.;
        let bar = (w / 2. - pad).max(0.);
        let max = self.structure.pyramid_max;
        ui.label(("男性", "Male"), [x + 11., y + 3., 75., 16.], TEAL);
        ui.right(ui.word(("女性", "Female")), [x + w - 85., y + 3., 72., 16.], GOLD);
        if max == 0 {
            ui.center(ui.word(("没有年龄与性别联合数据", "No joint age and sex data")), [x, y + h / 2. - 9., w, 20.], palette().muted);
            return;
        }
        let label = if self.structure.age.len() > PYRAMID_ROWS {
            ("人数最多的六个年龄组", "Six largest age groups")
        } else {
            ("年龄组", "Age groups")
        };
        ui.center(ui.word(label), [x, y + 3., w, 16.], palette().muted);
        let span = ((h - 26.) / self.structure.pyramid.len() as f32).min(30.);
        for (i, &index) in self.structure.pyramid.iter().rev().enumerate() {
            let (label, values) = &self.structure.age[index];
            let top = y + 23. + i as f32 * span;
            let width = |value| bar * value as f32 / max as f32;
            ui.fill.rect(axis - pad - width(values[0]), top, width(values[0]), (span - 2.).max(1.), TEAL);
            ui.fill.rect(axis + pad, top, width(values[1]), (span - 2.).max(1.), GOLD);
            ui.center(label, [axis - pad, top - 2., 2. * pad, span], palette().muted);
        }
    }

    fn draw_needs(&self, ui: &mut Surface<'_>, [x, y, w, h]: [f32; 4]) {
        let classes = &self.needs.classes;
        let group = self.class.checked_sub(1).and_then(|i| classes.get(i));
        let filter = group.map_or(ui.word(("全部人口", "All residents")), |group| group.label(ui.skin));
        ui.fill.rect(x, y, w, 28., palette().shade);
        ui.label(("阶层", "Class"), [x + 7., y + 3., 65., 20.], palette().muted);
        ui.text(filter, [x + 72., y + 3., w - 220., 20.], palette().ivory);
        if let Some(group) = group {
            ui.right(&compact(group.count as f64, ui.skin, 0), [x + w - 149., y + 3., 77., 20.], palette().muted);
        }
        if !classes.is_empty() {
            ui.button(("‹", "‹"), [x + w - 63., y, 30., 28.], false);
            ui.button(("›", "›"), [x + w - 30., y, 30., 28.], false);
        }
        let rows = if let Some(group) = group {
            self.needs.by_class.get(&group.name).map(Vec::as_slice)
        } else {
            Some(self.needs.rows.as_slice())
        };
        let Some(rows) = rows.filter(|rows| !rows.is_empty()) else {
            let note = if self.overview.current.is_none() { ("当地人口未分配", "Local population unallocated") }
                else { ("暂无需求资料", "No needs data") };
            ui.label(note, [x + 2., y + 33., w - 4., 22.], palette().muted);
            return;
        };
        let headers = [("商品或服务", "Good or service"), ("人均需求", "Per person"),
            ("总需求", "Total need"), ("实际消费", "Actual use"), ("满足率", "Fulfilled")];
        let widths = [0.245, 0.218, 0.247, 0.166, 0.124];
        let skin = ui.skin;
        let values = rows.iter().map(|need| {
            let individual = (need.eligible != 0).then(|| need.quantity / need.eligible as f64);
            vec![need.service.map_or(need.label.as_str(), |label| skin.choose(label.0, label.1)).into(),
                quantity(individual, &need.unit, need.period, true, skin),
                quantity(Some(need.quantity), &need.unit, need.period, false, skin),
                "—".into(), "—".into()]
        });
        self.table(ui, [x, y + 34., w, (h - 34.).max(0.)], &headers, &widths, rows.len(), values);
    }

    fn draw_changes(&self, ui: &mut Surface<'_>, [x, y, w, h]: [f32; 4]) {
        let button = population_chart::mobility_button([x, y, w, h]);
        population_chart::draw_trends(ui, [x, y, w, button[1] - y - 5.], &self.days, self.chart_cursor);
        self.max_scroll.set(0);
        if button[1] + button[3] > y + h { return; }
        ui.button(if self.mobility_open { ("−  阶层流动", "−  Class mobility") }
            else { ("+  阶层流动", "+  Class mobility") }, button, false);
        let mut top = button[1] + 33.;
        if self.mobility_open && top + 52. <= y + h {
            let headers = [("原阶层", "From class"), ("新阶层", "To class"), ("人数", "Residents")];
            ui.row(&headers.map(|label| ui.word(label).to_owned()), &[0.38, 0.38, 0.24], [x, top, w, 23.], true);
            top += 24.;
            ui.label(("暂无流动记录", "No mobility records"), [x + 7., top, w - 14., 23.], palette().muted);
            top += 28.;
        }
        if top + 20. > y + h { return; }
        ui.label(("人口变动记录  ·  — 表示无数据", "Population changes  ·  — unavailable"),
            [x + 4., top, w - 8., 20.], palette().muted);
        top += 23.;
        let headers = [("日期", "Date"), ("出生", "Births"), ("死亡", "Deaths"), ("迁入", "In"),
            ("迁出", "Out"), ("记录净变", "Recorded net")];
        let widths = [0.20, 0.16, 0.16, 0.16, 0.16, 0.16];
        let rows = self.days.iter().rev().map(|day| {
            vec![short_date(day), event_count(day.births, day.journal_covers_day), event_count(day.deaths, day.journal_covers_day),
                event_count(day.immigration, day.journal_covers_day), event_count(day.emigration, day.journal_covers_day),
                if day.journal_covers_day { format!("{:+}", day.net()) } else { "—".into() }]
        });
        self.table(ui, [x, top, w, (y + h - top).max(0.)], &headers, &widths, self.days.len(), rows);
    }

    fn table<const N: usize>(
        &self, ui: &mut Surface<'_>, [x, y, w, h]: [f32; 4],
        headers: &[Words; N], widths: &[f32; N], len: usize, rows: impl Iterator<Item = Vec<String>>,
    ) {
        let visible = ((h - ROW_H) / ROW_H).floor().max(0.) as usize;
        let limit = len.saturating_sub(visible);
        self.max_scroll.set(limit);
        if h < ROW_H { return; }
        let row_w = if limit > 0 { w - 7. } else { w };
        let header = headers.map(|label| ui.word(label).to_owned());
        ui.row(&header, widths, [x, y, row_w, ROW_H], true);
        let first = self.scroll.min(limit);
        for (i, cells) in rows.skip(first).take(visible).enumerate() {
            ui.row(&cells, widths, [x, y + (i + 1) as f32 * ROW_H, row_w, ROW_H], false);
        }
        if limit > 0 && visible > 0 {
            let track = visible as f32 * ROW_H;
            let thumb = (track * visible as f32 / len as f32).max(13.);
            ui.fill.rect(x + w - 4., y + ROW_H, 3., track, palette().line);
            ui.fill.rect(x + w - 4., y + ROW_H + (track - thumb) * first as f32 / limit as f32, 3., thumb, palette().gold);
        }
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

    fn pair(&mut self, label: Words, value: &str, [x, y, w, h]: [f32; 4]) {
        self.label(label, [x + 4., y, w * 0.45, h], palette().muted);
        self.right(value, [x + w * 0.45, y, w * 0.55 - 5., h], palette().ivory);
    }

    fn row(&mut self, cells: &[String], widths: &[f32], [x, y, w, h]: [f32; 4], header: bool) {
        let theme = palette();
        self.fill.rect(x, y, w, h - 1., if header { theme.raised } else { theme.shade });
        let mut left = x;
        for (i, (value, fraction)) in cells.iter().zip(widths).enumerate() {
            let width = w * fraction;
            let area = [left + 5., y + 3., width - 10., h];
            let color = if header || value == "—" { theme.muted } else { theme.ivory };
            if i == 0 && self.market && !header { self.text(value, area, color); }
            else if i == 0 || header { self.market_note(value, area, color); }
            else {
                // Keep the complete value visible after compact unit formatting.
                let scale = ((area[2] - 1.) / self.skin.width(value, 0).max(1.)).clamp(0., 1.);
                self.skin.text_scaled(self.text, value, 0,
                    [area[0] + area[2], area[1] + 8. * (1. - scale), area[2]], color, scale, true);
            }
            left += width;
        }
    }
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
    let width = w / 5.;
    [x + (index % 5) as f32 * width, y + (index / 5) as f32 * 25., width - 3., 23.]
}

fn structure_start(y: f32) -> f32 {
    let [_, top, _, height] = dimension_rect(0., y, 0., DIMENSIONS.len() - 1);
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

fn share(count: u64, total: u64) -> String {
    if total == 0 { "—".into() } else { format!("{:.1}%", count as f64 / total as f64 * 100.) }
}

fn quantity(value: Option<f64>, unit: &str, period: NeedPeriod, per_person: bool, skin: &Skin) -> String {
    let Some(mut value) = value else { return "—".into(); };
    let unit = match (unit, per_person, value.abs()) {
        ("吨", true, _) if value >= 0.001 => { value *= 1_000.; "kg" }
        ("吨", true, _) => { value *= 1_000_000.; "g" }
        ("吨", false, _) => "t",
        ("千件", true, _) => { value *= 1_000.; skin.choose("件", "items") }
        ("百件", true, _) => { value *= 100.; skin.choose("件", "items") }
        ("百套", true, _) => { value *= 100.; skin.choose("套", "sets") }
        ("百匹", true, _) => { value *= 100.; skin.choose("匹", "bolts") }
        ("百箱", true, _) => { value *= 100.; skin.choose("箱", "cases") }
        ("百万支", true, _) => { value *= 1_000_000.; skin.choose("支", "pieces") }
        ("兆瓦时", true, _) => { value *= 1_000.; "kWh" }
        ("dwellings", _, _) => skin.choose("户", "homes"),
        ("visits" | "trips", _, _) => skin.choose("次", "trips"),
        ("places", _, _) => skin.choose("位", "seats"),
        _ => unit,
    };
    let suffix = match period {
        NeedPeriod::Day => skin.choose("/日", "/d"),
        NeedPeriod::Year => skin.choose("/年", "/yr"),
        NeedPeriod::Occupancy => "",
    };
    format!("{} {unit}{suffix}", magnitude(value, skin))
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
    // The installed administrative atlas may also register extra city anchors.
    let atlas = crate::map_release::root(data).join("world.json").is_file();
    if atlas { assert!(count >= 230, "atlas: {count}"); } else { assert_eq!(count, 230); }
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
        for (i, &(section, _)) in MARKET_SECTIONS.iter().enumerate() {
            panel.click_control(size, [(x + w * (i as f32 + 0.5) / 6.).into(), (y + 11.).into()]);
            assert!(panel.market.section == section);
        }
        let [left, right] = product_arrows(x, y, w);
        for ([x, y, _, _], expected) in [(left, 1), (right, 0)] {
            panel.click_control(size, [(x + 1.).into(), (y + 1.).into()]);
            assert_eq!(panel.market.product, expected);
        }
        assert_eq!(Panel::for_session(false).market_sections().len(), 4);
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
        let credit = MarketDebugCredit {
            banks: 12, capital_paid: 10_000, principal_issued: 4_000, principal_repaid: 750, interest_received: 30,
        };
        let pools = MarketCashPools { banks_and_credit: 6_780, ..Default::default() };
        let report = CreditReport::new(&credit, &pools);
        assert_eq!(report.banks, 12);
        assert!(report.balanced);
        assert_eq!(report.rows.each_ref().map(|(_, value)| value.as_str()),
            ["100.00", "40.00", "7.50", "0.30", "67.80", "67.80", "0.00"]);

        let other = MarketCashPools { banks_and_credit: 6_781, ..pools };
        let mismatch = CreditReport::new(&credit, &other);
        assert!(!mismatch.balanced);
        assert_eq!(mismatch.rows[5].1, "67.81");
        assert_eq!(mismatch.rows[6].1, "-0.01");
    }

    #[test]
    fn daily_monitor_is_read_only_and_resets_on_exit() {
        let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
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
        panel.click_control(size, [f64::from(x + w * 0.875), f64::from(y + 12.)]);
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
