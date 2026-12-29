//! Published market diagnostics. Quantities always retain their catalogue unit.
use super::*;
use super::market_chart::{Trend, displayed_amount, price as quantity};
use std::f32::consts::{FRAC_PI_2,TAU};
use wwo_map_lab::formal_macro::{MarketScope, TradeBar};

#[derive(Clone,Copy)]
pub(super) struct CashRead {
    minute:i64,
    position:(usize,usize,usize,i64,i64),
    difference:i128,
}

impl CashRead {
    pub(super) fn capture(world: &InitialWorld, difference: i128) -> Self {
        Self {
            minute: world.clock().snapshot().total_minutes,
            position: world.ledger().cash_book_position(),
            difference,
        }
    }
}

pub(super) struct PhysicalGood {
    name:[String;2],
    unit:String,
    volume:Option<f64>,
    amount:Option<f64>,
    previous:Option<f64>,
    loss:Option<f64>,
}

pub(super) fn physical_goods(world:&InitialWorld, global:&BTreeMap<String,MarketDebugQuote>, day:i64,
    scope: MarketScope<'_>) -> Vec<PhysicalGood> {
    let economy=world.macro_economy();
    let (trades, previous) = if scope == MarketScope::Global {
        (economy.global_trade_day(day), economy.global_trade_day(day-1))
    } else {
        let (mut current, mut prior) = (BTreeMap::new(), BTreeMap::new());
        for id in global.keys() {
            for (date, bar) in economy.daily_trades(scope, id).into_iter().rev().take(2) {
                if date == day { current.insert(id.clone(), bar); }
                if date == day - 1 { prior.insert(id.clone(), bar); }
            }
        }
        (Some(current), Some(prior))
    };
    let mut losses=BTreeMap::<&str,f64>::new();
    let mut complete=false;
    for (id,unit,_) in world.observer_local_markets() {
        if matches!(scope, MarketScope::Domestic(key) if unit != key)
            || matches!(scope, MarketScope::Local(key) if id != key) { continue; }
        let Some(store)=economy.warehouse(id) else { complete=false; break; };
        complete=day>0;
        for (good,units) in &store.last_day.lost_units {
            *losses.entry(good.as_str()).or_default()+=units;
        }
    }
    // An empty recorded session has zero flow. Absent tape or legacy
    // multi-price bars without turnover cannot support an amount.
    let amount=|row:&Option<TradeBar>| match row {
        Some(trade)=>trade.turnover_centimes().map(|c|c/100.),
        None=>Some(0.),
    };
    global.keys().map(|id| {
        let (label,_,unit)=economy.commodity_info(id).unwrap_or((id,"",""));
        let row=trades.as_ref().and_then(|book|book.get(id));
        PhysicalGood {
            name:[market_name(id,label,false),market_name(id,label,true)],
            unit:unit.to_owned(),
            volume:row.map(|trade|trade.map_or(0.,|fill|fill.volume)),
            amount:row.and_then(amount),
            previous:previous.as_ref().and_then(|book|book.get(id)).and_then(amount),
            loss:complete.then(||losses.get(id.as_str()).copied().unwrap_or(0.)),
        }
    }).collect()
}

fn value(v:Option<f64>) -> String {
    v.map_or_else(||"—".into(),quantity)
}

fn pct(value:f64,total:f64)->String {
    if total>0. {
        let share=value/total*100.;
        if value>0. && share<0.0001 {"<0.0001%".into()}
        else if value<0. && share.abs()<0.0001 {">-0.0001%".into()}
        else {format!("{share:.4}%")}
    } else {"—".into()}
}

fn cards(ui:&mut Surface<'_>,[x,y,w,h]:[f32;4],rows:&[(Words,String,Color)]) {
    let stride=w/rows.len() as f32;
    for (i,(label,value,ink)) in rows.iter().enumerate() {
        let left=x+i as f32*stride;
        ui.fill.rect(left,y,stride-3.,h,palette().shade);
        ui.fill.rect(left,y,3.,h,*ink);
        ui.market_note(ui.word(*label),[left+8.,y+3.,stride-15.,19.],palette().muted);
        ui.fitted_right(value,[left+8.,y+h-23.,stride-15.,20.],*ink);
    }
}

struct Bar {
    name:String,
    metric:f64,
    label:String,
    color:Color,
    detail:Vec<String>,
}

const INKS:[Color;6]=[TEAL,GOLD,BLUE,[211,137,157,255],[168,147,219,255],BALANCED];

// Use the same row height and origin as the detail table. Clicking a
// market or ranked product resolves to the same row in either presentation.
fn bars(ui:&mut Surface<'_>,[x,y,w,h]:[f32;4],rows:&[Bar],cursor:Option<[f64;2]>,section:MarketSection) -> f64 {
    paint_bars(ui,[x,y,w,h],rows,cursor,section,None)
}

struct StockColumns {
    prices:Vec<String>,
    stock_width:f32,
    price_width:f32,
    gap:f32,
}

fn stock_reading(value:f64,unit:&str)->String {
    let number=if value.abs()<1. {quantity(value)} else {format!("{value:.2}")};
    if unit.is_empty() {number} else {format!("{number} {unit}")}
}

