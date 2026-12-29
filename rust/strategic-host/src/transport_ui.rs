use crate::{
    formal_ui::{Command, Display, Skin},
    overlay::Mesh,
    transport_scene::{GeometryEvidence, TransportScene},
    ui::{Action, Hit, Mode},
    world::World,
};
use serde::{Deserialize, Serialize};
use wwo_map_lab::{
    display_names as names,
    formal_bootstrap::{mode_name, InitialWorld},
    transport::{NodeCoverage, TransportMode, TransportSegment},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum ObjectId {
    Node(String),
    Segment(String),
    Vehicle { segment: String, reservation: u64 },
}

#[derive(Clone)]
pub enum Link {
    Object(ObjectId),
    MapMode(Mode),
    Travel(String),
    CurrentTravel,
    Market(String),
    Freight(u64),
}

pub struct Context<'a> {
    pub skin: &'a Skin,
    pub world: &'a InitialWorld,
    pub map: &'a World,
    pub date: &'a str,
    pub mode: Mode,
    pub scene: &'a TransportScene,
    pub debug: bool,
}

pub struct Detail {
    commodity: Option<String>,
    movement: u64,
    availability: u64,
    title: String,
    summary: Vec<String>,
    details: Vec<String>,
    pub links: Vec<(String, Link)>,
}

const TOP: f32 = 88.;
const ROW: f32 = 29.;

impl Detail {
    pub fn build(c: &Context<'_>, selected: &ObjectId) -> Option<Self> {
        let mut d = Self {
            commodity: c.world.administration().commodity_id().map(str::to_owned),
            movement: c.world.freight_movement_revision(),
            availability: c.world.transport().availability_revision(),
            title: String::new(), summary: vec![], details: vec![], links: vec![],
        };
        match selected {
            ObjectId::Node(id) => { c.node(id, &mut d)?; }
            ObjectId::Segment(id) => { c.segment(id, &mut d)?; }
            ObjectId::Vehicle { segment, reservation } => {
                c.segment(segment, &mut d)?;
                if c.world.is_player_transport_reservation(*reservation) {
                    d.links.push(("查看本人行程".into(), Link::CurrentTravel));
                }
                if let Some(lot) = c.world.freight_for_reservation(*reservation) {
                    d.links.push(("查看在途货物".into(), Link::Freight(lot.id)));
                }
            }
        }
        Some(d)
    }

    pub fn is_current(&self, world: &InitialWorld) -> bool {
        self.commodity.as_deref() == world.administration().commodity_id()
            && self.movement == world.freight_movement_revision()
            && self.availability == world.transport().availability_revision()
    }

    pub fn rect(&self, size: [u32; 2], expanded: bool) -> [f32; 4] {
        let base = 52. + self.summary.len() as f32 * 23.
            + (self.links.len() + usize::from(!self.details.is_empty())) as f32 * ROW;
        let details = if expanded { self.details.len() as f32 * 36. } else { 0. };
        [17., TOP, 402_f32.min(size[0] as f32 - 34.),
            (base + details).min((size[1] as f32 - TOP - 145.).max(base))]
    }
    pub fn floating_rect(&self,hud:&crate::formal_ui::Hud,size:[u32;2])->[f32;4] {
        hud.floating.bounds(crate::ui::floating::Kind::Transport,size,self.rect(size,hud.transport_detail_expanded))
    }
}

