use super::Host;
use crate::formal_ui::{
    self,
    gameplay::{self, Control, Drawer},
    Menu, Page,
};

/// One private directory avoids sharing or overwriting other capture requests.
struct MapReadback(std::path::PathBuf);
impl MapReadback {
    fn new() -> std::io::Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "wwo-meeting-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        }
    }
}
impl Drop for MapReadback {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0.join("map.png"));
        let _ = std::fs::remove_dir(&self.0);
    }
}

impl Host {
    pub(super) fn meeting_active(&self) -> bool {
        self.hud
            .desk
            .proposal
            .as_ref()
            .is_some_and(|(_, a)| a.meeting.is_some())
            && !self.loading()
            && !self.in_lobby()
            && self.battle_view.is_none()
            && self.gameplay_visible()
            && !self.gameplay_modal()
    }

    pub(super) fn meeting_mut(
        &mut self,
    ) -> Option<&mut wwo_map_lab::negotiation_balance::meeting::Meeting> {
        self.hud.desk.proposal.as_mut()?.1.meeting.as_deref_mut()
    }

    /// A separate scene on the game's own swap chain, like the native battle view.
    pub(super) fn draw_meeting(&mut self) -> std::io::Result<()> {
        use std::time::Instant;
        let now = Instant::now();
        let date = self.state.date.to_string();
        let player = self.player_polity();
        let mut view = crate::render::View::new(&self.camera, self.size);
        view.settings = [
            self.state.date.season_day(),
            self.mode.index() as f32,
            u8::from(crate::world::World::active_politics(&date)) as f32,
            u8::from(self.theme) as f32,
        ];
        view.administration[0] = u32::from(self.fixed_administrative_view());
        view.map_style[0] = player.map_or(0., |i| (i + 1) as f32);
        let renderer = self.renderer.as_mut().unwrap();
        view.map_style[1] = renderer.terrain_max_level() as f32;
        view.map_style[2] = renderer.terrain_view_level() as f32;
        view.natural_lod = renderer.terrain_viewport_mix();
        view.set_terrain_exact(renderer.terrain_exact());
        let pages: Vec<_> = self
            .visible
            .iter()
            .filter_map(|&id| {
                let tile = &self.world.tiles[id];
                let page = &self.cached.get(&id)?.page;
                let scissor = self.index.scissor(id, &self.camera, self.size)?;
                Some((page, tile, scissor, tile.weight(self.camera.mpp)))
            })
            .collect();
        let (order, assessment) = self.hud.desk.proposal.as_mut().unwrap();
        let meeting = assessment.meeting.as_deref_mut().unwrap();
        if !meeting
            .backdrop
            .as_ref()
            .is_some_and(|map| map.viewport == self.size)
        {
            // The public map renderer exposes readback as a PNG. Acquire it once on
            // entry/resize, and discard the private scratch file before painting.
            let captured = (|| -> std::io::Result<_> {
                let scratch = MapReadback::new()?;
                let path = scratch.0.join("map.png");
                let empty = std::array::from_fn(|_| {
                    (crate::overlay::Mesh::default(), crate::ui::Ink::Solid)
                });
                let value = renderer.render(
                    &view,
                    self.base.as_ref().unwrap(),
                    &pages,
                    &empty,
                    &[],
                    None,
                    self.started.elapsed().as_secs_f32(),
                    true,
                    Some(&path),
                    &[],
                    None,
                    None,
                    (&self.camera, false, now),
                    None,
                    None,
                )?;
                if let Some(result) = value {
                    result?;
                    let raster = super::decode_rgba(std::fs::File::open(path)?)?;
                    Ok(Some(crate::bargaining_balance_ui::frost(raster)))
                } else {
                    Ok(None)
                }
            })();
            match captured {
                Ok(Some(map)) => meeting.backdrop = Some(map),
                Ok(None) => {
                    self.dirty = true;
                    return Ok(());
                }
                Err(error) => {
                    eprintln!("Negotiation map readback: {error}");
                    meeting.backdrop = Some(wwo_map_lab::negotiation_balance::meeting::Frost {
                        viewport: self.size,
                        grid: [0; 2],
                        colors: Vec::new(),
                    });
                }
            }
        }
        meeting.advance(
            now.saturating_duration_since(self.last_present)
                .as_secs_f64(),
        );
        let flags = meeting.people.each_ref().map(|person| person.polity_index.and_then(|i| {
            let record = self.visuals.record(i);
            record.active(&date).then_some(record.flag)
        }));
        let choices = meeting.choices();
        let accepted = assessment.accepts_choices(order, choices);
        let missing_land = order.missing_cession(choices);
        let message = if missing_land && self.hud.desk.message.is_empty() {
            self.skin
                .choose("割地条件须放入左盘", "Offer the territory on the left pan")
        } else {
            &self.hud.desk.message
        };
        let layers = crate::bargaining_balance_ui::meeting_layers(
            self.size,
            &self.skin,
            assessment.meeting.as_ref().unwrap(),
            flags,
            accepted,
            message,
            self.hud.english,
        );
        let capture = self
            .screenshot
            .as_deref()
            .or_else(|| self.trial.captures.front().map(|r| r.png.as_path()));
        let result = renderer.render(
            &view,
            self.base.as_ref().unwrap(),
            &pages,
            &layers,
            &[],
            None,
            self.started.elapsed().as_secs_f32(),
            true,
            capture,
            &[],
            None,
            None,
            (&self.camera, false, now),
            None,
            None,
        )?;
        self.last_present = now;
        self.dirty = result.is_none();
        self.hits.clear();
        if let Some(result) = result {
            if let Some(path) = self.screenshot.take() {
                let status = match result {
                    Ok(()) => format!("F12  Saved: {}", path.display()),
                    Err(e) => format!("F12  Screenshot failed: {e}"),
                };
                if let Some(window) = &self.window {
                    window.set_title(&format!(
                        "{} | {status}",
                        crate::build_identity::window_title()
                    ));
                }
                self.screenshot_status = Some((now, status));
            } else if let Some(req) = self.trial.captures.pop_front() {
                let (id, extra) = req.response(result, || serde_json::json!({}));
                self.write_observation(&id, extra)?;
            }
        }
        Ok(())
    }

