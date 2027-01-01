//! Population charts and their optional detailed tables use the same published report.
use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum NeedCategory { #[default] All, Food, Energy, Daily, Industry }

impl NeedCategory {
    pub(super) fn for_item(id: &str) -> Self {
        match id {
            "bread" | "flour" | "rice" | "maize" | "potatoes" | "rye" | "pulses" | "vegetables"
            | "meat" | "fish" | "milk" | "butter" | "vegetable_oil" | "salt" | "sugar"
            | "preserved_food" | "tea" | "coffee" | "cocoa" => Self::Food,
            "coal" | "kerosene" | "wood_fuel" | "electricity_service" | "candles_matches" => Self::Energy,
            "glass" | "copper" | "fine_clothing" | "silk_goods" | "jewelry_watches" | "porcelain_fine_glass"
            | "perfume_cosmetics" | "cigars" | "tobacco" | "fine_wine_spirits" => Self::Industry,
            // Ordinary clothes, household goods and non-market daily services.
            _ => Self::Daily,
        }
    }
}

const CATEGORIES: [(NeedCategory, Words); 5] = [
    (NeedCategory::All, ("全部", "All")),
    (NeedCategory::Food, ("主食与食品", "Staples & food")),
    (NeedCategory::Energy, ("能源与燃料", "Energy & fuel")),
    (NeedCategory::Daily, ("衣着与日用", "Clothing & daily use")),
    (NeedCategory::Industry, ("工业与高档", "Industry & luxury")),
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum NeedOrder { #[default] Basket, LeastMet, MostMet, Demand }

impl NeedOrder {
    fn compare(self, a: &Need, b: &Need) -> std::cmp::Ordering {
        let key = |row: &Need| match self {
            Self::Demand => row.checkout.map(|c| c.daily_demand),
            Self::LeastMet | Self::MostMet => row.checkout.and_then(|c| c.fulfillment_bp).map(f64::from),
            Self::Basket => None,
        };
        // Unreported observations follow genuine zeros in either direction.
        match (key(a), key(b)) {
            (Some(a), Some(b)) if self == Self::LeastMet => a.total_cmp(&b),
            (Some(a), Some(b)) => b.total_cmp(&a),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
    }
}

const NEED_HEADER: f32 = 85.;
const SCROLL_GUTTER: f32 = 7.;
const DETAIL_WIDTHS: [f32; 6] = [0.18, 0.17, 0.17, 0.17, 0.17, 0.14];

fn class_arrows([x,y,w,_]: [f32;4]) -> [[f32;4];2] {
    [[x+w-63.,y,30.,28.], [x+w-30.,y,30.,28.]]
}

fn category_button([x,y,w,_]: [f32;4], i: usize) -> [f32;4] {
    section_rect(x,y+32.,w,i,CATEGORIES.len())
}

// Item, per-person basket, total basket, checkout demand, consumption, fulfillment.
fn need_columns([x,y,w,_]: [f32;4], details: bool) -> [[f32;4];6] {
    let w = w - SCROLL_GUTTER;
    let column = |left: f32, span: f32| [x+w*left,y+NEED_HEADER,w*span-2.,ROW_H-1.];
    if details {
        std::array::from_fn(|i| column(DETAIL_WIDTHS[..i].iter().sum(),DETAIL_WIDTHS[i]))
    } else {
        [column(0.,0.18),[0.;4],column(0.18,0.23),column(0.41,0.18),column(0.59,0.18),column(0.77,0.23)]
    }
}

fn need_number(ui: &mut Surface<'_>, value: &str, [x,_,w,_]: [f32;4], y: f32, color: Color) {
    let width = w - 8.;
    let scale = ((width - 1.) / ui.skin.width(value,0).max(1.)).clamp(0.,1.);
    ui.skin.text_scaled(ui.text,value,0,[x+w-3.,y+8.*(1.-scale),width],color,scale,true);
}

fn need_tooltip(ui: &mut Surface<'_>, [x,y,w,h]: [f32;4], row: f32, step: f32,
    point: [f64;2], lines: &[String]) {
    // Anchor to the row edge so moving the pointer within a row cannot flip the hint vertically.
    let above = row-y;
    let below = y+h-row-step;
    let readable = lines.len() as f32*17. + 10.;
    // On a short panel, keep at least a readable line height on the side away from the cursor.
    let height = (above.max(below)-3.).max(readable).min(h+NEED_HEADER+ROW_H);
    let top = if above >= below { y.min(y+h-height) } else { y+h-height };
    let edge = if above >= below { top+height } else { top };
    tooltip(ui,[x,top,w,height],[point[0],f64::from(edge)],lines);
}

fn chart_rows(panel: &Panel, ui: &mut Surface<'_>, area: [f32;4], count: usize) -> (usize,usize,f32) {
    visible_rows(panel,ui,area,count,29.,45.)
}

fn visible_rows(panel: &Panel, ui: &mut Surface<'_>, [x,y,w,h]: [f32;4], count: usize,
    min_height: f32, max_height: f32) -> (usize,usize,f32) {
    let visible = ((h / min_height).floor().max(1.) as usize).min(count);
    let limit = count - visible;
    panel.max_scroll.set(limit);
    let first = panel.scroll.min(limit);
    let step = (h / visible.max(1) as f32).min(max_height);
    if limit > 0 {
        let thumb = (h * visible as f32 / count as f32).max(10.).min(h);
        ui.fill.rect(x+w-4., y, 3., h, palette().line);
        ui.fill.rect(x+w-4., y + (h-thumb) * first as f32 / limit as f32, 3., thumb, palette().gold);
    }
    (first, visible, step)
}

impl Panel {
    pub(super) fn draw_structure(&self, ui: &mut Surface<'_>, [x,y,w,h]: [f32;4]) {
        for (i, &(_,label)) in DIMENSIONS.iter().enumerate() {
            ui.button(label, dimension_rect(x,y,w,i), self.dimension == i);
        }
        let top = structure_top(y,w);
        let area = [x,top,w,(y+h-top).max(0.)];
        if area[3] < 22. { return; }
        let Some(total) = self.overview.current.filter(|&n| n > 0) else {
            ui.label(("暂无人口资料","No population data"), area, palette().muted);
            return;
        };
        let key = DIMENSIONS[self.dimension].0;
        let skin = ui.skin;
        match key {
            "labour" if !self.details_open => self.labour_chart(ui,area),
            "labour" => {
                let count = |value: Option<u64>| value.map_or_else(|| "—".into(), |v| compact(v as f64,skin,0));
                let rows = self.structure.labour.iter().map(|row| vec![
                    if row.item.is_empty() { skin.choose(row.label.0,row.label.1).into() } else { row.item.clone() },
                    count(row.people), count(row.hours), row.output.as_ref().map_or_else(String::new, |v| v.display(skin)),
                ]);
                self.table(ui, area, &[("类别","Category"),("人数","People"),("年工时","Hours/year"),("产能 / 自用","Capacity / own use")],
                    &[0.27,0.16,0.19,0.38], self.structure.labour.len(), rows);
            }
            "age" if !self.details_open => self.draw_pyramid(ui,area,total),
            "age" => {
                let rows = self.structure.age.iter().map(|&(ref label,[m,f])| vec![label.clone(),
                    number(m),number(f),number(m+f),share(m+f,total)]);
                self.table(ui, area, &[("年龄","Age"),("男","Male"),("女","Female"),("合计","Total"),("占比","Share")],
                    &[0.16,0.22,0.22,0.22,0.18], self.structure.age.len(), rows);
            }
            _ => {
                let Some(data) = self.structure.by_dimension.get(key) else { return; };
                if data.groups.is_empty() {
                    ui.label(("暂无登记资料","No records"),area,palette().muted);
                    return;
                }
                if !self.details_open {
                    population_chart::draw_pie(ui,area,data,total);
                    population_chart::hover_pie(ui,area,data,total,self.chart_cursor);
                    return;
                }
                let rows = data.groups.iter().map(|g| vec![g.label(skin).into(),number(g.count),share(g.count,total)]);
                self.table(ui,area,&[("类别","Category"),("人数","People"),("占比","Share")],
                    &[0.54,0.27,0.19],data.groups.len(),rows);
            }
        }
    }

    fn draw_pyramid(&self, ui: &mut Surface<'_>, area @ [x,y,w,h]: [f32;4], total: u64) {
        let theme = palette();
        ui.fill.rect(x,y,w,h,theme.shade);
        let max = self.structure.pyramid_max;
        if max == 0 || h <= 35. {
            ui.label(("暂无年龄资料","No age data"),area,theme.muted);
            return;
        }
        let axis = x + w * 0.5;
        let pad = 31.;
        let span = (h - 31.) / PYRAMID_ROWS as f32;
        let width = |count: u64| (w*0.5-pad-14.).max(0.) * count as f32 / max as f32;
        let sexes = [ui.word(("男","Male")),ui.word(("女","Female"))];
        ui.center(sexes[0], [x,y+4.,w*0.5-pad,20.], TEAL);
        ui.center(ui.word(("年龄","Age")), [axis-pad,y+4.,2.*pad,20.], theme.muted);
        ui.center(sexes[1], [axis+pad,y+4.,w*0.5-pad,20.], GOLD);
        let mut hint = None;
        for (i,(label,counts)) in self.structure.age.iter().rev().enumerate() {
            let top = y + 27. + span * i as f32;
            let scale = (span / 21.).min(1.);
            let label_w = ui.skin.width(label,0) * scale;
            ui.skin.text_scaled(ui.text,label,0,[axis-label_w*0.5,top+(span-20.*scale)*0.5,label_w+1.],
                theme.ivory,scale,false);
            for (sex,&n) in counts.iter().enumerate() {
                if n == 0 { continue; }
                let size = width(n);
                let left = if sex == 0 { axis - pad - size } else { axis + pad };
                let bar = [left,top,size,(span-2.).max(1.)];
                let color = [TEAL,GOLD][sex];
                ui.fill.rect(left,top,size,bar[3],color);
                if let Some(point) = self.chart_cursor.filter(|&p| inside(bar,p)) {
                    let sum = counts.iter().sum::<u64>();
                    hint = Some((point,vec![
                        format!("{label}  ·  {}  {}",sexes[sex],number(n)),
                        format!("{}  {:.4}%",ui.word(("占总人口","Population share")),100.*n as f64/total as f64),
                        format!("{}  {}  ·  {:.4}%",ui.word(("同龄合计","Age group")),number(sum),100.*sum as f64/total as f64),
                    ]));
                }
            }
        }
        if let Some((point,lines)) = hint { tooltip(ui,area,point,&lines); }
    }

    fn labour_chart(&self, ui: &mut Surface<'_>, area @ [x,y,w,h]: [f32;4]) {
        let sector = |row: &&LaborRow| row.hours.is_some() && row.people.is_some();
        let mut workers = self.structure.labour.iter().filter(sector);
        let Some(all) = workers.next() else {
            ui.label(("暂无劳动资料","No labour data"),area,palette().muted);
            return;
        };
        let total = all.people.unwrap_or_default();
        let count = workers.clone().count();
        let summary = format!("{}  {}    ·    {}  {}",ui.word(("劳动人口","Workers")),number(total),
            ui.word(("年工时","Hours/year")),number(all.hours.unwrap_or_default()));
        ui.market_note(&summary,[x,y,w,24.],palette().gold);
        if h <= 55. { return; }
        let (first,visible,step) = chart_rows(self,ui,[x,y+29.,w,h-29.],count);
        let mut hint = None;
        for (i,row) in workers.skip(first).take(visible).enumerate() {
            let n = row.people.unwrap_or_default();
            let yy = y+29.+i as f32*step;
            let label = ui.word(row.label);
            ui.market_note(label,[x,yy+(step-19.)/2.,w*0.22,20.],palette().ivory);
            ui.fill.rect(x+w*0.23,yy+6.,w*0.54,step-12.,palette().shade);
            ui.fill.rect(x+w*0.23,yy+6.,w*0.54*n as f32/total.max(1) as f32,step-12.,TEAL);
            ui.right(&share(n,total),[x+w*0.78,yy+(step-19.)/2.,w*0.22-14.,20.],palette().ivory);
            if let Some(point) = self.chart_cursor.filter(|&p| inside([x,yy,w,step],p)) {
                hint = Some((point,vec![label.into(),format!("{}  {}    {}",ui.word(("人数","Workers")),number(n),share(n,total)),
                    format!("{}  {}",ui.word(("年工时","Hours/year")),number(row.hours.unwrap_or_default()))]));
            }
        }
        if let Some((point,lines)) = hint { tooltip(ui,area,point,&lines); }
    }

    pub(super) fn click_needs(&mut self, area: [f32;4], point: [f64;2]) {
        if area[3] < 28. { return; }
        let [back, next] = class_arrows(area);
        let [_,_,_,demand,_,rate] = need_columns(area, self.details_open);
        let count = self.needs.classes.len() + 1;
        if count > 1 && inside(back, point) {
            self.class = (self.class + count - 1) % count;
        } else if count > 1 && inside(next, point) {
            self.class = (self.class + 1) % count;
        } else if area[3] < 59. {
            return;
        } else if let Some(i) = (0..CATEGORIES.len()).find(|&i| inside(category_button(area,i),point)) {
            self.need_category = CATEGORIES[i].0;
        } else if area[3] >= NEED_HEADER + ROW_H && inside(demand, point) {
            self.need_order = NeedOrder::Demand;
        } else if area[3] >= NEED_HEADER + ROW_H && inside(rate, point) {
            self.need_order = if self.need_order == NeedOrder::LeastMet { NeedOrder::MostMet }
                else { NeedOrder::LeastMet };
        } else { return; }
        self.scroll = 0;
        self.max_scroll.set(0);
    }

    pub(super) fn draw_needs(&self, ui: &mut Surface<'_>, area @ [x,y,w,h]: [f32;4]) {
        if h < 28. { return; }
        let classes = &self.needs.classes;
        let group = self.class.checked_sub(1).and_then(|i| classes.get(i));
        let filter = group.map_or(ui.word(("全部人口","All residents")),|group| group.label(ui.skin));
        let theme = palette();
        let skin = ui.skin;
        ui.fill.rect(x,y,w,28.,theme.shade);
        ui.label(("阶层","Class"),[x+7.,y+3.,60.,20.],theme.muted);
        let count_w = if group.is_some() { (w*0.2).min(108.) } else { 0. };
        ui.market_note(filter,[x+68.,y+3.,w-140.-count_w,20.],theme.ivory);
        if let Some(group) = group {
            ui.market_note(&compact(group.count as f64,skin,0),[x+w-70.-count_w,y+3.,count_w,20.],theme.muted);
        }
        if !classes.is_empty() {
            let [back,next] = class_arrows(area);
            ui.button(("‹","‹"),back,false);
            ui.button(("›","›"),next,false);
        }
        if h < 59. { return; }
        for (i, &(category, label)) in CATEGORIES.iter().enumerate() {
            ui.button(label, category_button(area,i), category == self.need_category);
        }
        if h < NEED_HEADER { return; }
        let source = match group {
            None => self.needs.rows.as_slice(),
            Some(g) => self.needs.by_class.get(&g.name).map_or(&[][..], Vec::as_slice),
        };
        let mut common_unit = None;
        let mut rows = Vec::new();
        for row in source {
            if self.need_category != NeedCategory::All && row.category != self.need_category { continue; }
            if row.checkout.is_some() {
                let unit = row.unit.as_str();
                common_unit = Some(match common_unit {
                    Some(previous) if previous != unit => "",
                    _ => unit,
                });
            }
            rows.push(row);
        }
        if self.need_order != NeedOrder::Basket {
            rows.sort_by(|a,b| self.need_order.compare(a,b));
        }
        let stamp = self.needs.checkout_hour.map_or_else(
            || if self.needs.world_has_checkout { ui.word(("本范围无可归属日结 · — 暂无记录","No attributable checkout · — unavailable")) }
                else { ui.word(("尚未日结 · 仅列理论需求 · — 待结算","Awaiting first close · theoretical basket only")) }.to_owned(),
            |hour| format!("{}  {}", ui.word(("最近日结","Last checkout")), sample_time(hour*MINUTES_PER_HOUR)));
        ui.market_note(&stamp,[x,y+62.,w*0.52,21.],theme.muted);
        for (i,(label,color)) in [(("已满足","Fulfilled"),TEAL),(("缺口","Shortfall"),ALERT)].into_iter().enumerate() {
            let left = x+w*(0.55+0.22*i as f32);
            ui.fill.rect(left,y+68.,12.,10.,color);
            ui.market_note(ui.word(label),[left+17.,y+62.,w*0.2-18.,21.],theme.ivory);
        }
        if h < NEED_HEADER + ROW_H { return; }
        let top = y + NEED_HEADER;
        let [item,per,total,demand,used,rate] = need_columns(area,self.details_open);
        let unit = common_unit.filter(|u| !u.is_empty());
        let header_unit = match unit {
            Some("吨") => format!(" ({})",ui.word(("吨/日","t/d"))),
            Some(other) => format!(" ({other}{})",ui.word(("/日","/d"))),
            None => String::new(),
        };
        let number_width = demand[2]-9.-if unit.is_some() { 0. } else { skin.width(" 吨",0) };
        let decimals = [("888,888.888",3),("888,888.88",2),("888,888.8",1)]
            .into_iter().find(|(s,_)| skin.width(s,0) <= number_width).map_or(0,|(_,d)| d);
        ui.fill.rect(x,top,w-SCROLL_GUTTER,ROW_H-1.,theme.raised);
        ui.market_note(ui.word(("商品或服务","Item")),[x+5.,top+3.,item[2]-8.,20.],theme.muted);
        if self.details_open {
            let per_title = ui.word(("人均需求","Per person"));
            need_number(ui,per_title,per,top+3.,theme.muted);
        }
        need_number(ui,ui.word(("理论篮子总量","Basket total")),total,top+3.,theme.muted);
        let used_title = format!("{}{header_unit}",ui.word(("实际消费","Used")));
        need_number(ui,&used_title,used,top+3.,theme.muted);
        let by_demand = self.need_order == NeedOrder::Demand;
        let demand_title = format!("{}{header_unit}{}",ui.word(("日结需求","Demand")),if by_demand { " ↓" } else { "" });
        let rate_label = match self.need_order {
            NeedOrder::LeastMet => ("满足率 ↑","Fulfilled ↑"),
            NeedOrder::MostMet => ("满足率 ↓","Fulfilled ↓"),
            _ => ("满足率","Fulfilled"),
        };
        let by_rate = matches!(self.need_order,NeedOrder::LeastMet | NeedOrder::MostMet);
        for (rect,label,active) in [(demand,demand_title.as_str(),by_demand),(rate,ui.word(rate_label),by_rate)] {
            crate::skin1900::button(ui.fill,rect,active,true);
            need_number(ui,label,rect,top+3.,if active { theme.gold } else { theme.ivory });
        }
        let body_h = h - NEED_HEADER - ROW_H;
        if body_h < ROW_H { return; }
        if rows.is_empty() {
            let message = if source.is_empty() { ("暂无需求资料","No needs data") }
                else { ("此分类暂无品项","No items in this category") };
            ui.label(message,[x,top+ROW_H+3.,w,20.],theme.muted);
            return;
        }
        let body = [x,top+ROW_H,w,body_h];
        let (first,visible,step) = if self.details_open {
            visible_rows(self,ui,body,rows.len(),ROW_H,ROW_H)
        } else { chart_rows(self,ui,body,rows.len()) };
        let mut hint = None;
        for (i,need) in rows.iter().skip(first).take(visible).enumerate() {
            let yy = body[1]+step*i as f32;
            let ty = yy+(step-19.)*0.5;
            let level = need.checkout.and_then(|c| c.fulfillment_bp).map(|bp| {
                let bp = u32::from(bp.min(10_000));
                std::array::from_fn(|i| ((u32::from(ALERT[i])*(10_000-bp)+u32::from(TEAL[i])*bp)/10_000) as u8)
            });
            let ink = level.unwrap_or(theme.ivory);
            let consumption = need.daily(skin,true,decimals,unit.is_none());
            let demand_text = need.daily(skin,false,decimals,unit.is_none());
            if self.details_open {
                let per = (need.eligible > 0).then(|| need.quantity / need.eligible as f64);
                let cells = [need.title(skin).into(),quantity(per,&need.unit,need.period,true,skin,3),
                    quantity(Some(need.quantity),&need.unit,need.period,false,skin,decimals),
                    demand_text,consumption,need.rate()];
                ui.row(&cells,&DETAIL_WIDTHS,[x,yy,w-SCROLL_GUTTER,step],false);
            } else {
                ui.market_note(need.title(skin),[x+5.,ty,item[2]-8.,19.],ink);
                need_number(ui,&quantity(Some(need.quantity),&need.unit,need.period,false,skin,decimals),total,ty,theme.ivory);
                need_number(ui,&consumption,used,ty,theme.ivory);
                need_number(ui,&demand_text,demand,ty,theme.ivory);
                if let Some(c) = need.checkout.filter(|c| c.fulfillment_bp.is_some() && c.daily_demand > 0.) {
                    let span = rate[2]*0.41;
                    let good = span*(c.actual_consumption/c.daily_demand).clamp(0.,1.) as f32;
                    let left = rate[0]+3.;
                    if good > 0. { ui.fill.rect(left,yy+7.,good,step-14.,TEAL); }
                    if span > good { ui.fill.rect(left+good,yy+7.,span-good,step-14.,ALERT); }
                    need_number(ui,&need.rate(),[left+span,0.,rate[2]-span-3.,0.],ty,theme.ivory);
                } else {
                    need_number(ui,"—",rate,ty,theme.muted);
                }
            }
            if let Some(color) = level { ui.fill.rect(x,yy+1.,3.,step-3.,color); }
            if let Some(point) = self.chart_cursor.filter(|&p| inside([x,yy,w-SCROLL_GUTTER,step],p)) {
                ui.fill.rect(x,yy+step-2.,w-SCROLL_GUTTER,1.,theme.gold);
                hint = Some((point,yy,need.summary(ui,self.needs.quote_minute,self.needs.checkout_hour)));
            }
        }
        if let Some((point,yy,lines)) = hint { need_tooltip(ui,body,yy,step,point,&lines); }
    }

    pub(super) fn draw_changes(&self, ui: &mut Surface<'_>, area @ [x,y,w,_]: [f32;4]) {
        let button = population_chart::mobility_button(area);
        ui.button(if self.mobility_open { ("−  阶层流动","−  Class mobility") }
            else { ("+  阶层流动","+  Class mobility") },button,self.mobility_open);
        let end = button[1]-5.;
        if self.mobility_open {
            ui.label(("暂无流动记录","No mobility records"),[x+7.,end+39.,w-14.,23.],palette().muted);
        } else if let Some(day) = self.days.last() {
            let summary = format!("{}  ·  {}  {}    {}  {}    {}  {}",short_date(day),
                ui.word(("迁入","In")),event_count(day.immigration,day.journal_covers_day),
                ui.word(("迁出","Out")),event_count(day.emigration,day.journal_covers_day),
                ui.word(("记录净变","Net")),if day.journal_covers_day {format!("{:+}",day.net())} else {"—".into()});
            ui.market_note(&summary,[x+7.,end+39.,w-14.,23.],palette().muted);
        }
        let plot = [x,y,w,(end-y).max(0.)];
        if !self.details_open {
            population_chart::draw_trends(ui,plot,&self.days,self.chart_cursor);
            return;
        }
        let rows = self.days.iter().rev().map(|day| vec![
            short_date(day),option_number(day.population),event_count(day.births,day.journal_covers_day),
            event_count(day.deaths,day.journal_covers_day),event_count(day.immigration,day.journal_covers_day),
            event_count(day.emigration,day.journal_covers_day),
            if day.journal_covers_day { format!("{:+}",day.net()) } else { "—".into() }]);
        self.table(ui,plot,&[("日期","Date"),("总人口","Population"),("出生","Births"),("死亡","Deaths"),
            ("迁入","In"),("迁出","Out"),("记录净变","Net change")],
            &[0.11,0.21,0.14,0.14,0.13,0.13,0.14],self.days.len(),rows);
    }
}

fn need_amount(value: f64, decimals: usize, trim: bool) -> String {
    if !value.is_finite() { return "—".into(); }
    let step = [1.,0.1,0.01,0.001][decimals];
    if value > 0. && value < step { return format!("<{step}"); }
    let raw = format!("{:.decimals$}",value.abs());
    let (whole,fraction) = raw.split_once('.').unwrap_or((&raw,""));
    let fraction = if trim { fraction.trim_end_matches('0') } else { fraction };
    let mut text = grouped_digits(whole);
    if value < 0. { text.insert(0,'-'); }
    if !fraction.is_empty() { text.push('.'); text.push_str(fraction); }
    text
}

fn quantity(value: Option<f64>, unit: &str, period: NeedPeriod, per_person: bool, skin: &Skin, decimals: usize) -> String {
    let Some(mut value) = value else { return "—".into(); };
    let unit = match (unit, per_person) {
        ("吨", true) => { value *= 1_000_000.; "g" }
        ("吨", false) => skin.choose("吨", "t"),
        ("千件", true) => { value *= 1_000.; skin.choose("件", "items") }
        ("百件", true) => { value *= 100.; skin.choose("件", "items") }
        ("百套", true) => { value *= 100.; skin.choose("套", "sets") }
        ("百匹", true) => { value *= 100.; skin.choose("匹", "bolts") }
        ("百箱", true) => { value *= 100.; skin.choose("箱", "cases") }
        ("百万支", true) => { value *= 1_000_000.; skin.choose("支", "pieces") }
        ("兆瓦时", true) => { value *= 1_000.; "kWh" }
        ("dwellings", _) => skin.choose("户", "homes"),
        ("visits" | "trips", _) => skin.choose("次", "trips"),
        ("places", _) => skin.choose("位", "seats"),
        _ => unit,
    };
    let suffix = match period {
        NeedPeriod::Day => skin.choose("/日", "/d"),
        NeedPeriod::Year => skin.choose("/年", "/yr"),
        NeedPeriod::Occupancy => "",
    };
    format!("{} {unit}{suffix}", need_amount(value,decimals,true))
}

impl Need {
    fn gap(&self) -> Option<f64> {
        self.checkout.filter(|c| !matches!(c.lamp_basis, Some("mixed" | "purchase")))
            .map(|c| (c.daily_demand - c.actual_consumption).max(0.))
    }

    fn summary(&self, ui: &Surface<'_>, quote_minute: Option<i64>, checkout_hour: Option<i64>) -> Vec<String> {
        let mut lines = vec![format!("{}  ·  {} {} {}",self.title(ui.skin),
            ui.word(("适用人口","Eligible")),number(self.eligible),ui.word(("人","people")))];
        if let Some(mean) = self.mean_centimes {
            let when = quote_minute.map(sample_time).unwrap_or_default();
            lines.push(format!("{}  {when}",ui.word(("全球各国市场等权均价","Global equal-weight domestic quotes"))));
            lines.push(format!("{:.4} Fr / {}",mean / 100.,self.unit));
        } else {
            lines.push(ui.word(("均价  ·  暂无市场报价","Mean price  ·  No market quote")).into());
        }
        lines.push(format!("{}  {}",ui.word(("理论篮子总量","Basket total")),
            quantity(Some(self.quantity),&self.unit,self.period,false,ui.skin,3)));
        if let Some(c) = self.checkout {
            if let Some(hour) = checkout_hour {
                lines.push(format!("{}  {}",ui.word(("居民日结","Household checkout")),sample_time(hour*MINUTES_PER_HOUR)));
            }
            if let Some(q) = c.lamp_purchased_tonnes {
                lines.push(format!("{}  {} {}",ui.word(("家庭实购","Purchased")),need_amount(q,3,true),self.unit));
            }
            if let Some(q) = c.lamp_held_tonnes {
                lines.push(format!("{}  {} {}",ui.word(("当前家存","Home stock")),need_amount(q,3,true),self.unit));
            }
            if let (Some(open), Some(close)) = (c.lamp_opening_tonnes, c.lamp_closing_tonnes) {
                lines.push(format!("{}  {} → {} {}",ui.word(("家存期初 → 期末","Home stock, open → close")),
                    need_amount(open,3,true),need_amount(close,3,true),self.unit));
            }
            if let Some(q) = c.lamp_drawn_tonnes {
                lines.push(format!("{}  {} {}",ui.word(("提用旧存","Drawn from stock")),need_amount(q,3,true),self.unit));
            }
            if let Some(q) = c.lamp_pending_tonnes {
                lines.push(format!("{}  {} {}",ui.word(("有款未交","Funded, unfilled")),need_amount(q,3,true),self.unit));
            }
            if c.lamp_receipt_missing == Some(true) {
                lines.push(ui.word(("当日分层票不全，缺项未列","Incomplete wallet receipts. Missing items omitted.")).into());
            }
            let Some(gap) = self.gap() else {
                lines.push(if c.lamp_basis == Some("mixed") {
                    ui.word(("范围含未分账市场，无法合计实燃","Mixed records. Total burn unavailable."))
                } else {
                    ui.word(("购买与燃用未分账","Burn not tracked separately from purchases."))
                }.into());
                return lines;
            };
            lines.push(format!("{}  {} {}",ui.word(("日结需求","Daily demand")),need_amount(c.daily_demand,3,true),self.unit));
            let used = if c.lamp_basis == Some("burn") { ("实际燃用","Burned") } else { ("实际消费","Consumed") };
            lines.push(format!("{}  {} {}",ui.word(used),need_amount(c.actual_consumption,3,true),self.unit));
            lines.push(format!("{}  {} {}   ·   {}  {}",ui.word(("日结缺口","Unmet daily demand")),need_amount(gap,3,true),self.unit,
                ui.word(("实耗 / 日结需求","Used / checkout demand")),self.rate()));
        } else {
            let label = if checkout_hour.is_some() { ("本品项或所选阶层无日结明细","No receipt for this item or household group") }
                else { ("无可归属日结，未计算满足率","Fulfillment unavailable without an attributable checkout") };
            lines.push(ui.word(label).into());
        }
        lines
    }

    fn title(&self, skin: &Skin) -> &str {
        self.service.map_or(self.label.as_str(), |(zh,en)| skin.choose(zh,en))
    }

    fn daily(&self, skin: &Skin, used: bool, decimals: usize, show_unit: bool) -> String {
        let Some(row) = self.checkout else { return "—".into(); };
        if matches!(row.lamp_basis, Some("mixed" | "purchase")) { return "—".into(); }
        let value = if used { row.actual_consumption } else { row.daily_demand };
        let amount = need_amount(value,decimals,false);
        if !show_unit { return amount; }
        let unit = if self.unit == "吨" { skin.choose("吨","t") } else { &self.unit };
        format!("{amount} {unit}{}",skin.choose("/日","/d"))
    }

    fn rate(&self) -> String {
        let Some(c) = self.checkout else { return "—".into(); };
        match c.fulfillment_bp {
            Some(_) if c.actual_consumption > 0. && c.actual_consumption < c.daily_demand / 10_000. => "<0.01%".into(),
            Some(bp) => format!("{:.2}%",f64::from(bp)/100.),
            None => "—".into(),
        }
    }
}
