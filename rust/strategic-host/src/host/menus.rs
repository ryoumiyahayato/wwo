use super::{Focus, Host};
use crate::{
    camera, formal_ui::{self, Command as HudCommand, Menu as HudMenu, Page as HudPage},
    interface, lobby, prologue_ui, state::Request, ui::{Action, Mode, Object},
};
use std::time::{Duration, Instant};

impl Host {
    fn show_slot_diagnostic(&mut self, slot: u8) {
        let row = self.state.session.as_ref().and_then(|session|
            session.slots.iter().find(|row| row.slot == slot))
            .or_else(|| self.state.lobby.as_ref().and_then(|lobby|
                lobby.slots.iter().find(|row| row.slot == slot)));
        let Some((name, diagnostic)) = row.and_then(|row|
            row.diagnostic.as_ref().map(|diagnostic| (&row.name, diagnostic))) else { return; };
        let details = format!("{name}\n{}", diagnostic.details());
        #[cfg(windows)]
        crate::desktop_start::show_error(&details);
        #[cfg(not(windows))]
        {
            eprintln!("{details}");
            self.feedback = details;
        }
    }

    fn save_interface(&mut self) {
        self.emit(Request::Interface{volume:f64::from(self.hud.volume)/100.,locale:if self.hud.english{"en"}else{"zh_CN"}});
        self.save_preferences();
    }
    pub(super) fn save_preferences(&mut self) {
        let (fixed,last)=self.menu_themes.preference();
        let preferences=interface::Preferences{
            fullscreen:self.hud.fullscreen,volume:self.hud.volume,english:self.hud.english,
            reduce_opening_motion:self.hud.reduce_opening_motion,
            interface_theme:crate::skin1900::current(),
            map_style_theme:self.map_style_theme,
            fixed_painting:fixed.map(str::to_owned),last_painting:last.map(str::to_owned),
        };
        if let Some(path)=&self.config.preferences {
            if let Err(error)=preferences.save(path) {
                self.feedback=format!("设置保存失败：{error}");
            }
        }
    }
    pub(super) fn volume_slider(&self)->Option<[f64;4]> {
        (self.in_lobby()&&self.lobby_page==lobby::Page::Settings).then(||{
            crate::formal_ui::volume_track(lobby::settings_rect(self.size)).map(f64::from)
        })
    }
    pub(super) fn slide_volume(&mut self) {
        if let Some([x,_,width,_])=self.volume_slider(){
            let volume=((self.cursor[0]-x)/width*100.).round().clamp(0.,100.) as u8;
            if self.hud.volume!=volume {self.hud_action(HudCommand::Volume(volume));}
            self.dirty=true;
        }
    }

