use super::{CountryClick, Focus, Host, Pose, COUNTRY_DOUBLE_CLICK};
use crate::{camera::{self, Camera}, formal_ui::{self, Command as HudCommand, Menu as HudMenu, Page as HudPage}, lobby, state::Request, timeline::Date, ui::{self, Action, CountryAction, CountryPanel, CountryView, Mode, Object}};
use std::time::{Duration, Instant};
use wwo_map_lab::display_names as names;

pub(super) struct WheelZoom {
    anchor: [f64; 2],
    steps: f64,
}

impl WheelZoom {
    pub(super) fn destination(&self, current: &Camera, size: [u32; 2]) -> Camera {
        let mut next = current.clone();
        next.zoom(self.anchor, 1.22f64.powf(-self.steps), size);
        next
    }
}

impl Host {
    pub(super) fn available(&self,object:Object)->bool {
        let day=self.state.date.to_string();
        match object {
            Object::Polity(i)=>self.world.polities.get(i).is_some_and(|p|p.active(&day)),
            Object::Place(i)=>self.world.places.get(i).is_some_and(|p|ui::active(&day,&p.from_date,&p.to_date)
                && (self.in_lobby() || self.population_debug.is_some() || self.hud.page!=HudPage::Map
                    || self.place_visible_on_map(i,self.mode))),
            Object::Administration(i)=>self.world.admin.get(i).is_some_and(|admin|
                if admin.admin_id.is_some() { crate::world::World::active_politics(&day) }
                else { self.world.admin_parent(admin).is_some_and(|polity| polity.active(&day)) }),
        }
    }
    fn place_visible_on_map(&self, i:usize, mode:Mode) -> bool {
        let place=&self.world.places[i];
        let facility=crate::map_facilities::Facility::at(place,&self.state.date.to_string());
        let symbol=crate::map_facilities::symbol(&place.symbol);
        let kind=if symbol=="settlement" && facility.is_none() { "town" } else { symbol };
        crate::map_facilities::visible(mode,place,kind,facility)
            || (self.presented_palaces.contains(&i) && crate::map_facilities::geographic_palace(mode,place,facility))
    }
    pub(super) fn id(&self,object:Object)->String {
        match object {Object::Place(i)=>self.world.places[i].id.clone(),Object::Polity(i)=>self.world.polities[i].map_id(),Object::Administration(i)=>self.world.admin[i].id.clone()}
    }
    pub(super) fn select(&mut self,object:Option<Object>) {
        let _click = wwo_map_lab::runtime_perf::span("region_click");
        self.select_transport(None);
        self.country=None;
        self.details=false;
        self.hud.floating.restore(ui::floating::Kind::Selection);
        self.selected=object.filter(|o|self.available(*o));
        if self.gameplay_visible() && !self.gameplay_modal() {
            use formal_ui::gameplay::Drawer;
            match self.selected {
                Some(Object::Administration(i)) => self.hud.desk.open(Drawer::Region(i)),
                _ if matches!(self.hud.desk.drawer,Drawer::Region(_)) => self.hud.desk.open(Drawer::Closed),
                _ => (),
            }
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
        self.select(Some(Object::Polity(polity)));
        let view=if self.player_polity()==Some(polity){CountryView::Record}else{CountryView::Summary};
        self.country=Some(CountryPanel{polity,view});
    }
    fn click_country(&mut self,polity:usize,point:[f64;2]) {
        self.remember_area(Object::Polity(polity));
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
            (Go::Back,CountryView::Affairs{summary,..})=>if summary {CountryView::Summary}else{CountryView::Record},
            (Go::Affairs(page),view @ (CountryView::Summary|CountryView::Record|CountryView::Affairs{..}))=>
                CountryView::Affairs{page,summary:matches!(view,CountryView::Summary|CountryView::Affairs{summary:true,..})},
            (Go::Back,CountryView::Region{page,..})=>CountryView::Directory(page),
            (Go::Back,CountryView::Record) if self.player_polity()!=Some(panel.polity)=>CountryView::Summary,
            (Go::Record,CountryView::Summary)=>CountryView::Record,
            (Go::Directory,CountryView::Record) if count>0=>CountryView::Directory(0),
            (Go::Page(step),CountryView::Directory(page))=>{
                let last=count.saturating_sub(1)/panel.rows(self.size);
                CountryView::Directory(page.saturating_add_signed(step as isize).min(last))
            }
            (Go::Region(index),CountryView::Directory(_)) if index<count=>{
                if let Some(i) = self.skin.admin_record(&self.world, &self.world.polities[panel.polity], index)
                    .and_then(|row| row.boundary) {
                    self.remember_area(Object::Administration(i));
                }
                CountryView::Region{page:index/panel.rows(self.size),index}
            }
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
        self.wheel_zoom=None;
        self.focus=None;self.save_pose();self.camera.focus(target,mpp,self.size);
        self.jump_started=(!self.in_lobby() && self.window.is_some()).then(Instant::now);
        self.velocity=[0.;2];self.details=false;self.end_map_search();self.dirty=true;
    }
    fn focus_on(&mut self,object:Object,(target,mpp):([f64;2],f64)) {
        if !matches!(object,Object::Polity(i) if self.world.polities[i].display_only) {
            self.emit(Request::Locate{id:&self.id(object)});
        }
        self.save_pose();
        self.focus=Some(Focus{start:Instant::now(),elapsed:Duration::ZERO,camera:self.camera.clone(),target,mpp});
        self.velocity=[0.;2];
        self.dirty=true;
    }
    fn locate_object(&mut self,object:Object) {
        self.remember_area(object);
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
        self.end_map_search();
        if let Object::Polity(polity)=object{self.open_country(polity);}else{self.select(Some(object));}
    }
    pub(super) fn thematic_available(&self) -> bool {
        !self.in_lobby() && self.population_debug.is_none() && self.search.is_none() && self.country.is_none() && !self.details
            && crate::thematic_map::available(self.mode,self.hud.page,self.hud.menu,self.hud.market_map,self.transport_detail.is_some())
    }
    pub(super) fn resources_available(&self) -> bool {
        !self.in_lobby() && self.population_debug.is_none() && self.search.is_none() && self.country.is_none() && !self.details
            && crate::resource_map::available(self.mode,self.hud.page,self.hud.menu,self.hud.market_map,self.transport_detail.is_some())
    }
    pub(super) fn action(&mut self,action:Action) {
        self.country_click=None;
        self.feedback.clear();
        match action {
            Action::Mode(mode)=>{
                use ui::floating::Kind;
                if self.thematic.atlas.selected.is_some() || self.thematic.atlas.open {
                    self.thematic.command(self.mode,crate::thematic_map::Command::Atlas(crate::thematic_map::atlas::Choice::Clear));
                }
                self.resources.open=false;
                self.thematic.command(self.mode,crate::thematic_map::Command::Overview);
                self.hud.floating.restore(Kind::Legend(mode));
                if mode == Mode::Economic {
                    self.logistics.set_lens(Default::default());
                    self.hud.floating.restore(Kind::Logistics);
                    self.hud.floating.restore(Kind::LogisticsLegend);
                }
                if self.hud.page==HudPage::Market{self.market_command("close",0);}
                self.hud.military_grid = mode == Mode::Military;
                if self.mode!=mode {
                    self.staff_map.hide();
                    if matches!(self.selected, Some(Object::Place(i)) if !self.place_visible_on_map(i,mode)) {
                        self.selected=None;
                        self.details=false;
                    }
                    self.hud.market_map=false;
                    self.resources.open=false;
                    self.select_transport(None);
                    self.hud.transport_detail_expanded=false;
                    self.transport_detail=None;
                }
                self.mode=mode;
                self.last_palette=None;
                if self.hud.page!=HudPage::Travel || !mode.transport_overlay() {self.hud.page=HudPage::Map;}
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
                self.details=false;self.country=None;
                if self.search.is_some() {self.end_map_search();} else {
                    self.search=Some(String::new());
                    self.population_debug=None;
                    self.thematic.atlas.open=false;
                    self.hud.floating.restore(ui::floating::Kind::Search);
                    self.hud.floating.raise(ui::floating::Kind::Search);
                    if let Some(window)=&self.window {window.set_ime_allowed(true);}
                }
            }
            Action::Close=>self.select(None),
            Action::Details=>{
                self.details=!self.details;
                if !self.details && self.hud.floating.hidden(ui::floating::Kind::Selection) {
                    self.selected=None;
                    self.hud.floating.restore(ui::floating::Kind::Selection);
                }
            }
            Action::Country(go)=>self.country_action(go),
            Action::DeskSurface | Action::Floating(_)=>{},
            Action::Locate=>if let Some(o)=self.selected{self.locate_object(o);},
            Action::Select(o)=>if self.search.is_some(){self.locate_object(o);}else{
                self.remember_area(o);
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
            Action::Logistics(cmd)=>{
                #[cfg(windows)]
                if self.logistics_active() {
                    if self.written_world().is_none() {
                        self.feedback=self.skin.choose("正在更新货运资料，请稍后重试。", "Updating freight. Please try again.").into();
                        self.dirty=true;
                        return;
                    }
                    let observer=self.observing();
                    use crate::logistics_ui::Command;
                    let cmd=match cmd {
                        Command::PauseQuote if !observer=>{
                            self.hud_action(HudCommand::Clock(0));
                            if !self.state.session.as_ref().is_some_and(|s|s.paused) {return;}
                            Command::Preview
                        }
                        Command::Dispatch if !self.state.session.as_ref().is_some_and(|s|s.paused)=>return,
                        _=>cmd,
                    };
                    if let crate::logistics_ui::Command::CommerceLot(id)=cmd {
                        if !observer && self.config.native.as_ref().and_then(crate::native_start::NativeSession::active_world)
                            .is_some_and(|w|self.logistics_ui.current_held(w,id)) {
                            self.logistics_ui.reset();
                            self.open_commerce_lot(id);
                            self.dirty=true;
                        }
                        return;
                    }
                    if let Some(native)=self.config.native.as_mut() {
                        if observer {
                            if let Some(world)=native.active_world() {
                                self.logistics_ui.filter(world,cmd);
                                self.last_palette=None;
                            }
                        } else if let Some(world)=native.active_world_mut() {
                            if self.logistics_ui.command(world,cmd,observer) {
                                self.logistics.invalidate();
                                if let Err(e)=native.update_view(&mut self.state){self.feedback=e.to_string();}
                            }
                            self.last_palette=None;
                        }
                    }
                }
                #[cfg(not(windows))]
                let _=cmd;
            }
            Action::Catalog(entry)=>{
                use crate::thematic_map::{atlas::{catalog::Entry,Choice},Command};
                // Menu, search and keyboard all take this same dispatch path.
                self.end_map_search();
                let root=entry.group().root();
                self.action(Action::Mode(root));
                self.resources.open=false;
                match entry {
                    Entry::District(t)=>self.action(Action::Thematic(Command::Atlas(Choice::Read(t)))),
                    Entry::Network(lens)=>self.action(Action::Thematic(Command::Atlas(Choice::Network(lens)))),
                    Entry::Resources=>self.action(Action::Thematic(Command::Atlas(Choice::Resources))),
                    Entry::Unrest=>self.action(Action::Thematic(Command::Select(wwo_map_lab::thematic_overlays::ThematicLayer::Unrest))),
                    Entry::Deployment|Entry::Supply=>{
                        self.hud.military_grid=entry==Entry::Deployment;
                        self.hud.floating.restore(ui::floating::Kind::Legend(root));
                        self.hud.floating.raise(ui::floating::Kind::Legend(root));
                    }
                }
            }
            Action::Thematic(command)=>{
                use crate::thematic_map::{Command, atlas::Choice};
                use ui::floating::Kind;
                if let Command::Atlas(Choice::Network(lens))=command {
                    if self.mode!=Mode::Economic || self.thematic.atlas.open {
                        self.action(Action::Mode(Mode::Economic));
                    }
                    self.resources.open=false;
                    self.logistics.set_lens(lens);
                    self.hud.floating.restore(Kind::LogisticsLegend);
                    self.hud.floating.raise(Kind::LogisticsLegend);
                } else if matches!(command,Command::Atlas(Choice::Resources)) {
                    self.action(Action::Mode(Mode::Economic));
                    if !self.resources.open {
                        self.action(Action::Resources(crate::resource_map::Command::Toggle));
                    }
                } else if self.thematic_available() || matches!(command,Command::Atlas(_) | Command::Select(_)) {
                    if matches!(command,Command::Atlas(Choice::Clear)) {
                        self.logistics.set_lens(Default::default());
                        self.resources.open=false;
                    }
                    if matches!(command,Command::Atlas(Choice::Read(_)) | Command::Select(_)) {
                        let root=match command {
                            Command::Atlas(Choice::Read(t))=>crate::thematic_map::atlas::catalog::Entry::District(t).group().root(),
                            _=>Mode::Political,
                        };
                        if self.mode!=root {self.action(Action::Mode(root));}
                        self.resources.open=false;
                        self.hud.floating.restore(Kind::Legend(self.mode));
                        self.hud.floating.raise(Kind::Legend(self.mode));
                    }
                    self.thematic.command(self.mode,command);
                    if self.thematic.atlas.open {self.hud.floating.restore(Kind::Atlas);self.hud.floating.raise(Kind::Atlas);}
                    self.last_palette=None;
                }
            }
            Action::Resources(command)=>{
                if self.resources_available() {
                    let polity = crate::resource_map::State::site(command)
                        .and_then(|site| self.resource_owner(site));
                    if matches!(command,crate::resource_map::Command::Toggle) && !self.resources.open {
                        self.select(None);
                    }
                    self.resources.command(command,polity);
                }
            }
        }
        if self.pending_military_pick.is_some() && !self.military_grid_active() {
            self.pending_military_pick=None;
        }
        self.dirty=true;
    }
    pub(super) fn end_map_search(&mut self) {
        if self.search.take().is_some() {
            if let Some(window)=&self.window {window.set_ime_allowed(false);}
        }
    }
    pub(super) fn type_map_search(&mut self, value:&str) {
        if let Some(query)=&mut self.search {
            let room=80usize.saturating_sub(query.chars().count());
            query.extend(value.chars().filter(|c|!c.is_control()).take(room));self.dirty=true;
        }
    }
    pub(super) fn search_results(&self)->Vec<ui::SearchHit> {
        use ui::SearchHit;
        let q=self.search.as_deref().unwrap_or("").trim().to_lowercase();
        if q.is_empty(){return Vec::new();}
        let items=self.world.places.iter().enumerate().map(|(i,p)|(Object::Place(i),p.rank,&p.name,&p.id))
            .chain(self.world.polities.iter().enumerate().map(|(i,p)|(Object::Polity(i),p.rank,&p.name,&p.id)));
        let mut rows:Vec<_>=items.filter_map(|(o,rank,name,id)| {
            let localized=ui::object_name(&self.world,&self.skin,o).to_lowercase();
            let name=name.to_lowercase();
            if !(name.contains(&q)||localized.contains(&q)||id.contains(&q)||q.strip_prefix("state:")==Some(id))
                || !self.available(o) {return None;}
            let score=if localized==q || name==q || id==&q {0} else if localized.starts_with(&q)||name.starts_with(&q){1}else{2};
            Some((score,0u8,rank,localized,SearchHit::Place(o)))
        }).collect();
        if self.native_session_active() {
            for entry in crate::thematic_map::atlas::catalog::Entry::all() {
                if let Some(score)=entry.match_rank(&q) {
                    rows.push((score,1,0,entry.title(self.skin.english()).to_owned(),SearchHit::Topic(entry)));
                }
            }
        }
        rows.sort_by(|a,b|(&a.0,&a.1,&a.2,&a.3).cmp(&(&b.0,&b.1,&b.2,&b.3)));
        rows.into_iter().take(8).map(|r|r.4).collect()
    }
    pub(super) fn accept_search(&mut self) {
        if let Some(result)=self.search_results().first().copied(){
            match result {
                ui::SearchHit::Place(o)=>self.locate_object(o),
                ui::SearchHit::Topic(entry)=>self.action(Action::Catalog(entry)),
            }
            return;
        }
        if let Some(q)=self.search.as_ref() {
            let values:Result<Vec<f64>,_>=q.split(|c:char|c.is_whitespace()||c==',').filter(|s|!s.is_empty()).map(str::parse).collect();
            if let Ok(v)=values {
                if v.len()==2&&(-180. ..=180.).contains(&v[0])&&(-90. ..=90.).contains(&v[1]){
                    self.locate([v[0],v[1]],self.camera.mpp.min(1200.));return;
                }
            }
        }
        self.feedback=self.skin.choose("没有匹配的地点、国家或专题","No matching place, country or layer").into();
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
            && (matches!(self.mode, Mode::Political | Mode::Economic) || self.thematic.atlas.selected.is_some())
    }

    // Rendering and page requests must agree on the connected territory.
    // Keep the lobby's historical country/area picking rules independent.
    pub(super) fn connected_flag_view(&self) -> bool {
        self.fixed_administrative_view() || (self.in_lobby()
            && self.lobby_page == lobby::Page::Selection && self.mode == Mode::Political
            && self.world.fixed_admin_slots() > 0)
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
        } else if self.in_lobby() && self.lobby_page == lobby::Page::Selection {
            let (owner, historical) = page.historical_ids_at(tile, point);
            let admin = if !matches!(historical, crate::world::AdministrativePixel::Unmapped) {
                historical
            } else {
                let (_, fixed) = page.ids_at(tile, point);
                match fixed {
                    crate::world::AdministrativePixel::FixedLevel2(_)
                        if !self.renderer.as_ref().is_some_and(|renderer| renderer.political_water_at(point) == Some(true)) => fixed,
                    _ => crate::world::AdministrativePixel::Unmapped,
                }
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
                MarketDisplay::ReferenceOnly => self.skin.choose("旧报未注明日期", "Undated quotation"),
                MarketDisplay::BidOnly => self.skin.choose("仅有收购价", "Bid only"),
                MarketDisplay::Modeled(_) => self.skin.choose("有估价行情", "Indicative price"),
                MarketDisplay::Ask(_) => self.skin.choose("有卖价", "Ask available"),
            },
            (Mode::Political | Mode::Economic, None) => self.skin.choose("无状态资料", "Status unavailable"),
            _ => return None,
        })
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
    fn logistics_active(&self)->bool {
        // A district sheet replaces the freight rendering; its old hit index must not take clicks.
        self.mode==Mode::Economic && self.thematic.atlas.selected.is_none()
            && self.resources_available() && self.native_session_active()
    }

    #[cfg(windows)]
    pub(super) fn start_logistics_reroute(&mut self,id:u64) {
        if self.observing(){return;}
        self.hud.desk.open(formal_ui::gameplay::Drawer::Closed);
        self.select(None);
        self.select_transport(None);
        self.transport_detail=None;
        self.hud.market_map=false;
        self.action(Action::Mode(Mode::Economic));
        if let Some(w)=self.config.native.as_ref().and_then(crate::native_start::NativeSession::active_world) {
            self.logistics_ui.reroute(w,id);
        }
    }

    pub(super) fn click(&mut self,p:[f64;2]) {
        // Floating windows are above the notice. A click on the notice
        // itself does not supersede an earlier, still pending map pick.
        if self.military_grid_active() && self.military_notice.is_some_and(|n|n.contains(p,self.size))
            && self.floating_at(p).is_none() { return; }
        // A newer click supersedes an unresolved pick, even on water, a
        // marker, or outside the projected globe.
        self.pending_military_pick=None;
        if self.military_grid_active() && !p.into_iter().zip(self.size)
            .all(|(pixel, limit)| (0.0..f64::from(limit)).contains(&pixel)) {return;}
        if self.meeting_active() {return;}
        self.wheel_zoom=None;
        if self.opening_transition_active() {
            return;
        }
        if let (Some(view),Some((_,terrain)))=(&mut self.battle_view,&self.battle_terrain){
            let command=view.left_button(true,p,self.size,terrain);
            view.left_button(false,p,self.size,terrain);
            if let Some(command)=command {self.battle_command(command);}
            return;
        }
        if self.loading(){return;}
        let seal = self.hits.iter().rev().any(|hit| matches!(hit.action,Action::Hud(HudCommand::MapSeal(_)))
            && formal_ui::compass::contains(hit,p));
        let floating=self.floating_at(p);
        if let Some(panel)=self.population_debug.as_mut().filter(|_|matches!(floating,Some((ui::floating::Kind::Dashboard,_,_)))) {
            let frame = crate::pop_debug_ui::placement(&self.hud, self.size);
            if frame.contains(p) {
                let p = frame.local(p);
                match panel.quick_hit(self.size,p) {
                    crate::pop_debug_ui::QuickHit::Select(object) => {
                        self.dirty = true;
                        if self.available(object) { self.population_location(Some(object)); }
                        return;
                    }
                    crate::pop_debug_ui::QuickHit::Handled => { self.dirty = true; return; }
                    crate::pop_debug_ui::QuickHit::Pass => {}
                }
                if panel.close_at(self.size, p) { self.population_debug = None; self.dirty = true; }
                else if let Some(page) = panel.page_at(self.size, p) { self.population_page(page); }
                else { panel.click_control(self.size, p); self.dirty=true; }
                return;
            }
        }
        if self.population_debug.is_some() && !seal && !self.is_panel(p) {
            if !(0. .. f64::from(self.size[0])).contains(&p[0])
                || !(0. .. f64::from(self.size[1])).contains(&p[1]) { return; }
            let [x,y]=p.map(|v|v as f32);
            let place=self.hits.iter().rev().find_map(|hit| {
                let [left,top,width,height]=hit.area;
                match hit.action {
                    Action::Select(object @ Object::Place(_)) if x>=left&&x<=left+width&&y>=top&&y<=top+height => Some(object),
                    _ => None,
                }
            });
            if place.is_some() {
                self.population_location(place);
                return;
            }
            let Some(vector) = self.camera.vector(p,self.size) else { return };
            let q = camera::geographic(vector);
            let water = self.renderer.as_ref().is_some_and(|renderer| renderer.political_water_at(q) == Some(true));
            let object = if water { None } else {
                let (polity,admin)=self.object_at(q);
                admin.map(Object::Administration)
                    .filter(|&object|self.available(object))
                    .or_else(||polity.map(Object::Polity))
            };
            if object.is_some() {
                self.population_location(object);
            } else if let Some(panel) = &mut self.population_debug {
                panel.show_world();
                self.dirty = true;
            }
            return;
        }
        let [x,y]=p.map(|v|v as f32);
        let contains=|[a,b,w,h]:[f32;4]| x>=a&&x<=a+w&&y>=b&&y<=b+h;
        if let Some((kind,_,action))=floating {
            if kind==ui::floating::Kind::Staff {
                self.staff_map.click(p);
                self.dirty=true;
            } else if !matches!(action,Action::Floating(_)) {
                self.action(action);
            }
            return;
        }
        if self.hud.menu.modal() || self.gameplay_visible() && self.gameplay_modal() {return;}
        let resource_map=self.resources_available()&&self.resources.open;
        let in_menu=self.hud.menu!=HudMenu::None&&contains(formal_ui::menu_rect(&self.hud,self.size));
        let in_clock=!self.hud.mechanical.hidden&&formal_ui::clock_sector_hit(p,self.size[0],self.state.session.as_ref());
        let in_country=!self.hud.menu.modal()&&self.country.is_some_and(|panel|contains(self.hud.country_bounds(panel,self.size)));
        let in_report = self.staff_map.panel_at(p);
        if self.logistics_active() && !in_clock {
            #[cfg(windows)]
            if !self.is_panel(p) && self.cargo_projection_matches() {
                if let Some(hit)=self.logistics.pick(p) {
                    self.hud.floating.restore(ui::floating::Kind::Logistics);
                    let observer=self.observing();
                    self.select(None);
                    if observer || matches!(hit,crate::transport_ui::ObjectId::Segment(_)) {
                        self.logistics_ui.selected=Some(hit);
                        self.logistics_ui.discard_map_hover(false);
                        self.dirty=true;
                    } else if let Some(w)=self.config.native.as_mut().and_then(crate::native_start::NativeSession::active_world_mut) {
                        self.logistics_ui.pick(w,hit,observer);
                        self.dirty=true;
                    }
                    return;
                }
            }
        }
        if self.staff_visible() && !in_clock
            && (in_report || (self.staff_map.projection_matches(&self.camera,self.size) && !self.is_panel(p)))
            && self.staff_map.click(p) {
            if !in_report && self.gameplay_visible() {
                // Never let a foreign counter or a battle marker leave another
                // unit armed for M. Closing the report preserves the selection.
                self.selected_army=None;
                self.pending_army=self.staff_map.selected_army_if(|_|true).map(str::to_owned);
                self.resolve_army_selection();
            }
            self.dirty=true;
            return;
        }
        if let Some(hit)=self.hits.iter().rev().find(|h|{
            let gear=matches!(h.action,Action::Hud(HudCommand::Menu(HudMenu::System)))&&h.area[1]==0.;
            let portrait=match h.action{Action::Hud(HudCommand::PortraitAction(i))=>formal_ui::portrait_action_hit(i,self.size[1] as f32,p),
                _=>true};
            contains(h.area)&&formal_ui::compass::contains(h,p)&&(!gear||formal_ui::gear_hit(p,self.size[0]))
                &&portrait
                &&(!in_clock||!matches!(h.action,Action::Country(_)|Action::Select(_)))
                &&(!in_menu||!matches!(h.action,Action::Country(_)|Action::Select(_)))
                &&(!self.transport_panel_at(p)||!matches!(h.action,Action::Select(_)))
                &&(!resource_map||!matches!(h.action,Action::Select(_)))
                &&(!matches!(h.action,Action::Resources(crate::resource_map::Command::Site(_)))
                    || resource_map&&!contains(crate::resource_map::panel_bounds(&self.resources,&self.hud,self.size)))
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
        let coordinates=self.camera.geographic_at(p,self.size);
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
                    if let Some(index) = polity {
                        self.lobby_action(lobby::Command::Country(index));
                    }
                }
                return;
            }
            if self.opening_nav.stage == SelectionStage::Directory {
                if let Some(index) = polity {
                    self.lobby_action(lobby::Command::Country(index));
                } else {
                    self.lobby_action(lobby::Command::Back);
                }
                return;
            }
            match (polity, map_hit.and_then(|hit| hit.1)) {
                (Some(index), _) if index != self.lobby_country => {
                    self.lobby_action(lobby::Command::Country(index));
                }
                (Some(_), Some(admin)) => {
                    self.lobby_action(lobby::Command::MapArea(admin));
                }
                (Some(_), None) => {}
                (None, _) => {
                    let has_place = !self.opening_nav.path.is_empty()
                        || self.opening_nav.site.is_some()
                        || self.opening_nav.map_area.is_some()
                        || self.opening_nav.drawer;
                    if has_place {
                        if self.opening_nav.drawer { self.lobby_action(lobby::Command::Back); }
                        self.opening_nav.reset_place();
                        let polity = &self.world.polities[self.lobby_country];
                        let (target, mpp) = self.visuals.record(self.lobby_country).focus(self.size)
                            .unwrap_or((polity.coordinates, 3000.));
                        self.opening_focus(target, mpp);
                    } else {
                        self.lobby_action(lobby::Command::Back);
                    }
                }
            }
            return;
        }
        self.select_transport(None);
        if !resource_map && self.hud.page == HudPage::Map
            && self.hud.menu == HudMenu::None && coordinates.is_some_and(|point| self.pick_city(point))
        {
            return;
        }
        if coordinates.is_some_and(|q|self.click_military_cell(q,p,polity.is_some())){return;}
        if self.hud.page==HudPage::Map {
            // Observers have no government desk. Route terrain clicks through
            // the same country record / double-click focus as nameplate hits.
            if !self.observing() && self.fixed_administrative_view() && self.hud.menu == HudMenu::None {
                self.country_click = None;
                let selected = map_hit.and_then(|hit| hit.1).map(Object::Administration);
                if let Some(object) = selected { self.remember_area(object); }
                self.select(selected);
                return;
            }
            if let Some(i)=polity.filter(|_|self.hud.menu==HudMenu::None){self.click_country(i,p);return;}
        }
        self.country_click=None;
        if let Some(i)=polity { self.remember_area(Object::Polity(i)); }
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
        let [x,y,w,h]=detail.floating_rect(&self.hud,self.size).map(f64::from);
        p[0]>=x && p[0]<=x+w && p[1]>=y && p[1]<=y+h
    }
    fn place_card_bounds(&self) -> Option<[f32;4]> {
        let index=ui::place_card(self.selected,self.hud.page==HudPage::Map)?;
        Some(ui::map_card_bounds(&self.world,index,self.mode,&self.state.date.to_string(),&self.hud,self.size,self.debug))
    }

