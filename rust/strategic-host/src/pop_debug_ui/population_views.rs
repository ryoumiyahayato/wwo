//! Population charts and their optional detailed tables use the same published report.
use super::*;

fn chart_rows(panel: &Panel, ui: &mut Surface<'_>, [x,y,w,h]: [f32;4], count: usize) -> (usize,usize,f32) {
    let visible = ((h / 29.).floor().max(1.) as usize).min(count);
    let limit = count - visible;
    panel.max_scroll.set(limit);
    let first = panel.scroll.min(limit);
    let step = (h / visible.max(1) as f32).min(45.);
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

    pub(super) fn draw_needs(&self, ui: &mut Surface<'_>, [x,y,w,h]: [f32;4]) {
        let classes = &self.needs.classes;
        let group = self.class.checked_sub(1).and_then(|i| classes.get(i));
        let filter = group.map_or(ui.word(("全部人口","All residents")),|group| group.label(ui.skin));
        let theme = palette();
        ui.fill.rect(x,y,w,28.,theme.shade);
        ui.label(("阶层","Class"),[x+7.,y+3.,60.,20.],theme.muted);
        ui.market_note(filter,[x+68.,y+3.,w-245.,20.],theme.ivory);
        if let Some(group) = group {
            ui.right(&compact(group.count as f64,ui.skin,0),[x+w-174.,y+3.,102.,20.],theme.muted);
        }
        if !classes.is_empty() {
            ui.button(("‹","‹"),[x+w-63.,y,30.,28.],false);
            ui.button(("›","›"),[x+w-30.,y,30.,28.],false);
        }
        let rows = match group {
            None => self.needs.rows.as_slice(),
            Some(g) => self.needs.by_class.get(&g.name).map_or(&[][..], Vec::as_slice),
        };
        if rows.is_empty() {
            ui.label(("暂无需求资料","No needs data"),[x,y+34.,w,20.],theme.muted);
            return;
        }
        let stamp = self.needs.checkout_hour.map_or_else(
            || ui.word(("暂无可归属的日结记录","No attributable checkout")).to_owned(),
            |hour| format!("{}  {}", ui.word(("最近日结","Last checkout")), sample_time(hour*MINUTES_PER_HOUR)));
        ui.market_note(&stamp,[x,y+33.,w*0.5,21.],theme.muted);
        let area = [x,y+59.,w,(h-59.).max(0.)];
        let skin = ui.skin;
        if self.details_open {
            let values = rows.iter().map(|need| {
                let per = (need.eligible > 0).then(|| need.quantity / need.eligible as f64);
                vec![need.title(skin).into(),quantity(per,&need.unit,need.period,true,skin),
                    quantity(Some(need.quantity),&need.unit,need.period,false,skin),
                    need.daily(skin,false),need.daily(skin,true),need.rate()]
            });
            self.table(ui,area,&[("商品或服务","Item"),("人均需求","Per person"),("总需求","Total need"),
                ("日结需求","Daily demand"),("实际消费","Consumed"),("满足率","Fulfilled")],
                &[0.19,0.17,0.18,0.175,0.175,0.11],rows.len(),values);
            return;
        }
        if area[3] < 53. { return; }
        for (i,(label,color)) in [(("已满足","Fulfilled"),TEAL),(("缺口","Shortfall"),ALERT)].into_iter().enumerate() {
            let left = x+w*(0.55+0.22*i as f32);
            ui.fill.rect(left,y+39.,12.,10.,color);
            ui.label(label,[left+17.,y+33.,w*0.2-18.,21.],theme.ivory);
        }
        for (label,frac,span) in [(("品项","Item"),0.,0.19),(("实际消费","Daily use"),0.2,0.17),
            (("日结需求","Daily demand"),0.38,0.17),(("满足率","Fulfilled"),0.56,0.4)] {
            ui.market_note(ui.word(label),[x+w*frac,area[1],w*span,20.],theme.muted);
        }
        let (first,visible,step) = chart_rows(self,ui,[x,area[1]+24.,w,area[3]-24.],rows.len());
        let mut hint = None;
        for (i,need) in rows.iter().skip(first).take(visible).enumerate() {
            let yy = area[1]+24.+step*i as f32;
            let ty = yy+(step-19.)*0.5;
            ui.market_note(need.title(skin),[x,ty,w*0.19,19.],theme.ivory);
            ui.market_note(&need.daily(skin,true),[x+w*0.20,ty,w*0.17,19.],theme.ivory);
            ui.market_note(&need.daily(skin,false),[x+w*0.38,ty,w*0.17,19.],theme.ivory);
            if let Some(bp) = need.checkout.and_then(|c| c.fulfillment_bp) {
                let span = w*0.29;
                let good = span*f32::from(bp)/10_000.;
                let left = x+w*0.56;
                if good > 0. { ui.fill.rect(left,yy+7.,good,step-14.,TEAL); }
                if span > good { ui.fill.rect(left+good,yy+7.,span-good,step-14.,ALERT); }
                ui.market_note(&need.rate(),[x+w*0.86,ty,w*0.14-10.,19.],theme.ivory);
            } else {
                let basket = quantity(Some(need.quantity),&need.unit,need.period,false,skin);
                ui.market_note(&format!("{}  {basket}",ui.word(("需求","Need"))),[x+w*0.56,ty,w*0.44-10.,19.],theme.muted);
            }
            if let Some(point) = self.chart_cursor.filter(|&p| inside([x,yy,w,step],p)) {
                let mut lines = vec![need.title(skin).to_owned(),format!("{}  {} {}",
                    ui.word(("适用人口","Eligible")),number(need.eligible),ui.word(("人","people")))];
                if let Some(c) = need.checkout {
                    lines.push(format!("{}  {} {}",ui.word(("日结需求","Daily demand")),c.daily_demand,need.unit));
                    lines.push(format!("{}  {} {}",ui.word(("实际消费","Consumed")),c.actual_consumption,need.unit));
                    lines.push(format!("{}  {}",ui.word(("满足率","Fulfilled")),need.rate()));
                } else {
                    lines.push(format!("{}  {}",ui.word(("需求","Need")),
                        quantity(Some(need.quantity),&need.unit,need.period,false,skin)));
                }
                hint = Some((point,lines));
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
