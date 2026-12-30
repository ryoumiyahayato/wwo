//! Presentation only. Ledger, offers and saves keep integer centimes.
//! One centime represents 9/3100 g of fine gold.
use crate::{administrative::AdminId, formal_bootstrap::InitialWorld};

#[derive(Clone, Copy)]
pub struct Currency {
    pub name: &'static str,
    pub symbol: &'static str,
    numerator: i128,
    denominator: i128,
}

// Fine gold per major unit, in grams as a fraction.
fn gold(name: &'static str, symbol: &'static str, n: i128, d: i128) -> Currency {
    Currency { name, symbol, numerator: 9 * d, denominator: 3100 * n }
}

fn usd(name: &'static str, symbol: &'static str, thousandths: i128) -> Currency {
    gold(name, symbol, 1_504_632 * thousandths, 1_000_000_000)
}

// Fine silver in micrograms at the January 1900 Mexican dollar quotation.
fn silver(name: &'static str, symbol: &'static str, micrograms: i128) -> Currency {
    gold(name, symbol, 1_504_632 * 464 * micrograms, 1_000_000_000 * 24_440_000)
}

impl Currency {
    // A column with a single header stays in pounds. Standalone amounts
    // below one pound use the contemporary 20-shilling subdivision.
    fn denomination(self, centimes: i128) -> Self {
        if self.symbol == "£" && centimes != 0 && centimes.abs() * self.numerator < self.denominator {
            Self { name: "先令", symbol: "s", numerator: 20 * self.numerator, ..self }
        } else { self }
    }

    pub fn number(self, centimes: impl Into<i128>) -> String {
        let centimes = centimes.into();
        let n = centimes.abs() * self.numerator;
        // Keep small wages and prices visible, including a single centime.
        let (scale, digits) = if n != 0 && n < self.denominator / 10 { (10_000, 4) } else { (100, 2) };
        let rounded = n / self.denominator * scale
            + (n % self.denominator * scale + self.denominator / 2) / self.denominator;
        let sign = if centimes < 0 { "−" } else { "" };
        format!("{sign}{}.{:0digits$}", rounded / scale, rounded % scale)
    }

    // Chart averages already contain fractional centimes.
    pub fn average(self, centimes: f64) -> f64 {
        centimes * self.numerator as f64 / self.denominator as f64
    }

    pub fn amount(self, centimes: i64) -> String {
        self.localized(centimes, false)
    }

    /// Keep all three figures in the same unit, including a zero reserve.
    pub fn account_line(self, label: &str, cash: i64, held: i64, free: i64) -> String {
        let unit = self.denomination(i128::from(cash));
        format!("{label} {} {}    冻结 {} {}    可用 {} {}", unit.number(cash), unit.name,
            unit.number(held), unit.name, unit.number(free), unit.name)
    }

    /// Military obligations can exceed the range of an individual cash posting.
    pub fn ledger_amount(self, centimes: i128) -> String {
        if self.symbol == "Fr" || self.symbol == currency("kingdom_of_nepal").symbol
            || centimes.checked_abs().and_then(|v| v.checked_mul(self.numerator)).is_none() {
            let n = centimes.unsigned_abs();
            return format!("{}{}.{:02} 记账法郎", if centimes < 0 { "−" } else { "" }, n / 100, n % 100);
        }
        if let Ok(value) = i64::try_from(centimes) { return self.amount(value); }
        format!("{} {}", self.number(centimes), self.name)
    }

    pub fn signed(self, centimes: impl Into<i128>) -> String {
        let centimes = centimes.into();
        let money = self.denomination(centimes);
        format!("{}{} {}", if centimes >= 0 { "+" } else { "" }, money.number(centimes), money.name)
    }

    pub fn localized(self, centimes: i64, english: bool) -> String {
        let money = self.denomination(i128::from(centimes));
        format!("{} {}", money.number(centimes), if english { money.symbol } else { money.name })
    }
}

