use super::Host;
use wwo_map_lab::formal_bootstrap::{InitialWorld, organization_diplomacy::{Conflict,DiplomaticOrder}};
use crate::formal_ui::{
    self,
    gameplay::{self, Control, Drawer},
    Menu, Page,
};

fn diplomatic_receipt(w:&InitialWorld,order:&DiplomaticOrder,accepted:bool,english:bool)->Option<String> {
    use wwo_map_lab::formal_bootstrap::organization_diplomacy::DiplomaticAction::*;
    let target=w.organization_display_name(&order.counterparty,english);
    use wwo_map_lab::formal_bootstrap::organization_diplomacy::TreatyKind;
    if matches!(&order.decision, Conclude { treaty: TreatyKind::Embargo, .. }
            | Terminate { treaty: TreatyKind::Embargo }) {
        return Some(match (w.trade_restrictions(&order.issuer, &order.counterparty).map(|r| r.embargo), english) {
            (Some(true), true) => format!("Trade embargo against {target}: in force."),
            (Some(false), true) => format!("Trade embargo against {target}: not in force."),
            (None, true) => format!("Trade embargo against {target}: status unavailable."),
            (Some(true), false) => format!("对{target}的贸易禁运已生效。"),
            (Some(false), false) => format!("目前未对{target}实施贸易禁运。"),
            (None, false) => format!("对{target}的贸易禁运：暂无可查记录。"),
        });
    }
    let action=match (&order.decision,english,accepted) {
        (DeclareWar,false,_)=>format!("已向{target}宣战。"),
        (DeclareWar,true,_)=>format!("War declared against {target}."),
        (Armistice{..},false,true)=>format!("{target}已接受停战。"),
        (Armistice{..},false,false)=>format!("{target}未接受停战。"),
        (Armistice{..},true,true)=>format!("{target} accepted the armistice."),
        (Armistice{..},true,false)=>format!("{target} did not accept the armistice."),
        (MakePeace{..}|MakePeaceWithReparations{..}|ConcludePeace{..},false,true)=>format!("{target}已接受正式和约。"),
        (MakePeace{..}|MakePeaceWithReparations{..}|ConcludePeace{..},false,false)=>format!("{target}未接受正式和约。"),
        (MakePeace{..}|MakePeaceWithReparations{..}|ConcludePeace{..},true,true)=>format!("{target} accepted the peace treaty."),
        (MakePeace{..}|MakePeaceWithReparations{..}|ConcludePeace{..},true,false)=>format!("{target} did not accept the peace treaty."),
        _=>return None,
    };
    // Read both parties back after submission, including refusals.
    let state=match (w.bilateral_relation(&order.issuer,&order.counterparty).map(|pair|pair.conflict),english) {
        (Some(Conflict::War),false)=>"双方当前处于交战状态。",
        (Some(Conflict::War),true)=>"The two parties are at war.",
        (Some(Conflict::Peace),false)=>"双方当前处于和平状态。",
        (Some(Conflict::Peace),true)=>"The two parties are at peace.",
        (Some(Conflict::Armistice{..}),false)=>"双方处于停战状态，尚未缔和。",
        (Some(Conflict::Armistice{..}),true)=>"An armistice is in effect. No peace treaty has been concluded.",
        (None,false)=>"暂无双边关系记录。",
        (None,true)=>"Current bilateral status unavailable.",
    };
    Some(format!("{action}\n{state}"))
}

impl Host {
    pub(super) fn meeting_active(&self) -> bool {
        (self.hud.desk.operations.military.is_some()
            || self.hud.desk.proposal.as_ref().is_some_and(|(_, a)| a.meeting.is_some()))
            && !self.loading()
            && !self.in_lobby()
            && self.battle_view.is_none()
            && self.gameplay_visible()
            && !self.gameplay_modal()
    }

    pub(super) fn meeting_mut(
        &mut self,
    ) -> Option<&mut wwo_map_lab::negotiation_balance::meeting::Meeting> {
        let desk = &mut self.hud.desk;
        if let Some(military) = desk.operations.military.as_mut() {
            return Some(&mut military.editor);
        }
        desk.proposal.as_mut()?.1.meeting.as_deref_mut()
    }

    /// Render the live map and modal negotiation layers into the same frame.
    pub(super) fn draw_meeting(&mut self) -> std::io::Result<()> {
        self.draw_meeting_with_capture(None).map(|_| ())
    }

