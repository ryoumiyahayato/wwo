use crate::{
    compact::Raster,
    formal_ui::{self, Display},
    lobby::{self, Command, Opening},
    overlay::Mesh,
    ui::Hit,
    world::World,
};
use std::time::Instant;
use wwo_character_core::{Language, OpeningHealth, Prologue};
use wwo_map_lab::formal_character::{
    traits::{add_tag_with_physical_exclusivity, opening_pickable_traits, polity_default_tags, trait_label_zh},
    GoldenFinger, QuickOpeningConfig, StarterItem,
};

pub const CHAPTER_FADE: std::time::Duration = std::time::Duration::from_millis(1);
pub const SCENE_SIZE: [u32; 2] = [1672, 941];

const SCENE_POLITIES: [&str; 6] = [
    "state:country_fra",
    "state:british_isles_1900",
    "state:german_empire",
    "state:russian_empire",
    "state:qing_empire",
    "state:empire_of_japan",
];

struct Art {
    data: &'static [u8],
    places: &'static [&'static str],
    anchor: [f32; 2],
    safe_width: f32,
}

const ART: [Art; 8] = [
    Art {
        data: include_bytes!("../../../data/character/prologue/paris.png"),
        places: &["place:paris"],
        anchor: [0.96, 0.40],
        safe_width: 0.46,
    },
    Art {
        data: include_bytes!("../../../data/character/prologue/london.png"),
        places: &["place:london"],
        anchor: [0.965, 0.42],
        safe_width: 0.46,
    },
    Art {
        data: include_bytes!("../../../data/character/prologue/berlin.png"),
        places: &["place:berlin"],
        anchor: [0.965, 0.48],
        safe_width: 0.46,
    },
    Art {
        data: include_bytes!("../../../data/character/prologue/petersburg.png"),
        places: &["place:st_petersburg", "place:saint_petersburg"],
        anchor: [0.96, 0.48],
        safe_width: 0.46,
    },
    Art {
        data: include_bytes!("../../../data/character/prologue/beijing.png"),
        places: &["place:beijing", "place:peking"],
        anchor: [0.04, 0.42],
        safe_width: 0.46,
    },
    Art {
        data: include_bytes!("../../../data/character/prologue/tokyo.png"),
        places: &["place:tokyo"],
        anchor: [0.045, 0.61],
        safe_width: 0.46,
    },
    Art {
        data: include_bytes!("../../../data/character/prologue/marseille.png"),
        places: &["place:marseille"],
        anchor: [0.044, 0.43],
        safe_width: 0.46,
    },
    Art {
        data: include_bytes!("../../../data/character/prologue/period.png"),
        places: &[],
        anchor: [0.96, 0.43],
        safe_width: 0.46,
    },
];

#[derive(Clone)]
pub struct Draft {
    pub country: usize,
    pub stage: usize,
    pub previous_stage: Option<usize>,
    pub place: String,
    pub changed: Instant,
    pub opening: Prologue,
    pub health: Option<OpeningHealth>,
    pub polity_id: String,
    pub selected_tags: Vec<String>,
    pub starter: StarterItem,
    // None in normal play; only the explicit debug launch may choose a power.
    golden_finger: Option<GoldenFinger>,
    pub remember_last: bool,
    pub random_nonce: u64,
    language: Option<Language>,
}