impl Context<'_> {
    fn place<'a>(&'a self, id: &'a str) -> &'a str {
        self.world.place_display_name(id, self.skin.english())
    }

    fn destination(&self, id: &str, label: String, d: &mut Detail) {
        if self.world.player_alive() && self.world.can_book_transport_to(id) {
            d.links.push((label, Link::Travel(id.into())));
        }
    }

    fn jurisdiction<'a>(&'a self, id: &str) -> Option<&'a str> {
        let sources = self.world.sources();
        let polity = sources.place_polity(id).or_else(|| {
            sources.polities().get(self.world.transport().unit_at(id)?)
        })?;
        if self.date < polity.valid_from.as_str() || self.date >= polity.valid_to.as_str() {
            return None;
        }
        self.map.polities.iter().find(|row| row.id == polity.id && row.active(self.date))
            .map(|row| self.skin.country_name(row)).filter(|name| !name.is_empty())
            .or_else(|| names::entity_ref("political_units", &polity.id, self.skin.english()))
            .or_else(|| names::entity_ref("political_units", &polity.id, !self.skin.english()))
            .or_else(|| Some(names::safe_label(&polity.name_zh, true, "")).filter(|name| !name.is_empty()))
    }

    fn edge(&self, id: &str) -> Option<&TransportSegment> {
        let network = self.world.transport();
        if network.evidence(id).is_some_and(|record| !record.applies_on(self.date)) { return None; }
        network.segment(id)
    }

    fn node(&self, id: &str, d: &mut Detail) -> Option<()> {
        let network = self.world.transport();
        network.node(id)?;
        let name = self.place(id);
        if name.is_empty() { return None; }
        if self.mode == Mode::Political {
            d.links.push((self.skin.choose("在经济地图显示", "Show in economic map").into(), Link::MapMode(Mode::Economic)));
        }
        d.title = name.into();
        d.summary.push(match network.coverage(id) {
            NodeCoverage::Connected => "可办理运输",
            NodeCoverage::Impassable => "已知连接停运",
            _ => "暂无可办理的已知连接",
        }.into());
        if self.mode == Mode::Political {
            if let Some(name) = self.jurisdiction(id) { d.summary.push(name.into()); }
        }
        self.destination(id, "运往此处".into(), d);
        if self.mode == Mode::Economic {
            if let Some(unit) = self.world.market_unit_at(id) {
                d.links.push(("查看商品供需".into(), Link::Market(unit.into())));
            }
        }
        let sea_connections = || self.scene.node_corridors(id).iter().filter_map(|id| self.edge(id))
            .filter(|edge| edge.mode == TransportMode::Shipping);
        for edge in sea_connections().filter(|edge| edge.id == "shipping_channel")
            .chain(sea_connections().filter(|edge| edge.id != "shipping_channel")).take(2) {
            let other = if edge.from == id { &edge.to } else { &edge.from };
            let name = self.place(other);
            if name.is_empty() { continue; }
            d.links.push((format!("海运 · {name}"), Link::Object(ObjectId::Segment(edge.id.clone()))));
        }
        Some(())
    }

    fn segment(&self, id: &str, d: &mut Detail) -> Option<()> {
        let edge = self.edge(id)?;
        let network = self.world.transport();
        let direction = if edge.bidirectional { "往返" } else { "至" };
        let (from, to) = (self.place(&edge.from), self.place(&edge.to));
        if from.is_empty() || to.is_empty() { return None; }
        d.title = format!("{from} {direction} {to}");
        if let Some(access) = network.availability(id) {
            let status = if !access.open || access.capacity_units == 0 { "停运" }
                else if access.capacity_units < edge.profile.capacity_units { "减运" }
                else { "运营" };
            let capacity = if access.open { access.capacity_units } else { 0 };
            d.summary.push(format!("{} · {status} · 运力 {capacity}", mode_name(edge.mode)));
            if let Some(cause) = access.cause {
                use wwo_map_lab::transport::InterruptionCause;
                d.summary.push(match cause {
                    InterruptionCause::BrokenBridge => self.skin.choose("断桥", "Broken bridge"),
                    InterruptionCause::Blockade => self.skin.choose("封锁", "Blockade"),
                }.into());
            }
        }
        if self.mode == Mode::Political {
            let mut names: Vec<_> = [&edge.from, &edge.to].into_iter().filter_map(|id| self.jurisdiction(id)).collect();
            names.dedup();
            if !names.is_empty() { d.summary.push(names.join(" / ")); }
        }
        for endpoint in [&edge.from, &edge.to] {
            self.destination(endpoint, format!("运往 {}", self.place(endpoint)), d);
        }
        let geometry = self.scene.segment_geometry(&edge.id);
        match geometry {
            GeometryEvidence::EstimatedSeaTrack => d.summary.push("估计航迹".into()),
            GeometryEvidence::SeaRelation => d.summary.push("港口运输关系 · 航迹待核实".into()),
            GeometryEvidence::Unmapped if edge.mode == TransportMode::Shipping => d.summary.push("航迹待核实".into()),
            _ => (),
        }
        d.details.push(match geometry {
            GeometryEvidence::HistoricalCorridor => "走廊有历史线位资料",
            GeometryEvidence::EstimatedCorridor => "按历史站点与地理走廊概化，非实测线位",
            GeometryEvidence::EstimatedSeaTrack => "按历史通航走廊估计，参考现有水陆边界",
            GeometryEvidence::SeaRelation => "虚线指示承运关系，具体航道待考证",
            GeometryEvidence::Schematic => "端点示意",
            GeometryEvidence::Unmapped if edge.mode == TransportMode::Shipping => "海运联系 · 航迹未确认",
            GeometryEvidence::Unmapped => "运营连接 · 线位未确认",
        }.into());
        d.details.push(format!("基准运行 {} 分钟", edge.profile.travel_minutes));
        if id == "shipping_channel" {
            d.details.push("泰晤士河口的历史水深与分时潮位待核实。".into());
        }
        if self.debug {
            if let Some(evidence) = network.evidence(id) { d.details.push(evidence.source.clone()); }
        }
        Some(())
    }

}

