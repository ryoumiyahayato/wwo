use super::{decode_rgba, font, hud_type_atlas, ms, Drag, Host, HostEvent, CACHE_TTL, VIEW_SIZE};
use crate::{
    battle_view, camera::{Camera, Level}, compact::Raster,
    formal_ui::{self, Command as HudCommand, Hud, Menu as HudMenu, Page as HudPage},
    lobby, map_release, politics::PoliticalVisuals, pop_debug_ui, render::{self, Renderer},
    terrain, terrain_detail, timeline::Date, ui::{self, Action, CountryAction, Mode},
};
#[cfg(windows)]
use crate::native_start;
use std::{fs::{self, File}, io::{self, Read}, sync::Arc, time::{Duration, Instant}};
use winit::{
    application::ApplicationHandler, dpi::{LogicalSize, PhysicalSize},
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow}, keyboard::{Key, NamedKey}, window::{Window, WindowId},
};
use wwo_map_lab::diagnostics::{self, Diagnostic};

mod escape;
#[cfg(windows)]
mod clipboard;

const ACTIVE_FRAME: Duration = Duration::from_nanos(16_666_667);
const IDLE_FRAME: Duration = Duration::from_nanos(33_333_334);
const AMBIENT_FRAME: Duration = Duration::from_millis(100);

#[cfg(windows)]
fn clock_failure(error: &io::Error) -> String {
    let report = diagnostics::DiagnosticReport::from_error("advance.clock", error);
    if let Some(context) = report.diagnostics.iter().rev().find(|d|
        matches!(d.code.as_str(), "world.day.incomplete" | "world.read.failed"))
    {
        let reason = report.diagnostics.iter().find(|d|
            matches!(d.severity, diagnostics::Severity::Error | diagnostics::Severity::Fatal) && d.code != context.code);
        if let Some(reason) = reason {
            let title = if context.code == "world.read.failed" { "读取失败" } else { "日结失败" };
            return format!("{title} · {} · {}\n{}", context.stage, reason.cause, context.impact);
        }
    }
    format!("游戏时钟推进失败：{error}")
}

impl Host {
    pub(super) fn dispatch_wheel(&mut self,point:[f64;2],steps:f64) {
        if self.hud.floating.moving() {return;}
        if self.meeting_active() {return;}
        if self.opening_transition_active() || self.loading() {return;}
        self.country_click=None;
        if let Some(view) = &mut self.battle_view {
            if battle_view::battlefield_at(point, self.size) { view.zoom(steps); }
            self.dirty = true; return;
        }
        if self.scroll_countries(point,steps) {return;}
        if let Some((kind,_,_))=self.floating_at(point) {
            use ui::floating::Kind;
            match kind {
                Kind::Dashboard=>{self.scroll_population_debug(point,steps);}
                Kind::Desk(_) | Kind::Drawer | Kind::Event=>{self.scroll_gameplay(point,steps);}
                Kind::Resources=>{self.scroll_resources(point,steps);}
                Kind::Messages=>self.action(Action::Hud(HudCommand::MessageScroll(-(steps.signum() as i32)))),
                Kind::International | Kind::Regional | Kind::Page(HudPage::Market | HudPage::Property | HudPage::Relations)=>
                    self.action(Action::Hud(HudCommand::MarketScroll(-(steps.signum() as i32)*3))),
                Kind::Page(HudPage::Travel) if self.hud.transport_lots_open=>
                    self.action(Action::Hud(HudCommand::MarketScroll(-(steps.signum() as i32)*3))),
                _=>(),
            }
        } else if !self.is_panel(point) {
            self.last_camera_input=Some(Instant::now());self.zoom(point,steps);
        }
    }

    fn surface_suspended(&self) -> bool {
        self.surface_hidden || self.window.as_ref().is_some_and(|window|
            window.is_minimized() == Some(true) || window.is_visible() == Some(false))
    }

    pub(super) fn apply_window_mode(&self) {
        let Some(window) = &self.window else { return; };
        if self.config.background { return; }
        // A queued focus or menu event can arrive after the user switched away.
        #[cfg(windows)]
        if !crate::desktop_start::is_foreground(window) { return; }
        if window.fullscreen().is_some() != self.hud.fullscreen {
            window.set_fullscreen(self.hud.fullscreen.then_some(winit::window::Fullscreen::Borderless(None)));
        }
    }

    fn cancel_panel_move(&mut self) {
        if self.hud.floating.release() {
            self.hud.floating.pressed=None;
            self.map_pointer_release=true;
            self.panel_pointer_press=false;
            self.dirty=true;
        }
    }

    fn country_typing(&self) -> bool {
        use lobby::SelectionStage;
        self.country_directory.search_active && self.in_lobby() && self.lobby_page == lobby::Page::Selection
            && (self.opening_nav.stage == SelectionStage::Directory
                || (self.opening_nav.stage == SelectionStage::Profile && self.opening_nav.drawer))
    }

    fn council_typing(&self) -> bool {
        self.hud.desk.council.searching && self.gameplay_visible() && !self.gameplay_modal()
            && self.hud.desk.drawer == formal_ui::gameplay::Drawer::Council
            && self.keyboard_window() == Some(self.hud.drawer_kind())
    }

    fn council_query_changed(&mut self) {
        self.hud.desk.offset = 0;
        self.hud.desk.message.clear();
        self.published_desk = None;
        self.dirty = true;
    }

    fn council_key(&mut self, key: Key) {
        let edit = &mut self.hud.desk.council;
        // Windows dispatches composition through Ime; let the IME consume
        // selection keys and commit the final text exactly once.
        if !edit.preedit.is_empty() { return; }
        let ctrl = self.modifiers.control_key();
        let shift = self.modifiers.shift_key();
        if self.modifiers.alt_key() || self.modifiers.super_key() { return; }
        let shortcut = |letter: &str| ctrl && matches!(&key, Key::Character(ch) if ch.eq_ignore_ascii_case(letter));
        let mut changed = false;
        if shortcut("a") {
            edit.select_all();
        } else if shortcut("v") || (shift && key == Key::Named(NamedKey::Insert)) {
            #[cfg(windows)]
            if let Some(text) = self.window.as_deref().and_then(clipboard::read) {
                edit.type_query(&text);
                changed = true;
            } else { self.hud.desk.message = "剪贴板没有可用文本或正被占用。".into(); }
        } else if shortcut("c") || shortcut("x") {
            #[cfg(windows)]
            if !edit.selection().is_empty() {
                if self.window.as_deref().is_some_and(|w| clipboard::write(w, edit.selection())) {
                    if shortcut("x") { edit.delete_query(false); changed = true; }
                } else { self.hud.desk.message = "无法复制，请稍后重试。".into(); }
            }
        } else {
            match key {
                Key::Named(NamedKey::Escape | NamedKey::Enter | NamedKey::Tab) => {
                    edit.end_search();
                    if let Some(window) = &self.window { window.set_ime_allowed(false); }
                }
                Key::Named(NamedKey::Home) => edit.move_caret(false, true, shift),
                Key::Named(NamedKey::End) => edit.move_caret(true, true, shift),
                Key::Named(NamedKey::ArrowLeft) => edit.move_caret(false, ctrl, shift),
                Key::Named(NamedKey::ArrowRight) => edit.move_caret(true, ctrl, shift),
                Key::Named(NamedKey::Backspace) => { edit.delete_query(false); changed = true; }
                Key::Named(NamedKey::Delete) => { edit.delete_query(true); changed = true; }
                Key::Named(NamedKey::Space) if !ctrl => { edit.type_query(" "); changed = true; }
                Key::Character(value) if !ctrl => { edit.type_query(&value); changed = true; }
                _ => return,
            }
        }
        if changed { self.council_query_changed(); }
        else { self.published_desk = None; self.dirty = true; }
    }