// Mint parities, not paper exchange rates. Silver and non-gold quotations:
// US Director of the Mint, Annual Report 1900, pp. 304–305
// https://fraser.stlouisfed.org/files/docs/publications/treasar/pages/59129_1900-1904.pdf#page=106
// The Qing unit is the Haikwan tael at the Jan 1 valuation ($0.703).
pub fn currency(unit: &str) -> Currency {
    let id = unit.strip_prefix("market:legacy_aggregate:").or_else(|| unit.strip_prefix("market:")).unwrap_or(unit);
    let id = id.strip_prefix("state:").unwrap_or(id);
    let franc = |name, symbol| gold(name, symbol, 9, 31);
    match id {
        "russian_empire" | "emirate_of_bukhara" | "khanate_of_khiva" => gold("卢布", "Rbl", 774_234, 1_000_000),
        "sweden_norway_union" | "kingdom_of_denmark" | "iceland_under_denmark" => gold("克朗", "kr", 1000, 2480),
        "german_empire" | "cshapes_gw_460" | "cshapes_gw_470" | "cshapes_gw_565" | "cshapes_gw_912" =>
            gold("马克", "M", 1000, 2790),
        "austria_hungary" | "cshapes_gw_3461" | "cshapes_gw_3462" | "principality_of_montenegro" =>
            gold("克朗", "K", 1000, 3280),
        "british_isles_1900" | "south_african_republic" | "orange_free_state" | "cshapes_gw_31"
        | "cshapes_gw_51" | "cshapes_gw_52" | "cshapes_gw_53" | "cshapes_gw_110" | "cshapes_gw_338"
        | "cshapes_gw_420" | "cshapes_gw_451" | "cshapes_gw_452" | "cshapes_gw_552" | "cshapes_gw_553"
        | "cshapes_gw_561" | "cshapes_gw_562" | "cshapes_gw_570" | "cshapes_gw_571" | "cshapes_gw_572"
        | "cshapes_gw_901" | "cshapes_gw_902" | "cshapes_gw_903" | "cshapes_gw_904" | "cshapes_gw_905"
        | "cshapes_gw_906" | "cshapes_gw_911" | "cshapes_gw_920" | "cshapes_gw_940" | "cshapes_gw_950"
        | "cshapes_gw_4781" | "cshapes_gw_4783" | "cshapes_gw_4784" | "cshapes_gw_5518" | "cshapes_gw_5519" =>
            gold("英镑", "£", 732_238, 100_000),
        "cshapes_gw_750" | "cshapes_gw_780" | "cshapes_gw_781" | "cshapes_gw_590" | "cshapes_gw_500"
        | "cshapes_gw_501" | "cshapes_gw_510" | "cshapes_gw_521" | "cshapes_gw_5200"
        | "sultanate_of_zanzibar" | "trucial_states" | "sultanate_of_muscat_oman" =>
            gold("卢比", "Rs", 732_238, 1_500_000),
        "kingdom_of_netherlands" | "cshapes_gw_115" | "cshapes_gw_850" => gold("盾", "fl", 6048, 10_000),
        "kingdom_of_portugal" | "cshapes_gw_402" | "cshapes_gw_404" | "cshapes_gw_540"
        | "cshapes_gw_541" | "cshapes_gw_860" => usd("米尔雷斯", "mil-réis", 1080),
        "kingdom_of_spain" | "cshapes_gw_411" | "cshapes_gw_610" => franc("比塞塔", "Pta"),
        "kingdom_of_italy" | "cshapes_gw_531" => franc("里拉", "L"),
        "kingdom_of_serbia" => franc("第纳尔", "din"),
        "kingdom_of_greece" => franc("德拉克马", "Dr"),
        "principality_of_bulgaria" => franc("列弗", "lev"),
        "kingdom_of_romania" => franc("列伊", "lei"),
        "ottoman_empire" => gold("奥斯曼里拉", "LT", 6615, 1000),
        "persia_qajar" => usd("克朗", "kran", 79),
        "khedivate_of_egypt" | "cshapes_gw_625" => usd("埃及镑", "E£", 4943),
        "qing_empire" => usd("关平银两", "Hk.Tls", 703),
        "empire_of_japan" | "taiwan_under_japan" => gold("日元", "¥", 3, 4),
        "korean_empire" => silver("两", "yang", 4_850_000),
        "kingdom_of_siam" => silver("铢", "tical", 15_292_000 * 29 / 32),
        "cshapes_gw_811" | "cshapes_gw_812" | "cshapes_gw_815" => silver("皮阿斯特", "piastre", 24_300_000),
        "cshapes_gw_821" | "cshapes_gw_822" | "cshapes_gw_823" | "cshapes_gw_824"
        | "cshapes_gw_827" | "cshapes_gw_840" | "sultanate_of_brunei" | "mexican_republic" =>
            usd("银元", "$", 464),
        "united_states_1900" | "cshapes_gw_3" | "cshapes_gw_4" | "cshapes_gw_6" | "dominican_republic_1900"
        | "cshapes_gw_80" | "republic_of_liberia" => usd("美元", "$", 1000),
        "dominion_of_canada" => usd("加元", "C$", 1000),
        "colony_of_newfoundland" => usd("纽芬兰元", "N$", 1014),
        "cuba_occupation_1900" => usd("比索", "$", 926),
        "haiti_1900" => usd("古德", "G", 965),
        "guatemala_1900" | "honduras_1900" | "el_salvador_1900" | "nicaragua_1900"
        | "republic_of_colombia_1900" => usd("比索", "$", 427),
        "costa_rica_1900" => usd("科朗", "colón", 465),
        "venezuela_1900" => franc("玻利瓦尔", "Bs"),
        "ecuador_1900" => usd("苏克雷", "S/", 427),
        "peru_1900" => usd("索尔", "S/", 427),
        "brazil_1900" => usd("米尔雷斯", "mil-réis", 546),
        "bolivia_1900" => usd("玻利维亚诺", "Bs", 427),
        "chile_1900" => usd("比索", "$", 365),
        "argentina_1900" => usd("比索", "$", 965),
        "uruguay_1900" => usd("比索", "$", 1034),
        "paraguay_1900" => gold("金比索", "$", 45, 31),
        // Numista 20872, 22984, 87512, 33988. Mohar estimated by gross
        // silver coin weight because the precise fineness is unavailable.
        "moroccan_sultanate" => silver("里亚尔", "rial", 29_116_000 * 9 / 10),
        "ethiopian_empire" => silver("比尔", "birr", 28_075_000 * 835 / 1000),
        "emirate_of_afghanistan" => silver("卢比", "Rs", 4_600_000),
        "kingdom_of_nepal" => silver("莫哈尔（估）", "mohar est.", 5_590_000),
        "kingdom_of_bhutan" => gold("德布卢比", "deb", 732_238, 3_000_000),
        _ => franc("法郎", "Fr"),
    }
}

impl InitialWorld {
    pub fn currency_at(&self, place: &str) -> Currency {
        currency(self.market_unit_at(place).unwrap_or(self.opening_source()))
    }

    pub fn local_currency(&self) -> Currency {
        self.player_current_place().map_or_else(|| currency(self.opening_source()), |p| self.currency_at(p))
    }

    pub fn organization_currency(&self, id: &str) -> Currency {
        self.regime_legal_polity(id).or_else(|| self.organization(id).map(|o| o.unit.as_str()))
            .map_or_else(|| self.local_currency(), currency)
    }

    pub fn district_currency(&self, id: AdminId) -> Currency {
        let state = self.administration().get(id);
        state.and_then(|s| s.controlling_government_org_id.as_deref())
            .and_then(|org| self.regime_legal_polity(org))
            .or_else(|| state?.legal_polity_id.as_deref())
            .or_else(|| self.district_government_scaffold(id).map(|s| s.polity.as_str()))
            .or_else(|| state?.market_scope.as_ref().map(|s| s.domestic_market_id.as_str()))
            .map_or_else(|| self.local_currency(), currency)
    }
}