impl Display<'_> {
    pub(crate) fn transport_detail(&self, d: &Detail, panel: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>) {
        let expanded = self.hud.transport_detail_expanded;
        let [x, y, w, h] = d.floating_rect(self.hud,self.size);
        let left = x + 14.;
        let width = w - 28.;
        let theme = crate::skin1900::palette();
        crate::skin1900::panel(panel, [x, y, w, h]);
        crate::skin1900::rule(panel, left, y + 42., width);
        self.skin.paragraph(text, &d.title, 1, [left, y + 10., width - 38., 38.], theme.ivory, 0.94);
        crate::formal_ui::close_button(panel, hits, [x + w - 15., y + 8.],
            Action::Hud(Command::CloseTransportDetail));
        let mut top = y + 48.;
        for value in &d.summary {
            self.skin.text(text, value, 0, [left, top], width, theme.muted);
            top += 23.;
        }
        for (index, (value, _)) in d.links.iter().enumerate() {
            self.row(panel, text, hits, [left, top, width, 25.], value,
                Some(Action::Hud(Command::TransportDetail(index))), false);
            top += ROW;
        }
        if !d.details.is_empty() {
            self.transport_toggle(panel, text, hits, [left, top, 124., 25.], self.skin.choose("详细资料", "Details"),
                Command::ToggleTransportDetail, expanded);
            top += ROW;
            if expanded {
                for value in &d.details {
                    if top + 34. > y + h { break; }
                    self.skin.paragraph(text, value, 0, [left, top, width, 34.], theme.muted, 0.94);
                    top += 36.;
                }
            }
        }
    }
}

#[derive(Deserialize, PartialEq)]
pub struct TransportView {
    pub destinations: Vec<Destination>,
    pub destination: String,
    pub destination_label: String,
    pub location: String,
    #[serde(default)]
    pub station_location: String,
    pub cargo: bool,
    pub can_plan_work_trip: bool,
    pub can_move_home: bool,
    pub can_commute: bool,
    pub active: bool,
    #[serde(default)]
    pub freight_can_plan: bool,
    pub passenger_lines: Vec<String>,
    pub passenger_notice: String,
    pub travel_confirm: bool,
    #[serde(default)]
    pub report_for_work: bool,
    pub lots: Vec<CargoRow>,
    pub freight_lines: Vec<String>,
    pub freight_notice: String,
    pub freight_actions: Vec<TransportAction>,
    #[serde(default)]
    pub freight_stops: Vec<String>,
}

impl TransportView {
    pub fn planning(&self) -> bool {
        if self.cargo {
            self.freight_can_plan
        } else {
            !self.active
        }
    }
}

#[derive(Deserialize, PartialEq)]
pub struct Destination { pub id: String, pub label: String }

#[derive(Deserialize, PartialEq)]
pub struct CargoRow { pub id: u64, pub label: String, pub selected: bool }

#[derive(Deserialize, PartialEq)]
pub struct TransportAction { pub id: String, pub label: String }

fn action(command: Command) -> Option<Action> {
    Some(Action::Hud(command))
}

fn transport(verb: &'static str, index: usize) -> Option<Action> {
    action(Command::Transport(verb, index))
}