    pub(super) fn gameplay_visible(&self) -> bool {
        self.written_world().is_some() && self.hud.page == Page::Map && self.hud.menu == Menu::None
            && !self.hud.messages && self.country.is_none() && self.search.is_none() && !self.details
            && !self.hud.market_map && self.transport_detail.is_none() && self.population_debug.is_none()
    }
    pub(super) fn gameplay_modal(&self) -> bool {
        self.written_world().is_some_and(|w| self.hud.desk.pending(w).is_some()
            || gameplay::news::modal_id(&self.hud.desk.news,w).is_some())
    }
    pub(super) fn map_keyboard_available(&self) -> bool {
        self.hud.menu==Menu::None && self.hud.page==Page::Map && self.hud.desk.drawer==Drawer::Closed
            && self.country.is_none() && self.search.is_none() && !self.details && !self.hud.messages
            && self.transport_detail.is_none() && !self.resources.open && !self.gameplay_modal()
    }

    pub(super) fn clear_main_panels(&mut self) {
        if self.hud.page==Page::Market {self.market_command("close",0);}
        if self.hud.page==Page::Relations {self.emit(crate::state::Request::Relations{verb:"close",id:""});}
        self.hud.page=Page::Map;
        self.hud.desk.open(Drawer::Closed);
        self.hud.menu=Menu::None;self.hud.messages=false;
        self.hud.market_map=false;self.hud.market_search=None;
        self.hud.transport_directory=None;self.hud.quantity=None;self.hud.market_chooser=None;
        self.country=None;self.country_click=None;self.details=false;self.search=None;
        self.transport_detail=None;self.resources.open=false;self.population_debug=None;
        self.drag=None;self.velocity=[0.;2];
    }

    /// Input-time focus order mirrors painting. Escape removes one visible layer.
    pub(super) fn dismiss_ui_focus(&mut self) -> bool {
        if self.in_lobby() || self.battle_view.is_some() { return false; }
        if self.hud.menu!=Menu::None {
            let parent=match self.hud.menu {Menu::Overwrite(_)=>Menu::Save,Menu::Settings|Menu::Save|Menu::Load=>Menu::System,_=>Menu::None};
            if matches!(self.hud.menu,Menu::Save|Menu::Load) {self.emit(crate::state::Request::CloseSlots);}
            if self.hud.menu==Menu::Departure {self.hud_action(formal_ui::Command::Departure("departure:cancel"));}
            self.hud.menu=parent;
        } else if self.search.take().is_some() {
            if let Some(window)=&self.window {window.set_ime_allowed(false);}
        } else if self.gameplay_visible() && self.gameplay_modal() {
            #[cfg(windows)]
            if let Some(w)=self.config.native.as_ref().and_then(crate::native_start::NativeSession::active_world) {
                if !gameplay::news::dismiss(&mut self.hud.desk.news,w) {
                    if let Some(i)=self.hud.desk.pending(w) {self.hud.desk.deferred.insert(i);}
                }
            }
            self.hud.desk.invalidate();
        } else if self.hud.desk.operations.dismiss() {
            self.hud.desk.invalidate();
        } else if self.hud.desk.proposal.take().is_some() {
            self.hud.desk.invalidate();
        } else if self.details { self.details=false;
        } else if self.transport_detail.take().is_some() {
            self.select_transport(None);
            self.hud.transport_detail_expanded=false;
        } else if self.hud.market_chooser.take().is_some() || self.hud.quantity.take().is_some() {
        } else if self.hud.transport_directory.take().is_some() || self.hud.market_search.take().is_some() {
            if let Some(window)=&self.window {window.set_ime_allowed(false);}
        } else if self.hud.messages {self.hud.messages=false;
        } else if self.country.take().is_some() {
        } else if self.hud.desk.drawer!=Drawer::Closed {
            self.hud.desk.open(Drawer::Closed);
        } else if self.hud.page!=Page::Map {
            self.hud_action(formal_ui::Command::Page(Page::Map));
        } else if self.resources.open {self.resources.open=false;
        } else if self.feedback_area().is_some() {
            self.feedback.clear();self.military_pick=None;
        } else if self.selected.is_some() {self.action(crate::ui::Action::Close);
        } else {return false;}
        self.drag=None;self.velocity=[0.;2];self.dirty=true;true
    }