    fn begin_dashboard_move(&mut self) -> bool {
        let Some(panel) = &mut self.population_debug else { return false };
        let frame = crate::pop_debug_ui::placement(&self.hud, self.size);
        if !frame.contains(self.cursor) || !panel.title_at(self.size, frame.local(self.cursor)) {
            return false;
        }
        panel.point_at(self.size, [-1.; 2]);
        panel.dismiss_quick();
        self.hud.floating.begin_title(ui::floating::Kind::Dashboard, frame.rect, self.cursor, frame.rect[2], 42.)
    }

    // Each surface is emitted directly before its own controls. A blank portion
    // of an upper panel must also stop hits and wheel events for the lower one.
    pub(super) fn floating_at(&self, p:[f64;2])->Option<(ui::floating::Kind,[f32;4],Action)> {
        let mut top=None;
        for hit in self.hits.iter().rev() {
            if let Action::Floating(kind)=hit.action {
                // A dropdown can extend beyond its frame. Keep its action with its own window.
                if top.is_some() || lobby::contains(hit.area,p) {
                    return Some((kind,hit.area,top.unwrap_or(hit.action)));
                }
            } else if top.is_none() && lobby::contains(hit.area,p) {
                top=Some(hit.action);
            }
        }
        None
    }

    pub(super) fn point_dashboard(&mut self) {
        if self.population_debug.is_none() {return;}
        let point=if matches!(self.floating_at(self.cursor),Some((ui::floating::Kind::Dashboard,_,_))) {
            crate::pop_debug_ui::placement(&self.hud,self.size).local(self.cursor)
        } else {[-1.;2]};
        if let Some(panel)=&mut self.population_debug {panel.point_at(self.size,point);}
    }