    pub(super) fn key(&mut self,key:Key) {
        self.country_click=None;
        if self.state.session.as_ref().is_some_and(|s| s.saving) {
            if key == Key::Named(NamedKey::F12) { self.queue_screenshot(); }
            return;
        }
        if self.hud.floating.moving() {
            self.cancel_panel_move();
        }
        if self.meeting_active() {
            if key==Key::Named(NamedKey::Escape) {self.dismiss_gameplay();}
            if key==Key::Named(NamedKey::F12) {self.queue_screenshot();}
            return;
        }
        if key==Key::Named(NamedKey::F8){self.hud.mechanical.hidden=!self.hud.mechanical.hidden;self.dirty=true;return;}
        if key==Key::Named(NamedKey::F12){self.queue_screenshot();return;}
        if key==Key::Named(NamedKey::F10){
            use ui::floating::Kind;
            self.debug = !self.debug || self.hud.floating.hidden(Kind::BuildInfo)
                || self.hud.floating.hidden(Kind::RendererInfo);
            self.hud.floating.restore(Kind::BuildInfo);
            self.hud.floating.restore(Kind::RendererInfo);
            self.perf_at=Instant::now();self.perf_frames=0;self.perf.rate=0.;self.dirty=true;return;
        }
        if self.debug && key==Key::Named(NamedKey::F11) {self.reload_debug_resources();return;}
        if self.battle_view.is_some() && key==Key::Named(NamedKey::F5) {
            self.hud_action(HudCommand::Clock(0));
            self.battle_command(battle_view::Command::Back);
            self.hud_action(HudCommand::Menu(HudMenu::Save));
            return;
        }
        if let (Some(view),Some((_,terrain)))=(&mut self.battle_view,&self.battle_terrain){
            let command=view.key(key.clone(),ElementState::Pressed,false,terrain);
            view.key(key,ElementState::Released,false,terrain);
            if let Some(command)=command {self.battle_command(command);}
            return;
        }
        if self.hud.clock_drag.is_some() && matches!(&key,Key::Named(NamedKey::Escape|NamedKey::Space)) {
            self.hud.clock_drag=None;
            if self.hud.clock_origin.take().is_some() {self.map_pointer_release=true;}
            if key==Key::Named(NamedKey::Space){let speed=self.state.session.as_ref().map_or(0,|s|if s.paused{s.speed}else{0});self.hud_action(HudCommand::Clock(speed));}
            self.dirty=true;return;
        }
        if self.opening_transition_active() {
            if key == Key::Named(NamedKey::Escape) { self.skip_opening_transition(); }
            return;
        }
        if self.loading(){return;}
        if self.council_typing() {
            self.council_key(key);
            return;
        }
        if !self.in_lobby() && key==Key::Named(NamedKey::Escape) {
            self.escape_window();
            return;
        }
        if self.gameplay_visible() && self.gameplay_modal() {
            return;
        }
        if matches!(key, Key::Named(NamedKey::F6 | NamedKey::F7)) && !self.in_lobby()
            && self.state.session.is_some() && self.native_session_active() && !self.hud.menu.modal() {
            self.stop_map_drag();
            if self.population_debug.take().is_none() {
                self.open_overview(pop_debug_ui::Page::Overview);
            }
            self.dirty = true;
            return;
        }
        let top = self.keyboard_window();
        if let Some(panel)=self.population_debug.as_mut().filter(|_|top==Some(ui::floating::Kind::Dashboard)) {
            if panel.page != pop_debug_ui::Page::Market { panel.invalidate_input(); }
            match key {
                Key::Named(NamedKey::Enter) if panel.page == pop_debug_ui::Page::Market => self.read_market_debug(),
                Key::Named(NamedKey::Enter)=>{
                    let query=if panel.input.trim().is_empty() {panel.query.clone()} else {panel.input.trim().to_owned()};
                    if query != panel.query { panel.place_name = None; panel.observer_polity = None; }
                    self.inspect_population(query);
                }
                Key::Named(NamedKey::Tab)=>{
                    let page = panel.next_page();
                    self.population_page(page);
                }
                Key::Named(NamedKey::Backspace)=>{panel.input.pop();}
                Key::Named(NamedKey::Delete)=>panel.input.clear(),
                Key::Named(NamedKey::ArrowUp)=>panel.scroll_by(-1),
                Key::Named(NamedKey::ArrowDown)=>panel.scroll_by(1),
                Key::Named(NamedKey::PageUp)=>panel.scroll_by(-12),
                Key::Named(NamedKey::PageDown)=>panel.scroll_by(12),
                Key::Named(NamedKey::Home)=>panel.scroll=0,
                Key::Named(NamedKey::Space)=>{
                    let speed=self.state.session.as_ref().map_or(0,|s|if s.paused{s.speed}else{0});
                    self.hud_action(HudCommand::Clock(speed));
                }
                Key::Character(value) if panel.page != pop_debug_ui::Page::Market =>{
                    for ch in value.chars().filter(|ch|ch.is_ascii_alphanumeric()||matches!(ch,'_'|':'|'-'|'.')) {
                        if panel.input.len()<160 {panel.input.push(ch);}
                    }
                }
                _=>{}
            }
            self.dirty=true;
            return;
        }
        if self.in_lobby(){
            if self.country_typing() {
                if self.country_directory.composing || self.modifiers.alt_key() || self.modifiers.super_key() {
                    return;
                }
                let ctrl = self.modifiers.control_key();
                if (ctrl && matches!(&key, Key::Character(ch) if ch.eq_ignore_ascii_case("v")))
                    || (!ctrl && self.modifiers.shift_key() && key == Key::Named(NamedKey::Insert))
                {
                    #[cfg(windows)]
                    if let Some(text) = self.window.as_deref()
                        .filter(|window| crate::desktop_start::is_foreground(window))
                        .and_then(clipboard::read)
                    {
                        self.type_country_search(&text);
                    }
                    return;
                }
                if ctrl { return; }
                match key {
                    Key::Named(NamedKey::Escape|NamedKey::Enter)=>{
                        self.country_directory.search_active=false;
                        if let Some(window)=&self.window {window.set_ime_allowed(false);}
                        self.dirty=true;
                    }
                    Key::Named(NamedKey::Backspace)=>{
                        self.country_directory.query.pop();
                        self.opening_nav.offset = 0;
                        self.filter_countries();
                    }
                    Key::Named(NamedKey::Space)=>self.type_country_search(" "),
                    Key::Character(text)=>self.type_country_search(&text),
                    _=>(),
                }
                return;
            }
            if matches!(key,Key::Named(NamedKey::Escape|NamedKey::Backspace))&&!self.lobby_request{
                let command = match self.lobby_page {
                    lobby::Page::Prologue => lobby::Command::PrologueBack,
                    lobby::Page::Cloud => return,
                    lobby::Page::Selection => lobby::Command::Back,
                    _ => lobby::Command::Page(lobby::Page::Home),
                };
                self.lobby_action(command);
            } else if key==Key::Named(NamedKey::Enter)&&!self.lobby_request {
                if let Some(state)=&self.state.lobby{
                    if !state.busy {
                        match self.lobby_page {
                            lobby::Page::Home if state.ready=>self.lobby_action(lobby::Command::Page(lobby::Page::Selection)),
                            lobby::Page::Selection=>self.lobby_action(lobby::Command::Enter),
                            lobby::Page::Prologue=>self.lobby_action(lobby::Command::PrologueNext),
                            _=>(),
                        }
                    }
                }
            }
            return;
        }
        if self.hud.menu.modal() {return;}
        let market_keys = matches!(top, Some(ui::floating::Kind::International | ui::floating::Kind::Regional
            | ui::floating::Kind::Page(HudPage::Market)));
        if market_keys && self.hud.quantity.is_some() {
            match &key {
                Key::Named(NamedKey::Enter)=>self.market_command("requote",0),
                Key::Named(NamedKey::Backspace)=>{self.hud.quantity.as_mut().unwrap().pop();},
                Key::Character(value)=>{
                    let input=self.hud.quantity.as_mut().unwrap();
                    if input.len()<16&&value.bytes().all(|b|b.is_ascii_digit()||b==b'.'){input.push_str(value);}
                }
                _=>(),
            }
            self.dirty=true;return;
        }
        if let Some(query)=self.hud.market_search.as_mut().filter(|_|market_keys) {
            match key {
                Key::Named(NamedKey::Backspace)=>{query.pop();self.hud.market_offset=0;}
                Key::Named(NamedKey::Space)=>self.type_market_search(" "),
                Key::Character(value)=>self.type_market_search(&value),
                _=>(),
            }
            self.dirty=true;
            return;
        }
        if self.hud.transport_directory.is_some() && top==Some(ui::floating::Kind::Page(HudPage::Travel)) {
            match key {
                Key::Named(NamedKey::Backspace)=>{
                    self.hud.transport_directory.as_mut().unwrap().pop();
                    self.transport_search();
                }
                Key::Named(NamedKey::Enter)=>self.transport_command("destination",0),
                Key::Named(NamedKey::Space)=>self.type_transport_search(" "),
                Key::Character(value)=>self.type_transport_search(&value),
                _=>(),
            }
            self.dirty=true;
            return;
        }
        if self.search.is_some() && top==Some(ui::floating::Kind::Search) {
            match key {
                Key::Named(NamedKey::Backspace)=>{self.search.as_mut().unwrap().pop();}
                Key::Named(NamedKey::Enter)=>self.accept_search(),
                Key::Named(NamedKey::Space)=>self.type_map_search(" "),
                Key::Character(value)=>self.type_map_search(&value),
                _=>(),
            }
            self.dirty=true;return;
        }
        let military_input = self.gameplay_visible()
            && self.hud.desk.drawer == formal_ui::gameplay::Drawer::Closed && self.hud.clock_drag.is_none();
        #[cfg(windows)]
        if let (Key::Character(value), Some(selection)) = (&key, self.visible_military_selection()) {
            if military_input && selection.cell.size_km > 1 && self.army_key(&value.to_ascii_lowercase(), selection) { return; }
        }
        if military_input && key == Key::Named(NamedKey::Enter) && self.visible_military_selection().is_some() {
            #[cfg(windows)]
            self.enter_selected_battle();
            return;
        }
        if matches!(&key, Key::Character(value) if value == "]")
            && self.debug && self.hud.page == HudPage::Map && self.hud.menu == HudMenu::None && self.country.is_none()
            && self.transport_scene.as_mut().is_some_and(|scene| scene.next_corridors(self.cursor)) {
            self.dirty = true;
            return;
        }
        if let Some(s)=self.state.session.as_ref(){
            let step_up=||formal_ui::CLOCK_SPEEDS[(self.hud.mechanical.selected(formal_ui::clock_index(Some(s)))+1).min(formal_ui::CLOCK_SPEEDS.len()-1)];
            let step_down=||{
                let index=self.hud.mechanical.selected(formal_ui::clock_index(Some(s))).saturating_sub(1);
                let speed=formal_ui::CLOCK_SPEEDS[index];
                if speed==3 && self.config.requests.is_some(){2}else{speed}
            };
            let speed=match &key {
                Key::Character(v)=>match v.as_str(){
                    "0"=>Some(0),"1"=>Some(1),"2"=>Some(2),"3"=>Some(3),"4"=>Some(4),
                    "+"|"="=>Some(step_up()),
                    "-"=>Some(step_down()),
                    _=>None,
                },
                Key::Named(NamedKey::ArrowRight)=>Some(step_up()),
                Key::Named(NamedKey::ArrowLeft)=>Some(step_down()),
                _=>None,
            };
            if let Some(speed)=speed{self.action(Action::Hud(HudCommand::Clock(speed)));return;}
            if let Key::Named(NamedKey::F5|NamedKey::F9)=&key {
                self.action(Action::Hud(HudCommand::Menu(if key==Key::Named(NamedKey::F5){HudMenu::Save}else{HudMenu::Load})));return;
            }
            if matches!(&key,Key::Named(NamedKey::F1|NamedKey::F2|NamedKey::F3|NamedKey::F4|NamedKey::F6|NamedKey::F7)){return;}
        }
        // R68 keeps the formal clock shortcuts in the system menu; map actions stay out.
        if self.hud.menu!=HudMenu::None && !matches!(&key,Key::Named(NamedKey::Space)){return;}
        let year=self.state.date.year;
        match key {
            Key::Named(NamedKey::Home)=>self.action(Action::Home),
            Key::Named(NamedKey::Backspace) if self.country.is_some()=>self.country_action(CountryAction::Back),
            Key::Named(NamedKey::Backspace) if self.hud.page==HudPage::Relations=>{
                let has_detail=self.state.session.as_ref().and_then(|s|s.relations.as_ref())
                    .is_some_and(|view|!view.selected.is_empty());
                self.hud_action(if has_detail{HudCommand::Relation(None)}else{HudCommand::Page(HudPage::Map)});
            }
            Key::Named(NamedKey::Backspace)=>self.action(Action::Back),
            Key::Named(NamedKey::F1)=>self.set_date(Date::new(year,1,20)),
            Key::Named(NamedKey::F2)=>self.set_date(Date::new(year,4,20)),
            Key::Named(NamedKey::F3)=>self.set_date(Date::new(year,7,20)),
            Key::Named(NamedKey::F4)=>self.set_date(Date::new(year,10,20)),
            Key::Named(NamedKey::F5)=>self.set_date(Date::new(1900,7,20)),
            Key::Named(NamedKey::F6)=>self.set_date(Date::new(1950,7,20)),
            Key::Named(NamedKey::F7)=>self.set_date(Date::new(2000,7,20)),
            Key::Named(NamedKey::Space)=>{
                self.hud.clock_drag=None;
                if self.state.session.is_some(){let speed=self.state.session.as_ref().map_or(0,|s|if s.paused{s.speed}else{0});self.hud_action(HudCommand::Clock(speed));}
                else if self.config.world.is_none(){self.animate=!self.animate;}
            }
            Key::Named(NamedKey::Tab)=>if let Some(test)=&self.state.timeline {self.site=(self.site+1)%test.sites.len();},
            Key::Character(value)=>match value.to_ascii_lowercase().as_str() {
                "g"=>self.action(Action::Mode(Mode::Geographic)),"p"=>self.action(Action::Mode(Mode::Political)),
                "e"=>self.action(Action::Mode(Mode::Economic)),"/"=>self.action(Action::Search),
                "t"=>{
                    self.map_style_theme=self.map_style_theme.next();
                    self.hud.map_style_theme=self.map_style_theme;
                    self.save_preferences();
                }
                "n"=>self.labels=!self.labels,"["=>self.set_date(self.state.date.offset(-1)),"]"=>self.set_date(self.state.date.offset(1)),
                "v" if self.landmarks.is_some()&&self.hud.page==HudPage::Map=>{
                    self.focus=None;self.velocity=[0.;2];self.camera.toggle_oblique(self.size);
                }
                "r"=>{self.camera.north_up();},"1" if self.state.session.is_none()=>self.locate([11.12108,46.06787],260.),
                "2" if self.state.session.is_none()=>self.locate([2.3522,48.8566],33.),"3" if self.state.session.is_none()=>self.locate([8.94439,44.40478],125.),
                "l"=>if let Some(test)=&self.state.timeline {let q=test.sites[self.site].center_lon_lat;self.locate(q,12.);},
                "u"|"y"|"z"=>if let Some(test)=&mut self.state.timeline {
                    match value.to_ascii_lowercase().as_str() {"z"=>test.undo(self.site),"y"=>test.edit(self.site,true),_=>test.edit(self.site,false)}
                },
                _=>(),
            },
            _=>(),
        }
        self.dirty=true;
    }
    fn reload_debug_resources(&mut self) {
        let Some(renderer)=self.renderer.as_mut()else{return;};
        let data=&self.config.root;
        let overrides=data.join("debug-resources");
        let mut messages=Vec::new();
        let mut failures=Vec::new();
        let mut report=|name:&str,result:io::Result<bool>|match result {
            Ok(true)=>messages.push(name.to_owned()),
            Ok(false)=>{},
            Err(error)=>failures.push(format!("{name} · {error}")),
        };
        report("Shader",renderer.reload_map_shader(&overrides));
        report("地表贴图",renderer.reload_land_texture(&overrides));
        report("主题",self.menu_themes.reload(data).and_then(|value|{
            if let Some((themes,image))=value {
                renderer.reload_menu_painting(image)?;
                self.menu_themes=themes;
                Ok(true)
            } else {Ok(false)}
        }));
        let model=overrides.join("urban_landscape_r40.glb");
        if let Some(landmarks)=&mut self.landmarks {
            report("城市模型",match fs::read(&model) {
                Ok(bytes)=>landmarks.reload_city_models(&bytes).map(|()|{renderer.replace_city_models(bytes);true}),
                Err(error) if error.kind()==io::ErrorKind::NotFound=>Ok(false),
                Err(error)=>Err(error),
            });
        }
        let city_path=data.join("city-models");
        let city_available=city_path.join("catalogue.json").is_file() || self.city_models.is_some();
        if city_available && !self.city_reloading {
            report("城市分片",self.reload_city_catalogue(city_path).map(|()|false));
        }
        self.resource_warnings.retain(|warning|!warning.starts_with("Reload · "));
        if !failures.is_empty() {
            self.resource_warnings.extend(failures.iter().map(|error|format!("Reload · {error}")));
            #[cfg(windows)] crate::desktop_start::write_runtime_log(&self.resource_warnings.join("\n"));
        }
        let status=if !failures.is_empty(){format!("热加载失败 · {} · F10",failures[0].lines().next().unwrap_or(""))}
            else if messages.is_empty() && self.city_reloading {"城市分片正在后台热加载".into()}
            else if messages.is_empty(){"没有可热加载的资源".into()}
            else {format!("已热加载 · {}",messages.join("、"))};
        self.screenshot_status=Some((Instant::now(),status));
        self.dirty=true;
    }

