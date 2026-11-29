use super::Host;
use crate::formal_ui::{
    self,
    gameplay::{self, Control, Drawer},
    Menu, Page,
};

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
        let (order, assessment) = self.hud.desk.proposal.as_mut().unwrap();
        let meeting = assessment.meeting.as_deref_mut().unwrap();
        meeting.advance(
            now.saturating_duration_since(self.last_present)
                .as_secs_f64(),
        );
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
            accepted,
            message,
            self.hud.english,
        );
        let capture = self
            .screenshot
            .as_deref()
            .or_else(|| self.trial.captures.front().map(|r| r.png.as_path()));
        let renderer = self.renderer.as_mut().unwrap();
        let result = renderer.render(
            &crate::render::View::new(&self.camera, self.size),
            self.base.as_ref().unwrap(),
            &[],
            &layers,
            &[],
            None,
            self.started.elapsed().as_secs_f32(),
            false,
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
            && !self.hud.market_map && self.population_debug.is_none()
    }
    pub(super) fn gameplay_modal(&self) -> bool {
        self.written_world().is_some_and(|w| self.hud.desk.pending(w).is_some())
    }
    pub(super) fn hud_clock_hit(&self) -> bool {
        !(self.gameplay_visible() && self.gameplay_modal()) && formal_ui::clock_hit(self.cursor,self.size[0],self.state.session.as_ref(),self.hud.mechanical.angle)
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
        if matches!(control,Control::Research(_)|Control::CancelResearch|Control::War|Control::Blockade|Control::Propose(_)|Control::Cede(_)|Control::Submit)
            && w.player_organization_role(&gov) != Some(wwo_map_lab::formal_bootstrap::organization_registration::OrganizationRole::Officeholder) {
            return Err(invalid("此举须以本国政府任职人物办理"));
        }
        match control {
            Control::Open(d) => {
                self.country = None;
                self.country_click = None;
                self.details = false;
                self.hud.messages = false;
                self.transport_detail = None;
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
            Control::Propose(_) | Control::Cede(_) | Control::War | Control::Blockade => {
                let i = desk.partner.ok_or_else(|| invalid("请选择交涉政府"))?;
                let decision = match control {
                    Control::Propose(term) => term.decision(),
                    Control::Cede(id) => gameplay::Terms::Peace(Some(id)).decision(),
                    Control::War => DiplomaticAction::DeclareWar,
                    Control::Blockade => {
                        let id = format!("organization:gov_{}", self.world.polities[i].id);
                        if w.trade_restrictions(&gov, &id).is_some_and(|r| r.blockade) {
                            DiplomaticAction::Terminate {
                                treaty: TreatyKind::Blockade,
                            }
                        } else {
                            DiplomaticAction::Conclude {
                                treaty: TreatyKind::Blockade,
                                until_day: None,
                            }
                        }
                    }
                    _ => unreachable!(),
                };
                let order = gameplay::order(w, &self.world, i, decision)
                    .ok_or_else(|| invalid("无法向该政府提交决定"))?;
                if matches!(control, Control::War | Control::Blockade) {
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
                w.choose_historical_event(&id, opened, &option.id)?;
                desk.message = format!("{} · {}", d.title, option.label);
            }
        }
        if matches!(
            control,
            Control::Choose(..)
                | Control::Submit
                | Control::War
                | Control::Blockade
                | Control::Research(_)
                | Control::CancelResearch
        ) {
            w.refresh_administrative_markets();
            native.update_view(&mut self.state)?;
        }
        Ok(())
    }
}
