//! 1896 works description, https://infodon.org.ua/uzovka/1014.
//! The reported ore mix is for ironmaking, not an assay of a steel charge.
//! New International Encyclopaedia, Iron and Steel, Metallurgy of, acid
//! open hearth: phosphorus and sulphur must be known before charging.
pub(crate) const FIRM: &str = "firm:new_russia_yuzovka";

pub(crate) fn notes(output_kg: Option<i64>, ore: Option<(i64, i64)>, pig: Option<(i64, i64)>) -> Vec<String> {
    let mut rows = vec![
        "尤佐夫卡原装酸性平炉 11 座（1896 年厂志）。高炉用矿约三分之一本地矿、三分之二克里沃罗格矿。".into(),
    ];
    if let Some(kg) = output_kg {
        rows.push(format!("本厂上班高炉产出生铁 {kg} 千克。实产量不代表厂内留存。"));
    }
    for (name, quote) in [("铁矿石", ore), ("生铁", pig)] {
        rows.push(match quote {
            Some((minute, kg)) => format!("尤佐夫卡市场公报 · 第 {minute} 分钟 · {name}库存 {kg} 千克"),
            None => format!("尤佐夫卡市场 · {name}库存未知"),
        });
    }
    rows.push("酸性平炉缺可追溯的炉料批次与磷硫记录。同厂出铁和市场混仓均不能证明合格，平炉暂不能装料。".into());
    rows
}