    fn reload_city_catalogue(&mut self, root: std::path::PathBuf) -> io::Result<()> {
        use crate::city_models::{Catalogue, CPU_PAGE_BUDGET};
        let (revision, capacity) = self.city_models.as_mut()
            .map_or(Ok((1, CPU_PAGE_BUDGET)), Catalogue::reserve_reload)?;
        let camera = self.camera.clone();
        let size = self.size;
        let elevation = self.city_elevation.clone();
        let events = self.events.clone();
        let spawn = std::thread::Builder::new().name("WWO city catalogue".into()).spawn(move || {
            let result = Catalogue::reload(root, revision, &camera, size, elevation, capacity);
            let _ = events.send_event(HostEvent::CityCatalogue(result));
        });
        if let Err(error) = spawn {
            if let Some(catalogue) = &mut self.city_models { catalogue.resume(); }
            return Err(error);
        }
        self.city_reloading = true;
        Ok(())
    }

    pub(super) fn world_view_changed(&mut self, had_session:bool, loaded:bool, now:Instant) {
        let connected=self.state.session.is_some();
        // Ordinary ticks use the day and administration revision as the palette key.
        if loaded || had_session!=connected {
            self.cancel_panel_move();
            if !connected { self.state.restore_opening_administration(&self.world); }
            self.hud.day_closing=false;
            self.hud.floating=Default::default();
            self.hud.affairs=Default::default();
            self.published_desk=None;
            self.logistics=Default::default();
            self.traffic_motion=Default::default();
            self.glyph_interval=None;
            self.glyph_pacing=Default::default();
            self.traffic_publication=None;
            self.sky_motion=Default::default();
            self.published_map=None;
            self.presented_palaces.clear();
            self.logistics_ui=Default::default();
            self.last_palette=None;
            self.thematic=Default::default();
            self.resources.invalidate();
            self.country_click=None;
            self.hits.clear();
            self.shown_markers.clear();
            self.market_focus_serial=0;
            // Detach the old receiver together with its panel. A retired
            // WorldReady only wakes the loop and carries no report to publish.
            self.population_debug = None;
            self.dashboard_cache = Default::default();
            self.district_hover = Default::default();
        }
        if self.config.managed&&(had_session!=connected||loaded){
            self.battle_pointer_release |= self.battle_view.is_some();
            self.battle_view = None;
            // The just-built opening scene already references the resident rails.
            // Loads and world replacement still use their own transport network.
            if had_session || !connected || !matches!(self.lobby_page, lobby::Page::Selection | lobby::Page::Prologue) {
                self.transport_scene = None;
            }
            self.select_transport(None);
            self.military_pick=None;
            self.pending_military_pick=None;
            self.military_notice=None;
            self.selected_army=None;
            self.pending_army=None;
            self.published_cell=None;
            self.staff_map=Default::default();
            self.published_map=None;
            self.military_edges=Default::default();
            // Reset the published topology on replacement; never inherit it
            // from a different campaign. A worker read does not enter this path.
            self.published_military_grid_topology = self.written_world()
                .map_or(super::GridTopology::Legacy, |world| world.military_grid_topology());
            if let Some(catalogue)=&mut self.city_models { catalogue.idle_plans(); }
            self.battle_terrain = None;
            if let Some(renderer) = &mut self.renderer { renderer.clear_battle(); }
            if connected {
                self.opening_nav.departure_cloud = None;
                self.opening_nav.arrival_cloud = (!self.hud.reduce_opening_motion).then_some(now);
            }
            self.prologue = None;
            self.hud=Hud{fullscreen:self.hud.fullscreen,volume:self.hud.volume,english:self.hud.english,reduce_opening_motion:self.hud.reduce_opening_motion,map_style_theme:self.hud.map_style_theme,..Hud::default()};
            self.selected=None;self.details=false;self.country=None;
            self.search=None;self.history.clear();self.focus=None;self.velocity=[0.;2];
            self.mode=Mode::Political;
            self.wheel_zoom=None;
            self.camera.reset(self.size);
            self.camera.local_models=self.landmarks.is_some();
            if let Some(point)=self.state.session.as_ref().and_then(|s| <[f64;2]>::try_from(s.coordinates.as_slice()).ok()) {
                #[cfg(windows)]
                if self.config.native.is_some() {
                    // Start the session in the local north-up frame at the same location and scale.
                    self.camera.focus_at(point,1400.,[0.;2],self.size);
                }
                #[cfg(not(windows))]
                let _=point;
            }
            self.lobby_page=lobby::Page::Home;self.lobby_request=false;
            self.country_directory=lobby::Directory::default();
            self.departure_requested=false;
        }
        if let Some(lobby)=&self.state.lobby{
            self.seen_lobby_busy|=lobby.busy;
            if self.lobby_request&&!lobby.busy&&(self.seen_lobby_busy||!lobby.status.is_empty()){self.lobby_request=false;}
        }
        if let Some(s)=&self.state.session{
            if self.hud.waiting_slot {
                if !s.slot_open {self.hud.waiting_slot=false;self.hud.menu=HudMenu::None;}
                else if !s.slot_error.is_empty() {self.hud.waiting_slot=false;}
            }
            if !s.departure.is_empty(){self.hud.menu=HudMenu::Departure;}
            else if self.hud.menu==HudMenu::Departure{self.hud.menu=HudMenu::None;}
        }
        if self.hud.page==HudPage::Market {
            // Discard old quote actions but keep the visible window blocking
            // map input until the replacement controls have been painted.
            self.hits.retain(|hit|matches!(hit.action,Action::Floating(_)));
            if let Some(target)=self.state.session.as_ref().and_then(|s|s.market.as_ref()).and_then(|market|market.focus) {
                self.apply_market_focus(target);
            }
        }
        if self.selected.is_some_and(|o|!self.available(o)){self.selected=None;self.details=false;self.country=None;}
    }

    // Event delivery can wake the loop many times per presentation.
    // Advance observer gestures once per drawable frame.
    fn advance_movement(&mut self) {
        // A deferred presentation still owns its movement step.
        if self.trial.drag_frame {return;}
        self.trial.drag_frame=self.trial.movement.is_some();
        if let Some((from,to,steps,mut i,wheel))=self.trial.movement.take() {
            let lerp=|t:f64|[from[0]+(to[0]-from[0])*t,from[1]+(to[1]-from[1])*t];
            let a=lerp(f64::from(i)/f64::from(steps));let b=lerp(f64::from(i+1)/f64::from(steps));self.rotate(a,b,false);
            if wheel!=0. {self.zoom(b,wheel/f64::from(steps));}
            if let Some(prefix)=&self.trial.drag_capture {
                let png=prefix.with_extension(format!("{:03}.png",i+1));
                self.trial.captures.push_back(super::observe::ObservationCapture {
                    id:format!("drag-{}",i+1), png, terrain_samples:false, live:false,
                });
            }
            i+=1;if i<steps{self.trial.movement=Some((from,to,steps,i,wheel));}
        }
    }

    // Advance only once per acquired frame. A slow draw or an inactive
    // window must not spend the rest of the flight on the next poll.
    fn advance_focus(&mut self, now:Instant) {
        if let Some(mut focus)=self.focus.take() {
            focus.elapsed += now.saturating_duration_since(focus.start).min(Duration::from_millis(18));
            focus.start = now;
            let progress=(focus.elapsed.as_secs_f64()/0.85).min(1.);
            let t=if progress<0.5 {4.*progress.powi(3)} else {1.-4.*(1.-progress).powi(3)};
            let level=self.camera.level;
            let screen_offset = self.camera.screen_offset_x;
            self.camera=focus.camera.clone();
            self.camera.level=level;
            self.camera.screen_offset_x = screen_offset;
            self.camera.focus_toward(focus.target,t,focus.mpp);
            self.dirty=true;
            if progress<1. {self.focus=Some(focus);}
        }
    }

