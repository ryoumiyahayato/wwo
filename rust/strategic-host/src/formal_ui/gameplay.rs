use super::{arc, panel, Command, Display, BRASS, IVORY, MUTED, RIM};
use crate::{
    overlay::Mesh,
    ui::{Action, Hit, Mode},
    world::World,
};
use std::{collections::BTreeSet, f32::consts::TAU};
use wwo_map_lab::{
    administrative::AdminId,
    formal_bootstrap::{
        organization_diplomacy::{DiplomaticAction, DiplomaticOrder, ProposalAssessment, TreatyKind},
        InitialWorld,
    },
};

mod decisions;
mod pages;
pub(crate) mod operations;
pub(crate) mod briefings;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Drawer {
    #[default]
    Closed,
    Region(usize),
    Economy,
    Research,
    Diplomacy,
    Register,
    Events,
    Actions,
    Government,
    Forces,
    Finance,
    Telegraph,
    Crises,
}

#[derive(Clone, Copy)]
pub enum Control {
    Operations(operations::Control),
    Briefings(briefings::Control),
    Open(Drawer),
    ToggleRegister,
    FocusCrisis,
    Category(usize),
    Scroll(usize),
    Research(usize),
    CancelResearch,
    Partner(usize),
    Partners,
    Propose(Terms),
    Submit,
    Dismiss,
    War,
    Embargo,
    CessionList,
    Cede(AdminId),
    Later(usize),
    Reopen(usize),
    Choose(usize, usize),
}
#[derive(Clone, Copy)]
pub enum Terms {
    Alliance,
    Trade,
    NonAggression,
    Armistice,
    Peace(Option<AdminId>),
}

#[derive(Default)]
pub struct Desk {
    pub operations: operations::State,
    pub briefings: briefings::State,
    pub row_count: std::cell::Cell<usize>,
    pub leverage: Option<u64>,
    pub drawer: Drawer,
    pub offset: usize,
    pub category: usize,
    pub partner: Option<usize>,
    pub select_cession: bool,
    pub proposal: Option<(DiplomaticOrder, ProposalAssessment)>,
    pub deferred: BTreeSet<usize>,
    pub message: String,
}

impl Desk {
    pub(crate) fn toggle_register(&mut self) {
        self.open(if self.drawer == Drawer::Closed { Drawer::Register } else { Drawer::Closed });
    }

    pub fn open(&mut self, drawer: Drawer) {
        if self.drawer != drawer {
            while self.operations.dismiss() {}
            while self.briefings.dismiss() {}
        }
        self.drawer = drawer;
        self.proposal = None;
        self.offset = 0;
        self.select_cession = false;
        self.message.clear();
    }

    pub fn pending(&self, world: &InitialWorld) -> Option<usize> {
        world.pending_player_event_index(&self.deferred)
    }
}

pub fn owner(world: &InitialWorld) -> String {
    format!("organization:gov_{}", world.opening_source())
}

pub fn order(
    world: &InitialWorld,
    map: &World,
    partner: usize,
    decision: DiplomaticAction,
) -> Option<DiplomaticOrder> {
    let target = format!("organization:gov_{}", map.polities.get(partner)?.id);
    let issuer = owner(world);
    world.bilateral_relation(&issuer, &target)?;
    Some(DiplomaticOrder {
        id: format!("player_diplomacy_{}", world.diplomatic_events().len()),
        issuer,
        counterparty: target,
        decision,
    })
}

impl Terms {
    pub fn decision(self) -> DiplomaticAction {
        match self {
            Self::Alliance | Self::Trade | Self::NonAggression => DiplomaticAction::Conclude {
                treaty: match self {
                    Self::Alliance => TreatyKind::Alliance,
                    Self::Trade => TreatyKind::TradeAgreement,
                    _ => TreatyKind::NonAggression,
                },
                until_day: None,
            },
            Self::Armistice => DiplomaticAction::Armistice { until_day: None },
            Self::Peace(id) => DiplomaticAction::MakePeace {
                cede: id.into_iter().collect(),
            },
        }
    }
}

const FACE: [u8; 4] = [12, 22, 31, 249];
const BLUE: [u8; 4] = [66, 80, 96, 255];
const GREEN: [u8; 4] = [99, 133, 107, 255];
fn act(c: Control) -> Action {
    Action::Hud(Command::Gameplay(c))
}
pub fn drawer_rect([w, h]: [u32; 2]) -> [f32; 4] {
    [22., 84., (w as f32 * 0.44).clamp(250., 416.), (h as f32 - 264.).max(120.)]
}