    pub(super) fn draw_meeting_with_capture(&mut self, audit_png: Option<&std::path::Path>) -> std::io::Result<bool> {
        use std::time::Instant;
        let now = Instant::now();
        let date = self.state.date.to_string();
        let player = self.player_polity();
        let mut view = crate::render::View::new(&self.camera, self.size);
        view.settings = [
            self.state.date.season_day(),
            self.mode.index() as f32,
            u8::from(crate::world::World::active_politics(&date)) as f32,
            self.map_style_theme.shader_index(),
        ];
        view.set_water_phase(self.water_phase as f32);
        view.set_month(self.state.date.month_phase());
        view.administration[0] = u32::from(self.fixed_administrative_view());
        view.administration[3] = ((crate::state::LEGACY_PALETTE_BYTES
            + self.world.fixed_admin_slots() * crate::state::ADMIN_PALETTE_ROW_BYTES) / 16) as u32;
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
        let dt = now.saturating_duration_since(self.last_present).as_secs_f64();
        let desk = &mut self.hud.desk;
        let diplomatic = desk.operations.military.is_none();
        let (meeting, accepted, hint) = if let Some(military) = desk.operations.military.as_mut() {
            military.editor.advance(dt);
            let (accepted, hint) = military.status();
            (&military.editor, accepted, hint)
        } else {
            let (order, assessment) = desk.proposal.as_mut().unwrap();
            let meeting = assessment.meeting.as_deref_mut().unwrap();
            meeting.advance(dt);
            let choices = meeting.choices();
            use wwo_map_lab::formal_bootstrap::organization_diplomacy::DiplomaticAction::*;
            use wwo_map_lab::negotiation_balance::{ChipKind, Pan};
            let payment = matches!(&order.decision,
                MakePeaceWithReparations { .. } | ConcludePeace { payment: Some(_), .. });
            let left_missing = choices[ChipKind::Material.index()] != Some(Pan::Left);
            let hint = match (order.missing_cession(choices), payment && left_missing) {
                (true, true) => self.skin.choose("割地和赔款均须放入左盘", "Offer territory and reparations on the left pan"),
                (true, false) => self.skin.choose("割地条件须放入左盘", "Offer the territory on the left pan"),
                (false, true) => self.skin.choose("赔款条件须放入左盘", "Offer reparations on the left pan"),
                _ if left_missing && matches!(&order.decision, GrantPortTerms { .. } | PledgeCustoms { .. }) =>
                    self.skin.choose("实物条款须放入左盘", "Offer the material term on the left pan"),
                _ => "",
            };
            (assessment.meeting.as_deref().unwrap(), assessment.accepts_choices(order, choices), hint)
        };
        let message = if desk.message.is_empty() { hint } else { &desk.message };
        let layers = crate::bargaining_balance_ui::meeting_layers(
            self.size,
            &self.skin,
            meeting,
            accepted,
            message,
            self.hud.english,
            diplomatic,
            &desk.meeting_portraits,
        );
        let capture = audit_png
            .or_else(|| self.screenshot.as_deref())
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
            (&self.camera, false, false, now),
            None,
            None,
        )?;
        self.last_present = now;
        self.dirty = result.is_none();
        self.hits.clear();
        if let Some(result) = result {
            if audit_png.is_some() {
                return result.map(|_| true);
            } else if let Some(path) = self.screenshot.take() {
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
        Ok(false)
    }

    pub(super) fn gameplay_visible(&self) -> bool {
        !self.observing() && self.native_session_active() && self.hud.page == Page::Map && self.hud.menu == Menu::None
            && !self.hud.messages && self.country.is_none() && self.search.is_none() && !self.details
            && !self.hud.market_map
    }
    pub(super) fn gameplay_modal(&self) -> bool {
        !self.observing() && self.written_world().map_or_else(
            || self.native_session_active() && self.hud.desk.modal.get(), |w| self.hud.desk.pending(w).is_some())
    }
    pub(super) fn hud_clock_hit(&self) -> bool {
        self.floating_at(self.cursor).is_none()
            && !(self.gameplay_visible() && (self.gameplay_modal() || self.hud.desk.drawer != Drawer::Closed
            && crate::lobby::contains(self.hud.drawer_bounds(self.size),self.cursor)))
            && formal_ui::clock_hit(self.cursor,self.size[0],self.state.session.as_ref(),self.hud.mechanical.angle)
    }
    pub(super) fn stop_map_drag(&mut self) {
        if let Some(drag)=self.drag.take() {
            if !drag.bearing {self.map_pointer_release=true;}
            self.country_click=None;
        }
        if self.velocity!=[0.;2] {self.country_click=None;}
        self.velocity=[0.;2];
    }
    pub(super) fn dismiss_gameplay(&mut self) {
        // These are navigation changes only. No world access is needed while
        // a settlement owns the simulation or a negotiation is being closed.
        self.dirty = true;
        self.published_desk = None;
        if self.hud.desk.council.searching {
            self.hud.desk.council.end_search();
            if let Some(window) = &self.window { window.set_ime_allowed(false); }
            return;
        }
        let desk = &mut self.hud.desk;
        let nested = desk.operations.dismiss() || desk.proposal.take().is_some()
            || desk.briefings.dismiss() || desk.operations.dismiss_detail(desk.drawer)
            || std::mem::take(&mut desk.select_cession)
            || desk.drawer == Drawer::Diplomacy && desk.partner.take().is_some()
            || matches!(desk.drawer, Drawer::Region(_)) && desk.selected_region_org.take().is_some()
            || desk.drawer == Drawer::Council && desk.council.back()
            || desk.drawer == Drawer::Commerce && desk.dismiss_commerce_detail();
        if !nested { desk.open(Drawer::Closed); }
        desk.offset = 0;
        desk.message.clear();
    }
    pub(super) fn scroll_gameplay(&mut self, point:[f64;2], steps:f64)->bool {
        if !self.gameplay_visible() {return false;}
        if self.gameplay_modal() {self.stop_map_drag();return true;}
        let [x,y,w,h]=self.hud.drawer_bounds(self.size).map(f64::from);
        if self.hud.desk.drawer==Drawer::Closed || point[0]<x || point[0]>x+w || point[1]<y || point[1]>y+h {return false;}
        if self.hud.desk.drawer == Drawer::Council {
            let pad = if w < 760. { 12. } else { 20. };
            let aside = ((w - 2. * pad) * 0.274).clamp(137., 245.);
            if point[0] < x + pad + aside && point[1] >= y + 102. {
                self.hud.desk.council.browse(steps < 0.);
                self.hud.desk.offset = 0;
                self.stop_map_drag();
                self.dirty = true;
                return true;
            }
        }
        self.hud.desk.offset=self.hud.desk.offset.saturating_add_signed(-(steps.signum() as isize)*3)
            .min(self.hud.desk.row_count.get().saturating_sub(1));
        self.stop_map_drag();self.dirty=true;
        true
    }
    #[cfg(windows)]
    pub(super) fn open_commerce_lot(&mut self, id: u64) {
        if self.observing() || self.gameplay_modal()
            || self.written_world().is_none() { return; }
        if self.hud.desk.drawer != Drawer::Commerce {
            self.gameplay_action(Control::Open(Drawer::Commerce));
        }
        self.gameplay_action(Control::Commerce(gameplay::commerce::Order::Quote(id)));
    }

    pub(super) fn gameplay_action(&mut self, control: Control) {
        let was_searching = self.hud.desk.council.searching;
        self.stop_map_drag();
        if matches!(control, Control::Open(_) | Control::FocusCrisis) {
            self.select_transport(None);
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
        if self.hud.desk.drawer != Drawer::Council {
            self.hud.desk.council.end_search();
        }
        let editing = self.hud.desk.council.searching;
        if editing != was_searching {
            if let Some(window) = &self.window { window.set_ime_allowed(editing); }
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
        let desk = &mut self.hud.desk;
        // Navigation never mutates the world. Accept it even while a step owns the simulation.
        if let Control::Open(d) = control {
            if !self.state.session.as_ref().is_some_and(|session| !session.observer) { return Ok(()); }
            self.country = None;
            self.country_click = None;
            self.details = false;
            self.hud.messages = false;
            self.search = None;
            self.hud.market_map = false;
            self.transport_detail = None;
            desk.open(if desk.drawer == d { Drawer::Closed } else { d });
            return Ok(());
        }
        if native.settling_day() {
            self.feedback = self.skin.choose("正在更新资料，请稍后重试。", "Updating records. Please try again.").into();
            return Err(std::io::Error::new(std::io::ErrorKind::WouldBlock, self.feedback.clone()));
        }
        let Some(w) = native.active_world_mut() else { return Ok(()); };
        let gov = gameplay::diplomatic_issuer(w);
        let invalid = |s| std::io::Error::other(s);
        // Personal orders never pass through diplomatic credentials or treaty
        // settlement. The domain rechecks the actual player, unit and signer.
        let military_submit = matches!(control, Control::Submit)
            && desk.drawer == Drawer::Forces && desk.proposal.is_none()
            && desk.operations.military.is_some();
        if matches!(control,Control::War|Control::Embargo|Control::Propose(_)|Control::Cede(_)|Control::Submit)
            && !military_submit && !w.player_commands_government(&gov) {
            return Err(invalid("此举须由有实控的政府首长或代理人签署"));
        }
        let mut locate=None;
        match control {
            Control::Commerce(order) => {
                if desk.drawer != Drawer::Commerce { return Ok(()); }
                if let gameplay::commerce::Order::Reroute(id) = order {
                    self.start_logistics_reroute(id);
                    return Ok(());
                }
                gameplay::commerce::apply(order, desk, w)?;
            }
            Control::Operations(c) => {
                gameplay::operations::apply(c, desk, w, self.hud.reduce_opening_motion)?;
                if desk.operations.military.is_some() {
                    self.last_present = std::time::Instant::now();
                }
            }
            Control::Briefings(c) => locate=gameplay::briefings::apply(c,desk,w,&self.world)?,
            Control::Council(input) => {
                if !gameplay::council::apply(input, desk, w)? { return Ok(()); }
            }
            Control::VisitOrganization => {
                let raw = if desk.drawer == Drawer::Actions { desk.operations.selected_org() }
                    else { desk.selected_region_org.as_deref() }
                    .filter(|id| w.organization_directory_access(id) > 0)
                    .ok_or_else(|| invalid("请先选择一个可查阅的组织"))?;
                let id = wwo_map_lab::formal_bootstrap::market_party::OrgId::new(raw)?;
                desk.open(Drawer::Council);
                desk.council.visit(id);
            }
            Control::Open(_) => unreachable!(),
            Control::FocusCrisis => {
                self.country = None;
                self.country_click = None;
                self.details = false;
                self.hud.messages = false;
                self.search = None;
                self.hud.market_map = false;
                self.transport_detail = None;
                locate = gameplay::briefings::focus_active(desk, w, &self.world);
            }
            Control::Category(i) => {
                desk.category = i;
                desk.patent_fare=None;
                desk.offset = 0;
            }
            Control::Scroll(n) => desk.offset = n,
            Control::DropPatentVisit(ticket)=>{
                if w.patent_visit_status().map(|r|r.0)!=Some(ticket) {
                    return Err(invalid("访厂委任已变更"));
                }
                w.withdraw_career_visit();
                desk.patent_fare=None;
                desk.message="已撤回委任，原旅票照常".into();
            }
            Control::PatentFare(i,confirm)=>{
                let order=desk.research_orders.get_mut().get(i).ok_or_else(||invalid("访厂报价已过期"))?;
                if confirm {
                    let quote=desk.patent_fare.take().ok_or_else(||invalid("请重新查询个人旅票"))?;
                    w.confirm_patent_trip(&quote,order)?;
                    desk.message="访厂已订票。到站后请复核企业许可报价。".into();
                } else {
                    desk.patent_fare=Some(w.quote_patent_trip(order)?);
                    desk.message="请核对个人票款与时刻。询价不占座。".into();
                }
                desk.research_orders.get_mut().clear();
            }
            Control::Research(i) => {
                let order = desk.research_orders.get_mut().get(i)
                    .ok_or_else(|| invalid("研究委托已失效"))?;
                let before = order.assignment_owner().and_then(|owner|
                    w.player_research_funds(owner).map(|(cash, _)| (owner, cash)));
                w.submit_research_order(order)?;
                desk.message = order.confirmation().into();
                if let Some((owner, cash)) = before {
                    if let Some((after, _)) = w.player_research_funds(owner) {
                        desk.message.push_str(&format!(" · 账户变动 {}", w.organization_currency(owner).signed(after - cash)));
                    }
                }
                desk.patent_fare=None;
                desk.research_orders.get_mut().clear();
            }
            Control::Partner(i) => {
                desk.partner = Some(i);
                desk.open(Drawer::Diplomacy);
            }
            Control::ContactOrg(i) => {
                let Some(org_id) = desk.region_orgs.borrow().get(i)
                    .filter(|id| w.organization_directory_access(id) > 0).cloned() else {
                    return Err(invalid("组织入口已失效"));
                };
                desk.selected_region_org = Some(org_id.clone());
                desk.operations.select_org(org_id);
            }
            Control::RegionRefreshFulcrum => {
                let Some(org_id) = desk.selected_region_org.clone() else {
                    return Err(invalid("请先选择一个组织"));
                };
                desk.message = w.apply_player_lever_inspect(&org_id)?;
            }
            Control::RegionLeverAmplify => {
                let Some(org_id) = desk.selected_region_org.clone() else {
                    return Err(invalid("请先选择一个组织"));
                };
                desk.message = w.apply_player_lever_amplify(&org_id)?;
            }
            Control::RegionLeverReduce => {
                let Some(org_id) = desk.selected_region_org.clone() else {
                    return Err(invalid("请先选择一个组织"));
                };
                desk.message = w.apply_player_lever_reduce(&org_id)?;
            }
            Control::RegionLeverCash => {
                let Some(org_id) = desk.selected_region_org.clone() else {
                    return Err(invalid("请先选择一个组织"));
                };
                desk.message = w.apply_player_lever_cash_bribe(&org_id)?;
            }
            Control::RegionLeverReferral => {
                let Some(org_id) = desk.selected_region_org.clone() else {
                    return Err(invalid("请先选择一个组织"));
                };
                desk.message = w.apply_player_starter_referral(&org_id)?;
            }
            Control::RegionLeverLeverage => {
                let Some(org_id) = desk.selected_region_org.clone() else {
                    return Err(invalid("请先选择一个组织"));
                };
                desk.message = w.apply_player_starter_leverage(&org_id)?;
            }
            Control::RegionLeverBroker => {
                let Some(org_id) = desk.selected_region_org.clone() else {
                    return Err(invalid("请先选择一个组织"));
                };
                desk.message = w.apply_player_cross_org_broker(&org_id)?;
            }
            Control::DistrictMineralSurvey(i) | Control::DistrictMineralInvest(i) => {
                let (district, commodity_id, kind, is_invest) = desk
                    .region_mineral_ops
                    .borrow()
                    .get(i)
                    .cloned()
                    .ok_or_else(|| invalid("矿务入口已失效"))?;
                if is_invest != matches!(control, Control::DistrictMineralInvest(_)) {
                    return Err(invalid("矿务操作已失效，请重新打开政区面板"));
                }
                let actor = w.character().id.clone();
                let receipt = if is_invest {
                    w.invest_mineral_mine(&actor, district, &commodity_id, None)?
                } else {
                    w.dispatch_mineral_survey(&actor, district, &commodity_id, kind)?
                };
                let label = if is_invest { "已投资扩建矿井" } else { "已派出地质勘探" };
                desk.message = format!(
                    "{label}（支出 {}，工时 {}）",
                    w.local_currency().amount(receipt.cost_centimes),
                    receipt.labor_hours
                );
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
                    w.apply_player_diplomatic_order(order.clone())?;
                    desk.message = diplomatic_receipt(w,&order,true,self.skin.english())
                        .unwrap_or_else(||"外交决定已生效".into());
                } else {
                    let assessment = if let Some(id)=desk.leverage {
                        w.assess_proposal_with_leverage(&w.character().id,&order,id)?
                    } else { w.assess_proposal(&order)? };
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
                if desk.operations.military.is_some() {
                    desk.operations.dismiss();
                    desk.message.clear();
                } else {
                    desk.proposal = None;
                }
            }
            Control::Submit if military_submit => {
                desk.message = desk.operations.submit_military(w)?;
            }
            Control::Submit => {
                let (order, assessment) = desk.proposal.as_ref().ok_or_else(|| invalid("提案已关闭"))?;
                if order.issuer != gov { return Err(invalid("交涉政府已变更，请重新提出议案")); }
                let meeting=assessment.meeting.as_deref().ok_or_else(||invalid("谈判尚未开始"))?;
                let accepted=if let Some(id)=desk.leverage {
                    let actor=w.character().id.clone();
                    w.submit_placed_proposal_with_leverage(&actor,order.clone(),meeting.choices(),id)?
                } else {w.submit_player_proposal(order.clone(),meeting.choices())?};
                let receipt=diplomatic_receipt(w,order,accepted,self.skin.english());
                desk.leverage=None;
                desk.proposal=None;
                desk.message = receipt.unwrap_or_else(||if accepted {
                    "对方接受，协议已生效".into()
                } else {
                    "对方拒绝，原条约继续有效".into()
                });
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
                | Control::PatentFare(_,true)
                | Control::DropPatentVisit(_)
                | Control::Operations(_)
                | Control::Council(_)
                | Control::Briefings(_)
                | Control::RegionLeverAmplify
                | Control::RegionLeverReduce
                | Control::DistrictMineralSurvey(_)
                | Control::DistrictMineralInvest(_)
                | Control::Commerce(gameplay::commerce::Order::Sell(..) | gameplay::commerce::Order::Register)
        ) {
            w.refresh_administrative_markets();
            native.update_view(&mut self.state)?;
            self.thematic.invalidate();
            if matches!(control, Control::DistrictMineralSurvey(_) | Control::DistrictMineralInvest(_)) {
                self.resources.invalidate();
            }
            self.logistics.invalidate();
            self.logistics_ui.invalidate_detail();
            self.last_palette=None;
        }
        if let Some(point)=locate {self.locate(point,self.camera.mpp.min(1500.));}
        Ok(())
    }
}
