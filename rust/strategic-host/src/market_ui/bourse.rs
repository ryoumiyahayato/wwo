//! Player-facing market readings. Prices are quoted in integer ledger minor
//! units. Only the presentation converts them into the chosen local currency.
use super::*;
use crate::skin1900::{palette, rule};

pub(super) fn stamp(minute: u64) -> String {
    let mut clock=wwo_map_lab::formal_clock::GameClock::default();
    let Ok(n)=i64::try_from(minute) else {return "—".into();};
    if clock.advance_minutes(n).is_err() {return "—".into();}
    let d=clock.current_date();
    format!("{:04}-{:02}-{:02} {:02}:{:02}",d.year,d.month,d.day,d.hour,d.minute)
}

pub(super) fn change(bp:Option<i64>) -> String {
    bp.map_or_else(||"—".into(),|n|format!("{:+.2}%",n as f64/100.))
}

pub(super) fn units(value:f64)->String {
    if value>0. && value<0.001 {return "<0.001".into();}
    format!("{value:.3}").trim_end_matches('0').trim_end_matches('.').to_owned()
}

impl Market {
    pub(super) fn site(&self)->Option<(usize,&MarketSite)> {
        self.sites.iter().enumerate().find(|(_,r)|self.selected_site.as_deref()==Some(r.place.as_str()))
    }
    pub(super) fn location(&self,en:bool)->String {
        let country=names::entity_or("political_units",&self.polity,&self.country,en);
        if let Some((_,site))=self.site() {
            let place=names::entity_or("places",&site.place,&site.name,en);
            if !place.is_empty() && place!=country {return format!("{country} · {place}");}
        }
        country
    }
}

