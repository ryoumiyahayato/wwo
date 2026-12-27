use super::{Action, CountryAction, Host, HudCommand, HudMenu, HudPage, Mode};
use crate::{
    formal_ui::gameplay::{Control, Drawer},
    state::Request,
    ui::{floating::Kind, Object},
};

impl Host {
    fn window_live(&self, kind: Kind) -> bool {
        if self.hud.floating.hidden(kind) { return false; }
        match kind {
            Kind::Dashboard => self.population_debug.is_some(),
            Kind::Menu(_) => self.hud.menu != HudMenu::None && self.hud.menu_kind() == kind,
            Kind::Messages => self.hud.messages,
            Kind::Search => self.search.is_some(),
            Kind::MarketMap => self.hud.market_map,
            Kind::International | Kind::Regional | Kind::Page(_) =>
                self.hud.page != HudPage::Map && self.hud.page_kind(self.state.session.as_ref()) == kind,
            Kind::Country => self.country.is_some(),
            Kind::PlaceDetails => self.details,
            Kind::Selection => matches!(self.selected, Some(Object::Place(_))),
            Kind::Transport => self.transport_selection.is_some(),
            Kind::Drawer | Kind::Desk(_) => self.hud.desk.drawer != Drawer::Closed && self.hud.drawer_kind() == kind,
            Kind::Resources => self.resources.open,
            Kind::Atlas => self.thematic.atlas.open,
            Kind::Logistics | Kind::LogisticsLegend => self.mode == Mode::Economic,
            Kind::Legend(mode) => mode == self.mode,
            Kind::BuildInfo | Kind::RendererInfo => self.debug,
            Kind::Staff => self.staff_visible(),
            Kind::Event => false, // Handled before the ordinary stack.
        }
    }

    pub(super) fn keyboard_window(&self) -> Option<Kind> {
        if self.hud.menu.modal() { return Some(self.hud.menu_kind()); }
        let painted = |kind| self.hits.iter().any(|h| matches!(h.action,Action::Floating(k) if k==kind));
        // A shortcut can open a window before the next frame publishes its controls.
        if self.population_debug.is_some() && !painted(Kind::Dashboard) { return Some(Kind::Dashboard); }
        if self.hud.menu == HudMenu::System && !painted(self.hud.menu_kind()) { return Some(self.hud.menu_kind()); }
        if self.search.is_some() && !painted(Kind::Search) { return Some(Kind::Search); }
        if self.hud.page != HudPage::Map {
            let page = self.hud.page_kind(self.state.session.as_ref());
            if !painted(page) { return Some(page); }
        }
        // Account for a click that raised a window between presentations.
        self.hud.floating.top().filter(|&kind| painted(kind) && self.window_live(kind))
            .or_else(|| self.hits.iter().rev().find_map(|hit| match hit.action {
                Action::Floating(kind) if self.window_live(kind) => Some(kind),
                _ => None,
            }))
            .or_else(|| {
                if self.hud.messages { Some(Kind::Messages) }
                else if self.country.is_some() { Some(Kind::Country) }
                else if self.details { Some(Kind::PlaceDetails) }
                else if self.hud.market_map { Some(Kind::MarketMap) }
                else if self.hud.desk.drawer != Drawer::Closed && self.gameplay_visible() { Some(self.hud.drawer_kind()) }
                else if self.transport_detail_visible() { Some(Kind::Transport) }
                else if self.resources.open && self.resources_available() { Some(Kind::Resources) }
                else { None }
            })
    }