    #[cfg(windows)]
    fn publish_returned_traffic(&mut self) {
        let Some(world)=self.config.native.as_ref().and_then(native_start::NativeSession::active_world)
            else {return;};
        let Some(session)=self.state.session.as_ref() else {return;};
        let stamp=world.clock().snapshot();
        if u64::try_from(stamp.total_minutes)!=Ok(session.total_minutes) {return;}
        // Publish the authoritative upper bound, never an animation sample.
        // Motion is still committed only when its draw reaches the screen.
        self.traffic_publication=Some(stamp);
        if self.battle_view.is_some() || self.meeting_active() || self.in_lobby() || self.loading()
            || self.hud.menu.modal() || self.planning_transport() || !self.published_scope_matches(false)
            || self.logistics_ui.debug!=session.observer {return;}
        let economic=self.mode==Mode::Economic && !self.hud.market_map && self.thematic.atlas.selected.is_none();
        let political=self.mode==Mode::Political && self.camera.mpp<crate::cold_scene::consignments::POLITICAL_MAX;
        if !economic && !political {return;}
        let Some(map)=self.published_map.as_mut().filter(|map|map.cargo_date.is_some()) else {return;};
        if economic {self.logistics_ui.sync_viewer(world);}
        let good=if economic {self.logistics_ui.good.as_deref()} else {None};
        if self.logistics.update(world,session.observer,good,self.state.administration_revision) && economic {
            self.logistics_ui.invalidate_detail();
            self.last_palette=None;
        }
        map.cargo=self.logistics.publish_cargo(world);
        map.cargo_date=map.cargo.then_some(self.state.date);
        if let Some(scene)=self.transport_scene.as_mut().filter(|_|political) {
            map.vehicle_models.clear();
            map.vehicles=Default::default();
            scene.clear_vehicle_hits();
        }
    }

    pub(super) fn poll(&mut self,event_loop:&ActiveEventLoop,now:Instant) {
        if self.exit_requested {event_loop.exit();return;}
        if self.opening_nav.arrival_cloud.is_some_and(|start|
            now.saturating_duration_since(start).as_secs_f32() >= lobby::CLOUD_ARRIVE_TIME) {
            self.opening_nav.arrival_cloud = None;
            self.dirty = true;
        }
        if self.country_click.as_ref().is_some_and(|click|now>=click.deadline) {
            let click=self.country_click.take().unwrap();
            self.open_country(click.polity);
        }
        self.dirty |= self.focus.is_some();
        if self.trial.timing&&self.trial.times.len()>=36_000 {self.trial.timing=false;}
        if self.window.is_none() { self.advance_movement(); }
        if self.is_panel(self.cursor) {self.stop_map_drag();}
        if self.drag.is_none() && self.velocity[0].hypot(self.velocity[1])>9. {
            let dt=now.duration_since(self.moved_at).as_secs_f64().min(0.035);
            let center=self.size.map(|x|f64::from(x)/2.);
            let end=[center[0]+self.velocity[0]*dt,center[1]+self.velocity[1]*dt];
            self.rotate(center,end,false);
            self.velocity=self.velocity.map(|v|v*(-dt*7.8).exp());self.moved_at=now;
        }
        if self.animate&&now>=self.next_date {
            self.next_date=now+Duration::from_millis(85);self.set_date(self.state.date.offset(1));
        }
        if now.duration_since(self.last_input_check)>=Duration::from_millis(120) {
            self.last_input_check=now;
            if let Some(path)=&self.config.world {
                let exited=self.config.managed&&path.with_file_name("bridge-exited").exists();
                let version=if exited {None} else {fs::metadata(path).and_then(|m|m.modified()).ok()};
                if exited {
                    if self.departure_requested{event_loop.exit();return;}
                    let had_session=self.state.session.is_some();
                    self.state.session=None;self.state.lobby=None;self.lobby_page=lobby::Page::Home;
                    if had_session { self.world_view_changed(true,false,now); }
                    self.feedback="R68 兼容进程已退出。".into();self.dirty=true;
                } else if version.is_some()&&version!=self.version {
                    let had_session=self.state.session.is_some();
                    match self.state.input(path,&self.world){
                        Ok(())=>{
                            self.version=version;self.feedback.clear();
                            // Compatibility snapshots can replace legacy economic values
                            // within one day without carrying an administrative revision.
                            self.last_palette=None;
                            self.world_view_changed(had_session,false,now);
                        }
                        Err(e)=>self.feedback=format!("World snapshot: {e}"),
                    }
                    self.dirty=true;
                }
            }
            if self.lobby_request&&!self.opening_pending()&&now.duration_since(self.bridge_wait)>Duration::from_secs(90){
                self.lobby_request=false;self.feedback="正在等待 R68，检查兼容进程日志。".into();self.dirty=true;
            }
            self.observe(event_loop);
        }
        #[cfg(windows)]
        if let Some(job)=&self.opening_job {
            // Build the world during the flight. A fast worker cannot cut the
            // outgoing zoom short, and a slow one stays under the same cloud.
            if job.progress_changed() { self.dirty = true; }
            if !job.ready() || self.opening_nav.departure_cloud.is_some_and(|start|
                now.saturating_duration_since(start).as_secs_f32() < lobby::CLOUD_DEPART_TIME) {return;}
            let job=self.opening_job.take().unwrap();
            let native=self.config.native.as_mut().expect("native opening");
            let had_session=self.state.session.is_some();
            let revision=native.revision;
            let result=native.complete_opening(job,&mut self.state);
            native.clear_view_dirty();
            let loaded=native.revision!=revision;
            self.lobby_request=false;
            self.hud.waiting_slot=false;
            if let Some(lobby)=&mut self.state.lobby { lobby.bind_map_areas(&self.world); }
            match result {
                Ok(scene) => {
                    self.world_view_changed(had_session,loaded,Instant::now());
                    if let (Some(scene), Some(renderer)) = (scene, self.renderer.as_mut()) {
                        self.transport_scene = Some(scene.install(renderer));
                    }
                }
                Err(error)=>{
                    self.opening_nav.departure_cloud = None;
                    self.feedback=error.to_string();
                }
            }
            self.sync_diagnostics();
            self.dirty=true;
        }
        #[cfg(windows)]
        if let Some(native)=&mut self.config.native {
            let need_full_view = self.hud.page != HudPage::Map
                || self.hud.messages
                || matches!(self.hud.menu, HudMenu::Save | HudMenu::Load | HudMenu::Overwrite(_));
            if need_full_view {
                if let Err(error) = native.sync_dirty_view(&mut self.state) {
                    let _ = native.update_view(&mut self.state);
                    native.clear_view_dirty();
                    self.feedback = format!("视图同步失败：{error}");
                    self.dirty = true;
                }
            }
            let camera_busy = self.drag.as_ref().is_some_and(|d| d.moved)
                || self.focus.is_some()
                || self.velocity[0].hypot(self.velocity[1]) > 9.
                || self.last_camera_input.is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(120));
            let defer_tick = if camera_busy {
                let deferred_since = *self.sim_deferred_since.get_or_insert(now);
                now.saturating_duration_since(deferred_since) < Duration::from_millis(180)
            } else {
                false
            };
            if !defer_tick { self.sim_deferred_since=None; }
            // Input and GPU events can arrive much faster than the game
            // clock. Skip assembling tick inputs when tick would be a no-op.
            // A gesture may defer a new step, never the only wake that returns
            // an owned world. A late wake from a retired session is harmless.
            let needs_tick = if native.settling_day() {
                native.worker_finished()
            } else {
                !defer_tick && (native.tick_deadline().is_some_and(|at|now>=at)
                    || self.battle_view.is_some() || native.exit || self.hud.menu==HudMenu::Departure)
            };
            if needs_tick {
                let had_session=self.state.session.is_some();
                let was_saving=self.state.session.as_ref().is_some_and(|s| s.saving);
                let previous_date = self.state.date;
                let profile=self.trial.timing && self.trial.profile_frames;
                let tick_start=profile.then(Instant::now);
                let (same_battle, can_command, before) = native.active_world().map_or_else(|| {
                    (false, false, native.published_battle.as_ref().and_then(|frame| frame.battle.selected_ammunition()))
                }, |world| {
                    let same = world.land_battle_record().is_some_and(|record|
                        self.battle_view.as_ref().is_some_and(|view| view.battle_id == record.id));
                    (same, same && world.player_commands_land_battle(), world.land_battle().and_then(|battle| battle.selected_ammunition()))
                });
                if native.active_world().is_some() {
                    if let Some(view) = &mut self.battle_view { view.set_commandable(can_command); }
                }
                let controls = self.battle_view.as_ref().filter(|_| same_battle).map_or_else(Default::default, |view| view.controls());
                let terrain = self.battle_terrain.as_ref().filter(|_| same_battle).cloned();
                let wait = wwo_map_lab::runtime_perf::span("sim_wait");
                let panels = native_start::TickPanels {
                    full: need_full_view,
                    thematic: self.thematic.needs_snapshot(self.mode).then_some(&mut self.thematic),
                    logistics: (self.mode == Mode::Economic && !self.hud.market_map)
                        .then_some((&mut self.logistics, &mut self.logistics_ui)),
                    palette: Some(&mut self.last_palette),
                };
                let advanced=native.tick(now,terrain,controls,&mut self.state,panels);
                // Only a day boundary owns the indicator. Ordinary clock steps
                // and the subsequent dashboard read use the same worker.
                let closing = native.closing_market_day();
                if self.hud.day_closing != closing {
                    self.hud.day_closing = closing;
                    self.dirty = true;
                }
                drop(wait);
                if let Some(start)=tick_start { self.trial.tick_time+=start.elapsed(); }
                let result=advanced.and_then(|changed| {
                    if changed {
                        if let (Some(view), Some((_, terrain)), Some(world)) = (
                            &mut self.battle_view, &self.battle_terrain, native.active_world(),
                        ) {
                            if let Some(record) = world.land_battle_record().filter(|record| record.id == view.battle_id) {
                                view.set_commandable(world.player_commands_land_battle());
                                view.after_step(&record.battle, terrain, before);
                            }
                        }
                        let view_start=profile.then(Instant::now);
                        let _view = wwo_map_lab::runtime_perf::span("update_after_tick");
                        native.update_after_tick(&mut self.state, need_full_view)?;
                        // A dated shift or personal order can settle overnight.
                        // Show its fresh ledger state without yesterday's receipt.
                        if previous_date != self.state.date {
                            use formal_ui::gameplay::Drawer;
                            let desk = &mut self.hud.desk;
                            if matches!(desk.drawer, Drawer::Council | Drawer::Actions | Drawer::Finance) {
                                desk.message.clear();
                            }
                            if desk.drawer == Drawer::Finance {
                                if let Some(world) = native.active_world() {
                                    desk.operations.refresh_open_record(world);
                                }
                            }
                        }
                        if let Some(start)=view_start { self.trial.session_view_time+=start.elapsed(); }
                    }
                    Ok(changed)
                });
                self.exit_requested |= native.exit;
                let published = matches!(result, Ok(true));
                match result {
                    Ok(changed)=>self.dirty|=changed,
                    Err(error)=>{
                        let _=native.update_view(&mut self.state);
                        native.clear_view_dirty();
                        self.feedback=clock_failure(&error);self.dirty=true;
                        if let Some(panel) = &mut self.population_debug {
                            panel.read_failed(self.feedback.clone());
                        }
                    }
                }
                if had_session && self.state.session.is_none()
                    || was_saving && self.state.session.as_ref().is_some_and(|s| !s.saving) {
                    self.world_view_changed(true, false, now);
                }
                if published {
                    self.publish_returned_traffic();
                    if let Some(view) = &mut self.battle_view {
                        let pending = std::mem::take(&mut view.pending);
                        for command in pending { self.battle_command(command); }
                    }
                }
            }
        }
        self.resolve_army_selection();
        self.resolve_military_pick();
        wwo_map_lab::runtime_perf::clock(self.state.session.as_ref()
            .map(|s| (s.total_minutes, if s.paused { 0 } else { s.speed })));
        if self.battle_view.as_ref().is_some_and(|view|
            self.written_world().map_or(!self.native_session_active(), |world|
                world.land_battle_record().is_none_or(|record| record.id != view.battle_id))) {
            self.leave_battle_view();
        }
        if self.battle_view.is_none() { self.refresh_population_debug(); }
    }
}

