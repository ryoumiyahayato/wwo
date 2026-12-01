use super::{CountryClick, Focus, Host, Pose, COUNTRY_DOUBLE_CLICK};
use crate::{camera::{self, Camera}, formal_ui::{self, Command as HudCommand, Menu as HudMenu, Page as HudPage}, lobby, state::Request, timeline::Date, ui::{self, Action, CountryAction, CountryPanel, CountryView, Mode, Object}};
use std::time::Instant;
use wwo_map_lab::display_names as names;

fn market_minute(minute: i64) -> String {
    let mut clock = wwo_map_lab::formal_clock::GameClock::default();
    if clock.advance_minutes(minute).is_err() { return String::new(); }
    let date = clock.current_date();
    format!("{}-{:02}-{:02} {:02}:{:02}", date.year, date.month, date.day, date.hour, date.minute)
}

fn market_quantity(quantity: f64) -> String {
    if quantity > 0. && quantity < 0.001 {
        return "<0.001".into();
    }
    format!("{quantity:.3}").trim_end_matches('0').trim_end_matches('.').to_owned()
}

impl Host {
    pub(super) fn available(&self,object:Object)->bool {
        let day=self.state.date.to_string();
        match object {
            Object::Polity(i)=>self.world.polities.get(i).is_some_and(|p|p.active(&day)),
            Object::Place(i)=>self.world.places.get(i).is_some_and(|p|ui::active(&day,&p.from_date,&p.to_date)),
            Object::Administration(i)=>self.world.admin.get(i).is_some_and(|admin|
                if admin.admin_id.is_some() { crate::world::World::active_politics(&day) }
                else { self.world.admin_parent(admin).is_some_and(|polity| polity.active(&day)) }),
        }
    }
    pub(super) fn id(&self,object:Object)->String {
        match object {Object::Place(i)=>self.world.places[i].id.clone(),Object::Polity(i)=>self.world.polities[i].map_id(),Object::Administration(i)=>self.world.admin[i].id.clone()}
    }
    fn select(&mut self,object:Option<Object>) {
        self.select_transport(None);
        self.country=None;
        self.details=false;
        self.selected=object.filter(|o|self.available(*o));
        if self.gameplay_visible() {
            self.hud.desk.open(match self.selected {
                Some(Object::Administration(i)) => formal_ui::gameplay::Drawer::Region(i),
                _ => formal_ui::gameplay::Drawer::Closed,
            });
        }
        if let Some(object)=self.selected {
            let display_only=match object {
                Object::Polity(i)=>self.world.polities[i].display_only,
                Object::Place(i)=>self.world.places[i].transport_reference()
                    || self.landmarks.as_ref().is_some_and(|landmarks|landmarks.contains(i)),
                Object::Administration(_)=>false,
            };
            if !display_only {
                self.emit(Request::Inspect{id:&self.id(object)});
            }
        }
        self.dirty=true;
    }
    pub(super) fn open_country(&mut self,polity:usize) {
        if !self.available(Object::Polity(polity)){return;}
        if self.country.is_some_and(|panel|panel.polity==polity){return;}
        self.clear_main_panels();
        self.select(Some(Object::Polity(polity)));
        let view=if self.player_polity()==Some(polity){CountryView::Record}else{CountryView::Summary};
        self.country=Some(CountryPanel{polity,view});
    }
    fn click_country(&mut self,polity:usize,point:[f64;2]) {
        let now=Instant::now();
        if self.country_click.take().is_some_and(|first|first.polity==polity && now<=first.deadline &&
            (point[0]-first.point[0]).hypot(point[1]-first.point[1])<=8.) {
            let object=Object::Polity(polity);
            self.country=None;
            self.details=false;
            self.selected=Some(object);
            let target=self.visuals.record(polity).focus(self.size).unwrap_or((self.world.polities[polity].coordinates,1800.));
            self.focus_on(object,target);
        }else{
            self.country_click=Some(CountryClick{polity,point,deadline:now+COUNTRY_DOUBLE_CLICK});
        }
    }
    pub(super) fn country_action(&mut self,action:CountryAction) {
        use CountryAction as Go;
        let Some(mut panel)=self.country.take() else{return;};
        let count=self.skin.admin_count(&self.world,&self.world.polities[panel.polity]);
        panel.view=match (action,panel.view) {
            (Go::Close,_)=>{
                if self.selected==Some(Object::Polity(panel.polity)){self.selected=None;}
                return;
            }
            (Go::Back,CountryView::Directory(_))=>CountryView::Record,
            (Go::Back,CountryView::Region{page,..})=>CountryView::Directory(page),
            (Go::Back,CountryView::Record) if self.player_polity()!=Some(panel.polity)=>CountryView::Summary,
            (Go::Record,CountryView::Summary)=>CountryView::Record,
            (Go::Directory,CountryView::Record) if count>0=>CountryView::Directory(0),
            (Go::Page(step),CountryView::Directory(page))=>{
                let last=count.saturating_sub(1)/panel.rows(self.size);
                CountryView::Directory(page.saturating_add_signed(step as isize).min(last))
            }
            (Go::Region(index),CountryView::Directory(_)) if index<count=>CountryView::Region{page:index/panel.rows(self.size),index},
            (Go::Boundary(index),view @ CountryView::Region{..})=>{
                let target = self.world.admin.get(index)
                    .filter(|admin| admin.belongs_to(&self.world.polities[panel.polity]))
                    .and_then(|admin| camera::fit_bounds(admin.bounds, self.size));
                if let Some(target)=target{
                    self.focus_on(Object::Administration(index),target);
                }
                view
            }
            (_,view)=>view,
        };
        self.country=Some(panel);
    }
    fn save_pose(&mut self) {
        if self.history.len()>=24 {self.history.remove(0);}
        self.history.push(Pose{camera:self.camera.clone(),object:self.selected});
    }
    pub(super) fn locate(&mut self,target:[f64;2],mpp:f64) {
        self.focus=None;self.save_pose();self.camera.focus(target,mpp,self.size);
        self.velocity=[0.;2];self.details=false;self.search=None;self.dirty=true;
    }
    fn focus_on(&mut self,object:Object,(target,mpp):([f64;2],f64)) {
        if !matches!(object,Object::Polity(i) if self.world.polities[i].display_only) {
            self.emit(Request::Locate{id:&self.id(object)});
        }
        self.save_pose();
        self.focus=Some(Focus{start:Instant::now(),camera:self.camera.clone(),target,mpp});
        self.velocity=[0.;2];
        self.dirty=true;
    }
    fn locate_object(&mut self,object:Object) {
        let landmark=match object {
            Object::Place(index)=>self.landmarks.as_ref().and_then(|models|models.focus(index)),
            _=>None,
        };
        let (target,mpp)=match object {
            Object::Administration(i)=>{
                let Some(target)=camera::fit_bounds(self.world.admin[i].bounds,self.size) else{return;};
                target
            }
            Object::Place(i)=>landmark.unwrap_or_else(||(self.world.places[i].coordinates,if self.world.places[i].id=="place:paris" {36.}else{210.})),
            Object::Polity(i)=>self.visuals.record(i).focus(self.size).unwrap_or((self.world.polities[i].coordinates,1800.)),
        };
        if !matches!(object,Object::Place(_)) {
            self.focus_on(object,(target,mpp));
        } else {
            if landmark.is_none() && !matches!(object,Object::Place(index) if self.world.places[index].transport_reference()) {
                self.emit(Request::Locate{id:&self.id(object)});
            }
            self.locate(target,mpp);
        }
        self.search=None;
        if let Object::Polity(polity)=object{self.open_country(polity);}else{self.select(Some(object));}
    }
    pub(super) fn thematic_available(&self) -> bool {
        !self.in_lobby() && self.population_debug.is_none() && self.search.is_none() && self.country.is_none() && !self.details
            && !(self.mode==Mode::Economic && self.resources.open)
            && crate::thematic_map::available(self.mode,self.hud.page,self.hud.menu,self.hud.market_map,self.transport_detail.is_some())
    }
    pub(super) fn resources_available(&self) -> bool {
        !self.in_lobby() && self.population_debug.is_none() && self.search.is_none() && self.country.is_none() && !self.details
            && self.hud.desk.drawer==formal_ui::gameplay::Drawer::Closed
            && crate::resource_map::available(self.mode,self.hud.page,self.hud.menu,self.hud.market_map,self.transport_detail.is_some())
    }
    pub(super) fn action(&mut self,action:Action) {
        self.country_click=None;
        self.feedback.clear();
        match action {
            Action::PlaceFilter(mode,filter)=>{
                if self.mode==mode && self.hud.place_filter(mode)!=filter {
                    self.select(None);
                    self.hud.place_filters[mode.index() as usize]=filter;
                }
            }
            Action::Mode(mode)=>{
                if self.hud.page==HudPage::Market{self.market_command("close",0);}
                if mode==Mode::Military && self.mode!=Mode::Military && self.written_world().is_some(){self.hud.military_grid=true;}
                if self.mode!=mode {
                    self.hud.transport_detail_expanded=false;
                    self.transport_detail=None;
                }
                self.mode=mode;
                if mode==Mode::Economic && self.resources.open {
                    self.thematic.command(mode,crate::thematic_map::Command::Overview);
                }
                self.last_palette=None;
                if self.hud.page!=HudPage::Travel {self.hud.page=HudPage::Map;}
                self.hud.place_filters_open=None;
                self.hud.menu=HudMenu::None;
                self.emit(Request::SetMapMode{mode:mode.key()});
            }
            Action::Home=>{
                self.focus=None;self.save_pose();self.camera.set_scale(Camera::overview(self.size));
                self.velocity=[0.;2];self.details=false;self.country=None;self.search=None;
            }
            Action::Back=>{
                self.focus=None;
                if let Some(p)=self.history.pop(){self.camera=p.camera;self.select(p.object);}
                self.velocity=[0.;2];self.details=false;self.country=None;self.search=None;
            }
            Action::Search=>{
                if self.hud.page!=HudPage::Map {
                    self.hud_action(HudCommand::Page(HudPage::Map));
                }
                self.hud.menu=HudMenu::None;
                self.hud.desk.open(formal_ui::gameplay::Drawer::Closed);
                self.resources.open=false;self.transport_detail=None;
                self.details=false;self.country=None;
                self.search=if self.search.is_some(){None}else{Some(String::new())};
                if self.search.is_some() { self.population_debug=None; }
            }
            Action::Close=>self.select(None),
            Action::Details=>{
                let open=!self.details;
                self.clear_main_panels();self.details=open;self.hud.details_offset=0;
            },
            Action::Country(go)=>self.country_action(go),
            Action::Locate=>if let Some(o)=self.selected{self.locate_object(o);},
            Action::Select(o)=>if self.search.is_some(){self.locate_object(o);}else{
                self.select(Some(o));
                if let Object::Place(i)=o {
                    if self.hud.page==HudPage::Market {
                        let region=self.state.session.as_ref().and_then(|s|s.market.as_ref())
                            .and_then(|m|m.places.iter().position(|row|row.id==self.world.places[i].id));
                        if let Some(index)=region {self.market_command("region",index);}
                    }
                }
            },
            Action::Hud(command)=>self.hud_action(command),
            Action::Thematic(command)=>{
                if self.thematic_available() {
                    self.thematic.command(self.mode,command);
                    self.last_palette=None;
                }
            }
            Action::Resources(command)=>{
                if self.resources_available() {
                    let polity = crate::resource_map::State::site(command)
                        .and_then(|site| self.resource_owner(site));
                    if matches!(command,crate::resource_map::Command::Toggle) && !self.resources.open {
                        self.select(None);
                        self.thematic.command(self.mode,crate::thematic_map::Command::Overview);
                        self.last_palette=None;
                    }
                    self.resources.command(command,polity);
                }
            }
        }
        self.dirty=true;
    }
    pub(super) fn search_results(&self)->Vec<Object> {
        let q=self.search.as_deref().unwrap_or("").trim().to_lowercase();
        if q.is_empty(){return Vec::new();}
        let items=self.world.places.iter().enumerate().map(|(i,p)|(Object::Place(i),p.rank,&p.name,&p.id))
            .chain(self.world.polities.iter().enumerate().map(|(i,p)|(Object::Polity(i),p.rank,&p.name,&p.id)));
        let mut rows:Vec<_>=items.filter_map(|(o,rank,name,id)| {
            let localized=ui::readable_map_name(&self.world,&self.skin,self.written_world(),o)?.to_lowercase();
            let name=name.to_lowercase();
            ((name.contains(&q)||localized.contains(&q)||id.contains(&q)||q.strip_prefix("state:")==Some(id))&&self.available(o))
                .then(||(localized!=q&&name!=q,!localized.starts_with(&q)&&!name.starts_with(&q),rank,localized,o))
        }).collect();
        rows.sort_by(|a,b|(&a.0,&a.1,&a.2,&a.3).cmp(&(&b.0,&b.1,&b.2,&b.3)));
        rows.into_iter().take(6).map(|r|r.4).collect()
    }
    pub(super) fn accept_search(&mut self) {
        if let Some(o)=self.search_results().first().copied(){self.locate_object(o);return;}
        if let Some(q)=self.search.as_ref() {
            let values:Result<Vec<f64>,_>=q.split(|c:char|c.is_whitespace()||c==',').filter(|s|!s.is_empty()).map(str::parse).collect();
            if let Ok(v)=values {
                if v.len()==2&&(-180. ..=180.).contains(&v[0])&&(-90. ..=90.).contains(&v[1]){
                    self.locate([v[0],v[1]],self.camera.mpp.min(1200.));return;
                }
            }
        }
        self.feedback=self.skin.choose("没有匹配的地点或国家","No matching place or country").into();
    }
    fn political_page_at(&self, point: [f64; 2]) -> Option<(&crate::world::Tile, &super::Page)> {
        let [lon, lat] = point;
        self.visible.iter().rev().find_map(|&index| {
            let tile = &self.world.tiles[index];
            let [west, south, east, north] = tile.core;
            if !tile.ids || tile.weight(self.camera.mpp) <= 0.
                || !(west <= lon && lon < east && south <= lat && lat < north)
            { return None; }
            self.cached.get(&index).map(|cached| (tile, &cached.page))
        }).or_else(|| self.base.as_ref().map(|base| (&self.world.tiles[0], base)))
    }