impl Draft {
    pub fn new_for_opening(country: usize, opening: &Opening, debug_abilities: bool) -> Self {
        let polity_id = opening.id.clone();
        let language = opening.language;
        let pickable = opening_pickable_traits();
        let mut selected_tags = if language.is_some() {
            vec!["poor_laborer".to_owned(), "literate".to_owned()]
        } else {
            vec!["guild_apprentice".to_owned(), "robust_body".to_owned()]
        };
        let mut starter = StarterItem::Cash;
        let mut golden_finger = debug_abilities.then_some(GoldenFinger::InsightFulcrum);
        let saved = QuickOpeningConfig::load_preferences();
        let remember_last = saved.as_ref().is_none_or(|cfg| cfg.remember_last);
        let mut chosen_place = opening.sites.iter().find(|site| site.unavailable.is_none())
            .map(|site| site.id.clone()).unwrap_or_default();

        if let Some(saved) = saved.filter(|cfg| cfg.remember_last) {
            starter = saved.starter;
            if debug_abilities {
                golden_finger = saved.golden_finger.or(golden_finger);
            }
            if saved.polity == polity_id && opening.sites.iter()
                .any(|site| site.id == saved.place && site.unavailable.is_none()) {
                chosen_place = saved.place;
            }
            let mut valid = Vec::new();
            for id in saved.origin_tags {
                if pickable.iter().any(|def| def.id == id) {
                    add_tag_with_physical_exclusivity(&mut valid, &id);
                    if valid.len() == 3 { break; }
                }
            }
            if valid.len() >= 2 {
                selected_tags = valid;
            }
        }

        let mut draft = Self {
            country,
            stage: 0,
            previous_stage: None,
            place: chosen_place,
            changed: Instant::now(),
            health: None,
            polity_id,
            selected_tags,
            starter,
            golden_finger,
            remember_last,
            random_nonce: 1,
            language,
            opening: Prologue {
                age: 20,
                family: wwo_character_core::Family::Ordinary,
                education: wwo_character_core::Education::HomeWork,
                youth: wwo_character_core::Youth::Labor,
                temperament: wwo_character_core::Temperament::Practice,
            },
        };
        draft.sync_opening();
        draft
    }

    pub fn site_index(&self, opening: &Opening) -> Option<usize> {
        if self.polity_id != opening.id { return None; }
        opening.sites.iter().position(|site| site.id == self.place && site.unavailable.is_none())
    }

    pub fn toggle_tag(&mut self, index: usize) {
        let pickable = opening_pickable_traits();
        let Some(def) = pickable.get(index) else {
            return;
        };
        if let Some(pos) = self.selected_tags.iter().position(|id| id == &def.id) {
            if self.selected_tags.len() > 2 {
                self.selected_tags.remove(pos);
            }
        } else {
            add_tag_with_physical_exclusivity(&mut self.selected_tags, &def.id);
            while self.selected_tags.len() > 3 {
                self.selected_tags.remove(0);
            }
        }
        self.sync_opening();
    }

    pub fn select_starter(&mut self, index: usize) {
        if let Some(&item) = StarterItem::ALL.get(index) {
            self.starter = item;
        }
    }

    pub fn select_golden(&mut self, index: usize) {
        if let (Some(slot), Some(&item)) = (self.golden_finger.as_mut(), GoldenFinger::ALL.get(index)) {
            *slot = item;
        }
    }

    pub fn toggle_remember(&mut self) {
        self.remember_last = !self.remember_last;
    }

    pub fn cycle_city(&mut self, opening: &Opening, delta: i8) {
        let available: Vec<&str> = opening
            .sites
            .iter()
            .filter(|site| site.unavailable.is_none())
            .map(|site| site.id.as_str())
            .collect();
        if available.is_empty() {
            return;
        }
        let current = available
            .iter()
            .position(|&id| id == self.place.as_str())
            .unwrap_or(0);
        let len = available.len() as isize;
        let next = ((current as isize + isize::from(delta)).rem_euclid(len)) as usize;
        self.place = available[next].to_owned();
    }