impl ApplicationHandler<HostEvent> for Host {
    fn new_events(&mut self,_:&ActiveEventLoop,cause:winit::event::StartCause) {
        use winit::event::StartCause;
        crate::map_timing::sample(|now| {
            let (name,start,deadline)=match cause {
                StartCause::ResumeTimeReached{start,requested_resume}=>("deadline",start,Some(requested_resume)),
                StartCause::WaitCancelled{start,requested_resume}=>("event",start,requested_resume),
                StartCause::Poll=>("poll",now,None), StartCause::Init=>("init",now,None),
            };
            crate::map_timing::Event::Wake{cause:name,waited_ms:crate::map_timing::delta_ms(now,start),
                requested_ms:deadline.map(|end|crate::map_timing::delta_ms(end,start))}
        });
    }
    fn resumed(&mut self,event_loop:&ActiveEventLoop) {
        if self.renderer.is_some(){return;}
        #[cfg(windows)]
        let previous = crate::desktop_start::foreground_window();
        let result=(|| -> Result<_,Box<dyn std::error::Error>>{
            let window=if self.config.offscreen() {None} else {
                let mut attributes=Window::default_attributes().with_title(crate::build_identity::window_title())
                    .with_visible(false)
                    .with_inner_size(PhysicalSize::new(VIEW_SIZE[0],VIEW_SIZE[1])).with_min_inner_size(LogicalSize::new(800.,480.));
                // winit 0.30.12 forces activation via synthetic Alt input if
                // fullscreen is set at creation, even on a hidden Win32 window.
                #[cfg(windows)]
                {
                    use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
                    let icon = winit::window::Icon::from_resource(101, None).ok();
                    attributes=attributes.with_active(false)
                        .with_window_icon(icon.clone()).with_taskbar_icon(icon);
                }
                #[cfg(not(windows))]
                { attributes=attributes.with_fullscreen((self.hud.fullscreen&&!self.config.background).then_some(winit::window::Fullscreen::Borderless(None))); }
                if self.config.background {attributes=attributes.with_active(false).with_position(winit::dpi::PhysicalPosition::new(10000,10000));}
                Some(Arc::new(event_loop.create_window(attributes)?))
            };
            if let Some(window)=&window {self.size=window.inner_size().into();}
            self.camera=Camera::new(self.size);
            self.camera.local_models=self.landmarks.is_some();
            let decode_start=Instant::now();
            let mut layouts=Vec::new();
            if self.state.timeline.is_some() {
                let file=File::open(self.config.root.join("land-layout.rgba.z"))?;
                flate2::read::ZlibDecoder::new(file).take(524289).read_to_end(&mut layouts)?;
                if layouts.len()!=524288{return Err(io::Error::other("invalid simulation layout").into());}
            }
            let blank = || Raster { size: [1, 1], pixels: vec![0; 4] };
            let mut menu_themes=self.menu_themes.clone();
            let painting=self.config.managed.then(||menu_themes.start(&self.config.root)).flatten();
            let selected_theme=painting.is_some();
            let opening_asset = |data: &[u8]| {
                if self.config.managed { decode_rgba(data) } else { Ok(blank()) }
            };
            // The atlases are independent. Preserve the original error order.
            let root=&self.config.root;
            let map_root=&self.map_root;
            let packed=self.map_signature.is_some();
            let ((hud_art,hud_type),(flags,atlas))=rayon::join(
                ||rayon::join(||font(&root.join("hud-art.png")),||hud_type_atlas(&root.join("hud-type.png"))),
                ||rayon::join(|| {
                    if packed {
                        PoliticalVisuals::decode_atlas(map_release::open_art(map_root,"political-flags-hd.png")?)
                    } else {
                        let hd=map_root.join("political-flags-hd.png");
                        let path=if hd.is_file(){hd}else{map_root.join("political-flags.png")};
                        PoliticalVisuals::read_atlas(&path)
                    }
                }, ||font(&root.join("type.png"))),
            );
            let hud=[hud_art?,hud_type?,painting.unwrap_or_else(blank),
                opening_asset(include_bytes!("../../../../data/character/prologue/parchment.png"))?,
                opening_asset(include_bytes!("../../../../data/character/prologue/cloud.png"))?];

            let art=|name| {
                if packed {decode_rgba(map_release::open_art(map_root,name)?)}
                else {font(&map_root.join(name))}
            };
            let mut flags=flags?;
            self.visuals.install_flag_cells(&mut flags)?;
            self.visuals.read_flag_inks(&flags);
            let ocean_path = self.config.root.join("materials/ocean_surface.png");
            let fallback_ocean = || Raster { size: [1, 1], pixels: vec![71, 128, 128, 186] };
            let ocean_raster = if ocean_path.is_file() {
                font(&ocean_path).unwrap_or_else(|_| fallback_ocean())
            } else {
                fallback_ocean()
            };
            let globe_art=[art("galactic-chart.png")?,ocean_raster];
            let atlas=atlas?;
            let detail=if self.natural.is_some() && self.config.terrain_close_sample.is_none()
                && matches!(self.config.terrain_selection,terrain::LayerSelection::Auto) {
                let (default_dir,_)=self.config.terrain_root();
                let default=default_dir.join(terrain_detail::FILE_NAME);
                let path=self.config.terrain_detail.as_deref().unwrap_or(&default);
                match terrain_detail::Catalogue::open(path) {
                    Ok(catalogue)=>Some(catalogue),
                    Err(error)=>{
                        self.report_diagnostic(Diagnostic::warning("TERRAIN_DETAIL_CATALOGUE_LOAD_FAILED", "terrain_detail", "renderer.init",
                            "近景地形目录不可用；保留较低精度的地形。", error).with_path(path));
                        None
                    }
                }
            }else{None};
            #[cfg(windows)]
            let opening_models=self.landmarks.as_ref().filter(|_|self.config.native.is_some());
            #[cfg(not(windows))]
            let opening_models=None;
            if self.config.observe.is_some() {
                eprintln!("Startup host={:.2} ms art decode={:.2} ms",
                    decode_start.duration_since(self.started).as_secs_f64()*1000.,ms(decode_start));
            }
            let renderer=if let Some(window)=&window {
                pollster::block_on(Renderer::new(window.clone(),atlas,flags,hud,globe_art,&layouts,self.world.fixed_admin_slots(),self.natural.take(),detail,self.events.clone(),self.config.observe.is_some(),&self.config.root,opening_models))?
            } else {
                let sample=self.config.terrain_close_sample.as_deref().map(render::CloseSample::read).transpose()?;
                pollster::block_on(Renderer::new_offscreen(self.size,atlas,flags,hud,globe_art,&layouts,self.world.fixed_admin_slots(),self.natural.take(),sample,detail,self.events.clone(),self.config.audit_output.is_some(),&self.config.root,opening_models))?
            };
            let (pixels, texture) = self.base_pixels.take().ok_or("world overview already uploaded")?;
            #[cfg(windows)]
            if self.config.native.is_some() && !self.config.background {
                let exe=std::env::current_exe()?.display().to_string();
                let country_fonts = crate::ui::country_labels::fonts::selection_log();
                crate::desktop_start::write_runtime_log(&format!(
                    "EXE: {exe}\nData: {}\nMap: {}\n{country_fonts}\n{}",self.config.root.display(),
                    self.map_root.display(),self.resource_warnings.join("\n")
                ));
            }
            let base=renderer.upload_overview(&self.world.tiles[0],pixels,texture);
            Ok((window,renderer,base,selected_theme.then_some(menu_themes)))
        })();
        match result {
            Ok((window,renderer,base,menu_themes))=>{
                self.window=window;self.renderer=Some(renderer);self.base=Some(base);
                if let Some(themes)=menu_themes {self.menu_themes=themes;self.save_preferences();}
                diagnostics::set_stage("runtime.event_loop");
                #[cfg(all(windows, feature = "visual-audit"))]
                if let Some(output) = self.config.audit_output.clone() {
                    if let Err(error) = self.run_visual_audit(&output) {
                        self.set_fatal("runtime.visual_audit", &error);
                    }
                    event_loop.exit();
                    return;
                }
                if self.config.terrain_review {
                    self.dirty=false;
                } else if self.window.is_some() {
                    if let Err(error) = self.draw() {
                        #[cfg(windows)]
                        crate::desktop_start::close_splash_if_open();
                        self.set_fatal("render.initial", &error);
                        event_loop.exit();
                        return;
                    }
                }
                if let Some(window) = &self.window {
                    #[cfg(windows)]
                    if self.config.background { window.set_visible(true); }
                    else { crate::desktop_start::show_main_window(window, previous); }
                    #[cfg(not(windows))]
                    window.set_visible(true);
                }
                #[cfg(windows)]
                crate::desktop_start::close_splash_if_open();
            }
            Err(e)=>{
                #[cfg(windows)]
                crate::desktop_start::close_splash_if_open();
                self.set_fatal("window.renderer.init",e.as_ref());
                event_loop.exit();
            }
        }
    }
    fn user_event(&mut self,event_loop:&ActiveEventLoop,event:HostEvent) {
        let event=match event {
            // Consume the packet in poll, before refreshing the dashboard and
            // computing deadlines. The notification itself requests no frame.
            #[cfg(windows)]
            HostEvent::WorldReady => return,
            HostEvent::FrameReady(result,elapsed)=>{
                if let Some(renderer)=&mut self.renderer {
                    if let Err(error)=renderer.frame_ready(result,elapsed) {
                        self.set_fatal("render.acquire",&error);
                        event_loop.exit();
                    } else if !renderer.frame_available() {
                        // Lost, outdated and timed-out surfaces can fail immediately.
                        // Retry on a timer instead of chaining acquire events.
                        self.surface_retry_at=Instant::now()+AMBIENT_FRAME;
                        self.dirty=true;
                    }
                }
                return;
            }
            HostEvent::Map(mut event)=>{
                let mut frames = self.flag_frames.begin_survey(&event.pieces);
                let tile = &self.world.tiles[event.id];
                let city = (tile.city && self.renderer.as_ref().is_some_and(|r| r.compress_city(tile)))
                    .then(|| (tile.size, tile.city_levels()));
                if frames.is_some() || city.is_some() {
                    let proxy = self.events.clone();
                    rayon::spawn(move || {
                        if let Some(ref mut frames) = frames {
                            frames.extend(std::mem::take(&mut event.pieces));
                            frames.refresh();
                        }
                        if let (Some((size, levels)), Ok(pixels)) = (city, &mut event.result) {
                            render::encode_city_blocks(pixels, size, levels);
                        }
                        let _ = proxy.send_event(HostEvent::SurveyReady(event, frames));
                    });
                    return;
                }
                event
            }
            HostEvent::SurveyReady(event, frames)=>{
                // Even a tile that has scrolled away can introduce piece IDs
                // needed by the next map read. Only discard unwanted pixels.
                if let Some(frames) = frames { self.flag_frames.finish_survey(frames); }
                event
            }
            HostEvent::Model(revision,key,mesh,worker_memory)=>{
                drop(worker_memory);
                if let Some(renderer)=&mut self.renderer {
                    if let Err(error)=renderer.model_ready(revision,key,mesh) {
                        let source=if key.is_transport() {"交通 GLB"}else{"R68 GLB"};
                        self.feedback=format!("{source} · {error}");
                    }
                    self.dirty=true;
                }
                return;
            }
            HostEvent::CityTile(revision,index,result)=>{
                if let Some(catalogue)=&mut self.city_models {
                    if let Err(error)=catalogue.ready(revision,index,result) {
                        if self.resource_warnings.len()<24 { self.resource_warnings.push(error.to_string()); }
                    }
                    self.dirty=true;
                }
                return;
            }
            HostEvent::CityPlan(revision,index,result)=>{
                if let Some(catalogue)=&mut self.city_models {
                    if let Err(error)=catalogue.plan_ready(revision,index,result) {
                        if self.resource_warnings.len()<24 { self.resource_warnings.push(error.to_string()); }
                    }
                    self.dirty=true;
                }
                return;
            }
            HostEvent::CityPlanGeometry(revision,mesh_revision,result)=>{
                if let Some(catalogue)=&mut self.city_models {
                    if let Err(error)=catalogue.plan_geometry_ready(revision,mesh_revision,result) {
                        if self.resource_warnings.len()<24 { self.resource_warnings.push(error.to_string()); }
                    }
                    self.dirty=true;
                }
                return;
            }
            HostEvent::CityCatalogue(result)=>{
                self.city_reloading=false;
                let status=match result {
                    Ok(mut catalogue)=>{
                        catalogue.measure_loads(self.trial.city_memory.as_ref().map(|(_, loads)| Arc::clone(loads)));
                        self.city_models=Some(catalogue);
                        "已热加载 · 城市分片".into()
                    }
                    Err(error)=>{
                        if let Some(catalogue)=&mut self.city_models { catalogue.resume(); }
                        self.resource_warnings.push(format!("Reload · 城市分片 · {error}"));
                        #[cfg(windows)] crate::desktop_start::write_runtime_log(&self.resource_warnings.join("\n"));
                        format!("城市分片热加载失败 · {error} · F10")
                    }
                };
                self.screenshot_status=Some((Instant::now(),status));
                self.dirty=true;
                return;
            }
            HostEvent::TerrainRegional(ticket,sample,result)=>{
                let key=ticket.key;
                crate::map_timing::decode("regional",key,sample,result.is_ok());
                if let Some(renderer)=&mut self.renderer {
                    if let Err(error)=renderer.terrain_regional_ready(ticket,result) {
                        let terrain::Key(z,x,y)=key;
                        if self.resource_warnings.len()<24 {
                            self.resource_warnings.push(format!("Regional landscape {z}/{x}/{y} · {error}"));
                        }
                    }
                    self.dirty=true;
                }
                return;
            }
            HostEvent::Terrain(event)=>{
                crate::map_timing::decode("qpk",event.key,event.sample,event.result.is_ok());
                if let Some(renderer)=&mut self.renderer {
                    if self.trial.timing {
                        if let Ok(tile)=&event.result {
                            let terrain::Key(z,x,y)=event.key;
                            self.trial.loads.push((format!("terrain/{z}/{x}/{y}"),ms(event.requested)));
                            self.trial.terrain_decodes.push(tile.decode_time.as_secs_f64()*1000.);
                            if self.trial.profile_frames {self.trial.load_frames.push(self.trial.frames.len());}
                        }
                    }
                    if let Err(error)=renderer.terrain_ready(event) {
                        self.set_fatal("terrain.stream.upload",&error);event_loop.exit();return;
                    }
                    self.dirty=true;
                }
                return;
            }
            HostEvent::TerrainDetail(index,result)=>{
                if let Some(renderer)=&mut self.renderer {
                    if let Err(diagnostic)=renderer.close_terrain_ready(index,result) {
                        self.report_diagnostic(diagnostic);
                    }
                    self.dirty=true;
                }
                return;
            }
            HostEvent::Rivers(result)=>{
                if let Some(renderer)=&mut self.renderer {
                    if let Err(diagnostic)=renderer.rivers_ready(result) {
                        self.report_diagnostic(diagnostic);
                    }
                    self.dirty=true;
                }
                return;
            }
        };
        self.flag_frames.extend(event.pieces);
        match event.result {
            Ok(pixels) if self.candidate.contains(&event.id) => {
                // The reader slot stays reserved until the page is ready or no longer wanted.
                let near=self.picking_only();
                self.renderer.as_mut().unwrap().queue_regional_upload(event.id, event.requested,
                    self.world.tiles[event.id].clone(), pixels, event.texture, near);
                self.dirty = true;
                return;
            }
            Ok(_) => {}
            Err(e) if self.map_signature.is_some() && !self.world.tiles[event.id].city_ink_only=>{
                let error=Diagnostic::error("MAP_TILE_LOAD_FAILED", "map", "runtime.load", "正式地图分片不可用，无法继续显示地图。", e)
                    .with_path(&self.map_root.join(&self.world.tiles[event.id].path))
                    .with_record(format!("tiles[{}]",event.id)).into_io();
                self.set_fatal("map.stream.load",&error);
                event_loop.exit();
            }
            Err(e)=>{
                self.failed.insert(event.id);
                if self.world.tiles[event.id].city_ink_only {
                    self.resource_warnings.push(format!("City ground {} · {e}",self.world.tiles[event.id].path));
                } else {
                    self.feedback=format!("Source tile unavailable: {e}");
                }
            }
        }
        self.reader.inflight = None;
        self.dirty=true;
    }
    fn window_event(&mut self,event_loop:&ActiveEventLoop,_:WindowId,event:WindowEvent) {
        let _event = wwo_map_lab::runtime_perf::span(match &event {
            WindowEvent::RedrawRequested => "frame",
            WindowEvent::CloseRequested => "window_close",
            WindowEvent::MouseInput { .. } => "mouse_input",
            WindowEvent::KeyboardInput { .. } => "key_input",
            _ => "window_event",
        });
        if matches!(event,WindowEvent::CursorMoved{..}|WindowEvent::MouseInput{..}|
            WindowEvent::MouseWheel{..}|WindowEvent::KeyboardInput{..}|WindowEvent::Touch(_)) {
            self.last_activity=Instant::now();
        }
        match event {
            WindowEvent::CloseRequested=>{
                // Discard a read-only candidate before asking how to leave
                // the original session. A detached result cannot be installed.
                #[cfg(windows)]
                if self.opening_job.take().is_some() {
                    self.lobby_request=false;
                    self.hud.waiting_slot=false;
                }
                #[cfg(windows)]
                if let Some(native) = &self.config.native { native.request_close(); }
                if self.battle_view.is_some() { self.battle_command(battle_view::Command::Back); }
                if self.config.managed&&self.state.session.is_some(){self.hud_action(HudCommand::Departure("system:quit"));self.dirty=true;}
                else{event_loop.exit();}
            }
            WindowEvent::Occluded(hidden)=>{
                if hidden {self.cancel_panel_move();}
                self.surface_hidden=hidden;
                self.dirty=true;
                if !hidden { self.surface_retry_at=Instant::now(); }
            }
            WindowEvent::Resized(s)=>{
                self.cancel_panel_move();
                self.surface_hidden=s.width==0 || s.height==0;
                if self.surface_hidden {
                    return;
                }
                self.surface_retry_at=Instant::now();
                if let Some(renderer)=&mut self.renderer {
                    if let Err(error)=renderer.resize(s.into()) {
                        self.set_fatal("window.renderer.resize",&error);event_loop.exit();return;
                    }
                }
                if self.in_lobby() && self.lobby_page == lobby::Page::Selection && self.camera.level == Level::World {
                    let previous = lobby::globe_mpp(self.size);
                    let resized = lobby::globe_mpp(s.into());
                    self.camera.set_scale(self.camera.mpp*resized/previous);
                }
                self.size=s.into();self.camera.constrain_region(self.size);
                self.point_dashboard();
                self.dirty=true;
            }
            WindowEvent::RedrawRequested if self.renderer.is_some()=>{
                // An OS paint can arrive independently of our request. Keep
                // acquisition and pacing in about_to_wait for every scene.
                if self.surface_suspended() || self.last_frame_start.elapsed() < ACTIVE_FRAME
                    || !self.renderer.as_ref().is_some_and(Renderer::frame_available) {
                    self.dirty=true;
                    return;
                }
                self.last_frame_start=Instant::now();
                self.advance_focus(self.last_frame_start);
                self.advance_movement();
                self.advance_wheel_zoom();
                let result=if self.meeting_active() {self.draw_meeting()} else {
                    if let Some(m)=self.meeting_mut(){m.cancel();}
                    self.draw()
                };
                if let Err(e)=result {self.set_fatal("render.frame",&e);event_loop.exit();}
                if self.council_typing() {
                    if let Some(window) = &self.window {
                        let [x,y] = self.hud.desk.council.ime_position.get();
                        window.set_ime_cursor_area(winit::dpi::PhysicalPosition::new(x as i32, y as i32),
                            PhysicalSize::new(2u32, 24u32));
                    }
                }
                // A world update can open a decision or change the active view mid-drag.
                if let Some(kind)=self.hud.floating.captured() {
                    let visible=self.hits.iter().any(|h|matches!(h.action,Action::Floating(k) if k==kind));
                    if !visible || self.meeting_active() || self.battle_view.is_some() || self.loading() {
                        self.cancel_panel_move();
                    }
                }
            }
            WindowEvent::CursorLeft{..} if self.meeting_active()=>{
                self.meeting_mut().unwrap().cancel(); self.dirty=true;
            }
            WindowEvent::CursorLeft{..} if self.battle_view.is_some()=>{
                if let Some(view) = &mut self.battle_view { view.clear_controls(); }
                self.cursor = [-1.; 2];
                self.dirty=true;
            }
            WindowEvent::CursorLeft{..} if self.population_debug.is_some()=>{
                if let Some(panel) = &mut self.population_debug { panel.point_at(self.size, [-1.; 2]); }
                self.cursor = [-1.; 2];
                self.dirty = true;
            }
            WindowEvent::CursorLeft{..} if self.drag.is_none() && (self.military_grid_active()
                || matches!(self.mode, Mode::Political | Mode::Economic) && !self.in_lobby())=>{
                self.cursor=[-1.;2];self.dirty=true;
            }
            WindowEvent::CursorMoved{position,..}=>{
                let next:[f64;2]=position.into();
                if next==self.cursor && self.drag.is_none() && !self.meeting_active()
                    && self.battle_view.is_none() && self.hud.clock_drag.is_none()
                    && !self.hud.volume_drag && self.opening_nav.drawer_drag.is_none()
                    && self.country_directory.drag.is_none() {return;}
                self.cursor=next;
                self.trial.pointer_moves+=1;
                if self.hud.floating.motion(self.size,next) {self.dirty=true;return;}
                self.point_dashboard();
                if self.meeting_active() {
                    let at=wwo_map_lab::negotiation_balance::meeting::logical(self.size,next);
                    self.meeting_mut().unwrap().motion(at); self.dirty=true; return;
                }
                if let (Some(view), Some((_,terrain))) = (&mut self.battle_view, &self.battle_terrain) {
                    view.aim(next, self.size, terrain);
                    self.dirty=true;
                    return;
                }
                if self.opening_nav.drawer_drag.is_some() {
                    if let Some(layout) = self.opening_layout() {
                        self.opening_nav.slide_drawer(&layout, next[1]);
                    }
                    self.dirty = true;
                    return;
                }
                if self.country_directory.drag.is_some(){
                    self.country_directory.slide(self.size,next[1]);self.dirty=true;return;
                }
                if self.hud.volume_drag {self.slide_volume();return;}
                if self.hud.clock_drag.is_some() {
                    if self.hud.clock_origin.is_none_or(|p|(p[0]-next[0]).hypot(p[1]-next[1])>=4.) {
                        self.hud.clock_drag=Some(formal_ui::clock_angle(next,self.size[0]));
                    }
                    self.dirty=true;return;
                }
                if self.is_panel(next) {self.stop_map_drag();self.dirty=true;return;}
                if let Some(mut d)=self.drag.take(){
                    if (next[0]-d.origin[0]).hypot(next[1]-d.origin[1])>3. {d.moved=true;self.country_click=None;}
                    if d.moved {
                        let now=Instant::now();let dt=now.duration_since(d.last).as_secs_f64().max(0.005);
                        if !d.bearing {
                            self.velocity=std::array::from_fn(|i|(0.55*self.velocity[i]+0.45*(next[i]-d.at[i])/dt).clamp(-2400.,2400.));
                        }
                        self.last_camera_input=Some(now);
                        self.rotate(d.at,next,d.bearing);d.at=next;d.last=now;
                    }
                    self.drag=Some(d);
                }
                self.dirty=true;
            }
            WindowEvent::MouseInput{state,button,..} if matches!(button,MouseButton::Left|MouseButton::Right)=>{
                if self.hud.floating.moving() {
                    if button==MouseButton::Left && state==ElementState::Released {
                        self.hud.floating.release(); self.hud.floating.pressed=None;
                        self.panel_pointer_press=false; self.map_pointer_release=false; self.dirty=true;
                    }
                    return;
                }
                if button == MouseButton::Left {
                    if state == ElementState::Pressed {
                        self.hud.floating.pressed=None;
                        self.battle_pointer_release=false;self.map_pointer_release=false;self.panel_pointer_press=false;
                    } else {
                        let pressed=self.hud.floating.pressed.take();
                        let blocked=std::mem::take(&mut self.battle_pointer_release) | std::mem::take(&mut self.map_pointer_release);
                        let from_panel=std::mem::take(&mut self.panel_pointer_press);
                        if blocked || from_panel && !self.is_panel(self.cursor) {return;}
                        // A release over another window must never activate that window's controls.
                        if (from_panel || pressed.is_some()) && pressed!=self.floating_at(self.cursor).map(|hit|hit.0) {
                            return;
                        }
                    }
                }
                if self.meeting_active() {
                    use wwo_map_lab::negotiation_balance::meeting::{logical,Action};
                    use formal_ui::gameplay::Control;
                    if button==MouseButton::Left {
                        let size = self.size;
                        let at=logical(size,self.cursor);
                        let m=self.meeting_mut().unwrap();
                        if state==ElementState::Pressed {m.press(size, at);} else {
                            match m.release(size, at) {
                                Ok(Some(Action::Back))=>self.gameplay_action(Control::Dismiss),
                                Ok(Some(Action::Submit))=>self.gameplay_action(Control::Submit),
                                Ok(None)=>self.hud.desk.message.clear(),
                                Err(_)=>self.hud.desk.message="条件正在移盘，请稍候".into(),
                            }
                        }
                    }
                    self.dirty=true; return;
                }
                if self.loading() { return; }
                if self.opening_transition_active() {
                    if button == MouseButton::Left && state == ElementState::Released {
                        self.click(self.cursor);
                    }
                    return;
                }
                if let (Some(view), Some((_,terrain))) = (&mut self.battle_view, &self.battle_terrain) {
                    let down = state == ElementState::Pressed;
                    self.dirty=true;
                    if button == MouseButton::Left {
                        if let Some(command) = view.left_button(down, self.cursor, self.size, terrain) {
                            self.battle_command(command);
                        }
                    } else if down {
                        if let Some(command) = view.order(self.cursor, self.size, terrain) {
                            self.battle_command(command);
                        }
                    }
                    return;
                }
                if state==ElementState::Pressed {
                    if button==MouseButton::Left && self.begin_panel_move() {return;}
                    if self.population_debug.is_some() {
                        self.focus = None;
                        self.velocity = [0.; 2];
                        let over_ui = self.is_panel(self.cursor);
                        self.panel_pointer_press = button == MouseButton::Left && over_ui;
                        if button == MouseButton::Left {
                            if let Some(panel) = &mut self.population_debug {
                                panel.ui_press = over_ui.then_some(self.cursor);
                            }
                        }
                        self.drag = (!over_ui).then(|| Drag {
                            at: self.cursor, origin: self.cursor, last: Instant::now(),
                            bearing: button == MouseButton::Right, moved: false,
                        });
                        return;
                    }
                    if self.lobby_page != lobby::Page::Cloud { self.focus = None; }
                    self.opening_nav.last_input = Instant::now();
                    self.velocity=[0.;2];
                    if button == MouseButton::Left && self.in_lobby() && self.lobby_page == lobby::Page::Selection
                        && self.opening_nav.stage == lobby::SelectionStage::Profile && self.opening_nav.drawer && !self.loading()
                        && self.opening_layout().is_some_and(|layout| self.opening_nav.grab_drawer(&layout, self.cursor))
                    {
                        self.drag = None;
                        self.dirty = true;
                        return;
                    }
                    if button==MouseButton::Left&&self.in_lobby()&&self.lobby_page==lobby::Page::Selection
                        &&self.opening_nav.stage == lobby::SelectionStage::Directory
                        &&!self.loading()&&self.country_directory.grab(self.size,self.cursor)
                    {self.drag=None;self.dirty=true;return;}
                    if button==MouseButton::Left&&self.volume_slider().is_some_and(|[x,y,w,h]|{
                        self.cursor[0]>=x&&self.cursor[0]<=x+w&&self.cursor[1]>=y&&self.cursor[1]<=y+h
                    }) {self.hud.volume_drag=true;self.slide_volume();return;}
                    if button==MouseButton::Left&&self.hud.menu==HudMenu::None&&self.hud_clock_hit(){
                        self.hud.clock_origin=Some(self.cursor);
                        self.hud.clock_drag=Some(self.hud.mechanical.angle.unwrap_or(formal_ui::clock_angle(self.cursor,self.size[0])));
                        self.dirty=true;return;
                    }
                    let clock_surface=self.hud_clock_hit();
                    self.panel_pointer_press=button==MouseButton::Left&&self.is_panel(self.cursor);
                    self.drag=(!clock_surface&&!self.is_panel(self.cursor)).then(||Drag{
                        at:self.cursor,origin:self.cursor,last:Instant::now(),bearing:button==MouseButton::Right,moved:false});
                } else if self.population_debug.is_some() {
                    let drag = self.drag.take();
                    if drag.as_ref().is_some_and(|drag| drag.moved) {
                        self.moved_at = Instant::now();
                        self.velocity = [0.; 2];
                    } else if button == MouseButton::Left {
                        let press = self.population_debug.as_mut().and_then(|panel| panel.ui_press.take());
                        let ui_click = press.is_some_and(|[x,y]| (x-self.cursor[0]).hypot(y-self.cursor[1]) <= 3.);
                        if drag.is_some() || ui_click && self.is_panel(self.cursor) {
                            self.click(self.cursor);
                        }
                    } else if drag.is_some() {
                        self.population_polity_at(self.cursor);
                    }
                } else if button == MouseButton::Left && self.opening_nav.drawer_drag.take().is_some() {
                    self.dirty = true;
                } else if button==MouseButton::Left&&self.country_directory.drag.take().is_some() {
                    self.dirty=true;
                } else if button==MouseButton::Left&&self.hud.volume_drag {
                    self.slide_volume();self.hud.volume_drag=false;
                } else if button==MouseButton::Left&&self.hud.clock_drag.is_some() {
                    if self.hud.clock_origin.take().is_some_and(|p|(p[0]-self.cursor[0]).hypot(p[1]-self.cursor[1])<4.) {self.hud.clock_drag=None;}
                    if self.hud.menu==HudMenu::None {
                        let angle=formal_ui::clock_angle(self.cursor,self.size[0]);
                        self.action(Action::Hud(HudCommand::Clock(formal_ui::CLOCK_SPEEDS[formal_ui::clock_at(angle)])));
                    }
                } else if let Some(d)=self.drag.take() {
                    self.moved_at=Instant::now();
                    if d.last.elapsed()>Duration::from_millis(140)||!d.moved {self.velocity=[0.;2];}
                    if !d.moved&&!d.bearing{self.click(self.cursor);}
                } else if button==MouseButton::Left && !self.hud_clock_hit() {self.click(self.cursor);}
            }
            WindowEvent::MouseWheel{delta,..}=>{
                let steps=match delta {MouseScrollDelta::LineDelta(_,y)=>f64::from(y),MouseScrollDelta::PixelDelta(p)=>p.y/96.};
                self.dispatch_wheel(self.cursor,steps);
            }
            WindowEvent::ModifiersChanged(mods) => self.modifiers = mods.state(),
            WindowEvent::Ime(winit::event::Ime::Preedit(text, _)) if self.council_typing() => {
                self.hud.desk.council.preedit = text;
                self.published_desk = None;
                self.dirty = true;
            }
            WindowEvent::Ime(winit::event::Ime::Disabled) if self.hud.desk.council.searching => {
                self.hud.desk.council.preedit.clear();
                self.published_desk = None;
                self.dirty = true;
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text)) if self.council_typing() => {
                self.hud.desk.council.type_query(&text);
                self.council_query_changed();
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text)) if self.search.is_some()
                && self.keyboard_window()==Some(ui::floating::Kind::Search)=>self.type_map_search(&text),
            WindowEvent::Ime(winit::event::Ime::Commit(text)) if self.hud.market_search.is_some()
                && self.keyboard_window()==Some(self.hud.page_kind(self.state.session.as_ref()))=>self.type_market_search(&text),
            WindowEvent::Ime(winit::event::Ime::Commit(text)) if self.hud.transport_directory.is_some()
                && self.keyboard_window()==Some(ui::floating::Kind::Page(HudPage::Travel))=>self.type_transport_search(&text),
            WindowEvent::Ime(winit::event::Ime::Preedit(text, _)) if self.country_typing() => {
                self.country_directory.composing = !text.is_empty();
            }
            WindowEvent::Ime(winit::event::Ime::Disabled) if self.country_directory.composing => {
                self.country_directory.composing = false;
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text)) if self.country_typing() => {
                self.country_directory.composing = false;
                self.type_country_search(&text);
            }
            WindowEvent::KeyboardInput { is_synthetic: true, .. } if self.country_typing() => {}
            WindowEvent::KeyboardInput {event, is_synthetic:true, ..}
                if event.logical_key==Key::Named(NamedKey::Escape) => {}
            WindowEvent::KeyboardInput {event, ..} if self.battle_view.is_some() => {
                self.dirty=true;
                if matches!(event.logical_key, Key::Named(NamedKey::F5 | NamedKey::F10 | NamedKey::F12)) {
                    if event.state == ElementState::Pressed && !event.repeat { self.key(event.logical_key); }
                } else if let (Some(view), Some((_,terrain))) = (&mut self.battle_view, &self.battle_terrain) {
                    if let Some(command) = view.key(event.logical_key, event.state, event.repeat, terrain) {
                        self.battle_command(command);
                    }
                }
            }
            WindowEvent::KeyboardInput { event, is_synthetic, .. } if self.council_typing() => {
                if !is_synthetic && event.state == ElementState::Pressed
                    && (!event.repeat || !self.modifiers.control_key()) {
                    self.key(event.logical_key);
                }
            }
            WindowEvent::KeyboardInput{event,..} if event.state==ElementState::Pressed && !event.repeat=>self.key(event.logical_key),
            WindowEvent::Focused(true)=>{
                #[cfg(windows)]
                self.apply_window_mode();
                self.dirty=true;
            }
            WindowEvent::Focused(false)=>{
                self.modifiers = Default::default();
                self.country_directory.composing = false;
                self.hud.desk.council.preedit.clear();
                if let Some(m)=self.meeting_mut(){m.cancel();self.dirty=true;}
                if let Some(view) = &mut self.battle_view {view.clear_controls();}
                self.drag=None;self.country_click=None;self.hud.volume_drag=false;self.dirty|=self.hud.clock_drag.take().is_some();
                self.cancel_panel_move();
                self.dirty|=self.country_directory.drag.take().is_some();
                self.dirty |= self.opening_nav.drawer_drag.take().is_some();self.velocity=[0.;2];}
            _=>(),
        }
    }
    fn about_to_wait(&mut self,event_loop:&ActiveEventLoop) {
        let _poll = wwo_map_lab::runtime_perf::span("about_to_wait");
        let now=Instant::now();self.poll(event_loop,now);
        if self.exit_requested {event_loop.exit();return;}
        if let Some(catalogue)=&mut self.city_models { catalogue.maintain(now); }
        let gpu_uploading = self.renderer.as_mut().is_some_and(|renderer| {
            let city = renderer.maintain_city_gpu(now);
            city || renderer.regional_upload_active()
        });
        if let Some(renderer) = &self.renderer {
            self.trial.record_idle_city_memory(now,&self.camera,self.city_models.as_ref(),renderer);
        }
        let suspended=self.surface_suspended();
        if suspended {
            // An acquisition may finish after minimization.
            if let Some(renderer)=&mut self.renderer { renderer.discard_frame(); }
            self.dirty=true;
        } else {
            self.animate_opening(now);
            self.dirty |= self.hud.compass.advance(now);
            self.dirty |= self.wheel_zoom.is_some();
        }
        if self.hud.menu!=HudMenu::None {self.hud.clock_drag=None;}
        if let Some(s)=self.state.session.as_ref() {
            let moving=self.hud.mechanical.moving();
            self.hud.mechanical.update(now,formal_ui::clock_index(Some(s)),s.clock_ack,self.hud.clock_drag,if s.paused{0}else{s.speed});
            self.dirty |= moving && !self.hud.mechanical.moving() && !self.hud.mechanical.hidden;
        }
        if self.screenshot_status.as_ref().is_some_and(|(at,_)|at.elapsed()>=Duration::from_secs(7)){
            self.screenshot_status=None;self.dirty=true;
            if let Some(window)=&self.window{window.set_title(&crate::build_identity::window_title());}
        }

        // Timer work and painting are independent. A settled pause without
        // pending work has no deadline: input and worker events wake winit.
        let mut wake=self.country_click.as_ref().map(|click|click.deadline);
        let mut schedule=|at:Instant| {
            wake=Some(wake.map_or(at,|current|current.min(at)));
        };
        if let Some((at,_))=&self.screenshot_status { schedule(*at+Duration::from_secs(7)); }
        if self.animate { schedule(self.next_date); }
        if self.config.world.is_some() || self.config.observe.is_some() || self.config.offscreen()
            || self.lobby_request || self.loading() || self.trial.timing {
            schedule(self.last_input_check+Duration::from_millis(120));
        }
        #[cfg(windows)]
        let world_busy = self.config.native.as_ref().is_some_and(|native| {
            if let Some(tick) = native.tick_deadline().filter(|_| self.opening_job.is_none()) {
                // Camera input also wakes the loop. Don't poll a deferred step.
                let resume = self.sim_deferred_since.map(|at| at + Duration::from_millis(180));
                schedule(if tick <= now { resume.unwrap_or(tick) } else { tick });
            }
            native.settling_day()
        });
        #[cfg(not(windows))]
        let world_busy = false;

        let battle=self.battle_view.is_some();
        let meeting=self.meeting_active();
        let map=!battle && !meeting;
        let capture=self.screenshot.is_some() || !self.trial.captures.is_empty();
        let timing=!world_busy && self.trial.timing && !self.trial.passive_timing;
        let running=self.state.session.as_ref().is_some_and(|s| !s.paused);
        let focus=self.window.as_ref().is_none_or(|window|window.has_focus());
        let opening=map && self.in_lobby() && focus && !suspended && !self.hud.reduce_opening_motion;
        let profile=opening && self.lobby_page==lobby::Page::Selection
            && self.opening_nav.stage==lobby::SelectionStage::Profile && self.opening_choice().is_some()
            && (self.opening_nav.previous_country.is_some_and(|(_,at)|at.elapsed()<Duration::from_millis(350))
                || now.saturating_duration_since(self.opening_nav.last_input)<Duration::from_secs(2));
        let clock=map && self.state.session.is_some() && !self.hud.mechanical.hidden
            && !self.loading() && !self.hud.menu.modal();
        let clock_moving=clock && self.hud.clock_drag.is_none() && self.hud.mechanical.moving();
        let fading=map && !suspended && self.map_detail_active() && !self.loading()
            && (self.renderer.as_ref().is_some_and(Renderer::terrain_fading)
                || (self.mode==Mode::Political && !self.in_lobby() && self.flag_frames.borders_pending())
                || self.cached.values().any(|p|now.saturating_duration_since(p.ready)<Duration::from_millis(180)));
        let uploading=map && gpu_uploading;
        if map {
            // Eviction alone does not invalidate any visible tile.
            self.cached.retain(|id,p|now.saturating_duration_since(p.used)<=CACHE_TTL || self.candidate.contains(id));
            if let Some(expiry)=self.cached.iter().filter(|(id,_)|!self.candidate.contains(id))
                .map(|(_,p)|p.used+CACHE_TTL+Duration::from_millis(5)).min() {
                schedule(expiry);
            }
        }
        if !suspended {
            if let Some(deadline)=self.selection_globe_idle_deadline().filter(|&d|now<d) {
                schedule(deadline);
            }
            if opening && (profile || self.selection_globe_rotating(now)) {
                schedule(now+IDLE_FRAME);
            }
            let transition=map && focus && self.opening_transition_active();
            let meeting_motion=meeting && self.meeting_mut().is_some_and(|m|m.animated());
            // Native clock and water follow published simulation steps. While
            // the worker owns the world, input and actual completions still
            // invalidate the view, but cached terrain does not drive a timer.
            let counter_motion=map && focus && !world_busy && self.staff_map.counter_motion_pending() && self.staff_visible();
            let active=transition || clock_moving || meeting_motion || counter_motion
                || (!world_busy && (fading || uploading || (battle && running)));
            let ambient=!self.native_session_active() && clock && running && focus && !self.config.background;
            // Finish only the already published step while the worker runs.
            let traffic=map && focus && running && !self.config.background
                && !self.hud.menu.modal() && !self.loading() && self.traffic_motion.pending();
            let sky=map && focus && running && !self.config.background
                && self.hud.page==HudPage::Map && self.hud.menu==HudMenu::None && !self.hud.market_map
                && !self.hud.desk.modal.get() && !self.loading() && self.sky_motion.pending();
            let mut glyph_due=false;
            let periodic=if active {Some(self.last_frame_start+ACTIVE_FRAME)}
                else if traffic || sky {
                    let cost=self.last_present.saturating_duration_since(self.last_frame_start);
                    // Never delay a faster sky draw for a slow cargo glyph.
                    // Keep the original resident cadence and avoid queuing
                    // back-to-back wide projections on slower devices.
                    let traffic_delay=self.glyph_interval.map_or(IDLE_FRAME,|d|
                        d.max(IDLE_FRAME).max(cost+cost/4).min(Duration::from_millis(125)));
                    let sky_delay=self.sky_interval.max(cost*2).min(Duration::from_millis(200));
                    glyph_due=traffic && self.glyph_interval.is_some() && (!sky || traffic_delay<sky_delay);
                    let delay=if !traffic {sky_delay} else if sky {traffic_delay.min(sky_delay)} else {traffic_delay};
                    Some(self.last_frame_start+delay)
                }
                else if ambient {Some(self.last_frame_start+AMBIENT_FRAME)} else {None};
            let changed=self.dirty || capture || self.trial.movement.is_some()
                || periodic.is_some_and(|due|now>=due);
            if let Some(window)=&self.window {
                if changed { self.last_activity=now; }
                if !changed && !active && !self.trial.timing && map
                    && self.state.session.as_ref().is_some_and(|s|s.paused) {
                    if let Some(renderer)=self.renderer.as_mut().filter(|r|r.has_map_targets() && !r.frame_pending() && !r.frame_available()) {
                        let release=self.last_activity+Duration::from_millis(900);
                        if now>=release { renderer.release_map_targets(); } else { schedule(release); }
                    }
                }
                if let Some(renderer)=self.renderer.as_mut().filter(|r|!r.frame_pending()) {
                    if changed || timing || renderer.frame_available() {
                        let idle=now.saturating_duration_since(self.last_activity)>=Duration::from_millis(500);
                        let interval=if idle && timing {IDLE_FRAME} else {ACTIVE_FRAME};
                        let due=(self.last_frame_start+interval).max(self.surface_retry_at);
                        if now<due {
                            schedule(due);
                        } else {
                            match renderer.request_frame() {
                                // FrameReady wakes the loop. No timer is needed for the acquire.
                                Ok(false)=>self.glyph_pacing.requested=glyph_due && !self.dirty
                                    && !timing && !capture && self.trial.movement.is_none(),
                                Ok(true)=>{
                                    window.request_redraw();
                                    // Some platforms deliver the paint after AboutToWait.
                                    // Re-evaluate transitions and cache expiry after that draw.
                                    schedule(now+ACTIVE_FRAME);
                                }
                                Err(error)=>{
                                    self.set_fatal("render.acquire",&error);
                                    event_loop.exit();
                                    return;
                                }
                            }
                        }
                    } else if let Some(due)=periodic {
                        schedule(due);
                    }
                }
            } else if self.config.offscreen() && self.renderer.is_some() {
                let pending=changed || timing || active;
                if pending {
                    let due=self.last_frame_start+IDLE_FRAME;
                    if now>=due || capture {
                        self.last_frame_start=now;
                        self.advance_focus(now);
                        self.advance_wheel_zoom();
                        let result=if meeting {self.draw_meeting()} else {self.draw()};
                        if let Err(error)=result {self.set_fatal("render.offscreen",&error);event_loop.exit();}
                    }
                    schedule(self.last_frame_start+IDLE_FRAME);
                }
            }
        }
        event_loop.set_control_flow(match wake {
            Some(deadline)=>ControlFlow::WaitUntil(deadline.max(Instant::now()+Duration::from_millis(1))),
            None=>ControlFlow::Wait,
        });
    }
}
