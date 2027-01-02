use crate::{formal_ui::{Command,Display},overlay::Mesh,ui::{Action,Hit}};
use serde::Deserialize;
use wwo_map_lab::{display_currency::currency, display_names as names};

mod bourse;
mod catalogue;
mod chart;
mod quotation;

pub(crate) const GOODS_GROUPS: [(&str, &str); 4] = [
    ("all", "全部"),
    ("谷物、薯类与干豆", "基础食品"),
    ("工业制品", "工业用料"),
    ("其他初级产品", "其他商品"),
];

#[derive(Deserialize)]
pub struct Market {
    pub scope:String,pub content:String,pub polity:String,pub country:String,pub market_id:String,
    pub region:String,pub good:String,pub window_days:u32,pub chart_kind:String,pub minute:u64,
    pub book:Vec<Book>,pub offers:Vec<Offer>,pub places:Vec<Choice>,pub countries:Vec<Choice>,
    pub quote:Option<Quote>,pub orders:Vec<Order>,logistics:Vec<Logistics>,chart:Vec<Sample>,pub result:String,
    pub collections:Vec<Collection>,
    pub focus:Option<MarketFocus>,
    #[serde(default)] pub catalog:Vec<Book>,
    #[serde(default)] goods_group:String,
    #[serde(default)] pub good_label:String,
    #[serde(default)] good_unit:String,
    #[serde(default)] pub sites:Vec<MarketSite>,
    #[serde(default)] enterprise_offer:Option<EnterpriseOffer>,
    #[serde(default)] selected_site:Option<String>,
    #[serde(default)] observed:Option<u64>,
    #[serde(default)] change_bp:Option<i64>,
    #[serde(default)] volume:Option<f64>,
    #[serde(default)] unmet:Option<f64>,
}
#[derive(Deserialize)]
pub struct MarketSite {
    pub unit:String,pub place:String,pub point:[f64;2],pub name:String,pub country:String,
    pub ask:Option<i64>,pub bid:Option<i64>,pub carrier:bool,stock:i64,production:f64,demand:f64,
    #[serde(default)] pending_order:i64,
}
#[derive(Deserialize)]
struct EnterpriseOffer {name:String,price:i64,stock:i64,affordable:bool}
pub(crate) fn panel_kind(market: Option<&Market>) -> crate::ui::floating::Kind {
    use crate::ui::floating::Kind;
    match market.map(|m|m.scope.as_str()) {
        Some("international") => Kind::International,
        Some("regional") => Kind::Regional,
        _ => Kind::Page(crate::formal_ui::Page::Market),
    }
}

impl Market {
    pub fn matching_sites<'a>(&'a self, query:&str) -> impl Iterator<Item=(usize,&'a MarketSite)> + 'a {
        let query=query.trim().to_lowercase();
        self.sites.iter().enumerate().filter(move |(_,r)|
            query.is_empty() || r.name.to_lowercase().contains(&query) || r.country.to_lowercase().contains(&query)
                || [false, true].into_iter().any(|english|
                    names::entity_or("places", &r.place, &r.name, english).to_lowercase().contains(&query)
                    || names::entity_or("political_units", &r.unit, &r.country, english).to_lowercase().contains(&query)))
    }
}
#[derive(Clone, Copy, Deserialize)]
pub struct MarketFocus {
    pub serial:u64,
    pub point:[f64;2],
    pub mpp:f64,
    pub shift:f64,
}
#[derive(Deserialize)]
pub struct Book {
    pub id:String,pub label:String,price:String,quantity:String,
    #[serde(default)] category:String,
    #[serde(default)] unit:String,
    #[serde(default)] change_bp:Option<i64>,
    #[serde(default)] observed:Option<u64>,
}
#[derive(Deserialize)]
pub struct Offer {
    pub good:String,pub commodity:String,pub site:String,place:String,seller:String,
    currency:String,available:i64,
}
#[derive(Deserialize)]
pub struct Choice {pub id:String,label:String}
#[derive(Deserialize)]
pub struct Quote {
    pub token:u64,pub accepted:bool,pub commodity:String,pub name:String,pub quantity:u64,
    pub scale:u64,quoted_quantity:u64,amount:Option<i64>,
    currency_name:String,error:String,onsite:bool,
    #[serde(default)] price:Option<i64>,
    #[serde(default)] unit:String,
}
#[derive(Deserialize)]
pub struct Order {
    pub id:String,good:String,buyer:String,seller:String,from:String,to:String,
    pub pending:i64,pub transit:i64,pub arrived:i64,pub delivered:i64,pub cancelled:i64,
    pub goods_amount:Option<i64>,pub freight_amount:i64,currency:String,
    #[serde(default)] onsite:bool,
}
#[derive(Deserialize)]
pub struct Collection {pub order:String,pub shipment:String,pub quantity:u64}
#[derive(Deserialize)]
struct Logistics {
    name:String, details:String,
    #[serde(default)] english:Option<Box<[String;2]>>,
}
impl Logistics {
    fn display(&self,en:bool)->(&str,&str) {
        if en {
            if let Some([name,details])=self.english.as_deref() {return (name,details);}
        }
        (&self.name,&self.details)
    }
}
#[derive(Deserialize)]
struct Sample {minute:u64,value:f64}
#[derive(Deserialize)]
pub struct Holding {
    pub id: String,
    label: String,
    pub quantity: i64,
    scale: i64,
    unit: String,
    #[serde(default)]
    pub consume_quantity: Option<i64>,
}