    pub fn randomize(&mut self, opening: &Opening) {
        let now_nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos() as u64);
        self.random_nonce = self.random_nonce.wrapping_add(1);
        let mut s = now_nanos ^ self.random_nonce.wrapping_mul(0x9e3779b97f4a7c15);
        let mut next = || {
            s ^= s >> 12;
            s ^= s << 25;
            s ^= s >> 27;
            s.wrapping_mul(0x2545f4914f6cdd1d)
        };
        let available: Vec<&str> = opening
            .sites
            .iter()
            .filter(|site| site.unavailable.is_none())
            .map(|site| site.id.as_str())
            .collect();
        if !available.is_empty() {
            self.place = available[(next() as usize) % available.len()].to_owned();
        }
        let pickable = opening_pickable_traits();
        let target_count = if (next() & 1) == 0 { 2 } else { 3 };
        self.selected_tags.clear();
        let mut guard = 0;
        while self.selected_tags.len() < target_count && guard < 16 {
            guard += 1;
            let cand = pickable[(next() as usize) % pickable.len()];
            add_tag_with_physical_exclusivity(&mut self.selected_tags, &cand.id);
        }
        while self.selected_tags.len() < 2 && guard < pickable.len() + 16 {
            add_tag_with_physical_exclusivity(&mut self.selected_tags, &pickable[guard % pickable.len()].id);
            guard += 1;
        }
        self.starter = StarterItem::ALL[(next() as usize) % StarterItem::ALL.len()];
        if let Some(slot) = self.golden_finger.as_mut() {
            *slot = GoldenFinger::ALL[(next() as usize) % GoldenFinger::ALL.len()];
        }
        self.sync_opening();
    }

    pub fn to_quick_config(&self) -> QuickOpeningConfig {
        QuickOpeningConfig {
            polity: self.polity_id.clone(),
            place: self.place.clone(),
            origin_tags: self.selected_tags.clone(),
            starter: self.starter,
            golden_finger: self.golden_finger,
            remember_last: self.remember_last,
        }
    }

    fn sync_opening(&mut self) {
        let cfg = self.to_quick_config();
        let (opening, health) = cfg.to_prologue_and_health(self.language);
        self.opening = opening;
        self.health = health;
    }
}

pub(crate) fn scene_index(opening: &Opening, place: &str) -> usize {
    ART.iter()
        .position(|art| art.places.contains(&place))
        .or_else(|| SCENE_POLITIES.iter().position(|&id| id == opening.id))
        .unwrap_or(ART.len() - 1)
}

pub(crate) fn scene_raster(index: usize) -> std::io::Result<Raster> {
    let mut decoder = png::Decoder::new(ART[index].data);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info()?;
    let mut bytes = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut bytes)?;
    bytes.truncate(info.buffer_size());
    let pixels = match info.color_type {
        png::ColorType::Rgb => bytes
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::Rgba => bytes,
        _ => return Err(std::io::Error::other("invalid opening scene pixels")),
    };
    Ok(Raster {
        size: [info.width, info.height],
        pixels,
    })
}

const ORIGIN_COLUMNS: usize = 5;

pub(crate) fn quick_height() -> f32 {
    let rows = opening_pickable_traits().len().div_ceil(ORIGIN_COLUMNS);
    // Ordinary mode has no debug ability heading or option row.
    217. + 36. * rows as f32
}

fn quick_choice(
    skin: &formal_ui::Skin,
    surface: &mut Mesh,
    text: &mut Mesh,
    hits: &mut Vec<Hit>,
    area: [f32; 4],
    label: &str,
    command: Option<Command>,
    selected: bool,
    scale: f32,
) {
    let [x, y, w, h] = area;
    let theme = crate::skin1900::palette();
    crate::skin1900::button(surface, area, selected, command.is_some());
    let inset = if selected && command.is_some() && theme.style == crate::skin1900::Style::Walnut
        && w >= 42. && h >= 16. { 11. } else { 5. };
    let factor = (scale * 0.96).min((w - inset - 5.) / skin.width(label, 0).max(1.));
    skin.text_scaled(
        text,
        label,
        0,
        [x + inset, y + (h - 22. * factor) * 0.5, w - inset - 4.],
        if command.is_some() { theme.ivory } else { theme.muted },
        factor,
        false,
    );
    if let Some(command) = command {
        hits.push(Hit {
            area,
            action: lobby::action(command),
        });
    }
}