impl Display<'_> {
    // Right-align values by their column edge. Scale the complete reading,
    // including its denomination, without shortening the displayed number.
    pub(super) fn ledger_value(&self,t:&mut Mesh,value:&str,[right,center,width]:[f32;3],ink:[u8;4],large:bool) {
        let (font,height)=if large {(2,31.)} else {(1,27.)};
        let scale=((width-1.)/self.skin.width(value,font).max(1.)).clamp(0.,1.);
        self.skin.text_scaled(t,value,font,[right,center-height*scale*0.5,width],ink,scale,true);
    }

    pub(super) fn ledger_text(&self,t:&mut Mesh,label:&str,[x,y,w]:[f32;3],color:[u8;4],right:bool) {
        let scale=((w-1.)/self.skin.width(label,0).max(1.)).clamp(0.,1.);
        self.skin.text_scaled(t,label,0,[if right {x+w} else {x},y+(1.-scale)*9.,w],color,scale,right);
    }

    pub(super) fn good_header(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,v:&Market,
                   [x,y,w]:[f32;3],back:&'static str) {
        let skin=self.skin;
        let p=palette();
        let entry=v.book.iter().chain(v.catalog.iter()).find(|row|row.id==v.good);
        let original=if v.good_label.is_empty() {
            entry.map_or("",|row|row.label.as_str())
        } else {&v.good_label};
        let name=names::entity_or("commodities",&v.good,original,skin.english());
        crate::formal_ui::back_button(m,hits,[x,y,38.,28.],Action::Hud(Command::Market(back,0)));
        super::catalogue::seal(m,x+58.,y+14.,&v.good,entry.map_or("",|row|row.category.as_str()));
        let available=(w-86.).max(1.);
        let location=v.location(skin.english());
        let title=skin.width(&name,1)+4.;
        let site=(skin.width(&location,0)+4.).min(available*0.56);
        let span=title.min(available-site);
        let scale=span/title;
        skin.text_scaled(t,&name,1,[x+75.,y+12.*(1.-scale),span],p.gold,scale,false);
        self.ledger_text(t,&location,[x+86.+span,y+4.,available-span],p.ivory,true);
    }

    pub(super) fn good_panel(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,v:&Market,[x,y,w,h]:[f32;4],free_footer:bool) {
        let skin=self.skin;
        let p=palette();
        self.good_header(m,t,hits,v,[x,y,w],"quotes");
        let nav=|dx:f32,width:f32|[x+w*dx,y+35.,w*width-5.,27.];
        self.market_tab(m,t,hits,nav(0.,0.2),skin.choose("地图选点","Map"),command("map_locations",0),false);
        self.market_tab(m,t,hits,nav(0.2,0.21),skin.choose("搜索地点","Find sites"),command("search_locations",0),false);
        let count=v.sites.len();
        let coverage=if skin.english() && count==1 {"1 visible trading site".to_owned()}
            else if skin.english() {format!("{count} visible trading sites")} else {format!("当前可见 {count} 个交易地点")};
        skin.tab_label(t,&coverage,nav(0.41,0.38),p.muted);
        self.market_tab(m,t,hits,nav(0.79,0.21),skin.choose("行情趋势","History"),command("trend",0),false);
        let Some((index,site))=v.site() else {
            self.empty_market(m,t,hits,[x,y+78.,w,h-78.],skin.choose("本市场暂无可交易地点","No tradable site here"),
                skin.choose("可搜索其他可见地点。报价未送达或没有可办交易时，地点不列入。","Only delivered offers at eligible sites appear here."),"search_locations",
                skin.choose("搜索地点","Find sites"));
            return;
        };
        let english=skin.english();
        let money=currency(&site.unit);
        let currency=if english {money.symbol} else {money.name};
        let unit=market_unit(&v.good_unit,english);
        let bottom=y+h;
        let has_bread=v.enterprise_offer.is_some();
        let foot=bottom-if has_bread {66.} else {32.};
        let space=(foot-y-71.).min(224.);
        if site.pending_order>0 {
            self.ledger_text(t,&location_prices(site,&v.good_unit,english),[x,(y+88.).min(foot-30.),w],p.gold,false);
        } else {
            let compact=space<173.;
            let roomy=foot-y>=324.;
            let inline=space<121.;
            let tight=space<64.;
            let top=y+if tight {63.} else if inline {65.} else {70.};
            let tw=(w-10.)/3.;
            let card_height=if tight {18.} else if inline {21.} else if compact {45.} else if roomy {76.} else {56.};
            let price=|n:Option<i64>|n.map_or_else(||"—".to_owned(),|n|format!("{} {currency}/{unit}",money.number(n)));
            for (i,(label,value,ink)) in [
                (skin.choose("市场卖价",if inline {"Ask"} else {"Market ask"}),price(site.ask),p.gold),
                (skin.choose("市场收购价",if inline {"Bid"} else {"Funded bid"}),price(site.bid),p.success),
                (skin.choose("可见库存",if inline {"Stock"} else {"Reported stock"}),format!("{} {unit}",format_quantity(site.stock,1000)),p.ivory)
            ].into_iter().enumerate() {
                let left=x+(tw+5.)*i as f32;
                m.rect(left,top,tw,card_height,p.shade);
                if inline {
                    m.rect(left,top,2.,card_height,ink);
                    self.ledger_text(t,&format!("{label}  {value}"),[left+5.,top,tw-8.],ink,false);
                    continue;
                }
                m.rect(left,top,tw,2.,ink);
                self.ledger_text(t,label,[left+8.,top+if roomy {7.} else {3.},tw-16.],p.muted,false);
                if !compact {
                    self.ledger_value(t,&value,[left+tw-10.,top+if roomy {49.} else {38.},tw-20.],ink,roomy);
                } else {
                    self.ledger_text(t,&value,[left+8.,top+card_height-24.,tw-16.],ink,true);
                }
            }
            let stamp=v.observed.map(stamp).unwrap_or_else(||"—".into());
            let report=format!("{} {stamp}",skin.choose("报价发布","Published"));
            let delta=format!("{} {}",skin.choose("较上次报价","vs prior quote"),change(v.change_bp));
            let meta=top+card_height+if inline {0.} else if roomy {6.} else {3.};
            let meta_width=if tight {w*0.55} else {w};
            let delta_ink=match v.change_bp {Some(n) if n>0=>p.success,Some(n) if n<0=>p.danger,_=>p.muted};
            self.ledger_text(t,&report,[x,meta+if roomy {3.} else {0.},meta_width*0.55],p.muted,false);
            if roomy {
                let percent=change(v.change_bp);
                let amount=(skin.width(&percent,1)+2.).min(w*0.23);
                self.ledger_text(t,skin.choose("较上次报价","vs prior quote"),[x+w*0.56,meta+3.,w*0.44-amount-9.],p.muted,true);
                self.ledger_value(t,&percent,[x+w,meta+14.,amount],delta_ink,false);
            } else {
                self.ledger_text(t,&delta,[x+meta_width*0.56,meta,meta_width*0.44],delta_ink,true);
            }
            let max=site.production.max(site.demand);
            let track=crate::skin1900::alpha(p.muted,32);
            let span=w*0.53;
            let stride=if compact {23.} else if roomy {35.} else {28.};
            let start=meta+if roomy {37.} else {25.};
            let flows=[(skin.choose("日产","Output/day"),site.production,p.success),
                (skin.choose("日需","Demand/day"),site.demand,p.warning)];
            let bar=if inline && !tight {
                flows.iter().map(|(title,n,_)|w*0.49-skin.width(&format!("{title}  {} {unit}",units(*n)),0)-10.)
                    .fold(w*0.20,f32::min).max(0.)
            } else {0.};
            for (i,(title,n,ink)) in flows.into_iter().enumerate() {
                let ink=if n==0. {p.muted} else {ink};
                if inline {
                    let left=if tight {x+w*(0.56+0.22*i as f32)} else {x+w*0.51*i as f32};
                    let yy=if tight {meta} else {meta+19.};
                    let width=if tight {w*0.22} else {w*0.49};
                    let reading=format!("{title}  {} {unit}",units(n));
                    if bar>0. {
                        m.rect(left+width-bar,yy+6.,bar,8.,track);
                        if max>0. && n>0. {m.rect(left+width-bar,yy+6.,bar*(n/max) as f32,8.,ink);}
                    }
                    self.ledger_text(t,&reading,[left,yy,width-bar-3.],ink,false);
                    continue;
                }
                let yy=start+i as f32*stride;
                self.ledger_text(t,title,[x,yy,w*0.17],ink,false);
                m.rect(x+w*0.18,yy+6.,span,9.,track);
                if max>0. && n>0. { m.rect(x+w*0.18,yy+6.,span*(n/max) as f32,9.,ink); }
                let reading=format!("{} {unit}",units(n));
                if roomy {
                    self.ledger_value(t,&reading,[x+w,yy+11.,w*0.28],p.ivory,false);
                } else {
                    self.ledger_text(t,&reading,[x+w*0.72,yy,w*0.28],p.ivory,true);
                }
            }
            let last=if inline {meta+42.} else {start+2.*stride};
            // Keep the quote and enterprise actions at their original positions.
            let fits=last+22.<=foot-3.;
            if fits || free_footer {
                let row=if fits {last} else {bottom+12.};
                let volume=match v.volume {
                    Some(n)=>format!("{} {unit}",units(n)),
                    None if v.observed.is_some()=>skin.choose("未日结","No close").to_owned(),
                    None=>"—".to_owned(),
                };
                let unmet=v.unmet.map_or_else(||"—".to_owned(),|n|format!("{} {unit}",units(n)));
                if roomy {
                    m.rect(x,row,w,53.,p.shade);
                    m.rect(x+w*0.5,row+6.,1.,41.,p.line);
                    for (i,(label,value,known)) in [
                        (skin.choose("上期成交量","Last closed volume"),volume.as_str(),v.volume.is_some()),
                        (skin.choose("未满足需求","Unmet demand"),unmet.as_str(),v.unmet.is_some())
                    ].into_iter().enumerate() {
                        let left=x+w*0.5*i as f32;
                        self.ledger_text(t,label,[left+10.,row+2.,w*0.5-20.],p.muted,false);
                        self.ledger_value(t,value,[left+w*0.5-10.,row+36.,w*0.5-20.],if known {p.ivory} else {p.muted},false);
                    }
                } else {
                    m.rect(x,row-2.,w,24.,p.shade);
                    m.rect(x+w*0.5,row+2.,1.,16.,p.line);
                    self.ledger_text(t,&format!("{}  {volume}",skin.choose("上期成交量","Last closed volume")),
                        [x+5.,row,w*0.5-12.],if v.volume.is_some(){p.ivory}else{p.muted},false);
                    self.ledger_text(t,&format!("{}  {unmet}",skin.choose("未满足需求","Unmet demand")),
                        [x+w*0.5+7.,row,w*0.5-12.],if v.unmet.is_some(){p.ivory}else{p.muted},true);
                }
            }
        }
        if (64.0..121.0).contains(&space) {m.rect(x,foot-3.,w,1.,p.line);}
        else if space>=121. {rule(m,x,foot-6.,w);}
        let bw=(w*0.27).min(165.);
        if site.carrier && self.session.is_some_and(|s|s.place!=site.place) {
            self.market_tab(m,t,hits,[x+w-bw,foot,bw,29.],skin.choose("查询运输","Check transport"),command("carrier",index),false);
        }
        if v.offers.is_empty() {
            let info=if site.pending_order>0 {skin.choose("企业原料订单","Enterprise materials order")}
                else if self.session.is_some_and(|s|s.place!=site.place) {skin.choose("异地仅供查询，须到当地办理采购","Visit the site to purchase locally")}
                else {skin.choose("此处暂无可购买库存","No stock offered for sale")};
            self.ledger_text(t,info,[x,foot+4.,w-bw-8.],p.muted,false);
        }
        for (i,offer) in v.offers.iter().enumerate() {
            let yy=foot+i as f32*34.;
            if yy+28.>bottom {break;}
            let seller=if english && offer.seller=="当地市场" {"Local market".to_owned()} else {names::text(&offer.seller,english)};
            let label=format!("{seller} · {}",skin.choose("可现场交付","On-site delivery"));
            self.ledger_text(t,&label,[x,yy+4.,w-bw-8.],p.ivory,false);
            self.market_tab(m,t,hits,[x+w-bw,yy,bw,29.],skin.choose("查看报价","Get quote"),
                (offer.available>0).then(||command("offer",i)).flatten(),false);
        }
        if let Some(offer)=&v.enterprise_offer {
            let label=format!("{} · {} kg · {} / kg",names::text(&offer.name,english),offer.stock,money.localized(offer.price,english));
            self.ledger_text(t,&label,[x,bottom-28.,w-bw-8.],p.ivory,false);
            self.market_tab(m,t,hits,[x+w-bw,bottom-32.,bw,29.],skin.choose("购买 1 千克","Buy 1 kg"),
                offer.affordable.then(||command("local_bread",0)).flatten(),false);
        }
    }
}