impl Market {
    pub fn logistics_len(&self)->usize{self.logistics.len()}
    pub fn status(&self)->serde_json::Value {
        let quote=self.quote.as_ref().map(|q|serde_json::json!({"id":q.commodity,"token":q.token,
            "accepted":q.accepted,"quantity":q.quantity,"amount":q.amount}));
        let orders:Vec<_>=self.orders.iter().map(|r|serde_json::json!({"id":r.id,"buyer":r.buyer,"seller":r.seller,
            "delivered":r.delivered,"pending":r.pending,"goods":r.goods_amount})).collect();
        serde_json::json!({"scope":self.scope,"content":self.content,"polity":self.polity,"market_id":self.market_id,
            "region":self.region,"book":self.book.iter().map(|r|&r.id).collect::<Vec<_>>(),
            "offer_ids":self.offers.iter().map(|r|(&r.commodity,&r.site,&r.place,&r.currency)).collect::<Vec<_>>(),
            "quote":quote,"orders":orders,"result":self.result,
            "collections":self.collections.iter().map(|c|(&c.order,&c.shipment,c.quantity)).collect::<Vec<_>>()})
    }
}

pub fn format_quantity(value:i64,scale:i64)->String {
    if scale<=1 {return value.to_string();}
    format!("{:.3}", value as f64/scale as f64).trim_end_matches('0').trim_end_matches('.').to_owned()
}

pub fn parse_quantity(input:&str,scale:u64)->Option<u64>{
    let (whole,fraction)=input.split_once('.').unwrap_or((input,""));
    if !whole.bytes().chain(fraction.bytes()).all(|v|v.is_ascii_digit())||fraction.len()>6{return None;}
    let denominator=10u64.pow(fraction.len() as u32);
    let numerator=if fraction.is_empty(){0}else{fraction.parse::<u64>().ok()?};
    let scaled=numerator.checked_mul(scale)?;
    if scaled%denominator!=0{return None;}
    let whole=if whole.is_empty(){0}else{whole.parse::<u64>().ok()?};
    let value=whole.checked_mul(scale)?.checked_add(scaled/denominator)?;
    (value>0 && value<=1_000_000).then_some(value)
}