    pub(super) fn escape_window(&mut self) {
        self.dirty = true;
        self.stop_map_drag();
        if self.panel_pointer_press || self.hud.volume_drag || self.hud.floating.pressed.take().is_some() {
            self.panel_pointer_press = false;
            self.hud.volume_drag = false;
            self.map_pointer_release = true;
            self.hud.floating.pressed = None;
        }
        if let Some(panel) = self.population_debug.as_mut() { panel.ui_press = None; }
        if self.gameplay_visible() && self.gameplay_modal() {
            // "Later" only changes the desk. The event may still be visible while
            // the simulation owns the world, using the last published event index.
            let pending = self.written_world().and_then(|w| self.hud.desk.pending(w))
                .or_else(|| self.hits.iter().find_map(|h| match h.action {
                    Action::Hud(HudCommand::Gameplay(Control::Later(i))) => Some(i),
                    _ => None,
                }));
            if let Some(i) = pending {
                self.hud.desk.deferred.insert(i);
                self.hud.desk.message.clear();
                self.hud.desk.modal.set(false);
                self.published_desk = None;
                self.hits.clear();
            }
            return;
        }
        let Some(kind) = self.keyboard_window() else {
            self.hud_action(HudCommand::Menu(HudMenu::System));
            return;
        };
        match kind {
            Kind::Dashboard => {
                if self.population_debug.as_mut().is_some_and(|panel| panel.dismiss_quick()) { return; }
                self.population_debug = None;
            }
            Kind::Menu(_) => match self.hud.menu {
                HudMenu::Departure => {
                    if self.state.session.as_ref().is_some_and(|s| s.saving) { return; }
                    self.hud_action(HudCommand::Departure("departure:cancel"));
                }
                HudMenu::Overwrite(_) => self.hud_action(HudCommand::Menu(HudMenu::Save)),
                _ => self.hud_action(HudCommand::Menu(HudMenu::None)),
            },
            Kind::Page(_) | Kind::Regional | Kind::International => {
                if self.escape_page_detail() { return; }
                if self.hud.page == HudPage::Market { self.market_command("close", 0); }
                if self.hud.page == HudPage::Relations { self.emit(Request::Relations { verb: "close", id: "" }); }
                // Page(Map) also clears unrelated windows, including any lower drawer.
                self.hud.page = HudPage::Map;
                self.hud.market_offset = 0;
                self.hud.contacts_open = false;
                self.hud.transport_lots_open = false;
                self.hud.transport_steps = false;
            }
            Kind::MarketMap => self.market_command("market_back", 0),
            Kind::Search => self.end_map_search(),
            Kind::Messages => self.hud.messages = false,
            Kind::Country => self.country_action(CountryAction::Close),
            Kind::PlaceDetails => self.action(Action::Details),
            Kind::Selection => {
                // The record still needs the selected place when its card is raised over it.
                if self.details { self.hud.floating.hide(kind); }
                else { self.selected = None; }
            }
            Kind::Transport => self.select_transport(None),
            Kind::Staff => self.staff_map.hide(),
            Kind::Resources => self.resources.open = false,
            Kind::Atlas => self.thematic.atlas.open = false,
            Kind::Logistics => {
                self.logistics_ui.reset();
                self.hud.floating.hide(kind);
            }
            Kind::Legend(_) | Kind::LogisticsLegend => self.hud.floating.hide(kind),
            Kind::BuildInfo | Kind::RendererInfo => {
                self.hud.floating.hide(kind);
                if self.hud.floating.hidden(Kind::BuildInfo) && self.hud.floating.hidden(Kind::RendererInfo) {
                    self.debug = false;
                }
            }
            Kind::Drawer | Kind::Desk(_) => {
                self.dismiss_gameplay();
                if self.hud.desk.drawer != Drawer::Closed { return; }
                if kind == Kind::Drawer && matches!(self.selected, Some(Object::Administration(_))) {
                    self.selected = None;
                }
            }
            Kind::Event => return,
        }
        // A second physical press may arrive before the next redraw. Retire
        // only this surface and its controls, keeping every lower hit intact.
        let mut remove = false;
        self.hits.retain(|hit| {
            if let Action::Floating(owner) = hit.action { remove = owner == kind; }
            !remove
        });
    }

    fn escape_page_detail(&mut self) -> bool {
        let session = self.state.session.as_ref();
        match self.hud.page {
            HudPage::Market if self.hud.quantity.take().is_some() => {}
            HudPage::Market if self.hud.market_search.take().is_some() => {
                if let Some(window) = &self.window { window.set_ime_allowed(false); }
            }
            HudPage::Market if self.hud.market_chooser.take().is_some() => self.hud.market_offset = 0,
            HudPage::Market => match session.and_then(|s| s.market.as_ref()) {
                Some(v) if v.quote.is_some() => self.market_command("quote_back", 0),
                Some(v) if v.content == "trend" => self.market_command("back_good", 0),
                Some(v) if v.content == "good" => self.market_command("quotes", 0),
                _ => return false,
            },
            HudPage::Travel if self.hud.transport_directory.take().is_some() => {
                if let Some(window) = &self.window { window.set_ime_allowed(false); }
            }
            HudPage::Travel if self.hud.transport_lots_open => self.hud.transport_lots_open = false,
            HudPage::Travel if self.hud.transport_steps => self.hud.transport_steps = false,
            HudPage::Relations | HudPage::Character if self.hits.iter().any(|h|
                matches!(h.action,Action::Hud(HudCommand::WorkConfirm(false)))) =>
                self.hud_action(HudCommand::WorkConfirm(false)),
            HudPage::Character if self.hud.contacts_open => self.hud.contacts_open = false,
            HudPage::Relations if session.and_then(|s|s.relations.as_ref()).is_some_and(|v|!v.selected.is_empty()) =>
                self.hud_action(HudCommand::Relation(None)),
            _ => return false,
        }
        true
    }
}