fn paint_bars(ui:&mut Surface<'_>,[x,y,w,h]:[f32;4],rows:&[Bar],cursor:Option<[f64;2]>,section:MarketSection,
    columns:Option<&StockColumns>) -> f64 {
    if h<10. || rows.is_empty() { return 0.; }
    let pie=matches!(section,MarketSection::Cash | MarketSection::Industry);
    let total=rows.iter().map(|row|row.metric).sum::<f64>();
    let signed=rows.iter().any(|row|row.metric<0.);
    let max=rows.iter().map(|row|row.metric.abs()).fold(0.,f64::max);
    let mut left=x;
    let mut hot=None;
    if pie && !signed && total>0. {
        let radius=(h*0.46).min(w*0.19);
        let center=[x+radius+7.,y+h*0.5];
        left=center[0]+radius+16.;
        let hover=cursor.and_then(|[px,py]| {
            let dx=px as f32-center[0];
            let dy=py as f32-center[1];
            (dx.hypot(dy)<=radius).then(||(dy.atan2(dx)+FRAC_PI_2).rem_euclid(TAU))
        });
        let mut start=0.;
        for (i,row) in rows.iter().enumerate() {
            if row.metric<=0. {continue;}
            let end=start+TAU*(row.metric/total) as f32;
            let hit=hover.is_some_and(|v|v>=start && v<end);
            if hit {hot=Some(i);}
            let r=radius+if hit {3.} else {0.};
            let n=((end-start)*22.).ceil().max(1.) as usize;
            let mut points=Vec::with_capacity(n+2);
            points.push(center);
            for k in 0..=n {
                let a=start+(end-start)*k as f32/n as f32;
                points.push([center[0]+r*a.sin(),center[1]-r*a.cos()]);
            }
            ui.fill.shape(&points,row.color);
            start=end;
        }
    }
    let width=x+w-left;
    // Shift the whole local scale into spare label space, never one row at a time.
    let shift=if matches!(section,MarketSection::Local) && columns.is_none() && width<820. {
        let names=rows.iter().map(|r|ui.skin.width(&r.name,0)+13.).fold(0.,f32::max);
        let labels=rows.iter().map(|r|ui.skin.width(&r.label,0)+12.).fold(0.,f32::max);
        (names-width*0.35).min(width*0.26-labels).max(0.)
    } else {0.};
    let row_h=if pie {(h/rows.len() as f32).min(42.)} else {(h/rows.len() as f32).min(ROW_H)};
    let top=if pie {y+(h-row_h*rows.len() as f32)*0.5} else {y};
    for (i,row) in rows.iter().enumerate() {
        let y=top+i as f32*row_h;
        let rect=[left,y,width,row_h-1.];
        if cursor.is_some_and(|p|inside(rect,p)) {hot=Some(i);}
        ui.fill.rect(left,y,width,row_h-1.,if hot==Some(i){palette().raised}else{palette().shade});
        ui.fill.rect(left,y,3.,row_h-1.,row.color);
        let start=left+width*0.35+shift;
        let extent=columns.map_or(width*0.38,|c|
            (width*0.65-c.stock_width-c.price_width-c.gap-14.).min(width*0.38));
        let origin=if signed {start+extent*0.5} else {start};
        let amount=if max>0. {(row.metric.abs()/max) as f32*extent*if signed {0.5}else{1.}} else {0.};
        let mid=y+row_h*0.4+2.;
        ui.fill.rect(origin,mid-6.,1.,13.,palette().muted);
        if row.metric!=0. {
            ui.fill.rect(start,mid,extent,1.,palette().line);
            // Mark the midpoint and end of the existing stock scale behind
            // the fill. Keep the origin and subpixel diamond unobstructed.
            if !signed && matches!(section,MarketSection::Domestic | MarketSection::Local) {
                for tick in [start+extent*0.5,start+extent] {
                    ui.fill.rect(tick.floor(),mid-6.,1.,13.,palette().line);
                }
            }
        }
        if row.metric!=0. && amount<2. {
            // A point marks a nonzero reading below the resolution of the common scale.
            let dot=origin+if row.metric<0. {-5.}else{5.};
            ui.fill.shape(&[[dot,mid-3.],[dot+3.,mid],[dot,mid+3.],[dot-3.,mid]],row.color);
        } else if amount>0. {
            ui.fill.rect(if row.metric<0. {origin-amount}else{origin},y+row_h*0.4-2.,amount,9.,row.color);
        }
        let y=y+(row_h-18.)*0.5;
        ui.market_note(&row.name,[left+7.,y,width*0.35+shift-10.,19.],palette().ivory);
        if let Some(c)=columns {
            let stock=row.label.as_str();
            let price=c.prices[i].as_str();
            let right=left+width-4.;
            let price_x=right-c.price_width;
            ui.fitted_right(stock,[price_x-c.gap-c.stock_width,y,c.stock_width,19.],
                if stock=="—" {palette().muted} else {row.color});
            ui.fill.rect(price_x-c.gap*0.5,y+2.,1.,15.,palette().line);
            ui.fitted_right(price,[price_x,y,c.price_width,19.],
                if price=="—" {palette().muted} else {palette().ivory});
        } else {
            let label=[left+width*0.74+shift,y,width*0.26-4.-shift,19.];
            ui.fitted_right(&row.label,label,row.color);
        }
    }
    if let (Some(i),Some(p))=(hot,cursor) {
        if !pie && h >= 135. {
            row_tooltip(ui,[x,y,w,h],top+i as f32*row_h,row_h,None,p,&rows[i].detail);
        } else {
            tooltip(ui,[x,y,w,h],p,&rows[i].detail);
        }
    }
    max
}