fn command(verb:&'static str,index:usize)->Option<Action>{Some(Action::Hud(Command::Market(verb,index)))}

pub(crate) fn shipment_time(minute:i64) -> String {
    u64::try_from(minute).map(bourse::stamp).unwrap_or_default()
}

impl Display<'_> {
    fn market_tab(&self, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>, area: [f32; 4],
        label: &str, action: Option<Action>, active: bool) {
        let hover = action.is_some() && crate::lobby::contains(area, self.cursor);
        crate::skin1900::button_state(m, area, active, action.is_some(), hover);
        let theme = crate::skin1900::palette();
        let color = if action.is_some() { theme.ivory } else { theme.muted };
        self.skin.tab_label(t, label, area, color);
        if let Some(action) = action { hits.push(Hit { area, action }); }
    }

    pub(crate) fn property(&self,m:&mut Mesh,art:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>){
        let theme = crate::skin1900::palette();
        let Some([x,y,w,h])=self.page_rect() else{return;};
        self.folio(m,art,t,hits,[x,y,w,h],"人物 · 持有物");
        let Some(s)=self.session else{self.skin.text(t,"当前没有进行中的游戏",0,[x+20.,y+75.],w-40.,theme.muted);return;};
        if s.property.is_empty(){
            self.empty_market(m,t,hits,[x+20.,y+73.,w-40.,h-114.],
                self.skin.choose("暂无个人持有物","No personal items"),
                self.skin.choose("个人购买的物品在此查看或消费。采购的货批另见实物货运。","Purchases appear here. Freight lots are listed under Cargo."),
                "local_market",self.skin.choose("查看当地市场","Local market"));
        }
        for (index, row) in s.property.iter().enumerate().skip(self.hud.market_offset).take(((h-114.)/33.) as usize) {
            let top=y+74.+(index-self.hud.market_offset) as f32*33.;
            self.skin.text(t,&names::entity_or("commodities", &row.id, &row.label, self.skin.english()),0,[x+22.,top],w*0.36,theme.ivory);
            self.skin.text(t,&format!("{} {}",format_quantity(row.quantity,row.scale),row.unit),0,[x+w*0.4,top],w*0.30,theme.ivory);
            if let Some(quantity) = row.consume_quantity {
                self.market_tab(m,t,hits,[x+w*0.70,top-2.,w*0.30-23.,25.],
                    &format!("{} {} {}",self.skin.choose("消费","Use"),format_quantity(quantity, row.scale),row.unit),
                    Some(Action::Hud(Command::Consume(index))),false);
            }
            crate::skin1900::rule(m,x+22.,top+26.,w-46.);
        }
        if !s.property_feedback.is_empty() {
            self.skin.text(t,&names::text(&s.property_feedback, self.skin.english()),0,[x+22.,y+h-30.],w-44.,theme.muted);
        }
    }

    pub(crate) fn market(&self,m:&mut Mesh,art:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>){
        let theme = crate::skin1900::palette();
        let Some([x,y,w,h])=self.page_rect() else{return;};
        let market=self.session.and_then(|s|s.market.as_ref());
        let title=market.map(|view|match view.scope.as_str(){
            "international"=>"国际大宗市场".to_owned(),
            "regional"=>format!("{} · 区域市场", names::entity_or("places", &view.region,
                view.places.iter().find(|p|p.id==view.region).map_or("",|p|p.label.as_str()), self.skin.english())),
            _=>format!("{} · 国内市场",names::entity_or("political_units", &view.polity, &view.country, self.skin.english())),
        }).unwrap_or_else(||"市场".into());
        self.decorated_folio(m,art,t,hits,[x,y,w,h],&title,"market_crest");
        let Some(v)=market else {
            self.skin.text(t,if self.session.is_some(){"正在读取市场行情。"}else{"当前没有进行中的游戏"},0,[x+20.,y+72.],w-40.,theme.muted);return;
        };
        if let Some(q)=&v.quote {self.quote_panel(m,t,hits,v,[x,y,w,h],q);return;}
        let bx=x+20.;let bw=w-40.;
        let scope_width=bw/5.;
        for (i,(id,label)) in [("international",self.skin.choose("国际市场","International")),("domestic",self.skin.choose("国内市场","Domestic"))].into_iter().enumerate(){
            self.market_tab(m,t,hits,[bx+i as f32*scope_width,y+62.,scope_width-5.,27.],label,
                command(id,0),v.scope==id);
        }
        let international=v.scope=="international";
        let all=international && matches!(v.content.as_str(),"transport"|"activity");
        let market_name=if all && v.content=="transport" {
            self.skin.choose("各国货运 · 境内及跨境","All countries · domestic & cross-border").into()
        } else if all {
            self.skin.choose("各国可见订单","Visible orders · all countries").into()
        } else {
            names::entity_or("political_units",&v.polity,&v.country,self.skin.english())
        };
        let market_name = if !international && v.content=="transport" {
            format!("{market_name} · {}",self.skin.choose("始发或到达，含跨境","From or to, incl. cross-border"))
        } else if international && !all {
            format!("{} · {market_name}", self.skin.choose("所选国","Selected country"))
        } else { market_name };
        self.skin.tab_label(t,&market_name,[bx+2.*scope_width,y+62.,scope_width*2.-5.,27.],theme.gold);
        self.market_tab(m,t,hits,[bx+4.*scope_width,y+62.,scope_width-5.,27.],self.skin.choose("选择国家","Country"),
            (!v.countries.is_empty()).then(|| command("countries",0)).flatten(),self.hud.market_chooser==Some("countries"));
        let mut tabs = vec![("quotes",self.skin.choose("报价簿","Quotes")),("trends",self.skin.choose("商品地点","Sites")),("goods",self.skin.choose("商品目录","Catalogue")),
            ("transport",self.skin.choose("货运记录", "Shipments")),("activity",self.skin.choose("订单记录","Orders"))];
        if self.session.is_some_and(|s| s.transport.is_some()) { tabs.push(("freight",self.skin.choose("实物货运","Cargo"))); }
        let tab_width = bw / tabs.len() as f32;
        for (i,(id,label)) in tabs.into_iter().enumerate(){
            let selected=match id{"trends"=>matches!(v.content.as_str(),"good"|"trend"),_=>v.content==id};
            self.market_tab(m,t,hits,[bx+i as f32*tab_width,y+100.,tab_width-5.,28.],label,
                if id=="trends"&&v.book.is_empty(){None}else{command(id,0)},selected&&self.hud.market_chooser.is_none());
        }
        let top=y+145.;let floor=y+h-49.;
        let first=self.hud.market_offset;
        let order_rows=((floor-top)/64.) as usize;
        // Freight starts six pixels below the tabs. Reserve the taller receipt
        // footer when present and fit only complete records.
        let shipment_top=y+134.;
        let shipment_height=y+h-shipment_top-if v.result.starts_with("现场交付") {46.} else {40.};
        let shipment_pitch=if v.content=="transport" && v.logistics.iter().any(|r|r.details.lines().nth(2).is_some()) {
            96.
        } else {60.};
        let shipment_rows=(shipment_height/shipment_pitch) as usize;
        let footer=if !v.result.is_empty(){names::text(&v.result, self.skin.english())}
            else if self.hud.market_search.is_some(){self.skin.choose("仅列可见交易地点 · 卖为市场卖价，收为市场收购价","Visible sites only · ask and funded bid").into()}
            else if self.hud.market_chooser==Some("countries"){self.skin.choose("选国后切换至该国国内市场 · 仅显示已送达的报价","Select a country to open its domestic book of received quotes").into()}
            else if self.hud.market_chooser.is_some(){self.skin.choose("选择交易地点 · 报价须已送达","Select a site · Received quotes only").into()}
            else if matches!(v.content.as_str(),"quotes"|"goods") {
                let list=if v.content=="goods" {&v.catalog} else {&v.book};
                if let Some(time)=list.iter().filter_map(|r|r.observed).max().map(bourse::stamp) {
                    if self.skin.english() {format!("Selected country only · Latest {time} · vs prior quote · — unavailable")}
                    else {format!("仅列所选国 · 最新发布 {time} · 涨跌比前次报价 · — 缺测")}
                } else if v.content=="goods" {
                    self.skin.choose("当前目录未见已送达的报价 · — 表示缺测，库存未知","No received quotes in this selection · — means unknown, including stock").into()
                } else {
                    self.skin.choose("仅列所选国 · 可在商品目录查看未报价商品","Selected country only · See the catalogue for unquoted goods").into()
                }
            } else if v.content=="transport" {
                self.skin.choose("在途及最近到货 · 箭头为签约起讫地，缺地点时只列国家","In transit and recent arrivals · Contract endpoints, or countries if unknown").into()
            } else if v.content=="activity" && !v.orders.is_empty() {
                self.skin.choose("只列本人或获准企业的原料订单","Materials orders for you or authorized firms only").into()
            } else if international && !all {self.skin.choose("按所选国家和地点显示已送达报价","Received reports for the selected country and site").into()}
            else {String::new()};
        let (rows,total)=match v.content.as_str(){
            "transport"=>(shipment_rows,v.logistics.len()),
            "activity"=>(order_rows,v.orders.len()),
            _=>(0,0),
        };
        if v.result.starts_with("现场交付") {
            m.rect(bx,y+h-43.,bw,34.,theme.shade);
            m.rect(bx,y+h-43.,3.,34.,theme.success);
            self.ledger_text(t,&footer,[bx+10.,y+h-36.,bw-131.],theme.success,false);
            self.market_tab(m,t,hits,[bx+bw-113.,y+h-41.,110.,30.],
                self.skin.choose("查看持有物","Inventory"),command("inventory",0),false);
        } else if v.result.is_empty() && self.hud.market_search.is_none() && self.hud.market_chooser.is_none()
            && rows>0 && first<total && (total>rows || first>0) {
            let range=format!("{}–{} / {} · {}",first+1,(first+rows).min(total),total,self.skin.choose("滚轮翻阅","Scroll"));
            let span=(self.skin.width(&range,0)+4.).min(bw*0.32);
            self.ledger_text(t,&range,[bx,y+h-34.,span],theme.gold,false);
            self.ledger_text(t,&footer,[bx+span+12.,y+h-34.,bw-span-12.],theme.muted,true);
        } else {
            self.ledger_text(t,&footer,[bx,y+h-34.,bw],if v.result.is_empty(){theme.muted}else{theme.warning},false);
        }
        if let Some(query)=self.hud.market_search.as_deref() {
            let start=top+39.;
            let count=v.matching_sites(query).count();
            let en=self.skin.english();
            let title=self.skin.choose("搜索地点或国家","Find site or country");
            let fallback=if v.good_label.is_empty() {
                v.book.iter().chain(&v.catalog).find(|r|r.id==v.good).map_or("",|r|r.label.as_str())
            } else {v.good_label.as_str()};
            let product=names::entity_or("commodities",&v.good,fallback,en);
            let matches=format!("{}  {count} / {}",self.skin.choose("匹配","Matches"),v.sites.len());
            let tag=(self.skin.width(title,0).max(self.skin.width(&product,0))+10.).min(bw*0.36);
            let tally=(self.skin.width(&matches,0)+10.).min(bw*0.26);
            let field=bw-88.-tag-tally;
            if !product.is_empty() {
                self.ledger_text(t,&product,[bx,top-5.,tag-7.],theme.gold,false);
            }
            self.ledger_text(t,title,[bx,top+if product.is_empty(){4.}else{14.},tag-7.],theme.muted,false);
            m.rect(bx+tag,top,field,28.,theme.shade);
            m.rect(bx+tag,top+27.,field,1.,theme.gold);
            let input=self.skin.search_input(query,field-12.);
            self.skin.text_raw(t,&input,1,[bx+tag+6.,top],field-12.,theme.ivory);
            self.ledger_text(t,&matches,[bx+tag+field+6.,top+4.,tally-6.],theme.gold,true);
            self.row(m,t,hits,[bx+bw-76.,top,76.,27.],self.skin.choose("地图","Map"),command("map_locations",0),false);
            if count==0 {
                let empty=v.sites.is_empty();
                let title=if empty {self.skin.choose("暂无可见的交易地点","No visible trading sites")}
                    else {self.skin.choose("暂无符合搜索条件的可见交易地点","No visible sites match your search")};
                let hint=if empty {self.skin.choose("搜索范围仅限当前商品的可见交易地点。","Search covers only visible trading sites for this commodity.")}
                    else {self.skin.choose("请更改地点或国家名称，或清空搜索查看全部可见地点。","Try a different site or country, or clear the search to see all visible sites.")};
                m.rect(bx,start,bw,63.,theme.shade);
                m.rect(bx,start,3.,63.,theme.line);
                self.ledger_text(t,title,[bx+13.,start+7.,bw-26.],theme.ivory,false);
                self.ledger_text(t,hint,[bx+13.,start+33.,bw-26.],theme.muted,false);
            }
            for (row,(index,site)) in v.matching_sites(query).skip(first).take(((floor-start)/38.) as usize).enumerate() {
                let yy=start+row as f32*38.;
                let place = names::entity_or("places", &site.place, &site.name, self.skin.english());
                let country = names::entity_or("political_units", &site.unit, &site.country, self.skin.english());
                let label = if place == country { place } else { format!("{place} · {country}") };
                self.row(m,t,hits,[bx,yy,bw*0.51,31.],&label,command("location",index),false);
                if let (0,Some(ask),Some(bid))=(site.pending_order,site.ask,site.bid) {
                    let money=currency(&site.unit);
                    let unit=market_unit(&v.good_unit,en);
                    let denomination=if en {money.symbol} else {money.name};
                    let per=format!("{denomination}/{unit}");
                    let right=(self.skin.width(&per,0)+6.).min(bw*0.19);
                    let cell=(bw*0.48-right)*0.5;
                    for (i,(tag,price,ink)) in [(self.skin.choose("卖","Ask"),ask,theme.gold),
                        (self.skin.choose("收","Bid"),bid,theme.success)].into_iter().enumerate() {
                        self.ledger_text(t,&format!("{tag} {}",money.number(price)),[bx+bw*0.52+i as f32*cell,yy+5.,cell-7.],ink,true);
                    }
                    self.ledger_text(t,&per,[bx+bw-right,yy+5.,right],theme.muted,true);
                } else {
                    self.ledger_text(t,&location_prices(site,&v.good_unit,en),[bx+bw*0.53,yy+5.,bw*0.47],theme.ivory,true);
                }
            }
            return;
        }
        if let Some(which)=self.hud.market_chooser {
            let list=if which=="places"{&v.places}else{&v.countries};
            if list.is_empty() {
                self.ledger_text(t,self.skin.choose("暂无可选项","No choices available"),[bx,top,bw],theme.muted,false);
                return;
            }
            let rows=choice_page_size(floor-top);
            let last=list.len().saturating_sub(rows);
            let first=first.min(last);
            let end=(first+rows).min(list.len());
            for (i,row) in list.iter().enumerate().skip(first).take(rows){
                let label = names::entity_or(if which == "places" { "places" } else { "political_units" },
                    &row.id, &row.label, self.skin.english());
                self.row(m,t,hits,[bx,top+(i-first) as f32*30.,bw-17.,27.],&label,command(if which=="places"{"region"}else{"country"},i),false);
            }
            if let Some((track,thumb))=crate::formal_ui::drawer_scrollbar([bx,top,bw,rows as f32*30.],end-first,list.len(),first) {
                m.rect(track[0],track[1],track[2],track[3],theme.shade);
                m.rect(thumb[0]+3.,thumb[1],thumb[2]-6.,thumb[3],theme.gold);
            }
            let range=format!("{} – {end} / {}",first+1,list.len());
            self.ledger_text(t,&range,[bx,floor-26.,bw-90.],theme.ivory,false);
            let prev=if first==last {first.saturating_sub(1)/rows*rows} else {first.saturating_sub(rows)};
            for (i,(label,offset,enabled)) in [("<",prev,first>0),(">",end.min(last),end<list.len())].into_iter().enumerate() {
                self.market_tab(m,t,hits,[bx+bw-84.+44.*i as f32,floor-30.,40.,27.],label,
                    enabled.then(||command("book_page",offset)).flatten(),false);
            }
            return;
        }
        match v.content.as_str() {
            "freight"=>self.freight_page(m,t,hits,[bx,top,bw,floor-top]),
            "good"=>self.good_panel(m,t,hits,v,[bx,top,bw,floor-top],footer.is_empty() && v.result.is_empty()),
            "trend"=>self.trend_panel(m,t,hits,v,[bx,top,bw,floor-top],footer.is_empty() && v.result.is_empty()),
            "activity"=>{
                if v.orders.is_empty(){
                    self.empty_market(m,t,hits,[bx,top,bw,floor-top],
                        self.skin.choose("暂无可见的企业原料订单","No visible materials orders"),
                        self.skin.choose("只列本人或获准企业的订单。个人现场购买请查看持有物。","Only your own or authorized firms’ orders appear here. See Inventory for personal purchases."),
                        "inventory",self.skin.choose("查看持有物","Inventory"));
                }
                for (i,row) in v.orders.iter().skip(first).take(order_rows).enumerate(){
                    let yy=top+i as f32*64.;
                    let en=self.skin.english();
                    let route=format!("{} → {}",names::entity_or("places",&row.from,&row.from,en),
                        names::entity_or("places",&row.to,&row.to,en));
                    let good=names::entity_or("commodities",&row.good,&row.good,en);
                    self.market_record_header(m,t,[bx,yy,bw,62.],first+i,&route,&good);
                    let collection=v.collections.iter().enumerate().find(|(_,c)|c.order==row.id);
                    let width=bw-20.-if collection.is_some(){96.}else{0.};
                    let stage=if en && row.onsite {format!("Pending {} kg · Delivered {} kg",row.pending,row.delivered)}
                        else if en {format!("Pending {} · In transit {} · Ready {} · Delivered {} · Cancelled {}",row.pending,row.transit,row.arrived,row.delivered,row.cancelled)}
                        else if row.onsite {format!("待交付 {} 千克 · 已交付 {} 千克",row.pending,row.delivered)}
                        else {format!("待发 {} · 在途 {} · 待领 {} · 已交付 {} · 已取消 {}",row.pending,row.transit,row.arrived,row.delivered,row.cancelled)};
                    self.ledger_text(t,&stage,[bx+10.,yy+21.,width],theme.ivory,false);
                    let paid=row.goods_amount.map_or_else(|| self.skin.choose("货款未公开或未结算","Payment undisclosed or unsettled").to_owned(),
                        |amount|format!("{} {}",self.skin.choose("已付货款","Paid"),currency(&row.currency).amount(amount)));
                    let delivery=if row.onsite {self.skin.choose("现场交割","On site").to_owned()}
                        else {format!("{} {}",self.skin.choose("运费","Freight"),currency(&row.currency).amount(row.freight_amount))};
                    self.ledger_text(t,&paid,[bx+10.,yy+40.,width*0.56],theme.muted,false);
                    self.ledger_text(t,&delivery,[bx+10.+width*0.58,yy+40.,width*0.42],theme.muted,true);
                    if let Some((index,collection))=collection {
                        self.row(m,t,hits,[bx+bw-93.,yy+30.,93.,24.],&format!("提货 {}",collection.quantity),command("collect",index),false);
                    }
                }
            },
            "transport"=>{
                if v.logistics.is_empty(){
                    let cargo=self.session.is_some_and(|s|s.transport.is_some());
                    self.empty_market(m,t,hits,[bx,top,bw,floor-top],
                        self.skin.choose("暂无在途或最近到货记录","No current shipments or recent arrivals"),
                        self.skin.choose("本页列市场间货运。个人及企业可经办的货批另见实物货运。","Market shipments only. See Cargo for lots you can manage."),
                        if cargo {"freight"} else {"quotes"},if cargo {self.skin.choose("查看实物货运","Cargo")} else {self.skin.choose("查看报价簿","Quotes")});
                }
                let en=self.skin.english();
                let local=|s:&str|names::text(s,en);
                let x=bx+20.;
                let width=(bw-30.).max(0.);
                // Size columns from this page only. Country and city can share the
                // same endpoint, so keep the contract arrow separate from the dots.
                let rows=v.logistics.iter().skip(first).take(shipment_rows);
                let mut source=1_f32;
                let mut target=1_f32;
                let mut goods=0_f32;
                for row in rows.clone() {
                    let (name,_)=row.display(en);
                    let (route,good)=name.rsplit_once(" · ").unwrap_or((name,""));
                    goods=goods.max(self.skin.width(good,0)+4.);
                    if let Some((from,to))=route.split_once(" → ") {
                        source=source.max(self.skin.width(from,0));
                        target=target.max(self.skin.width(to,0));
                    }
                }
                let goods=goods.clamp(width*0.19,width*0.32);
                let route_width=width-goods-8.;
                let split=(route_width-24.)*(source/(source+target)).clamp(0.32,0.68);
                let pitch=(shipment_height/shipment_rows.max(1) as f32).floor().clamp(shipment_pitch,shipment_pitch+6.);
                let shown=rows.len();
                let mut previous=None;
                for (i,row) in rows.enumerate(){
                    let start=shipment_top+i as f32*pitch;
                    let (name,details)=row.display(en);
                    let height=if details.lines().nth(2).is_some() {96.} else {60.};
                    let yy=start+((pitch-height)*0.5).floor();
                    let (route,good)=name.rsplit_once(" · ").unwrap_or((name,""));
                    let mut lines=details.lines();
                    let status=lines.next().unwrap_or_default();
                    let (quantity,timing)=status.split_once(" · ").unwrap_or(("",status));
                    let (state,time)=timing.split_once(' ').unwrap_or((timing,""));
                    let (label,ink)=match state {
                        "已交付"=>(self.skin.choose("已交付","Delivered"),theme.success),
                        "预计到达"=>(self.skin.choose("预计到达","Expected"),theme.gold),
                        "旧约到达"=>(self.skin.choose("旧约到达","Legacy ETA"),theme.muted),
                        "返航"=>(self.skin.choose("返航","Returning"),theme.warning),
                        "停运待续"=>(self.skin.choose("停运待续","On hold"),theme.warning),
                        _=>(state,theme.ivory),
                    };
                    let fill=if (first+i)%2==0 {crate::skin1900::alpha(theme.raised,85)} else {theme.shade};
                    m.rect(bx,start,bw,pitch-2.,fill);
                    if previous.is_some_and(|s|s!=state) {m.rect(bx,start-2.,bw,1.,theme.edge);}
                    previous=Some(state);
                    let cx=bx+10.;
                    let cy=yy+29.;
                    let diamond=|r:f32|[[cx,cy-r],[cx+r,cy],[cx,cy+r],[cx-r,cy]];
                    if state=="已交付" {m.shape(&diamond(5.),ink);}
                    else {
                        let ring=diamond(4.5);
                        for j in 0..4 {m.line(ring[j],ring[(j+1)%4],1.5,ink);}
                    }
                    if let Some((from,to))=route.split_once(" → ") {
                        self.ledger_text(t,&local(from),[x,yy+2.,split],theme.ivory,false);
                        self.ledger_text(t,"→",[x+split+3.,yy+2.,18.],theme.muted,false);
                        self.ledger_text(t,&local(to),[x+split+24.,yy+2.,route_width-split-24.],theme.ivory,false);
                    } else { self.ledger_text(t,&local(route),[x,yy+2.,route_width],theme.ivory,false); }
                    self.ledger_text(t,&local(good),[x+width-goods,yy+2.,goods],theme.gold,true);
                    let tag=width.min(if en {440.} else {370.})*0.2;
                    let time=if en && state=="返航" {
                        time.replace("预计 ","ETA ").replace(" 返港"," at port")
                    } else {local(time)};
                    self.ledger_text(t,label,[x,yy+20.,tag-4.],ink,false);
                    self.ledger_text(t,&time,[x+tag,yy+20.,width*0.69-tag],theme.ivory,false);
                    self.ledger_text(t,&local(quantity),[x+width*0.71,yy+20.,width*0.29],theme.ivory,true);
                    let costs=lines.next().unwrap_or_default();
                    let (value,rest)=costs.split_once(" · ").unwrap_or((costs,""));
                    let (slots,fare)=rest.split_once(" · ").unwrap_or(("",rest));
                    let value=if en {value.replacen("货值 ","Value ",1)} else {local(value)};
                    let slots=if en && slots=="1 货位" {"1 slot".to_owned()}
                        else if en {slots.replace(" 货位"," slots")} else {local(slots)};
                    let fare=if en {fare.replacen("本次预约运费 ","Booked fare ",1)} else {local(fare)};
                    self.ledger_text(t,&value,[x,yy+38.,width*0.38],theme.muted,false);
                    self.ledger_text(t,&slots,[x+width*0.39,yy+38.,width*0.15],theme.muted,false);
                    self.ledger_text(t,&fare,[x+width*0.55,yy+38.,width*0.45],theme.muted,true);
                    for (line,extra) in lines.take(2).enumerate() {
                        for (column,field) in extra.split(" · ").take(3).enumerate() {
                            let cell=width/3.;
                            self.ledger_text(t,field,[x+column as f32*cell,yy+56.+line as f32*18.,cell-4.],
                                if line==0 && column==0 {theme.gold} else {theme.muted},column==2);
                        }
                    }
                }
                if shown>0 && total>shown {
                    let track=pitch*shipment_rows as f32-2.;
                    let thumb=(track*shown as f32/total as f32).max(12.);
                    let offset=(track-thumb)*first as f32/(total-shown) as f32;
                    m.rect(bx+bw-6.,shipment_top,3.,track,theme.edge);
                    m.rect(bx+bw-6.,shipment_top+offset,3.,thumb,theme.gold);
                }
            },
            _=>self.book_panel(m,t,hits,v,[bx,top,bw,floor-top]),
        }
    }

    fn market_record_header(&self,m:&mut Mesh,t:&mut Mesh,[x,y,w,h]:[f32;4],index:usize,route:&str,good:&str) {
        let theme=crate::skin1900::palette();
        let fill=if index%2==0 {crate::skin1900::alpha(theme.raised,85)} else {theme.shade};
        m.rect(x,y,w,h,fill);
        m.rect(x,y+4.,2.,16.,theme.edge);
        let width=w-20.;
        let span=(self.skin.width(good,0)+3.).min(width*0.34);
        self.ledger_text(t,route,[x+10.,y+2.,width-span-8.],theme.ivory,false);
        self.ledger_text(t,good,[x+w-10.-span,y+2.,span],theme.gold,true);
    }
}