/// The artwork is the sole drawer switch. Resolve open/close at click time:
/// two presses may arrive before the renderer has rebuilt its hit list.
pub(super) fn player_flag(slot: u8, session: Option<&super::Session>, native: bool,
                          flags: &mut Mesh, hits: &mut Vec<Hit>) {
    let area = [14., 22., 88., 44.];
    flags.flag_wave(area, slot, 1., 255.);
    if session.is_some_and(|s| !s.observer) {
        let action = if native { act(Control::ToggleRegister) } else { Action::Hud(Command::PlayerCountry) };
        hits.push(Hit { area, action });
    }
}

pub(super) fn crisis_badge_bounds(width: f32) -> [f32; 4] {
    [width - super::clock_radius(width) - 70., 1., 56., 56.]
}

/// Use the two actual discs for hover, map drag exclusion and click dispatch.
pub(crate) fn crisis_badge_hit([x, y, w, h]: [f32; 4], cursor: [f64; 2]) -> bool {
    let dx = cursor[0] as f32 - x - w * 0.5;
    let dy = cursor[1] as f32 - y - h * 0.5;
    dx.hypot(dy) <= w * 0.5 || (dx - 18.).hypot(dy + 17.) <= 10.
}

fn medallion_disc(mesh: &mut Mesh, [x, y]: [f32; 2], radius: f32, color: [u8; 4]) {
    let points: Vec<_> = (0..48).map(|i| {
        let (s, c) = (TAU * i as f32 / 48.).sin_cos();
        [x + c * radius, y + s * radius]
    }).collect();
    mesh.shape(&points, color);
}

enum Entry {
    Text(String, [u8; 4]),
    Person(String, [u8; 4]),
    Button(String, Action),
    Progress(String, f32),
}
struct List(Vec<Entry>);
impl List {
    fn text(&mut self, v: impl Into<String>) {
        self.0.push(Entry::Text(v.into(), IVORY));
    }
    fn person(&mut self, name: impl Into<String>, color: [u8; 4]) {
        self.0.push(Entry::Person(name.into(), color));
    }
    fn note(&mut self, v: impl Into<String>) {
        self.0.push(Entry::Text(v.into(), MUTED));
    }
    fn heading(&mut self, v: impl Into<String>) {
        self.0.push(Entry::Text(v.into(), BRASS));
    }
    fn button(&mut self, v: impl Into<String>, c: Control) {
        self.0.push(Entry::Button(v.into(), act(c)));
    }
    fn link(&mut self, v: impl Into<String>, cmd: Command) {
        self.0.push(Entry::Button(v.into(), Action::Hud(cmd)));
    }
    fn disabled(&mut self, label: impl Into<String>, reason: impl Into<String>) {
        self.note(format!("{} · {}", label.into(), reason.into()));
    }
    // Functional choices remain ordinary rows in the original scrolling list.
    fn tabs(&mut self, choices: Vec<(String, Control, bool)>) {
        for (label, control, selected) in choices {
            if selected { self.heading(format!("当前 · {label}")); }
            else { self.button(label, control); }
        }
    }
}