    pub(super) fn hud_action(&mut self,command:HudCommand) {
        if self.state.session.as_ref().is_some_and(|s| s.saving)
            && !matches!(command, HudCommand::Quit | HudCommand::Departure("system:quit")) {
            return;
        }
        // Also gate keyboard shortcuts and lingering hits from the prior frame.
        if self.observing() && !matches!(command,
            HudCommand::Page(HudPage::Map) | HudCommand::Clock(_) | HudCommand::Market("open", _)
            | HudCommand::Menu(HudMenu::None | HudMenu::System | HudMenu::Settings)
            | HudCommand::Compass | HudCommand::MapSeal(_) | HudCommand::MilitaryGrid
            | HudCommand::Labels | HudCommand::Fullscreen | HudCommand::Volume(_) | HudCommand::Language(_)
            | HudCommand::MapTheme(_) | HudCommand::Quit | HudCommand::Departure(_)
            | HudCommand::ToggleTransportDetail | HudCommand::CloseTransportDetail) {
            return;
        }
        match command {
            HudCommand::Gameplay(control) => self.gameplay_action(control),
            HudCommand::Compass => {
                if self.hud.menu.modal() { return; }
                if self.hud.page != HudPage::Travel && self.hud.page != HudPage::Map {
                    self.hud_action(HudCommand::Page(HudPage::Map));
                }
                self.hud.menu = HudMenu::None;
                self.hud.messages = false;
                self.search = None;
                self.hud.compass.toggle(Instant::now());
                // Folding the control never changes the current map.
                self.thematic.atlas.open = false;
                self.thematic.atlas.picking = false;
            }
            HudCommand::MapSeal(button) => {
                if self.hud.menu != HudMenu::None || !matches!(self.hud.page,HudPage::Map|HudPage::Travel) { return; }
                if let Some(mode) = self.hud.compass.target(button) {
                    self.action(Action::Mode(mode));
                    if self.native_session_active() {
                        self.hud.page=HudPage::Map;
                        self.action(Action::Thematic(crate::thematic_map::Command::Atlas(
                            crate::thematic_map::atlas::Choice::Root(mode))));
                    }
                }
            }
            HudCommand::Page(HudPage::Technology) if self.native_session_active() => {
                self.population_debug = None;
                self.search = None;
                self.gameplay_action(formal_ui::gameplay::Control::Open(formal_ui::gameplay::Drawer::Research));
            }
            HudCommand::Page(page)=>{
                self.hud.desk.open(formal_ui::gameplay::Drawer::Closed);
                if page!=HudPage::Map { self.population_debug=None; }
                if let (true,Some(window))=(self.hud.market_search.is_some() || self.hud.transport_directory.is_some(),&self.window) {
                    window.set_ime_allowed(false);
                }
                if self.hud.page==HudPage::Market&&page!=HudPage::Market{self.market_command("close",0);}
                if self.hud.page==HudPage::Relations&&page!=HudPage::Relations{
                    self.emit(Request::Relations{verb:"close",id:""});
                }else if page==HudPage::Relations&&self.hud.page!=HudPage::Relations{
                    self.emit(Request::Relations{verb:"open",id:""});
                }
                self.hud.contacts_open=false;
                self.hud.page=page;self.hud.menu=HudMenu::None;
                self.hud.market_map=false;
                self.hud.market_search=None;
                self.hud.transport_directory=None;
                self.hud.transport_lots_open=false;
                self.hud.market_offset=0;
                self.details=false;self.country=None;self.search=None;
            }
            HudCommand::PortraitAction(i)=>self.hud_action(formal_ui::portrait_actions(self.native_session_active())[i].2),
            HudCommand::RelationDrawer(id)=>{
                self.hud.market_offset=0;
                self.emit(Request::Relations{verb:"drawer",id});
            }
            HudCommand::WorkAction(row,index,revision)=>{
                let id=self.state.session.as_ref().and_then(|s|s.relations.as_ref())
                    .filter(|r|r.work_revision==revision)
                    .and_then(|r|r.work.get(row)).and_then(|r|r.actions.get(index))
                    .filter(|a|a.enabled).map(|a|a.id.clone());
                if id.as_deref()==Some("organization:freight_page"){
                    self.hud_action(HudCommand::Page(HudPage::Map));
                    self.action(Action::Mode(Mode::Economic));
                    self.market_command("open",0);
                    self.market_command("freight",0);
                } else if let Some(id)=id{self.emit(Request::Relations{verb:"work_action",id:&id});}
            }
            HudCommand::OralWorkAction(revision)=>{
                let id=self.state.session.as_ref().and_then(|s|s.activities.as_ref())
                    .and_then(|a|a.oral_work_action(revision)).map(str::to_owned);
                if let Some(id)=id{self.emit(Request::Relations{verb:"work_action",id:&id});}
            }
            HudCommand::Contacts=>{
                self.hud.contacts_open=!self.hud.contacts_open;
                self.hud.market_offset=0;
            }
            HudCommand::OralReferral=>{
                let id=self.state.session.as_ref().and_then(|s|s.character.as_ref())
                    .and_then(|c|c.oral_referral.as_ref()).map(|office|office.id.clone());
                if let Some(id)=id {self.emit(Request::Relations{verb:"oral_referral",id:&id});}
            }
            HudCommand::WorkConfirm(confirmed)=>{
                self.emit(Request::Relations{verb:if confirmed{"work_confirm"}else{"work_cancel"},id:""});
            }
            HudCommand::Consume(index) => {
                let choice = self.state.session.as_ref().and_then(|s| s.property.get(index))
                    .and_then(|row| row.consume_quantity.map(|quantity| (row.id.clone(), quantity)));
                if let Some((id, quantity)) = choice {
                    self.emit(Request::Consume { id: &id, quantity });
                }
            }
            HudCommand::RelationCouncil => {
                use formal_ui::gameplay::{Control, Drawer};
                let focus = self.state.session.as_ref().and_then(|s| s.relations.as_ref())
                    .and_then(|r| r.rows.iter().find(|row| row.id == r.selected))
                    .and_then(|r| wwo_map_lab::formal_bootstrap::market_party::OrgId::new(r.id.as_str()).ok());
                self.gameplay_action(Control::Open(Drawer::Council));
                if let Some(id) = focus { self.hud.desk.council.visit(id); }
            }
            HudCommand::Relation(index)=>{
                self.hud.market_offset=0;
                let id=index.and_then(|i|self.state.session.as_ref()?.relations.as_ref()?.rows.get(i))
                    .map(|row|row.id.clone());
                match (index,id) {
                    (_,Some(id))=>self.emit(Request::Relations{verb:"select",id:&id}),
                    (None,_)=>self.emit(Request::Relations{verb:"back",id:""}),
                    _=>(),
                }
            }
            HudCommand::Menu(menu)=>{
                let previous=self.hud.menu;
                self.hud.menu=if previous==menu{HudMenu::None}else{menu};
                self.hud.waiting_slot=false;
                self.hud.messages=false;
                if matches!(self.hud.menu,HudMenu::Save|HudMenu::Load){
                    self.emit(Request::OpenSlots{mode:if menu==HudMenu::Save{"save"}else{"load"}});
                }else if matches!(previous,HudMenu::Save|HudMenu::Load|HudMenu::Overwrite(_)){
                    self.emit(Request::CloseSlots);
                }
            }
            HudCommand::Messages=>{
                self.hud.messages=!self.hud.messages;self.hud.menu=HudMenu::None;
            }
            HudCommand::MessageScroll(delta)=>{
                if let Some(s)=self.state.session.as_ref().filter(|s|!s.messages.is_empty()) {
                    let i=self.hud.message_offset.min(s.messages.len()-1);
                    let last=|i:usize| formal_ui::last_message_line(&self.skin,self.size,&s.messages[i]);
                    let end=last(i);
                    let line=self.hud.message_line.min(end);
                    let (offset,line)=match delta.cmp(&0) {
                        std::cmp::Ordering::Greater if line<end=>(i,(line+3).min(end)),
                        std::cmp::Ordering::Greater if i+1<s.messages.len()=>(i+1,0),
                        std::cmp::Ordering::Less if line>0=>(i,line.saturating_sub(3)),
                        std::cmp::Ordering::Less if i>0=>(i-1,last(i-1)),
                        _=>(i,line),
                    };
                    self.hud.message_offset=offset;
                    self.hud.message_line=line;
                }
            }
            HudCommand::Technology(tab)=>self.hud.tech=tab,
            HudCommand::Milestone(index)=>self.hud.milestone=index,
            HudCommand::FinancePage(page)=>self.emit(Request::FinancePage{page}),
            HudCommand::Clock(mut speed)=>{
                if self.state.session.is_some(){
                    // The archived comparison bridge only accepts the original four speeds.
                    if speed == 3 && self.config.requests.is_some() { speed = 4; }
                    let index=formal_ui::CLOCK_SPEEDS.iter().position(|v|*v==speed).unwrap_or(0);
                    let serial=self.hud.mechanical.request(index,self.hud.clock_drag.take());
                    self.emit(Request::Clock{speed,serial});
                }
            }
            HudCommand::Player=>{
                if self.state.session.as_ref().is_some_and(|s| s.character.is_some()) {
                    self.hud_action(HudCommand::Page(HudPage::Character));
                } else {
                    self.hud_action(HudCommand::LocatePlayer);
                }
            }
            HudCommand::LocatePlayer=>{
                let position=self.state.session.as_ref().and_then(|s|match s.coordinates.as_slice(){[lon,lat]=>Some(([*lon,*lat],s.place.clone())),_=>None});
                if let Some((p,id))=position{self.emit(Request::Locate{id:&id});self.locate(p,1400.);self.hud.page=HudPage::Map;}
                else{self.feedback="当前没有进行中的游戏".into();}
            }
            HudCommand::PlayerMarker=>{
                if self.hud.page==HudPage::Market {
                    let region=self.state.session.as_ref().and_then(|s|s.market.as_ref()
                        .and_then(|m|m.places.iter().position(|row|row.id==s.place)));
                    if let Some(index)=region {self.market_command("region",index);}
                } else {
                    self.hud_action(HudCommand::Page(HudPage::Property));
                }
            }
            HudCommand::PlayerCountry=>{
                if let Some(i)=self.player_polity(){self.open_country(i);}
            }
            HudCommand::SlotDiagnostic(slot)=>self.show_slot_diagnostic(slot),
            HudCommand::Slot(slot)=>{
                let overwrite=self.state.session.as_ref().and_then(|s|s.slots.iter().find(|r|r.slot==slot)).is_some_and(|row|!row.empty);
                if self.hud.menu==HudMenu::Save && overwrite {self.hud.menu=HudMenu::Overwrite(slot);}
                else{self.request_slot(slot,self.hud.menu==HudMenu::Save);}
            }
            HudCommand::ConfirmSlot(slot)=>self.request_slot(slot,true),
            HudCommand::MessageLink(index)=>{
                let action=self.state.session.as_ref().and_then(|s|s.messages.get(index)).map(|m|m.action.clone());
                if let Some(action)=action {
                    if action=="person:accounts"{self.hud_action(HudCommand::Page(HudPage::Finance));}
                    else if action.starts_with("holding:select:")||action=="person:goods"{self.hud_action(HudCommand::Page(HudPage::Property));}
                    else if action.starts_with("technology:"){self.hud_action(HudCommand::Page(HudPage::Technology));}
                    else{self.feedback="此消息没有可用操作。".into();}
                }
            }
            HudCommand::Labels=>self.labels=!self.labels,
            HudCommand::MilitaryGrid=>{
                self.hud.military_grid=!self.hud.military_grid;
                self.feedback.clear();
            }
            HudCommand::Fullscreen=>{
                if self.window.is_some() {
                    self.hud.fullscreen=!self.hud.fullscreen;
                    self.apply_window_mode();
                    self.save_interface();
                }
            }
            HudCommand::Volume(volume)=>{
                self.hud.volume=volume.min(100);
                self.save_interface();
            }
            HudCommand::Language(english)=>{
                self.hud.english=english;
                self.skin.set_english(english);
                self.save_interface();
            }
            HudCommand::MapTheme(theme)=>{
                self.map_style_theme=theme;
                self.hud.map_style_theme=theme;
                self.save_preferences();
                self.dirty=true;
            }
            HudCommand::Quit=>{
                if self.config.managed&&self.state.session.is_some(){self.hud_action(HudCommand::Departure("system:quit"));}
                else if self.state.session.is_some(){self.feedback="此兼容会话请关闭窗口退出。".into();}
                else{self.exit_requested=true;}
            }
            HudCommand::Departure(verb)=>{
                if verb=="system:quit" {self.departure_requested=true;}
                self.emit(Request::HostAction{action:verb});
                if verb=="departure:cancel"{self.hud.menu=HudMenu::None;self.departure_requested=false;}
            }
            HudCommand::Lobby(command)=>self.lobby_action(command),
            HudCommand::PersonalActivity(activity)=>self.emit(Request::PersonalActivity{activity}),
            HudCommand::Training(verb)=>{
                if self.state.session.is_some(){self.emit(Request::Training{verb});}
            }
            HudCommand::Market(verb,index)=>self.market_command(verb,index),
            HudCommand::Transport(verb,index)=>self.transport_command(verb,index),
            HudCommand::TransportDetail(index)=>self.transport_detail_action(index),
            HudCommand::ToggleTransportDetail=>self.hud.transport_detail_expanded^=true,
            HudCommand::TransportSteps=>self.hud.transport_steps^=true,
            HudCommand::TransportLots=>{
                self.hud.transport_lots_open^=true;
                self.hud.lot_offset=0;
            }
            HudCommand::TransportDirectory=>{
                self.hud_action(HudCommand::Page(HudPage::Travel));
                self.hud.transport_directory=Some(String::new());
                if let Some(window)=&self.window {window.set_ime_allowed(true);}
                self.hud.transport_category=0;
                self.transport_search();
            }
            HudCommand::TransportCategory(category)=>{
                self.hud.transport_category=category;
                self.transport_search();
            }
            HudCommand::CloseTransportDetail=>self.select_transport(None),
            HudCommand::MarketScroll(delta)=>{
                let mut quote_start=None;
                let count=self.state.session.as_ref().map_or(0,|s| {
                    if self.hud.page==HudPage::Travel || self.hud.market_chooser==Some("transport_lots")
                        || s.market.as_ref().is_some_and(|v|v.content=="freight") {
                        return s.transport.as_ref().map_or(0,|v|v.lots.len());
                    }
                    if self.hud.page==HudPage::Property{return s.property.len();}
                    if self.hud.page==HudPage::Character{return s.character.as_ref().map_or(0,|c|c.oral_contacts.len());}
                    if self.hud.page==HudPage::Relations{return s.relations.as_ref().map_or(0,|view|{
                        if view.drawer=="work" || !view.selected.is_empty(){view.work.len()}else{view.rows.len()}
                    });}
                    let Some(v)=&s.market else{return 0;};
                    if let Some(query)=self.hud.market_search.as_deref() {
                        return v.matching_sites(query).count();
                    }
                    match self.hud.market_chooser.unwrap_or(&v.content){
                        which @ ("places"|"countries")=>{
                            let len=if which=="places" {v.places.len()} else {v.countries.len()};
                            let body=formal_ui::page_rect(&self.hud,self.size,Some(s)).map_or(0.,|r|r[3]-194.);
                            len.saturating_sub(crate::market_ui::choice_page_size(body)-1)
                        }
                        "good"=>v.offers.iter().filter(|o|o.good==v.good).count(),
                        "goods"|"quotes"=>{
                            let catalog=v.content=="goods";
                            let len=if catalog {v.catalog.len()} else {v.book.len()};
                            let body=formal_ui::page_rect(&self.hud,self.size,Some(s)).map_or(0.,|r|r[3]-194.);
                            let rows=crate::market_ui::book_page_size(body,catalog);
                            if catalog {len.saturating_sub(rows-1)} else {
                                let first=v.quote_first(&self.hud,rows);
                                quote_start=Some(first);
                                // A partial page reached by an arrow after scrolling
                                // must not jump backwards on another downward tick.
                                v.quote_last_start(rows).max(first)+1
                            }
                        }
                        "activity"=>v.orders.len(),"transport"=>v.logistics_len(),
                        _=>v.book.len(),
                    }
                });
                if self.hud.transport_lots_open {
                    self.hud.lot_offset=self.hud.lot_offset.saturating_add_signed(delta as isize).min(count.saturating_sub(1));
                } else {
                    if let Some(first)=quote_start {
                        self.hud.market_offset=first;
                        self.hud.quote_origin=None;
                    }
                    self.hud.market_offset=self.hud.market_offset.saturating_add_signed(delta as isize).min(count.saturating_sub(1));
                }
            },
        }
        if self.pending_military_pick.is_some() && !self.military_grid_active() {
            self.pending_military_pick=None;
        }
    }
    pub(super) fn in_lobby(&self)->bool {self.config.managed&&self.state.session.is_none()}
    pub(super) fn selection_globe(&self) -> bool {
        self.in_lobby() && matches!(self.lobby_page, lobby::Page::Selection | lobby::Page::Cloud)
    }
    pub(super) fn map_detail_active(&self)->bool {!self.in_lobby()||self.selection_globe()}
    pub(super) fn opening_transition_active(&self) -> bool {
        self.opening_nav.cloud.is_some() || self.opening_nav.departure_cloud.is_some()
            || self.opening_nav.arrival_cloud.is_some()
    }
    pub(super) fn skip_opening_transition(&mut self) {
        if self.opening_nav.cloud.take().is_some() {
            self.lobby_page = lobby::Page::Prologue;
            self.opening_nav.shift = None;
            self.camera.screen_offset_x = 0.;
            self.focus = None;
        } else if self.opening_nav.departure_cloud.take().is_some() {
            self.enter_prologue_world();
        } else {
            self.opening_nav.arrival_cloud = None;
        }
        self.dirty = true;
    }

