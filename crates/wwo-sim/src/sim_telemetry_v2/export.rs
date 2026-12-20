use super::{HealthReport, Rejection};

type Row = [String; 9];

impl HealthReport<'_> {
    fn report_rows(&self) -> Vec<Row> {
        let row = |section: &str, subject: &str, industry: &str, good: &str, metric: &str, value: String| {
            [section.into(), subject.into(), industry.into(), good.into(), metric.into(), value, String::new(), String::new(), String::new()]
        };
        let mut rows = vec![row("coverage", "", "", "", "days_observed", self.days_observed.to_string())];
        for &((industry, factory, good), stat) in &self.shortage_top {
            rows.push(row("factory_shortage", factory, industry, good, "factory_days", stat.factory_days.to_string()));
            rows.push(row("factory_shortage", factory, industry, good, "single_input_days", stat.single_input_days.to_string()));
        }
        for (section, items) in [("stockpile", &self.stock_top), ("market_shortage", &self.unfilled_top)] {
            for (good, g) in items {
                rows.push([section.into(), String::new(), String::new(), (*good).into(), "produced".into(), g.produced.to_string(), g.shipped.to_string(), g.consumed.to_string(), g.stock_to_output_percent().map(|x| format!("{x:.6}")).unwrap_or_default()]);
                rows.push(row(section, "", "", good, "closing_stock", g.closing_stock.map(|x| x.to_string()).unwrap_or_default()));
                rows.push(row(section, "", "", good, "unfilled_units", g.unfilled_units.to_string()));
            }
        }
        for (&reason, &count) in &self.rejections {
            let name = match reason {
                Rejection::CashDownPayment => "cash_down_payment",
                Rejection::Collateral => "collateral",
                Rejection::BankReserves => "bank_reserves",
                Rejection::TransportLeadTime => "transport_lead_time",
            };
            rows.push(row("retrofit_rejection", name, "", "", "count", count.to_string()));
        }
        rows.push(row("monetary", "", "", "", "suspension_issuer_days", self.suspension_issuer_days.to_string()));
        for (band, count) in ["0–25%", "25–50%", "50–75%", "75–100%", "100%+", "unknown"].into_iter().zip(self.reserve_bands) {
            rows.push(row("reserve_distribution", band, "", "", "issuer_days", count.to_string()));
        }
        for &(region, count) in &self.famine_top {
            rows.push(row("famine", region, "", "", "deaths", count.to_string()));
        }
        rows
    }

    pub fn to_csv(&self) -> String {
        let mut out = String::from("section,subject,industry,good,metric,value,shipped,consumed,stock_to_output_pct\r\n");
        for row in self.report_rows() {
            out.push_str(&row.map(|s| csv(&s)).join(","));
            out.push_str("\r\n");
        }
        out
    }

    pub fn to_markdown(&self) -> String {
        let mut out = String::from("# 年度经济体检\n\n");
        let mut section = String::new();
        for row in self.report_rows() {
            if row[0] != section {
                section.clone_from(&row[0]);
                let title = match section.as_str() {
                    "coverage" => "观测覆盖",
                    "factory_shortage" => "缺料厂日",
                    "stockpile" => "积压商品",
                    "market_shortage" => "短缺商品",
                    "retrofit_rejection" => "技改与融资拒绝",
                    "monetary" => "停兑",
                    "reserve_distribution" => "准备率分布",
                    "famine" => "饥荒死亡",
                    _ => unreachable!(),
                };
                out.push_str(&format!("\n## {title}\n\n| 对象 | 行业 | 商品 | 指标 | 数值 | 发运 | 下游消耗 | 库存/产出% |\n|---|---|---|---|---:|---:|---:|---:|\n"));
            }
            out.push_str("| ");
            out.push_str(&row[1..].iter().map(|s| markdown(s)).collect::<Vec<_>>().join(" | "));
            out.push_str(" |\n");
        }
        out
    }
}

fn csv(s: &str) -> String {
    if s.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

fn markdown(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' | '\n' => out.push(' '),
            '|' | '\\' | '[' | ']' | '*' | '_' | '`' => { out.push('\\'); out.push(c); }
            _ => out.push(c),
        }
    }
    out
}

