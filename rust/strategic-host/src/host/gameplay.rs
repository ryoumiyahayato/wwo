use super::Host;
use crate::formal_ui::{
    self,
    gameplay::{self, Control, Drawer},
    Menu, Page,
};

impl Host {
    pub(super) fn gameplay_visible(&self) -> bool {
        self.written_world().is_some()
            && self.hud.menu != Menu::MapModes
            && self.search.is_none()
            && !self.hud.market_map
            && self.population_debug.is_none()
    }
    pub(super) fn gameplay_modal(&self) -> bool {
        self.hud.desk.proposal.is_some()
            || self
                .written_world()
                .is_some_and(|w| self.hud.desk.pending(w).is_some())
    }
    pub(super) fn old_clock_hit(&self) -> bool {
        !self.gameplay_visible()
            && formal_ui::clock_hit(
                self.cursor,
                self.size[0],
                self.state.session.as_ref(),
                self.hud.mechanical.angle,
            )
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
        if let Control::People(tab) = control {
            self.hud.desk.people_tab = tab;
            self.hud.desk.offset = 0;
            self.emit(super::Request::Relations {
                verb: if tab == gameplay::PeopleTab::Organizations {
                    "open"
                } else {
                    "close"
                },
                id: "",
            });
            self.dirty = true;
            return;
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
        match control {
            Control::People(_) => unreachable!(),
            Control::Open(d) => {
                self.country = None;
                self.country_click = None;
                self.details = false;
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
                    w.assess_proposal(&order)?;
                    desk.proposal = Some(order);
                    desk.select_cession = false;
                    desk.offset = 0;
                    desk.message.clear();
                }
            }
            Control::Dismiss => {
                desk.proposal = None;
            }
            Control::Submit => {
                let order = desk.proposal.clone().ok_or_else(|| invalid("提案已关闭"))?;
                let accepted = w.submit_proposal(order)?;
                desk.proposal = None;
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
                desk.deferred.remove(&i);
            }
            Control::Choose(i, j) => {
                let row = w
                    .historical_event_log()
                    .get(i)
                    .ok_or_else(|| invalid("事件已失效"))?;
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