impl Display<'_> {
    pub(crate) fn travel_page(&self, panels: &mut Mesh, art: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>) {
        let Some([x, y, w, h]) = self.page_rect() else { return };
        self.folio(panels, art, text, hits, [x, y, w, h], "运输");
        self.transport_form(panels, text, hits, [x + 17., y + 55., w - 34., h - 65.], false);
    }

    pub(crate) fn freight_page(&self, panels: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>, bounds: [f32; 4]) {
        self.transport_form(panels, text, hits, bounds, true);
    }

    fn transport_form(&self, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>, [x,y,w,h]: [f32;4], freight: bool) {
        let theme = crate::skin1900::palette();
        let Some(v) = self.session.and_then(|s| s.transport.as_ref()) else { return };
        let half = w * 0.5;
        if let Some(query) = &self.hud.transport_directory {
            let field = if query.is_empty() { "输入地点名称" } else { query };
            self.row(m,t,hits,[x,y,w,30.],field,None,true);
            let width = w / 4.;
            for (i, label) in ["全部", "城市", "港口", "地区"].into_iter().enumerate() {
                self.row(m,t,hits,[x+i as f32*width,y+39.,width-4.,27.],label,
                    action(Command::TransportCategory(i)),self.hud.transport_category==i);
            }
            if v.destinations.is_empty() {
                self.skin.text(t,if query.is_empty() { "输入名称或选择类别" } else { "未找到可办理运输的地点" },
                    0,[x,y+78.],w,theme.muted);
            }
            let rows = ((h-76.)/32.).max(0.) as usize;
            for (i, row) in v.destinations.iter().take(rows).enumerate() {
                self.row(m,t,hits,[x,y+76.+i as f32*32.,w,28.],
                    &names::entity_or("places", &row.id, &row.label, self.skin.english()),transport("destination",i),false);
            }
            return;
        }

        let cargo = freight || v.cargo;
        let mut top = y;
        let heading = if cargo && v.lots.is_empty() && v.destination_label.is_empty() {
            self.skin.choose("实物货运 · 已有货物","Freight · Existing cargo").to_owned()
        } else if v.destination_label.is_empty() {
            if cargo && !v.lots.iter().any(|lot|lot.selected) {
                self.skin.choose("选择货物","Select cargo").to_owned()
            } else if cargo {
                self.skin.choose("选择目的地","Select destination").to_owned()
            } else {"选择目的地".to_owned()}
        } else {
            format!("运往 {}", names::entity_or("places", &v.destination, &v.destination_label, self.skin.english()))
        };
        self.skin.text(t,&heading,1,[x,top],w,theme.ivory);
        top += 30.;
        if v.planning() && !(cargo && v.lots.is_empty()) {
            self.skin.text(t,"点击地图上的城市或港口",0,[x,top+5.],half-4.,theme.muted);
        }
        self.row(m,t,hits,[x+half,top,half,27.],"搜索地点",action(Command::TransportDirectory),false);
        top += 36.;
        if !freight {
            self.row(m,t,hits,[x,top,half-4.,27.],"本人",transport("passenger",0),!cargo);
            self.row(m,t,hits,[x+half,top,half,27.],"已有货物",transport("cargo",0),cargo);
            top += 36.;
        }

        if cargo {
            if v.lots.is_empty() {
                m.rect(x,top,w,107.,theme.shade);
                m.rect(x,top,3.,107.,theme.edge);
                self.skin.text(t,self.skin.choose("暂无可经办货批","No freight lots to manage"),0,[x+12.,top+8.],w-24.,theme.gold);
                self.skin.tab_label(t,self.skin.choose("报价后选「购入货批 · 另办运输」。个人购买请查看持有物。","Choose “Buy freight lot · ship separately”. Personal purchases go to Inventory."),
                    [x+6.,top+34.,w-12.,22.],theme.ivory);
                self.row(m,t,hits,[x+12.,top+65.,half,29.],self.skin.choose("查看市场报价","Market quotes"),
                    action(Command::Market("local_market",0)),false);
                return;
            }
            let lot = v.lots.iter().find(|lot| lot.selected).map_or("选择货物", |lot| &lot.label);
            self.transport_toggle(m, t, hits, [x,top,w,28.], &names::text(lot, self.skin.english()),
                Command::TransportLots, self.hud.transport_lots_open);
            top += 35.;
            if self.hud.transport_lots_open {
                let rows = ((y+h-top)/31.).max(0.) as usize;
                for (i, lot) in v.lots.iter().enumerate().skip(self.hud.lot_offset).take(rows) {
                    self.row(m,t,hits,[x,top,w,27.],&names::text(&lot.label, self.skin.english()),transport("lot",i),lot.selected);
                    top += 31.;
                }
                return;
            }
            self.freight_callouts(m,t,&v.freight_stops);
            let mut buttons = Vec::new();
            for row in &v.freight_actions {
                let verb = match row.id.as_str() {
                    "freight_quote" => "freight_quote",
                    "freight_dispatch" => "freight_dispatch",
                    "sale_quote" => "sale_quote",
                    "sale_confirm" => "sale_confirm",
                    _ => continue,
                };
                buttons.push((row.label.as_str(),transport(verb,0)));
            }
            if !freight && v.freight_lines.len() > 3 {
                buttons.push((self.skin.choose("行程详情", "Itinerary"),action(Command::TransportSteps)));
            }
            top = self.transport_buttons(m,t,hits,[x,top,w],&buttons);
            self.transport_lines(t,[x,top,w,y+h-top],&v.freight_lines,&v.freight_notice,if freight {8} else {5});
        } else {
            let station = if v.station_location.is_empty() { &v.location } else { &v.station_location };
            self.skin.text(t,&format!("{} {}",if v.active { "上一站" } else { "出发地" }, names::text(station, self.skin.english())),0,[x,top],w,theme.muted);
            top += 25.;
            let mut buttons = Vec::new();
            if v.active {
                buttons.push(("到下一站下车",transport("stop",0)));
            } else if v.travel_confirm {
                buttons.push(("付款并预约",transport("depart",0)));
                if v.report_for_work {
                    buttons.push(("赴任并每日出勤",transport("report_for_work",0)));
                }
            } else if !v.destination.is_empty() && v.destination_label != v.location {
                buttons.push(("更新报价",transport("preview",0)));
            }
            if v.can_plan_work_trip && !v.travel_confirm { buttons.push(("查询赴任路线",transport("work_trip",0))); }
            if !v.passenger_lines.is_empty() || v.can_commute || v.can_move_home {
                buttons.push((self.skin.choose("行程详情", "Itinerary"),action(Command::TransportSteps)));
            }
            top = self.transport_buttons(m,t,hits,[x,top,w],&buttons);
            if self.hud.transport_steps && !v.travel_confirm {
                let mut options = Vec::new();
                if v.can_commute { options.push(("设／停通勤",transport("commute",0))); }
                if v.can_move_home { options.push(("登记迁居",transport("move_home",0))); }
                top = self.transport_buttons(m,t,hits,[x,top,w],&options);
            }
            self.transport_lines(t,[x,top,w,y+h-top],&v.passenger_lines,&v.passenger_notice,3);
        }
    }

    fn transport_toggle(&self, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>, area: [f32; 4],
        label: &str, command: Command, expanded: bool) {
        let [x, y, w, h] = area;
        crate::skin1900::button(m, area, expanded || crate::lobby::contains(area, self.cursor), true);
        let scale = ((w - 38.) / self.skin.width(label, 0).max(1.)).clamp(0.8, 1.);
        self.skin.text_scaled(t, label, 0, [x + 8., y + (h - 18. * scale) * 0.5, w - 38.],
            crate::skin1900::palette().ivory, scale, false);
        crate::skin1900::chevron(m, [x + w - 27., y, 24., h], expanded);
        hits.push(Hit { area, action: Action::Hud(command) });
    }

    fn transport_buttons(&self, m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,[x,y,w]:[f32;3],
        buttons:&[(&str,Option<Action>)]) -> f32 {
        if buttons.is_empty() { return y; }
        let cell=w/buttons.len() as f32;
        for (i,(label,action)) in buttons.iter().enumerate() {
            let area = [x+i as f32*cell,y,cell-4.,29.];
            if matches!(action, Some(Action::Hud(Command::TransportSteps))) {
                self.transport_toggle(m, t, hits, area, label, Command::TransportSteps, self.hud.transport_steps);
            } else {
                self.row(m,t,hits,area,&names::text(label, self.skin.english()),*action,false);
            }
        }
        y+36.
    }

    fn freight_callouts(&self,m:&mut Mesh,t:&mut Mesh,stops:&[String]) {
        if stops.len()<2 {return;}
        let Some(world)=self.written_world else {return;};
        let net=world.transport();
        let Ok(geometry)=net.map_geometry() else {return;};
        let theme=crate::skin1900::palette();
        let [w,h]=self.size.map(|n|n as f32);
        let mut blocked=vec![[0.,0.,w,94.],[0.,h-85.,w,85.],[w-42.,0.,42.,h]];
        if let Some(area)=self.page_rect(){blocked.push(area);}
        let intersects=|[x,y,w,h]:[f32;4],[a,b,c,d]:[f32;4]|x<a+c && x+w>a && y<b+d && y+h>b;
        if let Some([lon,lat])=self.session.map(|s|s.coordinates.as_slice()) {
            if let Some([x,y])=self.camera.project([*lon,*lat],self.size) {
                blocked.push([x as f32-15.,y as f32-45.,30.,36.]);
            }
        }
        let mut points=Vec::new();
        for (i,id) in stops.iter().enumerate() {
            if net.node(id).is_none_or(|n|n.kind==wwo_map_lab::transport::NodeKind::Area) {continue;}
            let Some(point)=geometry.station(id).map(|(_,p)|p).or_else(||net.node_coordinates(id)) else {continue;};
            let Some([x,y])=self.camera.project(point,self.size).map(|p|p.map(|n|n as f32)) else {continue;};
            let area=[x-10.,y-10.,20.,20.];
            if x<8. || x>w-8. || y<8. || y>h-8. || blocked[..3].iter().any(|&b|intersects(b,area))
                || self.page_rect().is_some_and(|b|intersects(b,area)) {continue;}
            let name=world.place_display_name(id,self.skin.english());
            if name.is_empty() || name==id {continue;}
            points.push((i,name,x,y));
            blocked.push(area);
        }
        points.sort_by_key(|&(i,_,_,_)| i!=0 && i+1!=stops.len());
        for (i,name,x,y) in points.into_iter().take(7) {
            let role=if i==0 {self.skin.choose("始发","From")} else if i+1==stops.len() {self.skin.choose("到达","To")}
                else {self.skin.choose("中转","Via")};
            let color=if i==0 {theme.success} else if i+1==stops.len(){theme.gold} else {theme.ivory};
            let label=format!("{} · {role} {name}",i+1);
            let width=(self.skin.width(&label,0)+15.).min(175.);
            let side=if i+1==stops.len(){-1.}else{1.};
            for (dx,dy) in [(33.,side*29.),(36.,-side*55.),(-width-26.,side*30.),
                (-width-26.,-side*55.),(23.,side*66.),(24.,-side*88.),(-width*0.5,72.),(-width*0.5,-97.)] {
                let area=[x+dx,y+dy,width,24.];
                if area[0]<3. || area[0]+width>w-3. || blocked.iter().any(|&b|intersects(area,b)) {continue;}
                let end=[x.clamp(area[0],area[0]+width),y.clamp(area[1],area[1]+24.)];
                m.line([x,y],end,3.,theme.shade);
                m.line([x,y],end,1.3,color);
                m.rect(area[0],area[1],width,24.,theme.shade);
                m.rect(area[0],area[1],3.,24.,color);
                self.skin.tab_label(t,&label,area,color);
                blocked.push(area);
                break;
            }
            let mark=|r|[[x-r,y],[x,y-r],[x+r,y],[x,y+r]];
            m.shape(&mark(9.),theme.shade);
            m.shape(&mark(6.),color);
            m.shape(&mark(3.),theme.shade);
        }
    }

    fn transport_lines(&self, t:&mut Mesh,[x,y,w,h]:[f32;4],lines:&[String],notice:&str,summary:usize) {
        let theme = crate::skin1900::palette();
        let mut top = y;
        if !notice.is_empty() {
            let ink=if notice.contains("已采购") || notice.starts_with("运费已支付") {theme.success} else {theme.muted};
            self.skin.paragraph(t, &names::text(notice, self.skin.english()), 0, [x,top,w,37.], ink, 1.);
            top += 40.;
        }
        let limit = if self.hud.transport_steps { lines.len() } else { summary };
        for (i,line) in lines.iter().take(limit).enumerate() {
            if top+22. > y+h { break; }
            let label=names::text(line,self.skin.english());
            let font=usize::from(i==1);
            let scale=((w-1.)/self.skin.width(&label,font).max(1.)).clamp(0.,1.);
            let ink=if i==1 || line.starts_with("始发 ") {theme.gold}
                else if line.starts_with("无可售余货") {theme.warning} else {theme.ivory};
            self.skin.text_scaled(t,&label,font,[x,top,w],ink,scale,false);
            top += 24.;
        }
    }
}