    pub(super) fn begin_panel_move(&mut self) -> bool {
        use ui::floating::Kind;
        if self.in_lobby() || self.loading() { return false; }
        let Some((kind,rect,action))=self.floating_at(self.cursor) else {return false};
        self.hud.floating.pressed=Some(kind);
        self.dirty |= self.hud.floating.raise(kind);
        let captured=if kind==Kind::Dashboard {
            self.begin_dashboard_move()
        } else if matches!(action,Action::Floating(_)) {
            let height=match kind {
                Kind::Menu(HudMenu::Settings)=>88.*rect[3]/596.,
                Kind::Menu(_) | Kind::Messages | Kind::Desk(_) | Kind::Drawer=>48.,
                Kind::Page(_) | Kind::International | Kind::Regional=>44.,
                Kind::MarketMap | Kind::Event | Kind::Transport=>40.,
                Kind::Search | Kind::LogisticsLegend=>30.,
                Kind::BuildInfo | Kind::RendererInfo=>22.,
                Kind::Staff if self.cursor[0]>=f64::from(rect[0]+rect[2]-34.)=>return false,
                _=>34.,
            };
            // Buttons are later hits, so only the exposed title reaches here.
            self.hud.floating.begin_title(kind,rect,self.cursor,rect[2],height)
        } else {false};
        if captured {
            self.stop_map_drag();
            self.focus=None;
            self.wheel_zoom=None;
            self.country_click=None;
            self.panel_pointer_press=true;
            self.dirty=true;
        }
        captured
    }