    pub(super) fn opening_pending(&self)->bool {
        #[cfg(windows)]
        { self.opening_job.is_some() }
        #[cfg(not(windows))]
        { false }
    }

    pub(super) fn loading(&self)->bool {
        self.selection_warmup.is_some() || self.opening_pending() || self.config.managed && (self.lobby_request||self.state.lobby.as_ref().is_some_and(|s|s.loading||s.busy||
                self.lobby_page==lobby::Page::Selection&&!s.selection_ready&&self.feedback.is_empty()&&s.status.is_empty())
            || self.state.lobby.is_none()&&self.state.session.is_none()&&self.feedback.is_empty())
    }
    pub(super) fn selection_globe_idle_deadline(&self) -> Option<Instant> {
        use lobby::{Page, SelectionStage};
        if !self.in_lobby() || self.loading()
            || self.hud.reduce_opening_motion
            || self.window.as_ref().is_some_and(|window| !window.has_focus() || window.is_minimized() == Some(true))
            || self.lobby_page != Page::Selection
            || self.opening_nav.stage == SelectionStage::Profile
            || self.focus.is_some()
            || self.drag.is_some()
            || self.camera.blend() != 0.
        {
            return None;
        }
        let start = self.opening_nav.last_input + Duration::from_secs(2);
        let end = self.opening_nav.last_input + Duration::from_secs(17);
        (Instant::now() < end).then_some(start)
    }

