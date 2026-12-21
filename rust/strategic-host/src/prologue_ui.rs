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
const INK: [u8; 4] = [54, 33, 22, 255];
const FAINT_INK: [u8; 4] = [94, 67, 48, 255];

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
    pub golden_finger: GoldenFinger,
    pub remember_last: bool,
    pub random_nonce: u64,
    language: Option<Language>,
}

impl Draft {
    pub fn new_for_opening(
        country: usize,
        polity_id: String,
        place: String,
        language: Option<Language>,
    ) -> Self {
        let pickable = opening_pickable_traits();
        let mut selected_tags = if language.is_some() {
            vec!["poor_laborer".to_owned(), "literate".to_owned()]
        } else {
            vec!["guild_apprentice".to_owned(), "robust_body".to_owned()]
        };
        let mut starter = StarterItem::Cash;
        let mut golden_finger = GoldenFinger::InsightFulcrum;
        let mut remember_last = true;
        let mut chosen_place = place;

        if let Some(saved) = QuickOpeningConfig::load_remembered() {
            remember_last = saved.remember_last;
            starter = saved.starter;
            golden_finger = saved.golden_finger;
            if !saved.polity.is_empty() && saved.polity == polity_id && !saved.place.is_empty() {
                chosen_place = saved.place;
            }
            let valid: Vec<String> = saved
                .origin_tags
                .into_iter()
                .filter(|id| pickable.iter().any(|def| def.id == *id))
                .collect();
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

    pub fn confirm(&self) -> bool {
        true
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
        if let Some(&item) = GoldenFinger::ALL.get(index) {
            self.golden_finger = item;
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
        self.golden_finger = GoldenFinger::ALL[(next() as usize) % GoldenFinger::ALL.len()];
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

fn paper_choice(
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
    skin.paragraph(
        text,
        label,
        0,
        [x + 6., y + 4., w - 12., h - 4.],
        if command.is_some() { theme.ivory } else { theme.muted },
        scale * 0.92,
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
        let skin = self.skin;
        let image = &ART[scene_index(country, &draft.place)];
        let aspect = width * SCENE_SIZE[1] as f32 / (height * SCENE_SIZE[0] as f32);
        let [u, v] = [0.5 * aspect.min(1.), 0.5 / aspect.max(1.)];
        art.image([0., 0., width, height], [0.5 - u, 0.5 - v, 0.5 + u, 0.5 + v], [255; 4]);

        let margin = (width * 0.025).clamp(14., 48.);
        let card_w = (width * image.safe_width).clamp(430., 680.).min(width - 2. * margin);
        let scale = (height / 660.).clamp(0.82, 1.08);
        let row_h = 30. * scale;
        let gap = 6. * scale;
        let card_h = (470. * scale).min(height - 24.);
        let [horizontal, vertical] = image.anchor;
        let card_x = (width * horizontal - if horizontal >= 0.5 { card_w } else { 0. })
            .clamp(margin, width - margin - card_w);
        let card_y = (height * vertical - card_h * 0.5).clamp(12., (height - card_h - 12.).max(12.));

        paper.image([card_x, card_y, card_w, card_h], [0., 0., 1., 1.], [255, 255, 255, 210]);
        crate::skin1900::rule(surface, card_x + 8., card_y + 5., card_w - 16.);
        crate::skin1900::rule(surface, card_x + 8., card_y + card_h - 6., card_w - 16.);

        let left = card_x + 18.;
        let inner = card_w - 36.;
        let mut y = card_y + 14. * scale;

        // Header + quick controls
        skin.paragraph(text, "快速开局 · 1900", 1, [left, y, inner * 0.48, 30. * scale], INK, 1.05 * scale);
        let rand_w = 88. * scale;
        let rem_w = 112. * scale;
        paper_choice(
            skin, surface, text, hits,
            [card_x + card_w - 18. - rand_w - rem_w - 6., y, rand_w, row_h],
            "一键随机",
            Some(Command::PrologueRandom),
            false,
            scale,
        );
        paper_choice(
            skin, surface, text, hits,
            [card_x + card_w - 18. - rem_w, y, rem_w, row_h],
            if draft.remember_last { "记住上次：开" } else { "记住上次：关" },
            Some(Command::PrologueToggleRemember),
            draft.remember_last,
            scale,
        );
        y += row_h + 12. * scale;

        // Section 1: Location & inherited ethnicity/culture tags
        let polity_key = if draft.polity_id.is_empty() {
            country.id.as_str()
        } else {
            draft.polity_id.as_str()
        };
        let place_label = country
            .sites
            .iter()
            .find(|site| site.id == draft.place)
            .map_or(country.label.as_str(), |site| {
                skin.opening_name(world, &site.id, &site.label)
            });
        let inherited = polity_default_tags(polity_key)
            .into_iter()
            .map(|id| trait_label_zh(&id).to_owned())
            .collect::<Vec<_>>()
            .join(" · ");
        skin.paragraph(text, "1. 落点（自动继承民族/文化）", 0, [left, y, inner, 20. * scale], FAINT_INK, scale * 0.92);
        y += 22. * scale;
        let nav_w = 34. * scale;
        paper_choice(skin, surface, text, hits, [left, y, nav_w, row_h], "<", Some(Command::PrologueCity(-1)), false, scale);
        paper_choice(
            skin, surface, text, hits,
            [left + card_w - 36. - nav_w, y, nav_w, row_h],
            ">",
            Some(Command::PrologueCity(1)),
            false,
            scale,
        );
        let loc_text = format!("{} · {}  [{}]", country.label, place_label, inherited);
        skin.paragraph(
            text, &loc_text, 0,
            [left + nav_w + 8., y + 5. * scale, inner - 2. * nav_w - 16., row_h],
            INK, scale * 0.95,
        );
        y += row_h + 12. * scale;

        // Section 2: Origin/background tags (2-3)
        let pickable = opening_pickable_traits();
        let cash_text = match draft.opening.family {
            wwo_character_core::Family::Poor => "紧",
            wwo_character_core::Family::Ordinary => "中",
            wwo_character_core::Family::Wealthy => "宽",
        };
        let lit_text = if draft.opening.education == wwo_character_core::Education::ReadingLessons {
            "识字"
        } else {
            "未识字"
        };
        let body_text = match draft.health {
            Some(OpeningHealth::Strong) => "强健",
            Some(OpeningHealth::OldInjury) => "旧伤",
            Some(OpeningHealth::ProlongedIllness) => "病弱",
            None => "常规",
        };
        skin.paragraph(
            text,
            &format!("2. 出身标签（选 2–3 项，当前 {}）· 资金:{cash_text} · {lit_text} · {body_text}", draft.selected_tags.len()),
            0, [left, y, inner, 20. * scale], FAINT_INK, scale * 0.92,
        );
        y += 22. * scale;
        let cols = 5usize;
        let pill_w = (inner - gap * (cols as f32 - 1.)) / cols as f32;
        for (idx, def) in pickable.iter().enumerate() {
            let r = idx / cols;
            let c = idx % cols;
            let selected = draft.selected_tags.iter().any(|id| id == &def.id);
            paper_choice(
                skin, surface, text, hits,
                [left + c as f32 * (pill_w + gap), y + r as f32 * (row_h + gap), pill_w, row_h],
                &def.label_zh,
                Some(Command::PrologueTag(idx)),
                selected,
                scale,
            );
        }
        let rows = pickable.len().div_ceil(cols);
        y += rows as f32 * (row_h + gap) + 10. * scale;

        // Section 3: Starter Item (4 pick 1)
        skin.paragraph(
            text,
            &format!("3. 起手物（4 选 1）· {}", draft.starter.summary_zh()),
            0, [left, y, inner, 20. * scale], FAINT_INK, scale * 0.92,
        );
        y += 22. * scale;
        let q_w = (inner - gap * 3.) / 4.;
        for (idx, item) in StarterItem::ALL.into_iter().enumerate() {
            paper_choice(
                skin, surface, text, hits,
                [left + idx as f32 * (q_w + gap), y, q_w, row_h],
                item.label_zh(),
                Some(Command::PrologueStarter(idx)),
                draft.starter == item,
                scale,
            );
        }
        y += row_h + 12. * scale;

        // Section 4: Golden Finger (4 pick 1)
        skin.paragraph(
            text,
            &format!("4. 金手指（4 选 1）· {}", draft.golden_finger.summary_zh()),
            0, [left, y, inner, 20. * scale], FAINT_INK, scale * 0.92,
        );
        y += 22. * scale;
        for (idx, item) in GoldenFinger::ALL.into_iter().enumerate() {
            paper_choice(
                skin, surface, text, hits,
                [left + idx as f32 * (q_w + gap), y, q_w, row_h],
                item.label_zh(),
                Some(Command::PrologueGolden(idx)),
                draft.golden_finger == item,
                scale,
            );
        }

        // Footer
        let foot = card_y + card_h - 44. * scale;
        paper_choice(
            skin, surface, text, hits,
            [left, foot, 92. * scale, 32. * scale],
            "返回",
            Some(Command::PrologueBack),
            false,
            scale,
        );
        paper_choice(
            skin, surface, text, hits,
            [card_x + card_w - 18. - 120. * scale, foot, 120. * scale, 32. * scale],
            "开始",
            Some(Command::PrologueNext),
            true,
            scale,
        );
    }
}