    pub(super) fn staff_visible(&self)->bool {
        self.military_map_visible() && !self.in_lobby() && !self.loading() && !self.gameplay_modal()
            && !self.hud.messages && self.country.is_none() && self.search.is_none() && !self.details
            && !self.hud.market_map && self.population_debug.is_none() && !self.transport_detail_visible()
            && self.place_card_bounds().is_none()
            && (!self.gameplay_visible() || self.hud.desk.drawer==formal_ui::gameplay::Drawer::Closed)
    }

    pub(super) fn is_panel(&self,p:[f64;2])->bool {
        if self.loading() || self.meeting_active(){return true;}
        if self.population_debug.is_some() && crate::pop_debug_ui::placement(&self.hud, self.size).contains(p) {
            return true;
        }
        let [x,y]=p;
        let contains=|[a,b,w,h]:[f32;4]| x>=f64::from(a)&&x<=f64::from(a+w)&&y>=f64::from(b)&&y<=f64::from(b+h);
        let h=self.size[1] as f32;
        if self.in_lobby(){
            return self.lobby_request||match self.lobby_page {
                lobby::Page::Selection => (match self.opening_nav.stage {
                    lobby::SelectionStage::Globe => false,
                    lobby::SelectionStage::Directory => lobby::contains(lobby::directory_rect(self.size), p),
                    lobby::SelectionStage::Profile => self.opening_layout().is_some_and(|layout| layout.contains(&self.opening_nav, p)),
                })
                    || lobby::contains(lobby::SELECTION_BACK, p)
                    || lobby::contains([12., h - 44., 124., 30.], p),
                _=>true,
            };
        }
        if self.gameplay_visible() && (self.gameplay_modal() || self.hud.desk.drawer != formal_ui::gameplay::Drawer::Closed && contains(self.hud.drawer_bounds(self.size))) { return true; }
        if self.staff_map.panel_at(p) && self.staff_visible(){return true;}
        let modal=self.hud.menu.modal();
        modal||self.search.is_some()||self.details||self.transport_panel_at(p)||
            (!self.hud.mechanical.hidden&&formal_ui::clock_sector_hit(p,self.size[0],self.state.session.as_ref()))||
            self.hits.iter().any(|hit|{
                // The pin tip sits on the player's station. Keep the rest of the pin
                // interactive, even when a freight line passes under its head.
                if matches!(hit.action,Action::Hud(HudCommand::PlayerMarker)) && contains(hit.area)
                    && self.logistics_active() && self.cargo_projection_matches() && self.logistics.node_at(p).is_some() {return false;}
                let gear=matches!(hit.action,Action::Hud(HudCommand::Menu(HudMenu::System)))&&hit.area[1]==0.;
                !matches!(hit.action,Action::Select(_)|Action::Resources(crate::resource_map::Command::Site(_)))&&contains(hit.area)&&formal_ui::compass::contains(hit,p)&&(!gear||formal_ui::gear_hit(p,self.size[0]))
            })||
            self.place_card_bounds().is_some_and(contains)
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
        if from != to { self.wheel_zoom = None; }
        if bearing{self.camera.bearing_drag(from,to,self.size);}else{self.camera.drag(from,to,self.size);}
        self.camera.update_level();self.dirty=true;
    }
    pub(super) fn zoom(&mut self,p:[f64;2],steps:f64) {
        crate::map_timing::sample(|_|crate::map_timing::Event::Input{kind:"wheel",mpp:self.camera.mpp});
        if !steps.is_finite() || steps == 0. { return; }
        self.opening_nav.last_input = Instant::now();
        self.focus=None;
        self.velocity=[0.;2];
        self.dirty=true;
        if !self.in_lobby() || (self.lobby_page == lobby::Page::Selection && !self.hud.reduce_opening_motion) {
            // Cancel opposite deltas algebraically, preserving a round trip.
            let pending = self.wheel_zoom.take();
            let steps = (steps + pending.map_or(0., |z| z.steps)).clamp(-60.,60.);
            self.wheel_zoom = Some(WheelZoom { anchor:p, steps });
        } else {
            self.wheel_zoom = None;
            self.camera.zoom(p,1.22f64.powf(-steps.clamp(-60.,60.)),self.size);
        }
    }

    // Spend wheel deltas only after acquiring a drawable surface. Polling or a
    // delayed GPU must not consume the intermediate views of a rapid scroll.
    pub(super) fn advance_wheel_zoom(&mut self) {
        let Some(mut zoom) = self.wheel_zoom.take() else { return; };
        if (self.in_lobby() && self.lobby_page != lobby::Page::Selection) || self.focus.is_some() { return; }
        let portion = if zoom.steps.abs() < 0.025 { zoom.steps } else { (zoom.steps * 0.52).clamp(-0.45,0.45) };
        let before = self.camera.mpp;
        self.camera.zoom(zoom.anchor,1.22f64.powf(-portion),self.size);
        self.last_camera_input = Some(Instant::now());
        zoom.steps -= portion;
        if zoom.steps != 0. && self.camera.mpp != before { self.wheel_zoom = Some(zoom); }
    }
}
