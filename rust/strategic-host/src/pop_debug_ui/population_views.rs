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

fn sort_buttons([x,y,w,_]: [f32;4], details: bool) -> [[f32;4];2] {
    let w = if details { w - SCROLL_GUTTER } else { w };
    let column = |left: f32, span: f32| [x+w*left,y+NEED_HEADER,w*span-2.,ROW_H-1.];
    if details {
        [3,5].map(|i| column(DETAIL_WIDTHS[..i].iter().sum(),DETAIL_WIDTHS[i]))
    } else {
        [column(0.38,0.18),column(0.56,0.44)]
    }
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
        let [demand, rate] = sort_buttons(area, self.details_open);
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
        let mut rows: Vec<_> = source.iter()
            .filter(|row| self.need_category == NeedCategory::All || row.category == self.need_category).collect();
        if self.need_order != NeedOrder::Basket {
            rows.sort_by(|a,b| self.need_order.compare(a,b));
        }
        let stamp = self.needs.checkout_hour.map_or_else(
            || ui.word(("暂无可归属的日结记录","No attributable checkout")).to_owned(),
            |hour| format!("{}  {}", ui.word(("最近日结","Last checkout")), sample_time(hour*MINUTES_PER_HOUR)));
        ui.market_note(&stamp,[x,y+62.,w*0.52,21.],theme.muted);
        for (i,(label,color)) in [(("已满足","Fulfilled"),TEAL),(("缺口","Shortfall"),ALERT)].into_iter().enumerate() {
            let left = x+w*(0.55+0.22*i as f32);
            ui.fill.rect(left,y+68.,12.,10.,color);
            ui.market_note(ui.word(label),[left+17.,y+62.,w*0.2-18.,21.],theme.ivory);
        }
        if h < NEED_HEADER + ROW_H { return; }
        let top = y + NEED_HEADER;
        if self.details_open {
            let headers = [("商品或服务","Item"),("人均需求","Per person"),("总需求","Total need"),
                ("",""),("实际消费","Consumed"),("","")].map(|label| ui.word(label).to_owned());
            ui.row(&headers,&DETAIL_WIDTHS,[x,top,w-SCROLL_GUTTER,ROW_H],true);
        } else {
            ui.market_note(ui.word(("品项","Item")),[x+6.,top+3.,w*0.19-6.,20.],theme.muted);
            ui.market_note(ui.word(("实际消费","Daily use")),[x+w*0.20,top+3.,w*0.17,20.],theme.muted);
        }
        let [demand, rate] = sort_buttons(area, self.details_open);
        let by_demand = self.need_order == NeedOrder::Demand;
        ui.button(if by_demand { ("日结需求 ↓","Demand ↓") } else { ("日结需求","Daily demand") },demand,by_demand);
        let rate_label = match self.need_order {
            NeedOrder::LeastMet => ("满足率 ↑","Fulfilled ↑"),
            NeedOrder::MostMet => ("满足率 ↓","Fulfilled ↓"),
            _ => ("满足率","Fulfilled"),
        };
        ui.button(rate_label,rate,matches!(self.need_order,NeedOrder::LeastMet | NeedOrder::MostMet));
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
            let short = need.gap().is_some_and(|v| v > 0.);
            let ink = if short { ALERT } else { theme.ivory };
            if self.details_open {
                let per = (need.eligible > 0).then(|| need.quantity / need.eligible as f64);
                let cells = [need.title(skin).into(),quantity(per,&need.unit,need.period,true,skin),
                    quantity(Some(need.quantity),&need.unit,need.period,false,skin),
                    need.daily(skin,false),need.daily(skin,true),need.rate()];
                ui.row(&cells,&DETAIL_WIDTHS,[x,yy,w-SCROLL_GUTTER,step],false);
            } else {
                ui.market_note(need.title(skin),[x+6.,ty,w*0.19-6.,19.],ink);
                ui.market_note(&need.daily(skin,true),[x+w*0.20,ty,w*0.17,19.],theme.ivory);
                ui.market_note(&need.daily(skin,false),[x+w*0.38,ty,w*0.17,19.],theme.ivory);
                if let Some(bp) = need.checkout.and_then(|c| c.fulfillment_bp) {
                    let span = w*0.29;
                    let good = span*f32::from(bp)/10_000.;
                    let left = x+w*0.56;
                    if good > 0. { ui.fill.rect(left,yy+7.,good,step-14.,TEAL); }
                    if span > good { ui.fill.rect(left+good,yy+7.,span-good,step-14.,ALERT); }
                    ui.market_note(&need.rate(),[x+w*0.86,ty,w*0.14-10.,19.],ink);
                } else {
                    let basket = quantity(Some(need.quantity),&need.unit,need.period,false,skin);
                    ui.market_note(&format!("{}  {basket}",ui.word(("需求","Need"))),[x+w*0.56,ty,w*0.44-10.,19.],theme.muted);
                }
            }
            if short {
                ui.fill.rect(x,yy+1.,3.,step-3.,ALERT);
                if self.details_open { ui.fill.rect(rate[0],yy,rate[2],step-1.,[104,49,38,255]); }
            } else if self.details_open && need.checkout.and_then(|c| c.fulfillment_bp).is_some() {
                ui.fill.rect(x,yy+1.,3.,step-3.,TEAL);
            }
            if let Some(point) = self.chart_cursor.filter(|&p| inside([x,yy,w-SCROLL_GUTTER,step],p)) {
                ui.fill.rect(x,yy+step-2.,w-SCROLL_GUTTER,1.,theme.gold);
                hint = Some((point,need.summary(ui,self.needs.quote_minute,self.needs.checkout_hour)));
            }
        }
        if let Some((point,lines)) = hint { tooltip(ui,area,point,&lines); }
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

impl Need {
    fn gap(&self) -> Option<f64> {
        self.checkout.map(|c| (c.daily_demand - c.actual_consumption).max(0.))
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
        if let (Some(c), Some(gap)) = (self.checkout, self.gap()) {
            if let Some(hour) = checkout_hour {
                lines.push(format!("{}  {}",ui.word(("居民日结","Household checkout")),sample_time(hour*MINUTES_PER_HOUR)));
            }
            lines.push(format!("{}  {} {}",ui.word(("日结需求","Daily demand")),c.daily_demand,self.unit));
            lines.push(format!("{}  {} {}",ui.word(("实际消费","Consumed")),c.actual_consumption,self.unit));
            lines.push(format!("{}  {gap} {}   ·   {}  {}",ui.word(("日结缺口","Unmet daily demand")),self.unit,
                ui.word(("满足率","Fulfilled")),self.rate()));
        } else {
            lines.push(format!("{}  {}",ui.word(("需求","Need")),
                quantity(Some(self.quantity),&self.unit,self.period,false,ui.skin)));
            lines.push(ui.word(("缺口  ·  暂无可归属的日结记录","Shortfall  ·  No attributable checkout")).into());
        }
        lines
    }

    fn title(&self, skin: &Skin) -> &str {
        self.service.map_or(self.label.as_str(), |(zh,en)| skin.choose(zh,en))
    }

    fn daily(&self, skin: &Skin, used: bool) -> String {
        let value = self.checkout.map(|row| if used { row.actual_consumption } else { row.daily_demand });
        quantity(value,&self.unit,NeedPeriod::Day,false,skin)
    }

    fn rate(&self) -> String {
        self.checkout.and_then(|c| c.fulfillment_bp)
            .map_or_else(|| "—".into(),|bp| format!("{:.2}%",f64::from(bp)/100.))
    }
}