    pub(super) fn selection_globe_rotating(&self, now: Instant) -> bool {
        self.selection_globe_idle_deadline().is_some_and(|deadline| {
            now >= deadline && now < self.opening_nav.last_input + Duration::from_secs(17)
        })
    }

    pub(super) fn animate_opening(&mut self, now: Instant) {
        use lobby::{Page, SelectionStage};
        if !self.in_lobby() || self.selection_warmup.is_some() || self.hud.reduce_opening_motion
            || self.window.as_ref().is_some_and(|window| !window.has_focus() || window.is_minimized() == Some(true)) { return; }
        let elapsed = now.saturating_duration_since(self.opening_nav.last_animation);
        if let Some((start, from, to)) = self.opening_nav.shift {
            let t = (now.saturating_duration_since(start).as_secs_f64() / 0.5).min(1.);
            self.camera.screen_offset_x = from + (to - from) * t * t * (3. - 2. * t);
            if t == 1. { self.opening_nav.shift = None; }
            self.dirty = true;
        }
        match self.lobby_page {
            Page::Cloud => {
                if self.opening_nav.cloud.is_some_and(|start| now.saturating_duration_since(start).as_secs_f32() >= lobby::CLOUD_SCENE_CUT) {
                    self.lobby_page = Page::Prologue;
                }
                self.dirty = true;
            }
            Page::Selection | Page::Prologue if self.opening_nav.cloud.is_some() || self.opening_nav.departure_cloud.is_some() => {
                if self.opening_nav.cloud.is_some_and(|start| start.elapsed().as_secs_f32() >= lobby::CLOUD_OPEN_TIME) {
                    self.opening_nav.cloud = None;
                }
                if self.opening_nav.departure_cloud.is_some_and(|start| start.elapsed().as_secs_f32() >= lobby::CLOUD_DEPART_TIME) {
                    self.enter_prologue_world();
                }
                self.dirty = true;
            }
            Page::Selection if self.opening_nav.stage == SelectionStage::Profile && elapsed >= Duration::from_millis(33) => {
                let crossfade = self.opening_nav.previous_country
                    .is_some_and(|(_, at)| at.elapsed() < Duration::from_millis(350));
                let since_input = now.saturating_duration_since(self.opening_nav.last_input);
                if crossfade || since_input < Duration::from_secs(2) {
                    self.opening_nav.last_animation = now;
                    self.dirty = self.opening_choice().is_some() || self.dirty;
                } else if self.opening_nav.last_animation.saturating_duration_since(self.opening_nav.last_input) < Duration::from_secs(2) {
                    self.opening_nav.last_animation = now;
                    self.dirty = true;
                }
            }
            Page::Selection if self.selection_globe_rotating(now) && elapsed >= Duration::from_millis(33) => {
                self.opening_nav.last_animation = now;
                let [lon, lat] = self.camera.coordinates();
                let lon = (lon + 180. + elapsed.as_secs_f64().min(0.08) * 2.4).rem_euclid(360.) - 180.;
                self.camera.focus([lon, lat], self.camera.mpp, self.size);
                self.dirty = true;
            }
            Page::Prologue if self.prologue.as_ref().is_some_and(|draft| draft.previous_stage.is_some() && now.saturating_duration_since(draft.changed) < prologue_ui::CHAPTER_FADE) => {
                self.dirty = true;
            }
            _ => (),
        }
    }

