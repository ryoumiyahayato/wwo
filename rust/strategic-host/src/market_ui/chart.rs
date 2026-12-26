//! A selected calendar window may contain daily, weekly, or no publications.
//! Join consecutive daily observations only. Longer intervals stay blank.
use super::*;
use super::bourse::{change,stamp};
use crate::skin1900::palette;

impl Display<'_> {
    pub(super) fn trend_panel(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,v:&Market,[x,y,w,h]:[f32;4]) {
        let skin=self.skin;
        let p=palette();
        self.good_header(m,t,hits,v,[x,y,w],"back_good");
        let supply=v.chart_kind=="supply";
        let money=currency(&v.polity);
        let unit=if supply {v.good_unit.clone()} else {
            format!("{}/{}",if skin.english() {money.symbol} else {money.name},v.good_unit)
        };
        // Match MarketQuoteSnapshot::stock_milli for labels. Plot original observations.
        let value=|n:f64|if supply {
            if n>0. && n<0.001 {"<0.001".into()} else {format_quantity((n*1000.).floor() as i64,1000)}
        } else {money.number(n.round() as i64)};
        for (i,(id,label)) in [("price",skin.choose("发布报价","Quoted price")),("supply",skin.choose("可见库存","Reported stock"))].into_iter().enumerate() {
            self.market_tab(m,t,hits,[x+i as f32*w*0.24,y+36.,w*0.24-6.,28.],label,command(id,0),v.chart_kind==id);
        }
        for (i,days) in [7,30,90].into_iter().enumerate() {
            let label=if skin.english() {format!("{days}d")} else {format!("{days}日")};
            self.market_tab(m,t,hits,[x+w*(0.55+i as f32*0.15)+4.,y+36.,w*0.15-4.,28.],&label,command("window",days),v.window_days==days as u32);
        }
        let from=v.minute.saturating_sub(u64::from(v.window_days)*1440);
        let rows:Vec<_>=v.chart.iter().filter(|s|s.minute>=from && s.minute<=v.minute && s.value.is_finite()).collect();
        let Some(last)=rows.last() else {
            self.empty_market(m,t,hits,[x,y+77.,w,h-77.],skin.choose("该时段暂无已送达记录","No reports received for this period"),
                skin.choose("可切换日期范围，或返回查看其他交易地点。","Try a different period or return to select another site."),
                "back_good",skin.choose("返回商品地点","Return to sites"));
            return;
        };
        let (low,high)=rows.iter().fold((f64::INFINITY,f64::NEG_INFINITY),|(lo,hi),s|(lo.min(s.value),hi.max(s.value)));
        let left=x+92.;
        let right=x+w-14.;
        let top=y+113.;
        let bottom=(y+h-81.).max(top+18.);
        let span=(v.minute-from).max(1) as f64;
        // Quotes are integer minor units. Leave headroom and keep a one-unit
        // move from filling the whole plot. Inventory keeps its own scale.
        let (floor,ceiling)=if supply {(low,high)} else {
            let mid=low+(high-low)*0.5;
            let tick=(((high-low)*1.25).max(mid.abs()*0.04)/4.).ceil().max(2.);
            let base=(mid-2.*tick).floor().max(0.).min(low);
            (base,base+4.*tick)
        };
        let point=|s:&Sample| {
            let u=if v.minute==from {0.5} else {(s.minute-from) as f64/span};
            let q=if ceiling==floor {0.5} else {(s.value-floor)/(ceiling-floor)};
            [left+(right-left)*u as f32,bottom-(bottom-top)*q as f32]
        };
        let ink=if supply {p.success} else {p.gold};
        let (cursor_x,cursor_y)=(self.cursor[0] as f32,self.cursor[1] as f32);
        let picked=rows.iter().copied().filter(|row|{
            let [xx,_]=point(row);
            (xx-cursor_x).abs()<=10. && (top-9.0..=bottom+9.0).contains(&cursor_y)
        }).min_by(|a,b|(point(a)[0]-cursor_x).abs().total_cmp(&(point(b)[0]-cursor_x).abs()));
        let current=picked.unwrap_or(last);
        m.rect(x,top-9.,w,bottom-top+42.,p.shade);
        let latest_x=point(last)[0];
        if last.minute<v.minute {
            // A report may still be in transit. Do not infer publication status.
            m.rect(latest_x,top,right-latest_x,bottom-top+8.,p.raised);
            m.rect(latest_x,top,1.,bottom-top+8.,p.edge);
        }
        let label=format!("{}   {} {unit}",stamp(current.minute),value(current.value));
        self.ledger_text(t,&label,[x,y+74.,w*0.68],ink,false);
        let info=if !supply && current.minute==last.minute {
            format!("{} {}",skin.choose("较前次报价","vs prior"),change(v.change_bp))
        } else {skin.choose("按发布时点","At publication").to_owned()};
        self.ledger_text(t,&info,[x+w*0.69,y+74.,w*0.31],p.muted,true);
        if ceiling==floor {
            self.ledger_text(t,&value(low),[x+3.,(top+bottom)*0.5-10.,80.],p.ivory,true);
        } else {
            let divisions=if supply || bottom-top<48. {1} else if bottom-top<100. {2} else {4};
            for i in 0..=divisions {
                let fraction=f64::from(i)/f64::from(divisions);
                let n=floor+(ceiling-floor)*fraction;
                let y=bottom-(bottom-top)*fraction as f32;
                self.ledger_text(t,&value(n),[x+3.,y-9.,80.],p.ivory,true);
                m.rect(left,y,right-left,1.,p.line);
            }
        }
        m.rect(left,top,1.,bottom-top+9.,p.line);
        m.rect(left,bottom+8.,right-left,1.,p.line);
        for pair in rows.windows(2) {
            if pair[1].minute-pair[0].minute==1440 {
                m.line(point(pair[0]),point(pair[1]),2.,ink);
            }
        }
        for s in &rows {
            let [xx,yy]=point(s);
            let r=if current.minute==s.minute {5.} else {3.5};
            if current.minute==s.minute {
                m.rect(xx-0.5,top,1.,bottom-top+8.,p.edge);
            }
            m.shape(&[[xx-r,yy],[xx,yy-r],[xx+r,yy],[xx,yy+r]],ink);
        }
        if from==v.minute {
            skin.tab_label(t,&stamp(from),[left,bottom+10.,right-left,22.],p.muted);
        } else {
            let axis_width=(right-left)*0.48;
            self.ledger_text(t,&stamp(from),[left,bottom+11.,axis_width],p.muted,false);
            self.ledger_text(t,&stamp(v.minute),[right-axis_width,bottom+11.,axis_width],p.muted,true);
        }
        let count=rows.len();
        let mut explanation=if count==1 {skin.choose("仅有一个发布点，暂无连续变化","Only one observation · no trend yet").to_owned()}
            else if skin.english() {format!("{count} publications · gaps between nonconsecutive dates")}
            else {format!("{count} 个发布点 · 非连续日留空 · 悬停查看数值")};
        if last.minute<v.minute {
            explanation.push_str(skin.choose(" · 末点后未收到新报"," · No later report received"));
        }
        self.ledger_text(t,&explanation,[x,bottom+36.,w],p.ivory,false);
        let note=if supply {
            skin.choose("库存向下取至 0.001 单位 · 仅列已送达且留存的记录","Stock rounded down to 0.001 · retained reports received only")
        } else if v.window_days>7 {
            skin.choose("仅展示留存且已送达的日报和周报。","Only retained daily and weekly reports received are shown.")
        } else {skin.choose("发布报价与实际成交价可能不同。","Quoted prices may differ from executed prices.")};
        self.ledger_text(t,note,[x,bottom+58.,w],p.muted,false);
    }
}
