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
struct Logistics {name:String,details:String}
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
        for (i,(id,label)) in [("international","国际市场"),("domestic","国内市场")].into_iter().enumerate(){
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
        let market_name = if international && !all {
            format!("{} · {market_name}", self.skin.choose("所选国","Selected country"))
        } else { market_name };
        self.skin.tab_label(t,&market_name,[bx+2.*scope_width,y+62.,scope_width*2.-5.,27.],theme.gold);
        self.market_tab(m,t,hits,[bx+4.*scope_width,y+62.,scope_width-5.,27.],"选择国家",
            (!v.countries.is_empty()).then(|| command("countries",0)).flatten(),self.hud.market_chooser==Some("countries"));
        let mut tabs = vec![("quotes","报价簿"),("trends","商品地点"),("goods","商品目录"),
            ("transport",self.skin.choose("货运记录", "Shipments")),("activity",self.skin.choose("订单记录","Orders"))];
        if self.session.is_some_and(|s| s.transport.is_some()) { tabs.push(("freight","实物货运")); }
        let tab_width = bw / tabs.len() as f32;
        for (i,(id,label)) in tabs.into_iter().enumerate(){
            let selected=match id{"trends"=>matches!(v.content.as_str(),"good"|"trend"),_=>v.content==id};
            self.market_tab(m,t,hits,[bx+i as f32*tab_width,y+100.,tab_width-5.,28.],label,
                if id=="trends"&&v.book.is_empty(){None}else{command(id,0)},selected&&self.hud.market_chooser.is_none());
        }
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
                self.skin.choose("列在途及最近到货 · 箭头表示签约起讫地，缺地点时只列国家","In transit and recent arrivals · Contract endpoints, or countries if unknown").into()
            } else if international && !all {self.skin.choose("按所选国家和地点显示已送达报价","Received reports for the selected country and site").into()}
            else {String::new()};
        if v.result.starts_with("现场交付") {
            m.rect(bx,y+h-43.,bw,34.,theme.shade);
            m.rect(bx,y+h-43.,3.,34.,theme.success);
            self.ledger_text(t,&footer,[bx+10.,y+h-36.,bw-131.],theme.success,false);
            self.market_tab(m,t,hits,[bx+bw-113.,y+h-41.,110.,30.],
                self.skin.choose("查看持有物","Inventory"),command("inventory",0),false);
        } else {
            self.ledger_text(t,&footer,[bx,y+h-34.,bw],if v.result.is_empty(){theme.muted}else{theme.warning},false);
        }
        let top=y+145.;let floor=y+h-49.;
        let first=self.hud.market_offset;
        if let Some(query)=self.hud.market_search.as_deref() {
            self.skin.text(t,&format!("搜索地点或国家  {query}_"),1,[bx,top],bw-82.,theme.ivory);
            self.row(m,t,hits,[bx+bw-76.,top,76.,27.],"地图",command("map_locations",0),false);
            let start=top+39.;
            let count=v.matching_sites(query).count();
            if count==0 { self.skin.text(t,"暂无符合条件的交易地点",0,[bx,start],bw,theme.muted); }
            for (row,(index,site)) in v.matching_sites(query).skip(first).take(((floor-start)/38.) as usize).enumerate() {
                let yy=start+row as f32*38.;
                let place = names::entity_or("places", &site.place, &site.name, self.skin.english());
                let country = names::entity_or("political_units", &site.unit, &site.country, self.skin.english());
                let label = if place == country { place } else { format!("{place} · {country}") };
                self.row(m,t,hits,[bx,yy,bw*0.51,31.],&label,command("location",index),false);
                self.skin.text(t,&location_prices(site,&v.good_unit),0,[bx+bw*0.54,yy+6.],bw*0.46,theme.ivory);
            }
            return;
        }
        if let Some(which)=self.hud.market_chooser {
            let list=if which=="places"{&v.places}else{&v.countries};
            let rows=((floor-top)/30.) as usize;
            for (i,row) in list.iter().enumerate().skip(first).take(rows){
                let label = names::entity_or(if which == "places" { "places" } else { "political_units" },
                    &row.id, &row.label, self.skin.english());
                self.row(m,t,hits,[bx,top+(i-first) as f32*30.,bw,27.],&label,command(if which=="places"{"region"}else{"country"},i),false);
            }
            return;
        }
        match v.content.as_str() {
            "freight"=>self.freight_page(m,t,hits,[bx,top,bw,floor-top]),
            "good"=>self.good_panel(m,t,hits,v,[bx,top,bw,floor-top]),
            "trend"=>self.trend_panel(m,t,hits,v,[bx,top,bw,floor-top]),
            "activity"=>{
                if v.orders.is_empty(){
                    self.empty_market(m,t,hits,[bx,top,bw,floor-top],
                        self.skin.choose("暂无可见的企业原料订单","No visible materials orders"),
                        self.skin.choose("只列本人或获准企业的订单。个人现场购买请查看持有物。","Only your own or authorized firms’ orders appear here. See Inventory for personal purchases."),
                        "inventory",self.skin.choose("查看持有物","Inventory"));
                }
                for (i,row) in v.orders.iter().skip(first).take(((floor-top)/64.) as usize).enumerate(){
                    let yy=top+i as f32*64.;
                    self.skin.text(t,&format!("{} · {} → {}",
                        names::entity_or("commodities", &row.good, &row.good, self.skin.english()),
                        names::entity_or("places", &row.from, &row.from, self.skin.english()),
                        names::entity_or("places", &row.to, &row.to, self.skin.english())),0,[bx,yy],bw,theme.ivory);
                    let stage=if row.onsite {format!("待交付 {} 千克 · 已交付 {} 千克",row.pending,row.delivered)}
                        else {format!("待发 {} · 在途 {} · 待领 {} · 已交付 {} · 已取消 {}",row.pending,row.transit,row.arrived,row.delivered,row.cancelled)};
                    self.ledger_text(t,&stage,[bx,yy+19.,bw],theme.muted,false);
                    let paid=row.goods_amount.map_or_else(|| "货款未公开或未结算".into(),|amount|format!("已付货款 {}",currency(&row.currency).amount(amount)));
                    let delivery=if row.onsite {"现场交割".into()}else{format!("运费 {}",currency(&row.currency).amount(row.freight_amount))};
                    self.skin.text(t,&format!("{paid} · {delivery}"),0,[bx,yy+37.],bw-96.,theme.muted);
                    if let Some((index,collection))=v.collections.iter().enumerate().find(|(_,c)|c.order==row.id){
                        self.row(m,t,hits,[bx+bw-93.,yy+30.,93.,24.],&format!("提货 {}",collection.quantity),command("collect",index),false);
                    }
                    crate::skin1900::rule(m,bx,yy+57.,bw);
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
                for (i,row) in v.logistics.iter().skip(first).take(((floor-top)/66.) as usize).enumerate(){
                    let yy=top+i as f32*66.;
                    self.ledger_text(t,&names::text(&row.name,self.skin.english()),[bx,yy,bw],theme.ivory,false);
                    for (j,line) in row.details.lines().take(2).enumerate(){
                        self.ledger_text(t,&names::text(line,self.skin.english()),[bx,yy+19.+j as f32*18.,bw],theme.muted,false);
                    }
                }
            },
            _=>self.book_panel(m,t,hits,v,[bx,top,bw,floor-top]),
        }
    }
}

pub(crate) fn book_page_size(h:f32,catalog:bool)->usize {
    let headers=if catalog {59.} else {27.};
    let pitch=if h>=295. {33.} else {29.};
    (((h-headers-35.)/pitch) as usize).max(1)
}

fn location_prices(site:&MarketSite,unit:&str)->String {
    if site.pending_order > 0 { return format!("企业待交 {} 千克",site.pending_order); }
    let money = currency(&site.unit);
    match (site.ask,site.bid) {
        (Some(ask),Some(bid))=>format!("卖 {} · 收 {} {} / {unit}",money.number(ask),money.number(bid),money.name),
        (Some(ask),None)=>format!("卖 {} / {unit}",money.amount(ask)),
        (None,Some(bid))=>format!("收 {} / {unit}",money.amount(bid)),
        _=>String::new(),
    }
}