    pub(super) fn opening_choice(&self) -> Option<&lobby::Opening> {
        self.state.lobby.as_ref()?.opening(self.world.polities.get(self.lobby_country)?)
    }

    pub(super) fn opening_shift(&mut self, target: f64) {
        if self.hud.reduce_opening_motion {
            self.camera.screen_offset_x = target;
        } else {
            self.opening_nav.shift = Some((Instant::now(), self.camera.screen_offset_x, target));
        }
    }

    pub(super) fn opening_focus(&mut self, target: [f64; 2], mpp: f64) {
        crate::map_timing::sample(|_|crate::map_timing::Event::Input{kind:"country",mpp:self.camera.mpp});
        self.velocity = [0.; 2];
        if self.hud.reduce_opening_motion {
            self.focus = None;
            // Match the north-up endpoint of the animated opening flight.
            self.camera.focus_at(target, mpp, [0.; 2], self.size);
        } else {
            self.focus = Some(Focus { start: Instant::now(), elapsed:Duration::ZERO, camera: self.camera.clone(), target, mpp });
        }
        self.dirty = true;
    }

    pub(super) fn opening_layout(&self) -> Option<lobby::ProfileLayout> {
        let polity = self.world.polities.get(self.lobby_country)?;
        Some(lobby::ProfileLayout::new(self.size, &self.world, &self.skin, polity,
            self.opening_choice(), &self.country_directory, &self.opening_nav))
    }

    fn opening_area(&mut self, path: Vec<String>) {
        self.opening_nav.map_area = path.iter().rev()
            .find_map(|id| self.world.admin.iter().position(|admin| (admin.has_legacy_pixels() || admin.admin_id.is_some()) && &admin.id == id));
        self.opening_nav.area_note = None;
        if !self.opening_nav.site.and_then(|i| self.opening_choice()?.sites.get(i)).is_some_and(|site|
            site.path.iter().map(|area| &area.id).take(path.len()).eq(path.iter())) {
            self.opening_nav.site = None;
        }
        self.opening_nav.path = path;
        self.opening_nav.drawer = true;
        self.opening_nav.drawer_drag = None;
        self.opening_nav.offset = 0;
        self.country_directory.query.clear();
        self.country_directory.search_active = false;
        let focus = self.opening_nav.path.last().and_then(|id| {
            if let Some(admin) = self.opening_nav.map_area.and_then(|i| self.world.admin.get(i)).filter(|admin| &admin.id == id) {
                return camera::fit_bounds(admin.bounds, self.size);
            }
            let mut points = self.opening_choice()?.sites.iter()
                .filter(|site| site.path.iter().any(|area| &area.id == id)).map(|site| site.coordinates);
            let [lon, lat] = points.next()?;
            let bounds = points.fold([lon, lat, lon, lat], |[w, s, e, n], [x, y]| [w.min(x), s.min(y), e.max(x), n.max(y)]);
            camera::fit_bounds(bounds, self.size).or(Some(([lon, lat], self.camera.mpp.min(2200.))))
        }).or_else(|| {
            let polity = self.world.polities.get(self.lobby_country)?;
            self.visuals.record(self.lobby_country).focus(self.size).or(Some((polity.coordinates, 3000.)))
        });
        if let Some((point, mpp)) = focus { self.opening_focus(point, mpp); }
        self.dirty = true;
    }