impl Panel {
    pub(super) fn draw_balance(&self,ui:&mut Surface<'_>,[x,y,w,h]:[f32;4],world:Option<&InitialWorld>) {
        // A balanced result is a complete reading too. Painting only compares
        // inexpensive revision metadata, never traverses the live ledger.
        let reading = self.cache.cash.get();
        let current = !self.market.settling && reading.zip(world).is_some_and(|(read, world)|
            read.minute == world.clock().snapshot().total_minutes
                && read.position == world.ledger().cash_book_position());
        let difference = reading.map(|read| read.difference);
        let theme=palette();
        let (label,ink,light)=match difference {
            None=>(ui.word(("现金 —","Cash —")),theme.muted,theme.muted),
            Some(0)=>(ui.word(("现金守恒","Cash balanced")),theme.ivory,theme.success),
            Some(_)=>(ui.word(("现金告警","Cash alert")),theme.danger,theme.danger),
        };
        ui.fill.rect(x,y,w,h,theme.shade);
        ui.fill.rect(x,y+h-1.,w,1.,if difference.is_some_and(|v|v!=0) {theme.danger} else {theme.line});
        let points:[[f32;2];20]=std::array::from_fn(|i| {
            let a=TAU*i as f32/20.;
            [x+13.+6.*a.cos(),y+h*0.5+6.*a.sin()]
        });
        ui.fill.shape(&points,light);
        // Keep the amount, warning colour and type size fixed across the
        // handoff. Only the small annotation in its own slot changes.
        let tag = (w * 0.24).min(46.);
        let top = y + (h - 18.) * 0.5;
        let amount=difference.map_or_else(String::new,|d|format!(" {} Fr",cash_number(d,false)));
        ui.market_note(&format!("{label}{amount}"),[x+23.,top,w-28.-tag,18.],ink);
        if !current && difference.is_some() {
            let last = ui.word(("上次","Last"));
            ui.fill.rect(x+w-tag-3.,y+3.,tag,h-6.,theme.raised);
            ui.skin.tab_label(ui.text,last,[x+w-tag-3.,y,tag,h],theme.gold);
        }
    }

