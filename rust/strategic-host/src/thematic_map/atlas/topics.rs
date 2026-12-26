//! A single catalogue supplies the selector, the map key and the district inspector.
use self::Topic::*;

pub(crate) type Label = (&'static str, &'static str);
pub(crate) fn tr(text: Label, english: bool) -> &'static str {
    if english { text.1 } else { text.0 }
}

pub(crate) const SECTIONS: &[Label] = &[
    ("人口社会", "Society"), ("政区外交", "States"), ("工商市场", "Economy"),
    ("民生战事", "Welfare & war"), ("自然地理", "Physical"), ("农林土地", "Land use"),
];

#[derive(Clone, Copy)]
pub(crate) enum Scale {
    Class,
    Number(&'static [f64], Label),
}
use Scale::*;

const PERCENT: Scale = Number(&[20., 40., 60., 80.], ("%", "%"));
const COUNT: Scale = Number(&[1., 2., 3., 5.], ("家", " firms"));
const PEOPLE: Scale = Number(&[10000., 50000., 250000., 1000000.], ("人", " people"));
const MONEY: Scale = Number(&[10000., 100000., 1000000., 10000000.], ("货币分", " cents"));
const LEDGER: Label = ("政区 · 常住人口账", "District · resident ledger");
const GROUP: Label = ("政区 · 人口分类及迁移账", "District · census & migration");
const ADMIN: Label = ("政区 · 行政登记", "District · administration");
const RELATIONS: Label = ("实控政府 · 双边外交记录", "Controller · bilateral record");
const INDUSTRY: Label = ("政区 · 工厂登记与日结", "District · industrial ledger");
const MARKET: Label = ("所属市场 · 经济汇总", "Market · economic accounts");
const COVERAGE: Label = ("政区 · 供给可达模型", "District · modelled reach");
const HOUSEHOLDS: Label = ("所属市场 · 住户日结", "Market · household close");
const WAR: Label = ("政区 · 战争影响日结", "District · war effects");
const LAND: Label = ("政区 · 开局地理资料", "District · opening geography");
const CROP: Label = ("有效种植区 · 当日农事模拟", "Active crop districts · simulation");

macro_rules! catalogue {
    ($($id:ident $section:literal $zh:literal $en:literal $source:ident $value:expr;)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Topic { $($id,)+ }
        impl Topic {
            pub(crate) const ALL: &'static [Topic] = &[$($id,)+];
            pub(crate) fn section(self) -> usize { match self { $($id => $section,)+ } }
            pub(crate) fn title(self, english: bool) -> &'static str {
                match self { $($id => tr(($zh, $en), english),)+ }
            }
            pub(crate) fn source(self, english: bool) -> &'static str {
                match self { $($id => tr($source, english),)+ }
            }
            pub(super) fn scale(self) -> Scale { match self { $($id => $value,)+ } }
        }
    };
}

catalogue! {
    Residents 0 "常住人口" "Residents" LEDGER PEOPLE;
    Urban 0 "城镇人口" "Urban residents" LEDGER PEOPLE;
    UrbanShare 0 "城镇人口占比" "Urban share" LEDGER PERCENT;
    Literacy 0 "识字率估计" "Estimated literacy" GROUP PERCENT;
    Culture 0 "主导文化" "Leading culture" GROUP Class;
    Language 0 "主要语言" "Leading language" GROUP Class;
    Religion 0 "主导信仰" "Leading faith" GROUP Class;
    Jurisdiction 1 "法理归属" "Legal polity" ADMIN Class;
    Control 1 "实控政府" "Controller" ADMIN Class;
    Occupied 1 "占领与争夺" "Occupation" ADMIN Class;
    Borders 1 "政区界来源" "Boundary source" ADMIN Class;
    Relations 1 "外交关系值" "Relations" RELATIONS Number(&[-20., 0., 1., 20.], ("分"," pts"));
    Treaties 1 "双边关系" "Bilateral status" RELATIONS Class;
    Embargo 1 "贸易禁运" "Embargoes" RELATIONS Class;
    Plants 2 "登记工厂" "Registered plants" INDUSTRY COUNT;
    Operating 2 "当日开工厂" "Operating plants" INDUSTRY COUNT;
    Capacity 2 "市场能力指数" "Market capacity" MARKET PERCENT;
    Reach 2 "供给可达度" "Supply reach" COVERAGE Number(&[50., 65., 80., 95.], ("%", "%"));
    Shortage 2 "短缺压力指数" "Shortage pressure" MARKET PERCENT;
    Turnover 2 "市场日销售额" "Daily sales" MARKET MONEY;
    Firms 2 "活跃企业" "Active firms" MARKET COUNT;
    Credit 2 "信贷本金余额" "Credit principal" MARKET MONEY;
    Nutrition 3 "营养水平" "Nutrition" HOUSEHOLDS Number(&[80.,95.,99.,100.], ("%", "%"));
    Needs 3 "基本需求满足" "Basic needs met" HOUSEHOLDS Number(&[80.,95.,99.,100.], ("%", "%"));
    Health 3 "市政卫生公告" "Health notices" HOUSEHOLDS Class;
    WarStatus 3 "实控政府交战" "War status" ADMIN Class;
    Fatigue 3 "战争疲劳" "War exhaustion" WAR PERCENT;
    Draft 3 "征兵压力" "Draft pressure" WAR PERCENT;
    Antiwar 3 "反战压力" "Antiwar pressure" WAR PERCENT;
    Climate 4 "气候区" "Climate zone" LAND Class;
    Rain 4 "年降水量" "Annual rainfall" LAND Number(&[250., 500., 1000., 2000.], ("毫米", " mm"));
    Elevation 4 "平均海拔" "Mean elevation" LAND Number(&[100., 500., 1500., 3000.], ("米", " m"));
    Slope 4 "平均坡度" "Mean slope" LAND Number(&[2., 5., 15., 30.], ("°", "°"));
    Moisture 4 "湿润指数" "Moisture index" LAND PERCENT;
    Desert 4 "气候沙漠占比" "Desert share" LAND PERCENT;
    Frozen 4 "多年冻土占比" "Permafrost" LAND PERCENT;
    Coast 4 "沿海陆格占比" "Coastal cells" LAND PERCENT;
    Soil 5 "土壤肥力指数" "Soil fertility" LAND PERCENT;
    Forest 5 "森林占比" "Forest share" LAND PERCENT;
    Grass 5 "自然草地占比" "Grassland" LAND PERCENT;
    Fields 5 "耕地占比" "Cropland" LAND PERCENT;
    Pasture 5 "牧地占比" "Pasture" LAND PERCENT;
    Phase 5 "农事阶段" "Crop phase" CROP Class;
    Shock 5 "农事灾害" "Crop shocks" CROP Class;
    Markets 6 "市场分布" "Markets" MARKET Class;
}

impl Topic {
    pub(crate) fn diplomatic(self) -> bool { matches!(self, Relations | Treaties | Embargo) }
    pub(crate) fn market_snapshot(self) -> bool {
        matches!(self, Markets | Capacity | Reach | Shortage | Turnover | Firms | Credit)
    }
    pub(crate) fn geography(self) -> bool { matches!(self.section(), 4 | 5) && !matches!(self, Phase | Shock) }
    pub(super) fn axis(self) -> Option<&'static str> {
        match self {
            Culture => Some("culture"), Language => Some("language"), Religion => Some("religion"),
            _ => None,
        }
    }
}