    pub(super) fn fixed_administrative_view(&self) -> bool {
        self.world.fixed_admin_slots() > 0 && !self.in_lobby()
            && matches!(self.mode, Mode::Political | Mode::Economic)
    }

    pub(super) fn object_at(&self, mut point: [f64; 2]) -> (Option<usize>, Option<usize>) {
        if point[0] == 180. { point[0] = -180.; }
        let Some((tile, page)) = self.political_page_at(point) else { return (None, None); };
        let (owner, admin) = if self.fixed_administrative_view() {
            let (owner, admin) = page.ids_at(tile, point);
            let admin = match admin {
                crate::world::AdministrativePixel::FixedLevel2(_)
                    if !self.renderer.as_ref().is_some_and(|renderer| renderer.political_water_at(point) == Some(true)) => admin,
                _ => crate::world::AdministrativePixel::Unmapped,
            };
            (owner, admin)
        } else {
            page.historical_ids_at(tile, point)
        };
        let owner = owner.filter(|&i| self.available(Object::Polity(i)));
        let admin = self.world.admin_from_pixel(admin, owner)
            .filter(|&i| self.available(Object::Administration(i)));
        (owner, admin)
    }

    pub(super) fn administrative_label(&self, area: &crate::world::Admin) -> String {
        let name = self.skin.division_name(area);
        let coverage = area.coverage.map(|coverage| {
            let (zh, en) = coverage.label();
            self.skin.choose(zh, en)
        });
        [Some(name), coverage, self.administrative_status(area)].into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }

