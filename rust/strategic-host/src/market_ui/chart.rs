//! A selected calendar window may contain daily, weekly, or no publications.
//! Join consecutive daily observations only. Longer intervals stay blank.
use super::*;
use super::bourse::{change,stamp};
use crate::skin1900::palette;

// Compare the same thousandths as the published stock labels. A positive
// sub-milli observation is a bound, not a measured zero.
fn stock_delta(before:f64,after:f64)->Option<i64> {
    let a=(before*1000.).floor() as i64;
    let b=(after*1000.).floor() as i64;
    if (a==0 && before>0.) || (b==0 && after>0.) {return None;}
    let delta=b.checked_sub(a)?;
    delta.checked_abs()?;
    Some(delta)
}

impl Display<'_> {
    pub(super) fn trend_panel(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,v:&Market,[x,y,w,h]:[f32;4],free_footer:bool) {
        let skin=self.skin;
        let p=palette();
        self.good_header(m,t,hits,v,[x,y,w],"back_good");
        let supply=v.chart_kind=="supply";
        let money=currency(&v.polity);
        let measure=if w<600. {super::catalogue::book_unit(&v.good_unit,skin.english())}
            else {market_unit(&v.good_unit,skin.english())};
        let unit=if supply {measure.to_owned()} else {
            format!("{}/{measure}",if skin.english() {money.symbol} else {money.name})
        };
        let unit=if supply && skin.english() && unit.starts_with(|c:char|c.is_ascii_digit()) {
            format!("({unit})")
        } else {unit};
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
        let compact=supply && h<242.;
        let left=x+if supply {(skin.width(&value(high),0)+30.).max(86.).min(w*0.30)} else {92.};
        let right=x+w-14.;
        let top=y+if compact {97.} else {113.};
        // A blank footer can hold the precision note without moving the plot.
        let reserve=if !compact {81.} else if v.result.starts_with("现场交付") {27.} else {19.};
        let bottom=(y+h-reserve).max(top+18.);
        let divisions=if bottom-top<44. {1} else if bottom-top<100. {2} else {4};
        let span=(v.minute-from).max(1) as f64;
        // Quotes are integer minor units. Leave headroom and keep a one-unit
        // move from filling the whole plot. Inventory keeps its own scale.
        let (floor,ceiling)=if supply {
            // Fit zero and leave headroom. Keep ticks on whole thousandths
            // even for a series of zeros or very small positive samples.
            let step=(high.max(0.)*1.1/f64::from(divisions)).max(0.001);
            let quantum=(0.5*10_f64.powf(step.log10().floor())).max(0.001);
            let tick=(step/quantum).ceil()*quantum;
            (0.,tick*f64::from(divisions))
        } else {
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
        m.rect(x,top-9.,w,bottom-top+if compact {38.} else {42.},p.shade);
        let latest_x=point(last)[0];
        if last.minute<v.minute {
            // A report may still be in transit. Do not infer publication status.
            m.rect(latest_x,top,right-latest_x,bottom-top+8.,p.raised);
            m.rect(latest_x,top,1.,bottom-top+8.,p.edge);
        }
        let label=format!("{} {}   {} {unit}",skin.choose("发布","Issued"),stamp(current.minute),value(current.value));
        let mut comparison=None;
        let info=if supply {
            let previous=rows.iter().rev().find(|row|row.minute<current.minute);
            match previous {
                None=>skin.choose("无前次发布点","No earlier report").to_owned(),
                Some(prev)=> {
                    let change=stock_delta(prev.value,current.value);
                    let basis=skin.choose("较前一可用发布点","vs previous report");
                    match change {
                        Some(delta)=>{
                            let (sign,color)=if delta==0 {("",p.ivory)} else if delta<0 {("-",p.warning)} else {("+",p.success)};
                            let amount=if delta==0 {"0".into()} else {format_quantity(delta.abs(),1000)};
                            comparison=Some((format!("{sign}{amount} {unit}"),color,delta));
                            basis.to_owned()
                        }
                        None=>format!("{basis} —"),
                    }
                }
            }
        } else if current.minute==last.minute {
            format!("{} {}",skin.choose("较前次报价","vs prior"),change(v.change_bp))
        } else {skin.choose("历史报价","Earlier quote").to_owned()};
        let header=y+if compact {65.} else {74.};
        if let Some((amount,color,delta))=comparison {
            // A small change can be less than a pixel on the zero-based plot.
            // Emphasize the signed reading, never exaggerate the slope.
            let font=if compact {0} else {1};
            let amount_width=(skin.width(&amount,font)+3.).min(w*0.27);
            let basis_width=(skin.width(&info,0)+2.).min(w*0.49-amount_width-8.);
            let arrow=delta!=0 && current.value>0. &&
                skin.width(&label,0)+basis_width+amount_width+31.<=w;
            let basis_x=x+w-amount_width-8.-basis_width-if arrow {14.} else {0.};
            if arrow {
                let cx=x+w-amount_width-8.;
                let cy=header+11.;
                let dy=if delta>0 {-4.} else {4.};
                m.shape(&[[cx-5.,cy-dy],[cx+5.,cy-dy],[cx,cy+dy]],color);
            }
            self.ledger_text(t,&label,[x,header,basis_x-x-7.],p.ivory,false);
            self.ledger_text(t,&info,[basis_x,header,basis_width],p.muted,true);
            if compact {
                self.ledger_text(t,&amount,[x+w-amount_width,header,amount_width],color,true);
            } else {
                self.ledger_value(t,&amount,[x+w,header+11.,amount_width],color,false);
            }
        } else {
            let side=if supply {(skin.width(&info,0)+5.).min(w*0.48)} else {w*0.31};
            self.ledger_text(t,&label,[x,header,w-side-7.],if supply {p.ivory} else {ink},false);
            let tone=if !supply && current.minute==last.minute {
                match v.change_bp {Some(n) if n>0=>p.success,Some(n) if n<0=>p.danger,_=>p.muted}
            } else {p.muted};
            self.ledger_text(t,&info,[x+w-side,header,side],tone,true);
        }
        if ceiling==floor {
            self.ledger_text(t,&value(low),[x+3.,(top+bottom)*0.5-10.,80.],p.ivory,true);
        } else {
            let divisions=if !supply && bottom-top<48. {1} else {divisions};
            for i in 0..=divisions {
                let fraction=f64::from(i)/f64::from(divisions);
                let n=floor+(ceiling-floor)*fraction;
                let y=bottom-(bottom-top)*fraction as f32;
                let tick=if supply {format_quantity((n*1000.).round() as i64,1000)} else {value(n)};
                self.ledger_text(t,&tick,[x+3.,y-9.,left-x-12.],p.ivory,true);
                m.rect(left,y,right-left,1.,if supply && i==0 {p.muted} else {p.line});
            }
        }
        m.rect(left,top,1.,bottom-top+if supply {1.} else {9.},p.line);
        if !supply {m.rect(left,bottom+8.,right-left,1.,p.line);}
        for pair in rows.windows(2) {
            if pair[1].minute-pair[0].minute==1440 {
                m.line(point(pair[0]),point(pair[1]),2.,ink);
            }
        }
        // Compare only with a strictly earlier received report, even at duplicate timestamps.
        let mut previous=None;
        for (i,s) in rows.iter().enumerate() {
            let [xx,yy]=point(s);
            let r=if current.minute==s.minute {5.} else {3.5};
            if current.minute==s.minute {
                m.rect(xx-0.5,top,1.,bottom-top+8.,p.edge);
            }
            if supply && i>0 && rows[i-1].minute<s.minute {
                previous=Some(rows[i-1].value);
            }
            let delta=previous.filter(|_|s.value>0.).and_then(|before|stock_delta(before,s.value));
            let tone=match delta {
                Some(0)=>p.ivory,
                Some(d) if d<0=>p.warning,
                _=>ink,
            };
            if !supply && current.minute==s.minute {
                // A hollow quote marker stays visible even on the axis or report boundary.
                // Keep the original footprint where neighbouring publications are close.
                let room=(i==0 || xx-point(rows[i-1])[0]>=12.)
                    && rows.get(i+1).is_none_or(|next|point(next)[0]-xx>=12.);
                let radius=if room {7.} else {r};
                for (size,color) in [(radius,tone),(radius-2.5,p.shade)] {
                    m.shape(&[[xx-size,yy],[xx,yy-size],[xx+size,yy],[xx,yy+size]],color);
                }
            } else {
                m.shape(&[[xx-r,yy],[xx,yy-r],[xx+r,yy],[xx,yy+r]],tone);
            }
            // Attach a chevron to the diamond without extending the time axis.
            // In dense runs leave room for the selected sample only.
            if let Some(d)=delta.filter(|d|*d!=0) {
                let clear=(i==0 || xx-point(rows[i-1])[0]>=11.)
                    && rows.get(i+1).is_none_or(|next|point(next)[0]-xx>=11.);
                let dir=if d>0 {-1.} else {1.};
                let tip=yy+dir*(r+5.);
                if (clear || current.minute==s.minute) && tip>=top-7. && tip<=bottom+6. {
                    let base=tip-dir*4.;
                    m.line([xx-r,base],[xx,tip],2.,tone);
                    m.line([xx,tip],[xx+r,base],2.,tone);
                }
            }
        }
        let count=rows.len();
        let now=format!("{} {}",skin.choose("当前","Now"),stamp(v.minute));
        if compact {
            let start=stamp(from);
            let a=(skin.width(&start,0)+5.).min(w*if free_footer {0.46} else {0.24});
            let b=(skin.width(&now,0)+5.).min(w*if free_footer {0.52} else {0.30});
            let mut detail=if skin.english() {format!("{count} received · gaps blank · floor to 0.001")}
                else {format!("{count} 点 · 非连续日留空 · 向下取至 0.001")};
            if free_footer && last.minute<v.minute {
                detail.push_str(skin.choose(" · 末点后未收到新报"," · No later report received"));
            }
            let axis=bottom+9.;
            if from!=v.minute {self.ledger_text(t,&start,[x,axis,a],p.muted,false);}
            if free_footer {
                self.ledger_text(t,&detail,[x,axis+24.,w],p.muted,false);
            } else {
                self.ledger_text(t,&detail,[x+a+6.,axis,w-a-b-12.],p.muted,false);
            }
            self.ledger_text(t,&now,[x+w-b,axis,b],p.ivory,true);
            return;
        }
        if from==v.minute {
            skin.tab_label(t,&now,[left,bottom+10.,right-left,22.],p.muted);
        } else {
            let axis_width=(right-left)*0.48;
            self.ledger_text(t,&stamp(from),[left,bottom+11.,axis_width],p.muted,false);
            self.ledger_text(t,&now,[right-axis_width,bottom+11.,axis_width],p.muted,true);
        }
        let mut explanation=if count==1 {skin.choose("仅有一个发布点，暂无连续变化","Only one observation · no trend yet").to_owned()}
            else if skin.english() {format!("{count} publications · gaps between nonconsecutive dates")}
            else {format!("{count} 个发布点 · 非连续日留空 · 悬停查看数值")};
        if last.minute<v.minute {
            explanation.push_str(skin.choose(" · 末点后未收到新报"," · No later report received"));
        }
        self.ledger_text(t,&explanation,[x,bottom+36.,w],p.ivory,false);
        let note=if supply {
            skin.choose("库存向下取至 0.001 后对比 · 仅列已送达且留存的记录","Change compares stock floored to 0.001 · retained reports received only")
        } else if v.window_days>7 {
            skin.choose("仅展示留存且已送达的日报和周报。","Only retained daily and weekly reports received are shown.")
        } else {skin.choose("发布报价与实际成交价可能不同。","Quoted prices may differ from executed prices.")};
        self.ledger_text(t,note,[x,bottom+58.,w],p.muted,false);
    }
}