    pub(super) fn draw_market_dashboard(&self,ui:&mut Surface<'_>,[x,y,w,h]:[f32;4],data:&MarketReport,world:Option<&InitialWorld>) {
        let heading=[x+3.,y+60.,w-6.,20.];
        let table=[x,y+83.,w,h-83.];
        let chart=[x,y+83.,w,h-83.];
        let skin=ui.skin;
        let en=skin.english();
        let cursor=self.chart_cursor;
        let range=|count:usize| {
            let visible=((h-83.-ROW_H)/ROW_H).floor().max(0.) as usize;
            let limit=count.saturating_sub(visible);
            self.max_scroll.set(limit);
            let first=self.scroll.min(limit);
            first..(first+visible).min(count)
        };
        let list=[x,y+83.+ROW_H,w,h-83.-ROW_H];
        match self.market.section {
            MarketSection::Cash=>{
                let names=[("居民","Residents"),("私营企业","Private firms"),("银行与信贷净额","Banks, net"),
                    ("国库及公企","Treasury and public firms"),("生产者清算","Producer clearing"),("贸易与承运","Trade and carriers")];
                let values=cash_values(data.cash.pools);
                let delta=data.net_change.map(cash_values);
                let since=sample_time(data.baseline_minute);
                ui.market_note(&format!("{} {} Fr     ·     {} {since}   ·   {}",ui.word(("全球净现金","World cash")),cash_number(values[6],false),
                    ui.word(("变动基准","Change since")),ui.word(("菱形表示微量非零","Diamond = small nonzero value"))),heading,palette().gold);
                let rows:Vec<_>=names.iter().enumerate().map(|(i,&key)| {
                    let name=ui.word(key).to_string();
                    let change=delta.map_or_else(||"—".into(),|d|cash_number(d[i],true));
                    let amount=cash_number(values[i],false);
                    let share=pct(values[i] as f64,values[6] as f64);
                    Bar{name:name.clone(),metric:values[i] as f64,label:share.clone(),color:INKS[i],
                        detail:vec![name,format!("{amount} Fr   ·   {share}"),format!("{} {change} Fr",ui.word(("净变动","Change")))]}
                }).collect();
                bars(ui,chart,&rows,cursor,self.market.section);
            }
            MarketSection::Credit=>{
                let c=&data.credit;
                c.draw_summary(ui,[heading[0],heading[1],w*0.72,heading[3]]);
                ui.fitted_right(ui.word(("菱形表示微量非零","Diamond = small nonzero value")),
                    [x+w*0.73,y+60.,w*0.27-4.,20.],palette().muted);
                let rows:Vec<_>=c.rows.iter().enumerate().map(|(i,(key,amount))| {
                    let name=ui.word(*key).to_string();
                    let color=if i==CreditReport::DIFFERENCE {c.status_color()}else{INKS[i%INKS.len()]};
                    Bar{name:name.clone(),metric:c.values[i] as f64,label:amount.clone(),
                        color,detail:vec![name,format!("{amount} Fr")]}
                }).collect();
                let mut top=chart[1];
                if chart[3]>=100. {
                    // Leave room for every line at 720p, down to the trend chart's 68 px minimum.
                    let height=(chart[3]-5.-ROW_H*rows.len() as f32).max(68.).min(chart[3]-25.);
                    let width=(w-6.)*0.5;
                    let history=self.cache.trends.borrow();
                    history.draw(ui,[x,top,width,height],Trend::Cash,cursor);
                    history.draw(ui,[x+width+6.,top,width,height],Trend::Issued,cursor);
                    top+=height+5.;
                }
                // Keep the reconciliation legible in shorter windows.
                let space=y+h-top;
                let visible=((space/20.).floor().max(0.) as usize).min(rows.len());
                let limit=rows.len()-visible;
                self.max_scroll.set(limit);
                let first=self.scroll.min(limit);
                let height=space.min(ROW_H*visible as f32);
                bars(ui,[x,top,w-5.,height],&rows[first..first+visible],cursor,self.market.section);
                if limit>0 && visible>0 {
                    let step=height/rows.len() as f32;
                    ui.fill.rect(x+w-3.,top,3.,height,palette().line);
                    ui.fill.rect(x+w-3.,top+step*first as f32,3.,step*visible as f32,palette().gold);
                }
            }
            MarketSection::Industry=>{
                let f=&data.freight;
                let ind=&data.industry;
                let total=ind.operating+ind.stopped;
                let strike=ind.by_reason.iter().find(|(reason,_)|*reason==StopReason::Strike).map_or(0,|v|v.1);
                let absent=if data.day==0 {ui.word(("未日结","No close"))} else {ui.word(("无日记录","No report"))};
                cards(ui,[x,y+60.,w,50.],&[
                    (("开工率","Operating"),if total==0 {absent.to_owned()} else {industrial_share(ind.operating,total)},TEAL),
                    (("罢工停产","On strike"),if total==0 {absent.to_owned()} else {strike.to_string()},ALERT),
                    (("未结破产案","Open insolvencies"),f.bankruptcies.to_string(),GOLD),
                    (("已完成并购","Acquisitions"),f.acquisitions.to_string(),BLUE)]);
                let mut rows=Vec::new();
                for (key,n,color) in [(("开工","Operating"),ind.operating,TEAL),(("停产","Stopped"),ind.stopped,ALERT)] {
                    if total==0 {break;}
                    let name=ui.word(key).to_string();
                    let percent=industrial_share(n,total);
                    rows.push(Bar{name:name.clone(),metric:n as f64,label:number(n as u64),color,
                        detail:vec![name,format!("{n} / {total}   ·   {percent}")]});
                }
                let space=h-116.;
                if space>=114. {
                    let height=(space*0.44).max(82.).min(space-46.);
                    bars(ui,[x,y+116.,w,space-height-6.],&rows,cursor,self.market.section);
                    self.cache.trends.borrow().draw(ui,[x,y+h-height,w,height],Trend::Operating,cursor);
                } else {
                    bars(ui,[x,y+116.,w,space],&rows,cursor,self.market.section);
                }
            }
            MarketSection::Physical=>{
                let goods=self.market.area.as_ref().and_then(|a|a.physical.as_ref()).unwrap_or(&data.physical);
                let sum:Option<f64>=goods.iter().map(|g|g.amount).sum();
                let amount=displayed_amount(sum);
                let label=if self.market.area.is_some() {("日成交额","Daily turnover")} else {("全球日成交额","World daily turnover")};
                let caption=if data.day==0 {
                    ui.word(("尚未日结 · 成交与仓损待结算 · 日变动需两期成交额","Awaiting first close for turnover and loss · changes require two closes")).to_owned()
                } else if goods.is_empty() {
                    ui.word(("该范围暂无商品记录","No goods reported in this scope")).to_owned()
                } else if sum.is_none() {
                    ui.word(("当日成交额记录不全 · — 无记录 · 0 已结算为零","Incomplete turnover records · — unavailable · 0 recorded zero")).to_owned()
                } else {
                    format!("{} {} Fr   ·   {} {}",ui.word(label),amount,goods.len(),
                        ui.word(("种商品 · 日变动比上期成交额 · 点击看行情","goods · Change from previous daily turnover · Select for quotes")))
                };
                ui.market_note(&caption,heading,palette().gold);
                if self.details_open {
                    let rows=goods.iter().map(|g|vec![g.name[en as usize].clone(),g.unit.clone(),
                        value(g.volume),displayed_amount(g.amount),value(g.loss),displayed_amount(g.amount.zip(g.previous).map(|(a,b)|a-b))]);
                    self.table(ui,table,&[("商品","Good"),("单位","Unit"),("日成交量","Volume"),("日成交额 Fr","Value Fr"),
                        ("仓储损耗","Storage loss"),("日变动 Fr","Change Fr")],&[0.19,0.11,0.17,0.20,0.16,0.17],goods.len(),rows);
                    return;
                }
                if goods.is_empty() || table[3]<55. {return;}
                let high=goods.iter().filter_map(|g|g.amount).fold(0.,f64::max);
                let plot=market_chart::turnover_plot([x,y,w,h]);
                let [px,py,pw,ph]=plot;
                let step=pw/goods.len() as f32;
                let hot=cursor.filter(|&p|inside(plot,p)).map(|p|((p[0] as f32-px)/step) as usize);
                let mut peaks=goods.iter().filter(|g|high>0. && g.amount==Some(high));
                let key=if let Some(g)=peaks.next() {
                    let n=peaks.count()+1;
                    let label=if n==1 {ui.word(("已报日成交额最高","Highest reported daily turnover")).to_owned()}
                        else {format!("{} {n} {}",ui.word(("并列最高","Top tie")),ui.word(("种","goods")))};
                    format!("{label}   {}   {} Fr",g.name[en as usize],displayed_amount(Some(high)))
                } else if goods.iter().any(|g|g.amount.is_some()) {
                    ui.word(("已报商品成交额均为零","All reported turnover is zero")).to_owned()
                } else {
                    ui.word(("暂无当日成交额记录","No daily turnover reported")).to_owned()
                };
                ui.market_note(&key,[x+3.,y+83.,w*0.59-5.,20.],palette().gold);
                ui.fitted_right(ui.word(("金色最高 · 蓝色下降 · 菱形小额 · 灰点缺测","Gold peak · Blue decline · Diamond tiny · Gray missing")),
                    [x+w*0.59,y+83.,w*0.41-4.,20.],palette().muted);
                if ph<35. {return;}
                ui.fill.rect(px,py,pw,ph,palette().shade);
                let usable=(ph-10.).max(1.);
                let ticks:u32=if high==0. {0} else if ph>=160. {4} else if ph>=70. {2} else {1};
                for i in 0..=ticks {
                    let part=i as f32/ticks.max(1) as f32;
                    let top=py+ph-usable*part;
                    let amount=high*f64::from(part);
                    let label=if i==0 {"0 Fr".to_owned()} else {format!("{} Fr",displayed_amount(Some(amount)))};
                    ui.fill.rect(px-3.,top,pw+3.,1.,palette().line);
                    ui.fitted_right(&label,[x,top-9.,px-x-7.,19.],palette().muted);
                }
                for (i,g) in goods.iter().enumerate() {
                    let left=px+i as f32*step;
                    let cx=left+step*0.5;
                    let bottom=py+ph;
                    if hot==Some(i) {
                        ui.fill.shape(&[[cx,bottom+1.],[cx+4.,bottom+6.],[cx-4.,bottom+6.]],palette().ivory);
                    }
                    if let Some(v)=g.amount {
                        let bar=if high>0. {(v/high) as f32*usable}else{0.};
                        let color=if v==high{palette().gold}else if g.previous.is_some_and(|old|v<old){BLUE}else{TEAL};
                        if v>0. && bar<2. {
                            let r=(step*0.42).min(3.);
                            ui.fill.shape(&[[cx,bottom-7.],[cx+r,bottom-4.],[cx,bottom-1.],[cx-r,bottom-4.]],color);
                        } else if bar>0. {ui.fill.rect(left+1.,bottom-bar,(step-2.).max(1.),bar,color);}
                    } else {
                        ui.fill.rect(cx-1.5,bottom-4.,3.,3.,MUTED);
                    }
                }
                // Reserve the peak caption before placing the sparse axis labels.
                // Keep every tick at the same centre as its clickable column.
                let mut captions=Vec::<(f32,f32)>::new();
                for priority in 0..3 {
                    for (i,g) in goods.iter().enumerate() {
                        let peak=high>0. && g.amount==Some(high);
                        let active=hot==Some(i);
                        let rank=if active {0} else if peak {1} else if i%8==0 {2} else {continue;};
                        if rank!=priority {continue;}
                        let cx=px+(i as f32+0.5)*step;
                        let name=&g.name[en as usize];
                        let width=(skin.width(name,0)+5.).min(154.).min(pw);
                        let left=(cx-width*0.5).clamp(px,px+(pw-width).max(0.));
                        let right=left+width;
                        let ink=if peak {palette().gold} else if active {palette().ivory} else {palette().muted};
                        if captions.iter().any(|&(l,r)|left<r+9. && right+9.>l) {continue;}
                        captions.push((left,right));
                        let line=if peak {3.} else {1.};
                        if !active {ui.fill.rect(cx-line*0.5,y+h-28.,line,5.,ink);}
                        ui.market_note(name,[left,y+h-23.,width,20.],ink);
                    }
                }
                if let (Some(p),Some(g))=(cursor,hot.and_then(|i|goods.get(i))) {
                    let share=g.amount.zip(sum).map_or_else(||"—".into(),|(v,t)|pct(v,t));
                    let missing=ui.word(("缺测","Unavailable"));
                    let units=|v:Option<f64>|v.map_or_else(||missing.to_owned(),|n|format!("{} {}",quantity(n),g.unit));
                    let amount=g.amount.map_or_else(||missing.to_owned(),|n|format!("{} Fr  ·  {share}",displayed_amount(Some(n))));
                    let change=match (g.amount,g.previous) {
                        (None,_)=>ui.word(("缺本期成交额","Current value unavailable")).to_owned(),
                        (_,None)=>ui.word(("无上期成交额","No previous value")).to_owned(),
                        (Some(a),Some(b))=>format!("{} Fr",displayed_amount(Some(a-b))),
                    };
                    tooltip(ui,table,p,&[g.name[en as usize].clone(),
                        format!("{} {}",ui.word(("日成交量","Volume")),units(g.volume)),
                        format!("{} {amount}",ui.word(("成交额","Turnover"))),
                        format!("{} {change}",ui.word(("日变动","Day change"))),
                        format!("{} {}",ui.word(("仓储损耗","Storage loss")),units(g.loss))]);
                }
            }
            MarketSection::Freight=>{
                let f=&data.freight;
                let congested=self.market.area.as_ref().map_or(&f.congested_nodes,|a|&a.congested);
                let blocked=self.market.area.as_ref().map_or(&f.blocked_nodes,|a|&a.blocked);
                let empty=congested.is_empty() && blocked.is_empty();
                let p=palette();
                let queued_ink=if congested.is_empty() {p.ivory} else {p.warning};
                let blocked_ink=if blocked.is_empty() {p.ivory} else {p.danger};
                let arrived=match f.arrived_slots {
                    Some(n)=>number(n),
                    None if data.day==0=>ui.word(("未日结","No close yet")).to_owned(),
                    None=>ui.word(("缺测","Unavailable")).to_owned(),
                };
                let metrics=[
                    (("全球上日到达货位","Global slots arrived yesterday"),arrived,
                        if f.arrived_slots.is_some() {p.ivory} else {p.muted}),
                    (("当前压港节点","Queued ports · now"),number(congested.len() as u64),queued_ink),
                    (("当前封锁节点","Blocked nodes · now"),number(blocked.len() as u64),blocked_ink),
                ];
                // An empty detail table needs its header and one scope message.
                // Keep the original table origin whenever it has actual nodes.
                let reserve=if self.details_open {ROW_H+44.} else {0.};
                let expanded=empty && h>=260.+reserve;
                let pitch=((h-132.-reserve)/3.).clamp(42.,if self.details_open {96.} else {72.});
                let arrivals_width=if en && !expanded {
                    (skin.width(ui.word(metrics[0].0),0)+20.).clamp(w/3.,w*0.40)
                } else {w/3.};
                let node_width=(w-arrivals_width)*0.5;
                for (i,(label,value,ink)) in metrics.iter().enumerate() {
                    let global=i==0;
                    let (left,top,width,height)=if expanded {
                        (x,y+89.+i as f32*pitch+if global {0.} else {35.},w,pitch-3.)
                    } else if global {
                        (x,y+60.,arrivals_width-4.,50.)
                    } else {
                        (x+arrivals_width+(i-1) as f32*node_width,y+60.,node_width-4.,50.)
                    };
                    ui.fill.rect(left,top,width,height,p.shade);
                    let (vx,vy,vw,font)=if expanded {
                        if i<2 {
                            let scope=if global {("全球 · 上日","Global · previous day")}
                                else if self.details_open {("当前范围 · 现在","Current scope · now")}
                                else {("当前范围 · 无压港或封锁节点","Current scope · No congestion or blockade")};
                            ui.market_note(ui.word(scope),[left+4.,top-25.,width-8.,20.],p.gold);
                        }
                        let (key,detail)=match i {
                            0=>(("到达货位","Slots arrived"),("全球合计，暂无分站明细","Global total · no station breakdown")),
                            1=>(("压港节点","Congestion"),("货物排队的港口","Ports with cargo waiting")),
                            _=>(("封锁节点","Blockade"),("受影响的线路端点","Affected route endpoints")),
                        };
                        let middle=top+height*0.5;
                        let span=(width*0.24).min(196.);
                        let val=(width*0.23).min(185.);
                        ui.market_note(ui.word(key),[left+10.,middle-10.,span-16.,20.],p.ivory);
                        ui.market_note(ui.word(detail),[left+span+val,middle-10.,width-span-val-12.,20.],p.muted);
                        (left+span,middle-15.,val-12.,2)
                    } else {
                        ui.market_note(ui.word(*label),[left+6.,top+1.,width-12.,20.],p.muted);
                        (left+8.,top+21.,width-16.,1)
                    };
                    let scale=((vw-2.)/skin.width(value,font).max(1.)).clamp(0.,1.);
                    skin.text_scaled(ui.text,value,font,[vx,vy+12.*(1.-scale),vw],*ink,scale,false);
                }
                if expanded && !self.details_open {self.max_scroll.set(0);return;}
                let sets=[(("压港","Congestion"),congested,queued_ink),(("封锁","Blockade"),blocked,blocked_ink)];
                let names=|id:&String|world.map_or_else(||id.clone(),|world|world.place_display_name(id,en).to_string());
                let table_offset=if expanded {132.+3.*pitch} else {115.};
                if self.details_open {
                    let rows=sets.iter().flat_map(|(key,ids,_)|ids.iter().map(move |id|vec![skin.choose(key.0,key.1).to_owned(),names(id),id.clone()]));
                    self.table(ui,[x,y+table_offset,w,h-table_offset],&[("状态","Status"),("压港或封锁节点","Queued or blocked nodes"),("节点编号","Node ID")],
                        &[0.18,0.36,0.46],congested.len()+blocked.len(),rows);
                    if !empty {return;}
                }
                if empty {
                    self.max_scroll.set(0);
                    let top=y+table_offset+3.+if self.details_open {ROW_H}else{0.};
                    let space=y+h-top;
                    if space<22. {return;}
                    if self.details_open {
                        let height=space.min(86.);
                        ui.fill.rect(x,top,w,height,p.shade);
                        ui.fill.rect(x,top,3.,height,p.muted);
                        let separate=!expanded && height>=43.;
                        let message=if expanded || separate {
                            ("当前范围无压港或封锁节点","No queued ports or blocked nodes in this scope")
                        } else {
                            ("当前范围无压港或封锁节点 · 到达货位暂无分站明细","No queues or blockades in this scope · No station arrivals breakdown")
                        };
                        let definitions=separate && height>=66.;
                        let lines=if definitions {3.} else if separate {2.} else {1.};
                        let step=height/lines;
                        let line=top+(step-20.)*0.5;
                        ui.market_note(ui.word(message),[x+12.,line,w-24.,20.],p.ivory);
                        if definitions {
                            ui.market_note(ui.word(("压港指货物排队的港口，封锁指受影响的线路端点。","Congestion counts queued ports. Blockades count affected route endpoints.")),
                                [x+12.,line+step,w-24.,20.],p.muted);
                        }
                        if separate {
                            ui.market_note(ui.word(("上日到达货位为全球合计，暂无分站明细","Previous-day arrivals are global totals only · No station breakdown")),
                                [x+12.,line+height-step,w-24.,20.],p.muted);
                        }
                        return;
                    }
                    ui.fill.rect(x,top,w,space.min(89.),palette().shade);
                    ui.fill.rect(x,top,3.,space.min(89.),palette().muted);
                    ui.market_note(ui.word(("当前范围无压港或封锁节点","No queues or blockades in this scope")),
                        [x+12.,top+3.,w-24.,20.],palette().ivory);
                    if space>=50. {
                        ui.market_note(ui.word(("压港指货物排队的港口，封锁指受影响的线路端点。","Congestion counts queued ports. Blockades count affected route endpoints.")),
                            [x+12.,top+29.,w-24.,20.],palette().muted);
                    }
                    if space>=76. {
                        ui.market_note(ui.word(("到达货位为全球上日合计，暂无分站明细。","Previous-day arrivals are global. There is no breakdown by station here.")),
                            [x+12.,top+54.,w-24.,20.],palette().muted);
                    }
                    return;
                }
                let available=((h-149.)/ROW_H).floor().max(0.) as usize;
                let limit=congested.len().max(blocked.len()).saturating_sub(available);
                self.max_scroll.set(limit);
                for (i,(key,ids,ink)) in sets.into_iter().enumerate() {
                    let left=x+i as f32*w*0.5;
                    let title=format!("{}   ·   {}",ui.word(key),ids.len());
                    ui.market_note(&title,[left,y+117.,w*0.5-8.,20.],ink);
                    for (j,id) in ids.iter().skip(self.scroll.min(limit)).take(available).enumerate() {
                        let top=y+142.+j as f32*ROW_H;
                        ui.fill.rect(left,top,w*0.5-5.,ROW_H-2.,palette().shade);
                        ui.fill.rect(left,top,3.,ROW_H-2.,ink);
                        ui.market_note(&names(id),[left+8.,top+2.,w*0.5-17.,20.],palette().ivory);
                    }
                }
            }
            MarketSection::Local | MarketSection::Domestic=>{
                let Some(world)=world else {ui.label(("正在更新行情","Updating quotes"),heading,palette().muted);return;};
                let Some(good)=self.market.products.get(self.market.product) else {return;};
                let local=self.market.section==MarketSection::Local;
                let (count,markets)=self.market_rows(world,local);
                let (label,_,unit)=world.macro_economy().commodity_info(good).unwrap_or((good,"",""));
                let unit=crate::market_ui::market_unit(unit,en);
                let [prev,next]=product_arrows(x,y,w);
                ui.button(("<","<"),prev,false);
                ui.button((">",">"),next,false);
                let item=format!("{}/{} · {} · {unit}",self.market.product+1,self.market.products.len(),market_name(good,label,en));
                let visible=range(count);
                let span=if visible.is_empty() {format!("—/{count}")} else {format!("{}–{}/{count}",visible.start+1,visible.end)};
                let short=w<820.;
                let stock_title=if short {ui.word(("库存条","Stock bars"))} else {ui.word(("条形表示库存","Bars show stock"))};
                let quote_title=if short {ui.word(("本币行情价","Price · local currency"))}
                    else {ui.word(("本币行情价","Quote · local currency"))};
                let scope=if local {ui.word(("地区市场","Local markets"))}
                    else {ui.word(("政体汇总","Polity totals"))};
                let guide=format!("{scope} {span} · {}",ui.word(("报价簿按地点发布库存 · 滚动 · 点行看行情",
                    "Quote book uses site stock reports · Scroll · Click for quotes")));
                let brief=format!("{scope} {span} · {}",ui.word(("报价簿为地点发布库存 · 滚动 · 点行看行情",
                    "Quote book · site stock reports · Scroll · Click for quotes")));
                let mut columns=(!unit.is_empty()).then(||StockColumns {
                    prices:Vec::with_capacity(visible.len()),
                    gap:if short {12.} else {18.},
                    stock_width:(skin.width(stock_title,0)+3.).max(if short {82.} else {0.}),
                    price_width:(skin.width(quote_title,0)+3.).max(if short {124.} else {0.}),
                });
                let mut has_stock=false;
                let rows:Vec<_>=markets.skip(visible.start).take(visible.len()).map(|(id,polity,goods)| {
                    let original=world.sources().polities().get(polity).map_or(polity,|p|p.name_zh.as_str());
                    let country=wwo_map_lab::display_names::entity_or("political_units",polity,original,en);
                    let name=if local {format!("{} / {country}",id.strip_prefix("market:center:")
                        .map(|id|world.place_display_name(id,en)).unwrap_or_else(||skin.choose("本区","Core")))} else {country};
                    let q=goods.get(good);
                    let mut detail=vec![name.clone()];
                    let label=q.map_or_else(||"—".into(),|r|stock_reading(r.inventory,unit));
                    if let Some(q)=q {
                        has_stock=true;
                        let quote=wwo_map_lab::display_currency::currency(polity).localized(q.price_centimes,en);
                        detail.push(format!("{} {quote}/{unit}",ui.word(("行情价","Quote"))));
                        detail.push(format!("{} {} {unit}",ui.word(("库存","Stock")),quantity(q.inventory)));
                        detail.push(format!("{} {}  ·  {} {} {unit}",ui.word(("产量","Output")),quantity(q.produced),ui.word(("需求","Demand")),quantity(q.demanded)));
                        if let Some(c)=&mut columns {
                            let price=format!("{quote}/{unit}");
                            c.stock_width=c.stock_width.max(skin.width(&label,0)+3.);
                            c.price_width=c.price_width.max(skin.width(&price,0)+3.);
                            c.prices.push(price);
                        }
                    } else if let Some(c)=&mut columns {
                        c.prices.push("—".into());
                    }
                    Bar{name,metric:q.map_or(0.,|r|r.inventory),label,color:TEAL,detail}
                }).collect();
                // Reserve the original name column and at least a quarter of the
                // panel for a common stock scale. Never squeeze individual prices.
                let columns=columns.filter(|c|c.stock_width+c.price_width+c.gap+14.<=w*0.40
                    && (!short || !local || rows.iter().all(|r|skin.width(&r.name,0)*0.85+13.<=w*0.35)));
                let arrows=ui.word(("左右箭头切换商品","Arrows change product"));
                let product=if columns.is_some() {format!("{arrows} · {item}")}
                    else {format!("{} {item}",ui.word(("商品","Product")))};
                if let Some(c)=&columns {
                    let price_x=x+w-4.-c.price_width;
                    let stock_x=price_x-c.gap-c.stock_width;
                    let room=stock_x-x-10.;
                    let guidance=if skin.width(&guide,0)+3.<=room {&guide} else {&brief};
                    ui.market_note(guidance,[x,y+85.,room,20.],palette().muted);
                    ui.fitted_right(stock_title,[stock_x,y+85.,c.stock_width,20.],TEAL);
                    ui.fitted_right(quote_title,[price_x,y+85.,c.price_width,20.],palette().gold);
                } else {
                    let arrow_width=skin.width(arrows,0)+4.;
                    let room=w-arrow_width-15.;
                    let guidance=if skin.width(&guide,0)+3.<=room {&guide} else {&brief};
                    ui.market_note(guidance,[x,y+85.,room,20.],palette().muted);
                    ui.fitted_right(arrows,[x+w-arrow_width-4.,y+85.,arrow_width,20.],palette().gold);
                }
                // Use the same visible rows and denominator as the painted bars.
                let max=paint_bars(ui,list,&rows,cursor,self.market.section,columns.as_ref());
                let basis=if !has_stock {
                    ui.word(("本屏暂无库存数据","No stock data in view")).to_owned()
                } else if max==0. {
                    if en {format!("Max in view 0 {unit}")} else {format!("本屏最大值 0 {unit}")}
                } else {
                    let value=stock_reading(max,unit);
                    if en {format!("Full bar {value} · in view")} else {format!("满条 {value} · 本屏")}
                };
                // Share only the space between the existing arrows. Both
                // captions can contain a long unit, so reserve the gap first.
                let left=prev[0]+prev[2]+5.;
                let right=next[0]-6.;
                let gap=18.;
                let title_width=skin.width(&product,0);
                let basis_width=skin.width(&basis,0);
                let scale=((right-left-gap)/(title_width+basis_width).max(1.)).clamp(0.,1.);
                let key=right-basis_width*scale;
                let title_x=left+(key-gap-left-title_width*scale).max(0.)*0.5;
                let line_y=prev[1]+(prev[3]-18.*scale)*0.5;
                ui.fill.rect((key-gap*0.5).round(),prev[1]+5.,1.,prev[3]-10.,palette().line);
                skin.text_scaled(ui.text,&product,0,[title_x,line_y,title_width*scale+1.],palette().gold,scale,false);
                skin.text_scaled(ui.text,&basis,0,[right,line_y,basis_width*scale+1.],TEAL,scale,true);
            }
            MarketSection::Ranking=>{
                ui.market_note(ui.word(("涨跌幅对比目录基价 · 缺口按有资金需求计算","Change vs catalogue · Gaps relative to funded demand")),heading,palette().muted);
                let goods=self.market.area.as_ref().map_or(&data.goods, |a| &a.goods);
                let visible=range(goods.len());
                ui.market_note(ui.word(("商品  ·  点击查看行情","Goods · Click for quotes")),[x,y+85.,w,20.],palette().gold);
                let rows:Vec<_>=goods[visible].iter().map(|item| {
                    let gap=item.group.1=="Gap";
                    let metric=item.metric;
                    let name=format!("{}  {}",ui.word(item.group),market_name(&item.id,&item.name,en));
                    Bar{name:name.clone(),metric,label:format!("{metric:.2}%"),color:if gap {GOLD}else if metric<0. {BLUE}else{ALERT},
                        detail:vec![name,format!("{} Fr",item.price),format!("{} {}  ·  {} {}",ui.word(("涨跌","Change")),item.change,ui.word(("缺口","Gap")),item.gap)]}
                }).collect();
                bars(ui,list,&rows,cursor,self.market.section);
            }
            MarketSection::Goods=>{}
        }
    }
}