    pub(super) fn administrative_status(&self, area: &crate::world::Admin) -> Option<&'static str> {
        use crate::administrative::{MarketDisplay, Occupation};

        let id = area.admin_id?;
        Some(match (self.mode, self.state.administration(id)) {
            (Mode::Political, Some(row)) if row.contested => self.skin.choose("交战中", "Contested"),
            (Mode::Political, Some(row)) => match row.occupation {
                Occupation::Unknown => self.skin.choose("占领状态未知", "Occupation unknown"),
                Occupation::Unoccupied => self.skin.choose("未被占领", "Unoccupied"),
                Occupation::Occupied => self.skin.choose("被占领", "Occupied"),
            },
            (Mode::Economic, Some(row)) => match row.market_display() {
                MarketDisplay::Unselected => self.skin.choose("未选商品", "No commodity selected"),
                MarketDisplay::NoAssociation => self.skin.choose("市场归属未知", "Market association unknown"),
                MarketDisplay::NoCommodity => self.skin.choose("缺商品记录", "Commodity record missing"),
                MarketDisplay::NoQuote => self.skin.choose("无可用报价", "No quote"),
                MarketDisplay::Expired => self.skin.choose("报价已过期", "Expired quote"),
                MarketDisplay::ReferenceOnly => self.skin.choose("存档报价引用 · 时效未知", "Saved quote ref. / age unknown"),
                MarketDisplay::BidOnly => self.skin.choose("仅有收购价", "Bid only"),
                MarketDisplay::Modeled(_) => self.skin.choose("有市场估价", "Market estimate available"),
                MarketDisplay::Ask(_) => self.skin.choose("有卖价", "Ask available"),
            },
            (Mode::Political | Mode::Economic, None) => self.skin.choose("无状态资料", "Status unavailable"),
            _ => return None,
        })
    }

    pub(super) fn administrative_market_details(&self, area: &crate::world::Admin) -> Vec<String> {
        use crate::administrative::{MarketLevel, MarketQuote};
        use wwo_map_lab::formal_clock::MINUTES_PER_HOUR;

        let Some(state) = area.admin_id.and_then(|id| self.state.administration(id)) else { return Vec::new(); };
        let mut details = Vec::new();
        if let Some(scope) = &state.market_scope {
            let level = match scope.level {
                MarketLevel::District => self.skin.choose("政区中心市场", "District center market"),
                MarketLevel::Regional => self.skin.choose("区域中心市场", "Regional center market"),
                MarketLevel::Domestic => self.skin.choose("国内聚合市场", "Domestic aggregate market"),
            };
            let center = scope.center_place.as_deref().and_then(|id| {
                self.written_world().map(|world| world.place_name(id))
            });
            details.push(center.map_or_else(|| level.to_owned(), |place| format!("{level} · {place}")));
            if state.market_id.as_deref().is_some_and(|market| market != scope.domestic_market_id) {
                details.push(format!("{}  {}", self.skin.choose("上级国内市场", "Parent domestic market"),
                    names::name(&scope.domestic_market_id, self.skin.english())));
            }
        }
        let currency = self.skin.choose("生丁", "centimes");
        if let Some(quote) = &state.market_quote {
            details.push(format!("{}  {} {currency}/{} · {}  {}",
                self.skin.choose("市场估价", "Market estimate"), quote.unit_centimes, quote.unit,
                self.skin.choose("有效至", "Valid until"), market_minute(quote.valid_until_minute)));
            details.push(format!("{}  {} · {}  {} · {}  {} {}",
                self.skin.choose("日需求", "Daily demand"), market_quantity(quote.demand_units_per_day),
                self.skin.choose("日产出", "Daily production"), market_quantity(quote.production_units_per_day),
                self.skin.choose("分摊库存", "Allocated stock"), market_quantity(quote.allocated_stock_units), quote.unit));
        }
        let Some(observation) = &state.market_observation else { return details; };
        let terms = &observation.terms;
        let unit = &terms.unit;
        let no_quote = self.skin.choose("无报价", "Unquoted");
        let quote = |name: &str, record: Option<MarketQuote>| match record {
            Some(record) => format!("{name}  {} {currency}/{unit} · {} {unit} / {} {currency}",
                record.unit_centimes, crate::market_ui::format_quantity(record.quantity_milli, 1000),
                record.amount_centimes),
            None => format!("{name}  {no_quote}"),
        };
        details.push(quote(self.skin.choose("国内市场卖价", "Domestic market ask"), terms.ask));
        details.push(quote(self.skin.choose("国内市场收购价", "Domestic market bid"), terms.bid));
        let stock = market_quantity(terms.stock_units);
        let shortage = terms.unmet_units.map_or_else(
            || self.skin.choose("未知", "Unknown").into(),
            |quantity| format!("{} {unit}", market_quantity(quantity)),
        );
        details.push(format!("{}  {stock} {unit} · {}  {shortage}",
            self.skin.choose("国内市场库存", "Domestic market stock"), self.skin.choose("上次日结短缺", "Last settled shortage")));
        let observed = if terms.ask.is_some() || terms.bid.is_some() {
            self.skin.choose("报价读取", "Quote read")
        } else {
            self.skin.choose("库存读取", "Stock read")
        };
        details.push(format!("{observed}  {}", market_minute(observation.minute)));
        if terms.last_settlement_hour > 0 {
            if let Some(minute) = terms.last_settlement_hour.checked_mul(MINUTES_PER_HOUR) {
                details.push(format!("{}  {}", self.skin.choose("上次日结", "Last settlement"), market_minute(minute)));
            }
        }
        details
    }

    fn resource_owner(&self, site: &wwo_map_lab::resource_geography::Resource) -> Option<usize> {
        let [lon, lat] = site.geometry.anchor();
        let owner = self.object_at([lon, lat]).0?;
        let (tile, _) = self.political_page_at([lon, lat])?;
        let [west, south, east, north] = tile.bounds;
        let uncertainty = (f64::from(site.spatial_accuracy_m.unwrap_or(0)) / camera::EARTH).to_degrees();
        // Rasterized boundary pixels can straddle even a precisely located site.
        let dx = uncertainty / lat.to_radians().cos().max(0.01)
            + 2. * (east - west) / f64::from(tile.size[0]);
        let dy = uncertainty + 2. * (north - south) / f64::from(tile.size[1]);
        let agrees = [-dx, 0., dx].into_iter().all(|x| {
            [-dy, 0., dy].into_iter().all(|y| {
                let longitude = (lon + x + 180.).rem_euclid(360.) - 180.;
                self.object_at([longitude, (lat + y).clamp(-90., 90.)]).0 == Some(owner)
            })
        });
        agrees.then_some(owner)
    }
    pub(super) fn click(&mut self,p:[f64;2]) {
        if self.opening_transition_active() {
            if lobby::contains(lobby::cloud_skip_rect(self.size), p) {
                self.skip_opening_transition();
            }
            return;
        }
        if let (Some(view),Some((_,terrain)))=(&mut self.battle_view,&self.battle_terrain){
            let command=view.left_button(true,p,self.size,terrain);
            view.left_button(false,p,self.size,terrain);
            if let Some(command)=command {self.battle_command(command);}
            return;
        }
        if self.loading(){return;}
        if let Some(panel)=self.population_debug.as_mut().filter(|_|p[1]<f64::from(self.size[1].saturating_sub(92))) {
            if panel.contains(self.size,p) {
                if let Some(page) = panel.page_at(self.size, p) { self.population_page(page); }
                else { panel.click_control(self.size, p); self.dirty=true; }
                return;
            }
            let [x,y]=p.map(|v|v as f32);
            let object=self.hits.iter().rev().find_map(|hit| {
                let [left,top,width,height]=hit.area;
                match hit.action {
                    Action::Select(object @ Object::Place(_)) if x>=left&&x<=left+width&&y>=top&&y<=top+height => Some(object),
                    _ => None,
                }
            }).or_else(|| {
                let q=camera::geographic(self.camera.vector(p,self.size)?);
                let (polity,admin)=self.object_at(q);
                admin.map(Object::Administration)
                    .filter(|&object|self.available(object))
                    .or_else(||polity.map(Object::Polity))
            });
            self.population_location(object);
            return;
        }
        let [x,y]=p.map(|v|v as f32);
        let contains=|[a,b,w,h]:[f32;4]| x>=a&&x<=a+w&&y>=b&&y<=b+h;
        if self.feedback_area().is_some_and(contains) {return;}
        if self.gameplay_visible() && (self.gameplay_modal() || self.hud.desk.drawer != formal_ui::gameplay::Drawer::Closed && contains(formal_ui::gameplay::drawer_rect(self.size))) {
            if let Some(hit)=self.hits.iter().rev().find(|hit| contains(hit.area) && matches!(hit.action, Action::Hud(command) if !matches!(command,HudCommand::PlayerMarker))) {
                self.action(hit.action);
            }
            return;
        }
        let resource_map=self.resources_available()&&self.resources.open;
        let in_thematic=self.thematic_available()&&contains(self.thematic.interaction_bounds(self.size,self.mode));
        let in_menu=self.hud.menu!=HudMenu::None&&contains(formal_ui::menu_rect(&self.hud,self.size));
        if self.hud.menu==HudMenu::MapModes&&in_menu {
            if let Some(hit)=self.hits.iter().rev().find(|hit|matches!(hit.action,
                Action::Mode(_)|Action::PlaceFilter(_,_)|Action::Hud(HudCommand::PlaceFilters(_)))
                &&contains(hit.area)) {
                self.action(hit.action);
            }
            return;
        }
        let in_country=!self.hud.menu.modal()&&self.country.is_some_and(|panel|contains(panel.rect(self.size)));
        let blocks_markers=in_menu || in_country || self.transport_panel_at(p)
            || formal_ui::page_rect(&self.hud,self.size).is_some_and(contains)
            || self.details && contains(crate::ui_layout::Layout::new(self.size).main)
            || resource_map && contains(crate::resource_map::bounds(self.size))
            || crate::ui_layout::Layout::new(self.size).blocks_map(p);
        if let Some(hit)=self.hits.iter().rev().find(|h|{
            let gear=matches!(h.action,Action::Hud(HudCommand::Menu(HudMenu::System)))&&h.area[1]==0.;
            let portrait=match h.action{Action::Hud(HudCommand::PortraitAction(i,_))=>formal_ui::portrait_action_hit(i,self.size[1] as f32,p),_=>true};
            contains(h.area)&&(!gear||formal_ui::gear_hit(p,self.size[0]))
                &&portrait
                &&(!blocks_markers||!matches!(h.action,Action::Hud(HudCommand::PlayerMarker)))
                &&(!in_thematic||matches!(h.action,Action::Thematic(_)))
                &&(!in_menu||!matches!(h.action,Action::Country(_)|Action::Select(_)))
                &&(!formal_ui::page_rect(&self.hud,self.size).is_some_and(contains)||!matches!(h.action,Action::Select(_)))
                &&(!crate::ui_layout::Layout::new(self.size).blocks_map(p)||!matches!(h.action,Action::Select(_)))
                &&(!self.transport_panel_at(p)||!matches!(h.action,Action::Select(_)))
                &&(!resource_map||!matches!(h.action,Action::Select(_)))
                &&(!matches!(h.action,Action::Resources(crate::resource_map::Command::Site(_)))
                    || resource_map&&!contains(crate::resource_map::bounds(self.size)))
                &&(!in_country||in_menu||matches!(h.action,Action::Country(_)|Action::Search))
                &&(!self.details||!matches!(h.action,Action::Select(_))||self.search.is_some())
        }) {
            let action=hit.action;
            match action {
                Action::Hud(HudCommand::PlayerCountry) if self.search.is_none()&&self.hud.menu==HudMenu::None
                    && p[0]<=104. && p[1]<=76.=>{
                    if let Some(i)=self.player_polity(){self.click_country(i,p);}
                }
                Action::Select(_) if self.hud.market_map=>{},
                Action::Select(object) if self.search.is_none()
                    && (self.hud.page == HudPage::Travel || self.planning_transport()) => {
                    let place = match object { Object::Place(index) => Some(index), _ => None };
                    self.pick_transport_destination(p, place);
                }
                Action::Select(Object::Polity(i)) if self.search.is_none()&&self.hud.menu==HudMenu::None&&self.hud.page==HudPage::Map=>{
                    self.click_country(i,p);
                }
                Action::Select(Object::Place(i)) if self.search.is_none() && !in_country && self.mode!=Mode::Political
                    && !matches!(self.world.places[i].symbol.as_str(),"station"|"bridge") && self.pick_transport(p)=>{},
                _=>self.action(action),
            }
            return;
        }
        if self.is_panel(p){return;}
        if resource_map {
            if let Some(point)=self.camera.vector(p,self.size).map(camera::geographic) {
                let owner=self.object_at(point).0;
                if self.resources.pick(point,owner) {self.dirty=true;return;}
            }
        }
        if self.pick_transport_destination(p,None)||self.pick_transport(p)||self.hud.market_map{return;}
        let coordinates=self.camera.vector(p,self.size).map(camera::geographic);
        let map_hit = coordinates.map(|q| self.object_at(q));
        let polity = map_hit.and_then(|hit| hit.0);
        if self.in_lobby(){
            use lobby::SelectionStage;
            if self.lobby_page != lobby::Page::Selection { return; }
            self.opening_nav.last_input = Instant::now();
            if self.opening_nav.stage == SelectionStage::Globe {
                if coordinates.is_some() {
                    self.opening_nav.stage = SelectionStage::Directory;
                    self.filter_countries();
                    self.opening_shift(-0.11);
                }
                return;
            }
            if self.opening_nav.stage == SelectionStage::Directory {
                if let Some(index) = polity { self.lobby_action(lobby::Command::Country(index)); }
                return;
            }
            let admin = map_hit.filter(|_| polity == Some(self.lobby_country)).and_then(|hit| hit.1);
            if let Some(admin) = admin { self.lobby_action(lobby::Command::MapArea(admin)); }
            return;
        }
        self.select_transport(None);
        if !resource_map && self.hud.page == HudPage::Map
            && self.hud.menu == HudMenu::None && coordinates.is_some_and(|point| self.pick_city(point))
        {
            return;
        }
        if coordinates.is_some_and(|q|self.click_military_cell(q)){return;}
        if self.hud.page==HudPage::Map {
            if self.fixed_administrative_view() && self.hud.menu == HudMenu::None {
                self.country_click = None;
                self.select(map_hit.and_then(|hit| hit.1).map(Object::Administration));
                return;
            }
            if let Some(i)=polity.filter(|_|self.hud.menu==HudMenu::None){self.click_country(i,p);return;}
        }
        self.country_click=None;
        self.select(polity.map(Object::Polity));
    }

    fn pick_city(&mut self, point: [f64; 2]) -> bool {
        use crate::city_models::CitySelection;
        let Some((catalogue, renderer)) = self.city_models.as_ref().zip(self.renderer.as_ref()) else {
            return false;
        };
        let selection = catalogue.pick(self.camera.mpp, point, self.mode == Mode::Geographic,
            self.trial.road_layer < 2, self.written_world(), renderer.city_plan_revision(),
            |revision, page| renderer.city_page_ready(revision, page));
        let status = match selection {
            Some(CitySelection::Facility(facility)) => {
                use crate::city_plan::FacilityUse;
                use wwo_map_lab::formal_bootstrap::ConstructionPhase;
                let kind = match facility.kind {
                    FacilityUse::Military => self.skin.choose("军事设施", "Military facility"),
                    FacilityUse::Industrial(phase) => match phase {
                        ConstructionPhase::Building => self.skin.choose("工业设施·在建", "Industrial facility · building"),
                        ConstructionPhase::Suspended => self.skin.choose("工业设施·暂停建设", "Industrial facility · suspended"),
                        ConstructionPhase::Completed => self.skin.choose("工业设施·已完成", "Industrial facility · completed"),
                        ConstructionPhase::Cancelled => self.skin.choose("工业设施·已取消", "Industrial facility · cancelled"),
                        ConstructionPhase::Removed => self.skin.choose("工业设施·已拆除", "Industrial facility · removed"),
                    },
                };
                let condition = if facility.damaged { self.skin.choose("受损", "Damaged") }
                    else { self.skin.choose("完好", "Intact") };
                format!("{kind} · {} · {condition}", self.click_place_name(&facility.parcel.city_id))
            }
            Some(CitySelection::Building { city_id, role, .. }) => {
                let label = self.skin.choose("城市建筑", "City building");
                format!("{label} · {} · {}", self.click_place_name(city_id),
                    names::label("city_roles", role, self.skin.english()))
            }
            Some(CitySelection::Street { city_id, adjacent, .. }) => {
                let label = self.skin.choose("城市街段", "City street");
                let connected = self.skin.choose("相邻街段", "adjacent streets");
                format!("{label} · {} · {connected} {adjacent}", self.click_place_name(city_id))
            }
            Some(CitySelection::CivilianApproach(approach)) => {
                use crate::city_plan::CityTransportMode;
                let missing = self.skin.choose("缺资料", "unrecorded");
                let anchor = approach.anchor_id.as_deref().map(|id| self.click_place_name(id))
                    .unwrap_or_else(|| missing.into());
                if let Some(mode) = approach.mode {
                    let label = match mode {
                        CityTransportMode::Rail => self.skin.choose("模拟车站接路", "Simulated station approach"),
                        CityTransportMode::Port => self.skin.choose("模拟港口接路", "Simulated port approach"),
                        CityTransportMode::MainRoad => self.skin.choose("模拟干道接路", "Simulated trunk road approach"),
                        CityTransportMode::Other => self.skin.choose("模拟民用接路", "Simulated civilian approach"),
                    };
                    let mut details = vec![label.to_owned(), anchor];
                    if let Some(segment) = approach.network_segment_id.as_deref() {
                        if let Some(name) = names::name_ref(segment, self.skin.english()) { details.push(name.into()); }
                    }
                    if approach.prototype_only {
                        details.push(self.skin.choose("原型线路", "Prototype route").into());
                    }
                    match approach.coordinate_role.as_deref() {
                        Some("SETTLEMENT_DISPLAY_ONLY") => details.push(self.skin.choose("聚落级定位", "Settlement-level position").into()),
                        Some("PROTOTYPE_PORT_DISPLAY_POINT") => details.push(self.skin.choose("原型港口点", "Prototype port position").into()),
                        _ => {}
                    }
                    details.join(" · ")
                } else {
                    let label = self.skin.choose("历史民用连接", "Historic civilian approach");
                    let segment = approach.network_segment_id.as_deref()
                        .and_then(|id| names::name_ref(id, self.skin.english()))
                        .unwrap_or_else(|| self.skin.choose("连接线路", "Connecting route"));
                    let peer = approach.network_peer_port.as_deref().map(|id| self.click_place_name(id))
                        .unwrap_or_else(|| missing.into());
                    format!("{label} · {anchor} / {segment} / {peer}")
                }
            }
            None => return false,
        };
        self.country_click = None;
        self.screenshot_status = Some((Instant::now(), status));
        self.dirty = true;
        true
    }

    fn click_place_name(&self, id: &str) -> String {
        if let Some(name) = names::place_ref(id, self.skin.english()) { return name.into(); }
        if let Some(place) = self.world.places.iter().find(|place|
            place.id == id || place.id.strip_prefix("place:") == Some(id)) {
            return names::entity_or("places", &place.id,
                if self.skin.english() || place.name_zh.is_empty() { &place.name } else { &place.name_zh }, self.skin.english());
        }
        self.written_world().map(|world| world.place_display_name(id, self.skin.english()).to_owned())
            .unwrap_or_else(|| names::place(id, self.skin.english()))
    }

    fn transport_panel_at(&self, p: [f64; 2]) -> bool {
        let Some((_, detail))=self.transport_detail.as_ref().filter(|_|self.transport_detail_visible()) else{return false;};
        let [x,y,w,h]=detail.rect(self.size,self.hud.transport_detail_expanded).map(f64::from);
        p[0]>=x && p[0]<=x+w && p[1]>=y && p[1]<=y+h
    }
    pub(super) fn feedback_area(&self)->Option<[f32;4]> {
        if self.hud.page!=HudPage::Map || self.hud.menu!=HudMenu::None
            || self.hud.desk.drawer!=formal_ui::gameplay::Drawer::Closed
            || self.country.is_some() || self.search.is_some() || self.details
            || self.transport_detail.is_some() || self.resources.open || self.population_debug.is_some()
            || self.hud.market_map || self.hud.messages
            || self.feedback.is_empty() && self.visible_military_selection().is_none() {return None;}
        Some(ui::feedback_rect(self.size,matches!(self.selected,Some(Object::Place(_)|Object::Administration(_)))))
    }
    pub(super) fn is_panel(&self,p:[f64;2])->bool {
        if self.loading(){return true;}
        let [x,y]=p;
        let contains=|[a,b,w,h]:[f32;4]| x>=f64::from(a)&&x<=f64::from(a+w)&&y>=f64::from(b)&&y<=f64::from(b+h);
        let [w,h]=self.size.map(|v|v as f32);
        if self.in_lobby(){
            return self.lobby_request||match self.lobby_page {
                lobby::Page::Selection => (match self.opening_nav.stage {
                    lobby::SelectionStage::Globe => false,
                    lobby::SelectionStage::Directory => lobby::contains(lobby::directory_rect(self.size), p),
                    lobby::SelectionStage::Profile => self.opening_layout().is_some_and(|layout| layout.contains(&self.opening_nav, p)),
                })
                    || lobby::contains([12., 14., 67., 30.], p)
                    || lobby::contains([12., h - 44., 124., 30.], p),
                _=>true,
            };
        }
        if self.gameplay_visible() && (self.gameplay_modal() || self.hud.desk.drawer != formal_ui::gameplay::Drawer::Closed && contains(formal_ui::gameplay::drawer_rect(self.size))) { return true; }
        if crate::ui_layout::Layout::new(self.size).blocks_map(p) {return true;}
        if self.feedback_area().is_some_and(contains) {return true;}
        let modal=self.hud.menu.modal();
        modal||self.search.is_some()||(self.details&&contains(crate::ui_layout::Layout::new(self.size).main))||self.transport_panel_at(p)||
            (self.resources_available()&&self.resources.open&&contains(crate::resource_map::bounds(self.size)))||
            (self.thematic_available()&&contains(self.thematic.interaction_bounds(self.size,self.mode)))||
            self.country.is_some_and(|country|contains(country.rect(self.size)))||
            formal_ui::page_rect(&self.hud,self.size).is_some_and(contains)||
            (self.hud.menu!=HudMenu::None&&contains(formal_ui::menu_rect(&self.hud,self.size)))||
            (self.hud.messages&&contains(formal_ui::message_rect([w,h],((h+16.)*0.5).max(190.))))||
            self.hits.iter().any(|hit|{
                let gear=matches!(hit.action,Action::Hud(HudCommand::Menu(HudMenu::System)))&&hit.area[1]==0.;
                !matches!(hit.action,Action::Select(_)|Action::Resources(crate::resource_map::Command::Site(_)))&&contains(hit.area)&&(!gear||formal_ui::gear_hit(p,self.size[0]))
            })||
            (self.hud.page==HudPage::Map && match self.selected {
                Some(Object::Polity(_))=>false,
                Some(_)=>contains(ui::selection_rect(self.size)),
                None=>false,
            })
    }
    pub(super) fn set_date(&mut self,date:Date) {
        if self.config.managed||self.config.world.is_some(){self.feedback="日期由正式世界时钟决定。".into();self.dirty=true;return;}
        self.state.date=date;
        if let Some(model)=self.state.timeline.as_mut(){model.set_date(date);}
        if self.selected.is_some_and(|o|!self.available(o)){self.select(None);}
        self.dirty=true;
    }
    pub(super) fn rotate(&mut self,from:[f64;2],to:[f64;2],bearing:bool) {
        self.focus=None;
        self.opening_nav.last_input = Instant::now();
        if bearing{self.camera.bearing_drag(from,to,self.size);}else{self.camera.drag(from,to,self.size);}
        self.camera.update_level();self.dirty=true;
    }
    pub(super) fn zoom(&mut self,p:[f64;2],steps:f64) {
        self.opening_nav.last_input = Instant::now();
        self.focus=None;self.velocity=[0.;2];self.camera.zoom(p,1.22f64.powf(-steps.clamp(-60.,60.)),self.size);self.dirty=true;
    }
}