    fn opening_map_division(&mut self, index: usize) {
        let Some(admin) = self.world.admin.get(index) else { return; };
        let admin_id = admin.id.clone();
        let admin_level = admin.level();
        let bounds = admin.bounds;
        let division_label = self.skin.division_name(admin).to_owned();
        enum Match {
            Path(Vec<String>),
            Contained { common_path: Vec<String>, single_available: Option<usize> },
            Empty { parent_admin: Option<(String, String)>, has_l2_children: bool },
        }
        let outcome = {
            let Some(admin) = self.world.admin.get(index) else { return; };
            let polity_id = admin.polity_id();
            let parent_admin = if admin_level == Some(2) {
                let center = [(bounds[0] + bounds[2]) * 0.5, (bounds[1] + bounds[3]) * 0.5];
                self.world.admin.iter().find(|cand| {
                    cand.level() == Some(1) && polity_id.is_some() && cand.polity_id() == polity_id && cand.contains(center)
                }).map(|cand| (cand.id.clone(), self.skin.division_name(cand).to_owned()))
            } else {
                None
            };
            let has_l2_children = admin_level == Some(1) && polity_id.is_some() && self.world.admin.iter().any(|cand| {
                cand.level() == Some(2) && cand.polity_id() == polity_id && {
                    let center = [(cand.bounds[0] + cand.bounds[2]) * 0.5, (cand.bounds[1] + cand.bounds[3]) * 0.5];
                    admin.contains(center)
                }
            });
            if let Some(opening) = self.opening_choice() {
                if let Some(path) = opening.sites.iter().find_map(|site| {
                    let depth = site.path.iter().position(|area| area.id == admin_id)?;
                    Some(site.path.iter().take(depth + 1).map(|area| area.id.clone()).collect())
                }) {
                    Match::Path(path)
                } else {
                    let contained: Vec<_> = opening.sites.iter().enumerate()
                        .filter(|(_, site)| admin.contains(site.coordinates))
                        .collect();
                    if contained.is_empty() {
                        Match::Empty { parent_admin, has_l2_children }
                    } else {
                        let first = &contained[0].1.path;
                        let mut common_len = first.len();
                        for (_, site) in &contained[1..] {
                            common_len = common_len.min(
                                first.iter().zip(&site.path).take_while(|(a, b)| a.id == b.id).count()
                            );
                        }
                        let common_path = first.iter().take(common_len).map(|a| a.id.clone()).collect();
                        let mut avail = contained.iter().filter(|(_, s)| s.unavailable.is_none());
                        let single_available = match (avail.next(), avail.next()) {
                            (Some((i, _)), None) => Some(*i),
                            _ => None,
                        };
                        Match::Contained { common_path, single_available }
                    }
                }
            } else {
                Match::Empty { parent_admin, has_l2_children }
            }
        };
        match outcome {
            Match::Path(path) => {
                self.opening_area(path);
                self.opening_nav.map_area = Some(index);
            }
            Match::Contained { common_path, single_available } => {
                self.opening_nav.map_area = Some(index);
                self.opening_nav.area_note = None;
                self.opening_nav.path = if common_path.is_empty() && admin_level == Some(1) {
                    vec![admin_id]
                } else {
                    common_path
                };
                self.opening_nav.site = single_available;
                if let Some(place) = single_available.and_then(|i| self.opening_choice()?.sites.get(i))
                    .map(|site| site.id.clone()) {
                    if let Some(draft) = &mut self.prologue { draft.place = place; }
                }
                self.opening_nav.drawer = true;
                self.opening_nav.drawer_drag = None;
                self.opening_nav.offset = 0;
                self.country_directory.query.clear();
                self.country_directory.search_active = false;
                if let Some((point, mpp)) = camera::fit_bounds(bounds, self.size) {
                    self.opening_focus(point, mpp);
                }
                self.dirty = true;
            }
            Match::Empty { parent_admin, has_l2_children } => {
                self.opening_nav.map_area = Some(index);
                self.opening_nav.site = None;
                self.opening_nav.drawer = true;
                self.opening_nav.drawer_drag = None;
                self.opening_nav.offset = 0;
                if admin_level == Some(1) && has_l2_children {
                    self.opening_nav.path = vec![admin_id];
                    self.opening_nav.area_note = None;
                } else {
                    self.opening_nav.path = match &parent_admin {
                        Some((parent_id, _)) => vec![parent_id.clone(), admin_id],
                        None => vec![admin_id],
                    };
                    let full_label = parent_admin
                        .map_or_else(|| division_label.clone(), |(_, parent)| format!("{parent} / {division_label}"));
                    self.opening_nav.area_note = Some(format!(
                        "{full_label} · {}",
                        self.skin.choose(
                            "该政区暂无可登记开局城镇，可从列表或地图光点选择其他城镇",
                            "No opening towns here; choose another town from the list or map"
                        )
                    ));
                }
                self.country_directory.query.clear();
                self.country_directory.search_active = false;
                if let Some((point, mpp)) = camera::fit_bounds(bounds, self.size) {
                    self.opening_focus(point, mpp);
                }
                self.dirty = true;
            }
        }
    }

    fn sync_quick_site(&mut self) {
        self.opening_nav.reset_place();
        self.country_directory.query.clear();
        self.country_directory.search_active = false;
        self.opening_nav.site = self.prologue.as_ref().zip(self.opening_choice())
            .and_then(|(draft, opening)| draft.site_index(opening));
    }

    fn enter_prologue_world(&mut self) {
        self.opening_nav.departure_cloud = None;
        if self.lobby_request || self.opening_pending() { return; }
        let Some((draft, opening)) = self.prologue.as_ref().zip(self.opening_choice()) else { return; };
        if draft.site_index(opening).is_none() {
            self.feedback = self.skin.choose("本国暂无可登记的出生地", "No eligible birthplace in this country").into();
            return;
        }
        let polity = opening.id.clone();
        let place = draft.place.clone();
        let prologue = draft.opening;
        let health = draft.health;
        let quick = draft.to_quick_config();
        quick.save_remembered();
        self.lobby_request = true;
        self.bridge_wait = Instant::now();
        self.seen_lobby_busy = false;
        self.emit(Request::NewPlayer { polity: &polity, place: &place, prologue, health, quick: Some(&quick) });
        if self.state.session.is_none() && !self.opening_pending() {
            self.lobby_request = false;
            self.opening_nav.departure_cloud = None;
            self.opening_nav.arrival_cloud = None;
        }
    }