impl Display<'_> {
    pub(crate) fn draw_prologue(
        &self,
        art: &mut Mesh,
        paper: &mut Mesh,
        surface: &mut Mesh,
        text: &mut Mesh,
        hits: &mut Vec<Hit>,
        draft: &Draft,
        country: &Opening,
        world: &World,
    ) {
        let [width, height] = self.size.map(|n| n as f32);
        let image = &ART[scene_index(country, &draft.place)];
        let aspect = width * SCENE_SIZE[1] as f32 / (height * SCENE_SIZE[0] as f32);
        let [u, v] = [0.5 * aspect.min(1.), 0.5 / aspect.max(1.)];
        art.image([0., 0., width, height], [0.5 - u, 0.5 - v, 0.5 + u, 0.5 + v], [255; 4]);

        let margin = (width * 0.025).clamp(14., 48.);
        let card_w = (width * image.safe_width).clamp(430., 680.).min(width - 2. * margin);
        let card_h = (quick_height() + 34.).min(height - 24.);
        let [horizontal, vertical] = image.anchor;
        let card_x = (width * horizontal - if horizontal >= 0.5 { card_w } else { 0. })
            .clamp(margin, width - margin - card_w);
        let card_y = (height * vertical - card_h * 0.5).clamp(12., (height - card_h - 12.).max(12.));

        paper.image([card_x, card_y, card_w, card_h], [0., 0., 1., 1.], [255, 255, 255, 210]);
        crate::skin1900::rule(surface, card_x + 8., card_y + 5., card_w - 16.);
        crate::skin1900::rule(surface, card_x + 8., card_y + card_h - 6., card_w - 16.);

        crate::skin1900::panel(surface, [card_x + 7., card_y + 7., card_w - 14., card_h - 14.]);
        self.draw_quick_choices(surface, text, hits, draft, country, world,
            [card_x + 18., card_y + 17., card_w - 36., card_h - 34.], false, None);
    }

    pub(crate) fn draw_quick_choices(
        &self, surface: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>,
        draft: &Draft, country: &Opening, world: &World,
        [left, top, width, height]: lobby::Rect, busy: bool, nav: Option<&lobby::Selection>,
    ) {
        let skin = self.skin;
        let theme = crate::skin1900::palette();
        let scale = height / (quick_height() + if draft.golden_finger.is_some() { 65. } else { 0. });
        let row = 31. * scale;
        let gap = 5. * scale;
        let right = left + width;
        let mut y = top;
        let heading = |text: &mut Mesh, label: &str, y: f32, span: f32| {
            let factor = (0.94 * scale).min((span - 1.) / skin.width(label, 0).max(1.));
            skin.text_scaled(text, label, 0, [left, y, span], theme.gold, factor, false);
        };
        let button = |surface: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>,
                      area, label: &str, command: Option<Command>, selected| {
            quick_choice(skin, surface, text, hits, area, label, command.filter(|_| !busy), selected, scale);
        };
        let inherited = polity_default_tags(&draft.polity_id).iter()
            .map(|tag| trait_label_zh(tag)).collect::<Vec<_>>().join(" · ");
        let random_w = 76. * scale;
        let remember_w = 111. * scale;
        let random_x = right - random_w - remember_w - gap;
        heading(text, &format!("快速开局 · {inherited}"), y + gap, random_x - left - gap);
        button(surface, text, hits, [random_x, y, random_w, row],
            "一键随机", Some(Command::PrologueRandom), false);
        button(surface, text, hits, [right - remember_w, y, remember_w, row],
            if draft.remember_last { "记住上次 · 开" } else { "记住上次 · 关" },
            Some(Command::PrologueToggleRemember), draft.remember_last);
        y += row + 7. * scale;

        let site = draft.site_index(country).map(|index| &country.sites[index]);
        let location = site.map_or_else(|| "本国暂无可登记的出生地".to_owned(), |site| {
            let name = skin.opening_name(world, &site.id, &site.label);
            let district = site.path.last().map(|area| skin.opening_name(world, &area.id, &area.label));
            match district {
                Some(label) if label != name => format!("出生地 · {label} / {name}"),
                _ => format!("出生地 · {name}"),
            }
        });
        let arrow = 32. * scale;
        button(surface, text, hits, [left, y, arrow, row], "<",
            site.map(|_| Command::PrologueCity(-1)), false);
        button(surface, text, hits, [left + arrow + gap, y, width - 2. * (arrow + gap), row],
            &location, nav.filter(|_| !country.sites.is_empty()).map(|_| Command::Drawer),
            nav.is_some_and(|nav| nav.drawer));
        button(surface, text, hits, [right - arrow, y, arrow, row], ">",
            site.map(|_| Command::PrologueCity(1)), false);
        y += row + 10. * scale;

        let funds = match draft.opening.family {
            wwo_character_core::Family::Poor => "拮据",
            wwo_character_core::Family::Ordinary => "普通",
            wwo_character_core::Family::Wealthy => "宽裕",
        };
        let literacy = if draft.opening.education == wwo_character_core::Education::ReadingLessons {
            "识字"
        } else { "未识字" };
        let health = match draft.health {
            Some(OpeningHealth::Strong) => "强健",
            Some(OpeningHealth::OldInjury) => "旧伤",
            Some(OpeningHealth::ProlongedIllness) => "病弱",
            None => "常规",
        };
        heading(text, &format!("出身标签 · 已选 {} 项（选 2–3 项）  家境{funds} · {literacy} · {health}",
            draft.selected_tags.len()), y, width);
        y += 24. * scale;
        let traits = opening_pickable_traits();
        let stride = (width + gap) / ORIGIN_COLUMNS as f32;
        for (i, def) in traits.iter().enumerate() {
            let x = left + (i % ORIGIN_COLUMNS) as f32 * stride;
            let top = y + (i / ORIGIN_COLUMNS) as f32 * (row + gap);
            button(surface, text, hits, [x, top, stride - gap, row], &def.label_zh,
                Some(Command::PrologueTag(i)), draft.selected_tags.contains(&def.id));
        }
        y += traits.len().div_ceil(ORIGIN_COLUMNS) as f32 * (row + gap) + gap;

        let bonus = draft.to_quick_config().opening_cash_bonus();
        let summary = draft.starter.summary_zh();
        let starter = if bonus > 0 {
            let money = wwo_map_lab::display_currency::currency(&draft.polity_id);
            format!("起手物 · 开局入账 {} · {summary}", money.localized(bonus, skin.english()))
        } else {
            format!("起手物 · {summary}")
        };
        heading(text, &starter, y, width);
        y += 24. * scale;
        let stride = (width + gap) / StarterItem::ALL.len() as f32;
        for (i, item) in StarterItem::ALL.into_iter().enumerate() {
            button(surface, text, hits, [left + i as f32 * stride, y, stride - gap, row],
                item.label_zh(), Some(Command::PrologueStarter(i)), draft.starter == item);
        }
        y += row + 10. * scale;

        if let Some(selected) = draft.golden_finger {
            heading(text, &format!("调试能力 · {}", selected.summary_zh()), y, width);
            y += 24. * scale;
            let stride = (width + gap) / GoldenFinger::ALL.len() as f32;
            for (i, item) in GoldenFinger::ALL.into_iter().enumerate() {
                button(surface, text, hits, [left + i as f32 * stride, y, stride - gap, row],
                    item.label_zh(), Some(Command::PrologueGolden(i)), selected == item);
            }
            y += row + 10. * scale;
        }

        crate::skin1900::rule(surface, left, y, width);
        let footer = 34. * scale;
        let foot = top + height - footer;
        let half = (width - gap) * 0.5;
        if nav.is_none() {
            button(surface, text, hits, [left, foot, half, footer], "返回", Some(Command::PrologueBack), false);
        } else if country.sovereign {
            button(surface, text, hits, [left, foot, half, footer], "以任职人物开局", Some(Command::Officeholder), false);
        }
        let start = if nav.is_some() { Command::Enter } else { Command::PrologueNext };
        button(surface, text, hits, [right - half, foot, half, footer],
            if skin.english() { "Start" } else { "开始" }, site.map(|_| start), site.is_some());
    }
}
