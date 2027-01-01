//! Read-only evidence for the original Margherita operator. No mineral key,
//! market offer or railway permit follows from a historical survey.
use super::{FieldBook, ONE_WAY, Working};

// GSI Memoirs 41, pp.17–18, reporting Mallet (1875). The later Harris
// estimate covers different depths on the same ground. Neither is a
// remaining recoverable quantity. Production before opening is incomplete
// and field-wide, so never subtract it from one seam or create a deposit.
// AOC prospectus, Economist, 6 May 1899, scan 36 p.676. Imperial Gazetteer, Eastern
// Bengal and Assam, p.79: imported miners and their 1903 wage observations
// cannot establish a local roster, wages paid or a coal transfer to AOC.
const LEASE: &str = "马库姆煤田自1881年起由阿萨姆铁路贸易公司承租。1899年分出的石油业务没有煤矿收款户和矿工薪册，炼厂不能自行提煤。";
// GSI Records 32(1), table 17, pp.35–36. Keep the printed unit. Do not
// assign the whole field's 1898 output to the Tirap–Namdang section.
const SURVEY: &str = "1875年马利特估测，蒂拉普河与南当河之间自露头向下400英尺内至少有煤18,000,000 tons。1898年全煤田采出202,178 tons。两项沿用原表单位，分区剩余可采量未核定。";

impl FieldBook {
    /// Caller checks original ownership, closed books and access to the
    /// observer's published quote. Shelf and private fuel never offset.
    pub(crate) fn makum_notes(
        &self,
        quote: Option<(i64, i64, i64)>,
        paid_coal_kg: i64,
        batch_coal_kg: i64,
    ) -> Vec<String> {
        let mut notes = vec![LEASE.to_owned(), SURVEY.to_owned()];
        if let Some((minute, stock, price)) = quote {
            notes.push(format!("第 {minute} 分钟马尔盖里塔公报，煤存 {stock} 千克，每吨 {price} 生丁。工业已订料优先，公报不保证成交。"));
        } else {
            notes.push("尚无可查的马尔盖里塔煤价和库存公报。".to_owned());
        }
        if batch_coal_kg > 0 {
            let gap = batch_coal_kg.saturating_sub(paid_coal_kg).max(0);
            notes.push(format!("厂内已付煤料 {paid_coal_kg} 千克，现工艺首批需 {batch_coal_kg} 千克，尚需另购 {gap} 千克。"));
        }
        let rail = self.rail.as_deref();
        let waiting = self.waiting_kg.floor() as i64;
        let tank = self.received_stock();
        notes.push(format!("迪格博伊井仓待运原油 {waiting} 千克，厂罐已卸余油 {tank} 千克。专列只运井油，不能从煤矿捎煤。"));
        if let Some(work) = rail.and_then(|r| r.active.as_ref()) {
            notes.push(receipt(work));
        } else if waiting > 0 {
            notes.push(format!("井仓尚未签出空车。须另购往返用煤 {} 千克，付得起两程运费及装卸工钱，并有两程车位。", 2 * ONE_WAY));
        }
        if let Some(last) = rail.and_then(|r| r.last.as_ref()) {
            notes.push(receipt(last));
        }
        notes
    }
}

fn receipt(work: &Working) -> String {
    // A single coal purchase on the empty ticket covers both directions.
    let mut note = format!("空车票 {}，第 {} 分钟购煤 {} 千克，实付 {} 生丁，去程运费 {} 生丁。",
        work.empty.id, work.empty.minute, 2 * ONE_WAY, work.coal_cost, work.empty.fare);
    if let Some(back) = &work.loaded {
        note.push_str(&format!("回程票 {}，装原油 {} 千克，运费 {} 生丁，装车工资 {} 生丁。",
            back.id, work.kg, back.fare, work.load_pay));
        if let Some((minute, wages)) = work.unloaded {
            note.push_str(&format!("第 {minute} 分钟签收，卸车工资 {wages} 生丁。"));
        } else {
            note.push_str("尚未卸入厂罐。");
        }
    } else {
        note.push_str(&format!("尚未装油，车上留回程煤 {} 千克。", work.return_coal_kg));
    }
    note
}