    pub(super) fn lobby_action(&mut self, command: lobby::Command) {
        use lobby::{Command, Page, SelectionStage};
        if !self.in_lobby() { return; }
        self.opening_nav.last_input = Instant::now();
        match command {
            // Story screens are not ordinary opening destinations.
            Command::Page(Page::Prologue | Page::Cloud) => return,
            Command::Page(page) => {
                self.lobby_page = page;
                self.country_directory.search_active = false;
                self.country_directory.drag = None;
                self.lobby_request = false;
                self.seen_lobby_busy = false;
                match page {
                    Page::Selection => {
                        self.country_directory = lobby::Directory::default();
                        self.opening_nav = lobby::Selection::default();
                        self.prologue = None;
                        self.mode = Mode::Political;
                        self.focus = None;
                        self.velocity = [0.; 2];
                        self.camera.screen_offset_x = 0.;
                        self.camera.set_scale(lobby::globe_mpp(self.size));
                        self.hits.clear();
                        self.wheel_zoom = None;
                        if let Some(lobby) = &mut self.state.lobby { lobby.selection_ready = false; }
                        #[cfg(windows)]
                        if self.config.native.is_some() {
                            self.selection_warmup = Some(super::warmup::Stage::new());
                        }
                        if self.selection_warmup.is_none() {
                            self.emit(Request::Lobby { verb: "select", polity: "", slot: 0 });
                            self.filter_countries();
                        }
                    }
                    Page::Load => self.emit(Request::Lobby { verb: "slots", polity: "", slot: 0 }),
                    Page::Home => {
                        self.selection_warmup = None;
                        self.focus = None;
                        self.opening_nav.shift = None;
                        self.camera.screen_offset_x = 0.;
                        self.emit(Request::Lobby { verb: "home", polity: "", slot: 0 });
                    }
                    _ => (),
                }
            }
            Command::Back => {
                if self.opening_nav.drawer {
                    self.opening_nav.drawer = false;
                    self.country_directory.search_active = false;
                } else {
                    match self.opening_nav.stage {
                        SelectionStage::Globe => self.lobby_action(Command::Page(Page::Home)),
                        SelectionStage::Directory => {
                            self.opening_nav.stage = SelectionStage::Globe;
                            self.opening_shift(0.);
                            self.opening_focus(self.camera.coordinates(), lobby::globe_mpp(self.size));
                            self.country_directory.search_active = false;
                        }
                        SelectionStage::Profile => {
                            self.opening_nav.stage = SelectionStage::Directory;
                            self.opening_nav.reset_place();
                            self.prologue = None;
                            self.country_directory.query.clear();
                            self.filter_countries();
                            self.country_directory.reveal(self.size, self.lobby_country);
                            self.opening_focus(self.camera.coordinates(), lobby::globe_mpp(self.size));
                        }
                    }
                }
            }
            Command::Country(index) if self.lobby_page == Page::Selection => {
                if self.opening_nav.stage == SelectionStage::Globe { return; }
                if self.world.polities.get(index).is_some() && self.available(Object::Polity(index)) {
                    self.country_directory.search_active = false;
                    self.country_directory.query.clear();
                    self.country_directory.drag = None;
                    self.opening_nav.previous_country = (self.lobby_country != index)
                        .then_some((self.lobby_country, Instant::now()));
                    self.lobby_country = index;
                    self.opening_nav.stage = SelectionStage::Profile;
                    self.prologue = self.opening_choice().filter(|opening| opening.native)
                        .map(|opening| prologue_ui::Draft::new_for_opening(index, opening, self.config.debug_opening_abilities));
                    self.sync_quick_site();
                    let polity = &self.world.polities[index];
                    let (target, mpp) = self.visuals.record(index).focus(self.size).unwrap_or((polity.coordinates, 3000.));
                    self.opening_focus(target, mpp);
                }
            }
            Command::Drawer => {
                self.opening_nav.drawer = !self.opening_nav.drawer;
                self.opening_nav.drawer_drag = None;
                self.country_directory.search_active = false;
                self.country_directory.query.clear();
                self.opening_nav.offset = 0;
            }
            Command::Up => {
                let mut path = self.opening_nav.path.clone();
                if path.pop().is_some() {
                    if path.is_empty() {
                        self.opening_nav.path.clear();
                        self.opening_nav.map_area = None;
                        self.opening_nav.area_note = None;
                        self.opening_nav.offset = 0;
                        let polity = &self.world.polities[self.lobby_country];
                        let (target, mpp) = self.visuals.record(self.lobby_country).focus(self.size)
                            .unwrap_or((polity.coordinates, 3000.));
                        self.opening_focus(target, mpp);
                        self.dirty = true;
                    } else {
                        self.opening_area(path);
                    }
                } else if self.opening_nav.map_area.is_some() {
                    self.opening_nav.map_area = None;
                    self.opening_nav.area_note = None;
                    self.opening_nav.offset = 0;
                    let polity = &self.world.polities[self.lobby_country];
                    let (target, mpp) = self.visuals.record(self.lobby_country).focus(self.size)
                        .unwrap_or((polity.coordinates, 3000.));
                    self.opening_focus(target, mpp);
                    self.dirty = true;
                }
            }
            Command::Area(index, depth) => {
                if let Some(site) = self.opening_choice().and_then(|opening| opening.sites.get(index)) {
                    let path = site.path.iter().take(depth + 1).map(|area| area.id.clone()).collect();
                    self.opening_area(path);
                }
            }
            Command::MapArea(index) => {
                if self.world.admin.get(index).is_some_and(|admin| admin.has_legacy_pixels() || admin.admin_id.is_some()) {
                    self.opening_map_division(index);
                }
            }
            Command::Site(index) => {
                if let Some(site) = self.opening_choice().and_then(|opening| opening.sites.get(index))
                    .filter(|site| site.unavailable.is_none())
                {
                    let point = site.coordinates;
                    let place = site.id.clone();
                    let path: Vec<_> = site.path.iter().map(|area| area.id.clone()).collect();
                    let mapped_area = path.iter().rev().find_map(|id|
                        self.world.admin.iter().position(|area| (area.has_legacy_pixels() || area.admin_id.is_some()) && &area.id == id))
                        .or_else(|| self.object_at(point).1);
                    self.opening_nav.site = Some(index);
                    if let Some(draft) = &mut self.prologue { draft.place = place; }
                    self.opening_nav.map_area = mapped_area;
                    self.opening_nav.area_note = None;
                    self.opening_nav.path = path;
                    self.opening_nav.drawer = false;
                    self.country_directory.search_active = false;
                    self.country_directory.query.clear();
                    self.opening_focus(point, self.camera.mpp.min(800.));
                }
            }
            Command::Search => {
                self.country_directory.search_active = true;
                if let Some(window) = &self.window { window.set_ime_allowed(true); }
            }
            Command::ClearSearch => {
                self.country_directory.query.clear();
                self.country_directory.search_active = false;
                self.opening_nav.offset = 0;
                self.filter_countries();
            }
            Command::ChangePainting=>{
                if let Some(renderer)=&mut self.renderer {
                    let mut themes=self.menu_themes.clone();
                    if let Some(image)=themes.change(&self.config.root) {
                        match renderer.replace_menu_painting(image) {
                            Ok(())=>{self.menu_themes=themes;self.save_preferences();}
                            Err(error)=>self.screenshot_status=Some((Instant::now(),format!("主题切换失败 · {error}"))),
                        }
                    }
                }
            }
            Command::InterfaceTheme(style)=>{
                crate::skin1900::select(style);
                self.save_preferences();
                self.dirty=true;
            }
            Command::FixPainting(fixed)=>{
                self.menu_themes.set_fixed(fixed);
                self.save_preferences();
            }
            Command::ToggleOpeningMotion => {
                self.hud.reduce_opening_motion = !self.hud.reduce_opening_motion;
                self.save_preferences();
            }
            Command::Observe if self.lobby_page == Page::Selection
                && self.opening_nav.stage == SelectionStage::Globe
                && self.state.lobby.as_ref().is_some_and(|s| s.observer_ready(self.lobby_request)) => {
                self.prologue = None;
                self.lobby_request = true;
                self.bridge_wait = Instant::now();
                self.seen_lobby_busy = false;
                self.emit(Request::Lobby { verb: "observe", polity: "", slot: 0 });
                if !self.opening_pending() {self.lobby_request = false;}
            }
            Command::Officeholder => {
                if self.lobby_page!=Page::Selection || self.opening_nav.stage!=SelectionStage::Profile || self.lobby_request {return}
                if let Some(id)=self.opening_choice().filter(|o|o.sovereign).map(|o|o.id.clone()) {
                    self.emit(Request::Lobby{verb:"officeholder",polity:&id,slot:0});
                }
            }
            Command::Enter => {
                if self.lobby_page != Page::Selection || self.lobby_request || self.opening_nav.stage != SelectionStage::Profile
                    || self.state.lobby.as_ref().is_none_or(|state| !state.selection_ready || state.busy) { return; }
                if let Some(opening) = self.opening_choice() {
                    if opening.native {
                        self.enter_prologue_world();
                    } else {
                        let id = opening.id.clone();
                        self.lobby_request = true;
                        self.bridge_wait = Instant::now();
                        self.seen_lobby_busy = false;
                        self.emit(Request::Lobby { verb: "new", polity: &id, slot: 0 });
                    }
                }
            }
            Command::PrologueRandom => {
                let opening = self.state.lobby.as_ref()
                    .and_then(|s| self.world.polities.get(self.lobby_country).and_then(|p| s.opening(p)));
                if let (Some(opening), Some(draft)) = (opening, &mut self.prologue) {
                    draft.randomize(opening);
                    self.sync_quick_site();
                }
            }
            Command::PrologueToggleRemember => {
                if let Some(draft) = &mut self.prologue {
                    draft.toggle_remember();
                    draft.to_quick_config().persist_remember_flag();
                }
            }
            Command::PrologueCity(delta) => {
                let opening = self.state.lobby.as_ref()
                    .and_then(|s| self.world.polities.get(self.lobby_country).and_then(|p| s.opening(p)));
                if let (Some(opening), Some(draft)) = (opening, &mut self.prologue) {
                    draft.cycle_city(opening, delta);
                    self.sync_quick_site();
                }
            }
            Command::PrologueTag(index) => {
                if let Some(draft) = &mut self.prologue { draft.toggle_tag(index); }
            }
            Command::PrologueStarter(index) => {
                if let Some(draft) = &mut self.prologue { draft.select_starter(index); }
            }
            Command::PrologueGolden(index) => {
                if let Some(draft) = &mut self.prologue { draft.select_golden(index); }
            }
            Command::PrologueBack if self.lobby_page == Page::Prologue => {
                self.lobby_page = Page::Selection;
                self.camera.screen_offset_x = -0.11;
                if let Some(point) = self.opening_choice().and_then(|opening| self.opening_nav.site.and_then(|i| opening.sites.get(i))).map(|site| site.coordinates) {
                    self.opening_focus(point, 800.);
                }
            }
            Command::PrologueNext if !self.lobby_request && !self.opening_transition_active()
                && self.prologue.as_ref().zip(self.opening_choice()).is_some_and(|(draft, opening)| draft.site_index(opening).is_some()) => {
                if self.hud.reduce_opening_motion {
                    self.enter_prologue_world();
                } else {
                    self.opening_nav.departure_cloud = Some(Instant::now());
                }
            }
            Command::Load(slot) => {
                self.lobby_request = true;
                self.bridge_wait = Instant::now();
                self.seen_lobby_busy = false;
                self.emit(Request::Lobby { verb: "load", polity: "", slot });
            }
            Command::Exit => self.exit_requested = true,
            _ => ()
        }
        if !self.country_directory.search_active {
            self.country_directory.composing = false;
            if let Some(window) = &self.window { window.set_ime_allowed(false); }
        }
        self.dirty = true;
    }