impl Display<'_> {
    fn desk_button(
        &self,
        m: &mut Mesh,
        t: &mut Mesh,
        hits: &mut Vec<Hit>,
        a: [f32; 4],
        label: &str,
        action: Action,
        active: bool,
    ) {
        let [x, y, w, h] = a;
        self.row(m, t, hits, a, "", Some(action), active);
        let margin = if w < 65. { 4. } else { 9. };
        let width = w - 2. * margin;
        let scale = (width / self.skin.width(label, 0).max(1.)).min(1.);
        self.skin.paragraph(t, label, 0, [x + margin, y + (h - 18. * scale) * 0.5, width + 0.1, h], IVORY, scale);
    }

    pub(crate) fn gameplay(
        &self,
        map: &World,
        world: &InitialWorld,
        thematic: &crate::thematic_map::State,
        m: &mut Mesh,
        t: &mut Mesh,
        hits: &mut Vec<Hit>,
    ) {
        let desk = &self.hud.desk;
        desk.row_count.set(0);
        if let Some(event) = desk.pending(world) {
            hits.push(Hit { area:[-1.,-1.,0.,0.], action: Action::DeskSurface });
            self.event_dialog(world,event,m,t,hits);
            return;
        }
        self.crisis_badge(world.player_active_crises().count(), m, t, hits);
        if desk.drawer == Drawer::Closed { return; }
        if let Drawer::Region(i)=desk.drawer {
            if !self.can_read_world() {
                // The local navigation title is not the economic record beneath it.
                let title=self.skin.choose("政区与经济","District and economy");
                let home=self.session.map(|s|s.polity.strip_prefix("state:").unwrap_or(&s.polity));
                let region=map.admin.get(i).filter(|r|home.is_some_and(|id|{
                    r.admin_id.and_then(|key|world.administration().get(key))
                        .and_then(|state|state.legal_polity_id.as_deref())
                        .map(|value|value.strip_prefix("state:").unwrap_or(value)).or_else(||r.registered_polity_id())==Some(id)
                }));
                let title=region.map_or_else(||title.to_owned(),|r|format!("{title} · {}",self.skin.division_name(r)));
                self.desk_list(&title,None,m,t,hits);
                return;
            }
        }
        let mut list = List(Vec::new());
        let title = match desk.drawer {
            Drawer::Closed => return,
            Drawer::Region(i) => {
                self.district(&mut list, map, world, i);
                self.skin.choose("政区与经济","District and economy")
            }
            Drawer::Economy => {
                self.economy(&mut list, world);
                "财政与市场"
            }
            Drawer::Research => {
                self.research(&mut list, world);
                "科技研发"
            }
            Drawer::Diplomacy => {
                if let Some((order, assessment)) = &desk.proposal {
                    self.proposal_terms(&mut list,world,map,order,assessment);
                } else { self.diplomacy(&mut list, map, world); }
                "外交与条约"
            }
            Drawer::Register => {
                list.heading(&world.sources().polities()[world.opening_source()].name_zh);
                list.person(&world.character().name, IVORY);
                list.button("科技研发", Control::Open(Drawer::Research));
                list.button("外交与条约", Control::Open(Drawer::Diplomacy));
                list.link("人物档案", Command::Page(super::Page::Character));
                list.link("组织与任职", Command::Page(super::Page::Relations));
                list.link("赴任与通勤", Command::Page(super::Page::Travel));
                list.button("历史事件日志", Control::Open(Drawer::Events));
                list.button("财政与市场", Control::Open(Drawer::Economy));
                list.button("个人行动", Control::Open(Drawer::Actions));
                list.button("政务与继承", Control::Open(Drawer::Government));
                list.button("陆海军指挥", Control::Open(Drawer::Forces));
                list.button("银行与企业", Control::Open(Drawer::Finance));
                list.button("世界电讯报", Control::Open(Drawer::Telegraph));
                list.button("动态危机", Control::Open(Drawer::Crises));
                "政务簿"
            }
            Drawer::Events => {
                self.events(&mut list, world);
                "事件日志"
            }
            Drawer::Actions => { operations::draw(self, &mut list, map, world, operations::Panel::Actions); "个人行动" }
            Drawer::Government => { operations::draw(self, &mut list, map, world, operations::Panel::Government); "政务与继承" }
            Drawer::Forces => { operations::draw(self, &mut list, map, world, operations::Panel::Forces); "陆海军指挥" }
            Drawer::Finance => { operations::draw(self, &mut list, map, world, operations::Panel::Finance); "银行与企业" }
            Drawer::Telegraph => { briefings::draw(self, &mut list, map, world, false); "世界电讯报" }
            Drawer::Crises => {
                if self.mode == Mode::Political {
                    list.0.extend(thematic.crisis_controls().into_iter()
                        .map(|(label, command)| Entry::Button(label.into(), Action::Thematic(command))));
                }
                briefings::draw(self, &mut list, map, world, true);
                "动荡与危机"
            }
        };
        self.desk_list(title, Some(list), m, t, hits);
    }

    fn crisis_badge(&self, active: usize, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>) {
        if active == 0 { return; }
        let bounds = crisis_badge_bounds(self.size[0] as f32);
        let radius = bounds[2] * 0.5;
        let center = [bounds[0] + radius, bounds[1] + radius];
        let [x, y] = center;
        let hovering = crisis_badge_hit(bounds, self.cursor);
        let selected = self.hud.desk.drawer == Drawer::Crises;
        medallion_disc(m, [x, y + 2.], radius + 1., [5, 8, 12, 210]);
        medallion_disc(m, center, radius - 2., if selected || hovering { [40, 48, 52, 255] } else { [16, 29, 40, 255] });
        for (r, w, color) in [(27., 3., RIM), (26., 1.2, IVORY), (23., 1.4, BRASS), (20.5, 0.8, RIM)] {
            arc(m, center, r, 0., TAU, w, color);
        }
        for i in 0..16 {
            let (s, c) = (TAU * (i as f32 + 0.5) / 16.).sin_cos();
            let point = |r| [x + c * r, y + s * r];
            m.line(point(21.3), point(22.7), 0.8, IVORY);
        }

        // Separate silhouettes stay legible on the native HUD at one pixel per unit.
        let mut shape = |points: &[[f32; 2]], color| {
            let translated: Vec<_> = points.iter().map(|p| [x + p[0], y + p[1]]).collect();
            m.shape(&translated, color);
        };
        // Sword, flame and the two open leaves of the book.
        shape(&[[14., -15.], [14., -8.], [3., 5.], [0., 3.]], IVORY);
        shape(&[[1., 1.], [7., 6.], [5., 8.], [-1., 3.]], BRASS);
        shape(&[[-8., -14.], [-3., -19.], [-4., -13.], [0., -10.], [-2., -5.], [-8., -5.], [-11., -9.]], [215, 142, 69, 255]);
        shape(&[[-8., -9.], [-5., -12.], [-3., -8.], [-5., -5.], [-8., -6.]], IVORY);
        shape(&[[-9., -5.], [-3., -5.], [-5., 3.], [-7., 3.]], BRASS);
        shape(&[[-16., 5.], [-8., 5.], [0., 9.], [0., 17.], [-8., 13.], [-16., 13.]], IVORY);
        shape(&[[0., 9.], [8., 5.], [16., 5.], [16., 13.], [8., 13.], [0., 17.]], [203, 174, 113, 255]);
        for offset in [0., 3.] {
            m.line([x - 14., y + 7. + offset], [x - 4., y + 9. + offset], 0.75, RIM);
            m.line([x + 4., y + 9. + offset], [x + 14., y + 7. + offset], 0.75, RIM);
        }

        let count = if active > 999 { "999+".into() } else { active.to_string() };
        let [bx, by] = [x + 18., y - 17.];
        medallion_disc(m, [bx, by], 10., BRASS);
        medallion_disc(m, [bx, by], 8.7, [108, 41, 41, 255]);
        let scale = (16. / self.skin.width(&count, 0).max(1.)).min(0.62);
        let text_width = self.skin.width(&count, 0) * scale;
        self.skin.paragraph(t, &count, 0, [bx - text_width * 0.5, by - 6., text_width + 1., 15.], IVORY, scale);
        hits.push(Hit { area: bounds, action: act(Control::FocusCrisis) });
    }

    fn desk_list(&self, title: &str, list: Option<List>, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>) {
        let [x, y, w, h] = self.hud.drawer_bounds(self.size);
        hits.push(Hit { area:[-1.,-1.,0.,0.], action: Action::DeskSurface });
        panel(m, [x, y, w, h], FACE);
        self.skin
            .text(t, title, 1, [x + 16., y + 9.], w - 70., IVORY);
        self.desk_button(
            m,
            t,
            hits,
            [x + w - 50., y + 8., 39., 25.],
            "关闭",
            act(Control::Open(Drawer::Closed)),
            false,
        );
        let Some(list)=list else {
            self.mask_record(m,t,[x,y,w,h]);
            return;
        };
        let width = w - 32.;
        let msg = &self.hud.desk.message;
        let bottom = y + h - if msg.is_empty() { 40. } else { 80. };
        let mut entries = Vec::new();
        for row in list.0 {
            match row {
                Entry::Text(s, color) => {
                    for line in self.skin.wrapped_lines(&s, 0, width, 1.) {
                        entries.push(Entry::Text(line, color));
                    }
                }
                other => entries.push(other),
            }
        }
        self.hud.desk.row_count.set(entries.len());
        let offset = self.hud.desk.offset.min(entries.len().saturating_sub(1));
        let mut yy = y + 47.;
        let mut end = offset;
        for entry in &entries[offset..] {
            let height = match entry {
                Entry::Text(_, _) => 24.,
                Entry::Person(name, _) => if self.skin.width(name, 0) <= width - 1. { 24. } else { 44. },
                _ => 34.,
            };
            if yy + height > bottom {
                break;
            }
            match entry {
                Entry::Text(s, c) => self.skin.text(t, s, 0, [x + 16., yy], width + 1., *c),
                Entry::Person(name, color) => {
                    self.skin.person_name(t, name, 0, [x + 16., yy, width, height - 2.], *color, 1.);
                }
                Entry::Button(s, a) => {
                    self.desk_button(m, t, hits, [x + 16., yy, width, 29.], s, *a, false)
                }
                Entry::Progress(s, frac) => {
                    self.skin.text(t, s, 0, [x + 16., yy], width, IVORY);
                    m.rect(x + 16., yy + 23., width, 4., BLUE);
                    m.rect(x + 16., yy + 23., width * frac.clamp(0., 1.), 4., GREEN);
                }
            }
            yy += height;
            end += 1;
        }
        if !msg.is_empty() {
            self.skin
                .paragraph(t, msg, 0, [x + 16., bottom + 2., width, 40.], BRASS, 0.84);
        }
        if offset > 0 {
            self.desk_button(
                m,
                t,
                hits,
                [x + 16., y + h - 33., 92., 26.],
                "上一页",
                act(Control::Scroll(
                    offset.saturating_sub((end - offset).max(1)),
                )),
                false,
            );
        }
        if end < entries.len() {
            self.desk_button(
                m,
                t,
                hits,
                [x + w - 108., y + h - 33., 92., 26.],
                "下一页",
                act(Control::Scroll(end)),
                false,
            );
        }
    }
}

#[cfg(test)]
mod hud_polish;