    pub(super) fn scroll_ui_focus(&mut self, point:[f64;2], steps:f64) -> bool {
        if self.in_lobby() || self.battle_view.is_some() { return false; }
        if self.hud.menu.modal() || self.gameplay_visible() && self.gameplay_modal() {return true;}
        let delta=-(steps.signum() as isize)*crate::ui_layout::SCROLL_ROWS;
        if self.gameplay_visible() && self.hud.desk.drawer!=Drawer::Closed
            && crate::ui_layout::contains(gameplay::drawer_rect(self.size),point) {
            if self.hud.desk.drawer==Drawer::Telegraph && gameplay::news::scroll(&mut self.hud.desk,self.size,point,delta) {self.dirty=true;return true;}
            let max=self.hud.desk.row_count.get().saturating_sub(1);
            self.hud.desk.offset=self.hud.desk.offset.saturating_add_signed(delta).min(max);
            self.dirty=true;return true;
        }
        if self.details && crate::ui_layout::contains(crate::ui_layout::Layout::new(self.size).main,point) {
            self.hud.details_offset=self.hud.details_offset.saturating_add_signed(delta);
            self.dirty=true;return true;
        }
        crate::ui_layout::Layout::new(self.size).blocks_map(point)
    }

    pub(super) fn gameplay_action(&mut self, control: Control) {
        if matches!(control, Control::Open(_)) {
            if self.hud.page != Page::Map {
                self.hud_action(formal_ui::Command::Page(Page::Map));
            }
            if self.hud.menu != Menu::None {
                self.hud_action(formal_ui::Command::Menu(Menu::None));
            }
        }
        self.drag=None; self.velocity=[0.;2];
        self.hud.desk.invalidate();
        #[cfg(windows)]
        if let Err(e) = self.apply_gameplay(control) {
            self.hud.desk.message = e.to_string();
        }
        #[cfg(not(windows))]
        let _ = control;
        self.dirty = true;
    }
    #[cfg(windows)]
    fn apply_gameplay(&mut self, control: Control) -> std::io::Result<()> {
        use wwo_map_lab::formal_bootstrap::organization_diplomacy::{DiplomaticAction, TreatyKind};
        let Some(native) = self.config.native.as_mut() else {
            return Ok(());
        };
        let Some(w) = native.active_world_mut() else {
            return Ok(());
        };
        let desk = &mut self.hud.desk;
        let gov = gameplay::owner(w);
        let invalid = |s| std::io::Error::other(s);
        if matches!(control,Control::Research(_)|Control::CancelResearch|Control::War|Control::Embargo|Control::Propose(_)|Control::Cede(_)|Control::Submit)
            && w.player_organization_role(&gov) != Some(wwo_map_lab::formal_bootstrap::organization_registration::OrganizationRole::Officeholder) {
            return Err(invalid("此举须以本国政府任职人物办理"));
        }
        let mut locate=None;
        match control {
            Control::Operations(c) => gameplay::operations::apply(c,desk,w,&self.world)?,
            Control::News(c) => locate=gameplay::news::apply(c,desk,w,&self.world)?,
            Control::Open(d) => {
                self.country = None;
                self.country_click = None;
                self.details = false;
                self.hud.messages = false;
                self.transport_detail = None;
                self.resources.open=false;
                self.search=None;
                self.population_debug=None;
                self.hud.market_map=false;
                desk.open(if desk.drawer == d { Drawer::Closed } else { d });
            }
            Control::Category(i) => {
                desk.category = i;
                desk.offset = 0;
            }
            Control::Scroll(n) => desk.offset = n,
            Control::Research(i) => {
                let id = w
                    .technologies()
                    .keys()
                    .nth(i)
                    .ok_or_else(|| invalid("科技已失效"))?
                    .clone();
                w.switch_research(&gov, &id)?;
                desk.message = "研究项目已更新".into();
            }
            Control::CancelResearch => {
                w.cancel_research(&gov)?;
                desk.message = "研究项目已取消".into();
            }
            Control::Partner(i) => {
                desk.partner = Some(i);
                desk.open(Drawer::Diplomacy);
            }
            Control::Partners => {
                desk.partner = None;
                desk.open(Drawer::Diplomacy);
            }
            Control::CessionList => {
                desk.select_cession = true;
                desk.offset = 0;
            }
            Control::Propose(_) | Control::Cede(_) | Control::War | Control::Embargo => {
                let i = desk.partner.ok_or_else(|| invalid("请选择交涉政府"))?;
                let decision = match control {
                    Control::Propose(term) => term.decision(),
                    Control::Cede(id) => gameplay::Terms::Peace(Some(id)).decision(),
                    Control::War => DiplomaticAction::DeclareWar,
                    Control::Embargo => {
                        let id = format!("organization:gov_{}", self.world.polities[i].id);
                        if w.trade_restrictions(&gov, &id).is_some_and(|r| r.embargo) {
                            DiplomaticAction::Terminate {
                                treaty: TreatyKind::Embargo,
                            }
                        } else {
                            DiplomaticAction::Conclude {
                                treaty: TreatyKind::Embargo,
                                until_day: None,
                            }
                        }
                    }
                    _ => unreachable!(),
                };
                let order = gameplay::order(w, &self.world, i, decision)
                    .ok_or_else(|| invalid("无法向该政府提交决定"))?;
                if matches!(control, Control::War | Control::Embargo) {
                    w.apply_diplomatic_order(order)?;
                    desk.message = "外交决定已生效".into();
                } else {
                    let assessment = w.assess_proposal(&order)?;
                    desk.begin_meeting(w, &self.world, &self.skin, order, assessment, self.hud.reduce_opening_motion)?;
                    self.drag=None;
                    self.velocity=[0.;2];
                    self.country_click=None;
                    self.last_present=std::time::Instant::now();
                    desk.select_cession = false;
                    desk.offset = 0;
                    desk.message.clear();
                }
            }
            Control::Dismiss => {
                desk.proposal = None;
            }
            Control::Submit => {
                let (order, assessment) = desk.proposal.as_ref().ok_or_else(|| invalid("提案已关闭"))?;
                let meeting=assessment.meeting.as_deref().ok_or_else(||invalid("谈判尚未开始"))?;
                let accepted=w.submit_placed_proposal(order.clone(),meeting.choices())?;
                desk.proposal=None;
                desk.message = if accepted {
                    "对方接受，协议已生效"
                } else {
                    "对方拒绝，原条约继续有效"
                }
                .into();
            }
            Control::Later(i) => {
                desk.deferred.insert(i);
                desk.message.clear();
            }
            Control::Reopen(i) => {
                if w.historical_event_log().get(i).is_some_and(|r| w.player_event(&r.event)) { desk.deferred.remove(&i); }
            }
            Control::Choose(i, j) => {
                let row = w
                    .historical_event_log()
                    .get(i)
                    .ok_or_else(|| invalid("事件已失效"))?;
                if !w.player_event(&row.event) { return Err(invalid("该事件由当地当事方决定")); }
                let id = row.event.clone();
                let opened = row.opened;
                let d = w
                    .historical_event_definition(&id)
                    .ok_or_else(|| invalid("没有事件定义"))?;
                let option = d.options.get(j).ok_or_else(|| invalid("无此选项"))?;
                w.choose_player_historical_event(&id, opened, &option.id)?;
                desk.message = format!("{} · {}", d.title, option.label);
            }
        }
        if matches!(
            control,
            Control::Choose(..)
                | Control::Submit
                | Control::War
                | Control::Embargo
                | Control::Research(_)
                | Control::CancelResearch
                | Control::Operations(_)
                | Control::News(_)
        ) {
            w.refresh_administrative_markets();
            native.update_view(&mut self.state)?;
            self.thematic.invalidate();
            self.last_palette=None;
        }
        if let Some(point)=locate {self.locate(point,self.camera.mpp.min(1500.));}
        Ok(())
    }
}