    pub(super) fn filter_countries(&mut self) {
        if self.opening_nav.stage != lobby::SelectionStage::Profile {
            self.country_directory.filter(&self.world, self.state.lobby.as_ref(), &self.state.date.to_string(), self.hud.english);
        }
        self.dirty = true;
    }

    pub(super) fn scroll_resources(&mut self, point: [f64; 2], steps: f64) -> bool {
        let [x,y,_,_]=crate::resource_map::panel_bounds(&self.resources,&self.hud,self.size);
        let [ox,oy,_,_]=crate::resource_map::bounds(self.size);
        let local=[point[0]+f64::from(ox-x),point[1]+f64::from(oy-y)];
        if self.resources_available() && self.resources.scroll_categories(self.size,local,steps) {
            self.dirty = true;
            return true;
        }
        false
    }

    pub(super) fn scroll_countries(&mut self, point: [f64; 2], steps: f64) -> bool {
        use lobby::SelectionStage;
        if !self.in_lobby() || self.lobby_page != lobby::Page::Selection { return false; }
        let moved = match self.opening_nav.stage {
            SelectionStage::Directory if lobby::contains(lobby::directory_rect(self.size), point) => {
                self.country_directory.scroll(self.size, steps as f32);
                true
            }
            SelectionStage::Profile => self.opening_layout().is_some_and(|layout| {
                if self.opening_nav.drawer && lobby::contains(layout.drawer, point) {
                    let max = layout.max_scroll();
                    self.opening_nav.offset = self.opening_nav.offset.min(max)
                        .saturating_add_signed((-steps * 3.).round() as isize).min(max);
                    return true;
                }
                let max = layout.summary_lines.saturating_sub((layout.summary[3] / 21.).floor() as usize);
                if max > 0 && lobby::contains(layout.summary, point) {
                    self.opening_nav.profile_scroll = self.opening_nav.profile_scroll.min(max)
                        .saturating_add_signed((-steps).round() as isize).min(max);
                    return true;
                }
                false
            }),
            _ => false,
        };
        self.dirty |= moved;
        moved
    }
    pub(super) fn type_country_search(&mut self,text:&str) {
        let query=&mut self.country_directory.query;
        let remaining=64_usize.saturating_sub(query.chars().count());
        query.extend(text.chars().filter(|c|!c.is_control()).take(remaining));
        self.opening_nav.offset = 0;
        self.filter_countries();
    }
}