// Keep catalogue paging and wheel limits on the same row interval as the panel.
fn book_layout(h:f32,catalog:bool)->(f32,f32,f32) {
    let pitch=if h>=295. {33.} else {29.};
    let (lift,drop)=if catalog && h<295. {(10.,6.)} else {(0.,0.)};
    let start=if catalog {59.-lift} else {27.};
    (start,h-30.+drop,pitch)
}

pub(crate) fn choice_page_size(h:f32)->usize {
    (((h-30.)/30.) as usize).max(1)
}

pub(crate) fn book_page_size(h:f32,catalog:bool)->usize {
    let (start,footer,pitch)=book_layout(h,catalog);
    (((footer-start-5.)/pitch) as usize).max(1)
}

// Translate a catalogue unit as a whole, before composing prices or quantities.
pub(crate) fn market_unit(unit:&str,en:bool)->&str {
    if !en {return unit;}
    match unit {
        "吨"=>"t", "千克"=>"kg", "百头"=>"(100 head)", "兆瓦时"=>"MWh",
        "百吨公里"=>"(100 t-km)", "千件"=>"(1,000 items)", "标准机组"=>"standard machine set",
        "标准车组"=>"standard trainset", "千支"=>"(1,000 arms)", "百万发"=>"million rounds",
        "百套"=>"(100 sets)", "百匹"=>"(100 bolts)", "百箱"=>"(100 cases)",
        "百件"=>"(100 items)", "百万支"=>"million sticks", _=>unit,
    }
}

fn location_prices(site:&MarketSite,unit:&str,en:bool)->String {
    if site.pending_order > 0 { return if en {format!("Firm order · {} kg pending",site.pending_order)}
        else {format!("企业待交 {} 千克",site.pending_order)}; }
    let money = currency(&site.unit);
    if en {
        let unit=market_unit(unit,true);
        return match (site.ask,site.bid) {
            (Some(a),Some(b))=>format!("Ask {} · Bid {} {}/{unit}",money.number(a),money.number(b),money.symbol),
            (Some(a),None)=>format!("Ask {}/{unit}",money.localized(a,true)),
            (None,Some(b))=>format!("Bid {}/{unit}",money.localized(b,true)),
            _=>String::new(),
        };
    }
    match (site.ask,site.bid) {
        (Some(ask),Some(bid))=>format!("卖 {} · 收 {} {} / {unit}",money.number(ask),money.number(bid),money.name),
        (Some(ask),None)=>format!("卖 {} / {unit}",money.amount(ask)),
        (None,Some(bid))=>format!("收 {} / {unit}",money.amount(bid)),
        _=>String::new(),
    }
}
