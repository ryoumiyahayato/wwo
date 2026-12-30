use crate::{skin1900::{self, palette}, overlay::Mesh, ui::{Action,CountryAction,CountryPanel,CountryView,Hit,Mode}, camera::Camera,
    world::{Admin,Polity,World}};
pub(crate) mod compass;
mod character_card;
pub(crate) mod mirror_avatar;
pub(crate) mod country_affairs;
pub(crate) use character_card::CharacterCard;
pub(crate) mod gameplay;
pub(crate) mod system_glyphs;
use serde::Deserialize;
use wwo_map_lab::{display_names as names, formal_bootstrap::PersonalActivity};
use wwo_map_lab::diagnostics::{Diagnostic, DiagnosticReport};
use std::{collections::HashMap, fs::File, io, path::Path};

#[derive(Default, Deserialize)]
pub struct Session {
    #[serde(skip)] pub observer: bool,
    pub player:String, pub polity:String, pub coordinates:Vec<f64>, pub place:String,
    #[serde(default)] pub clock_ack:u64,
    pub hour:u32, pub minute:u32, pub paused:bool, pub speed:u32,
    #[serde(default)] pub total_minutes:u64,
    #[serde(default)] pub rust_clock: Option<RustClock>,
    pub finance:Finance, pub technology:Technology, pub messages:Vec<Message>,
    #[serde(default)] pub activities: Option<Activities>,
    pub slots:Vec<Slot>, pub slot_open:bool, pub slot_error:String,
    #[serde(default)] pub market:Option<crate::market_ui::Market>,
    #[serde(default)] pub property:Vec<crate::market_ui::Holding>,
    #[serde(default)] pub property_feedback: String,
    #[serde(default)] pub relations:Option<Relations>,
    #[serde(default)] pub transport:Option<crate::transport_ui::TransportView>,
    #[serde(default)] pub character:Option<Character>,
    #[serde(default)] pub training:String,
    #[serde(default)] pub departure:String,
    #[serde(default)] pub saving:bool,
}
fn slot_readable_default() -> bool { true }

#[derive(Deserialize)]
pub struct Activities {
    scheduled: Option<PersonalActivity>,
    pub lesson: bool,
    pub rest: bool,
    pub read_notice: bool,
    oral_notice: Option<String>,
    #[serde(default)] oral_work: Option<OralWork>,
    #[serde(default)] oral_work_feedback: Option<OralWorkFeedback>,
}

#[derive(Deserialize)]
struct OralWork {
    employer: String,
    employer_english: String,
    #[serde(default)] referred: bool,
    hours: i64,
    wage_per_hour: i64,
    #[serde(default)] wage_polity: Option<String>,
    wage_delay: i64,
    action: String,
    revision: u64,
    state: OralWorkState,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum OralWorkState {
    Offer { vacancies: usize, confirming: bool },
    Contract { booked: bool, present: bool, can_book: bool },
}

#[derive(Clone, Copy, Deserialize, serde::Serialize)]
pub(crate) enum OralWorkFeedback {
    Signed,
    Unavailable,
}

impl Activities {
    pub fn oral_work_action(&self, revision: u64) -> Option<&str> {
        let work = self.oral_work.as_ref()?;
        let enabled = match work.state {
            OralWorkState::Offer { vacancies, confirming } => vacancies > 0 && !confirming,
            OralWorkState::Contract { booked, present, can_book } => !booked && present && can_book,
        };
        (work.revision == revision && enabled).then_some(work.action.as_str())
    }

    pub(crate) fn refresh_oral_work_booking(&mut self, eligible: impl FnOnce() -> bool) {
        if let Some(OralWork { state: OralWorkState::Contract { can_book, .. }, .. }) = self.oral_work.as_mut() {
            *can_book = eligible();
        }
    }
}

#[derive(Deserialize)]
pub struct RustClock {
    #[serde(rename = "world")] pub _world: String,
    #[serde(rename = "tick_ack")] pub _tick_ack: u64,
}
#[derive(Default, Deserialize)]
pub struct Finance {pub summary:String,pub page:usize,pub more:bool,pub rows:Vec<Receipt>}
#[derive(Deserialize)]
pub struct Receipt {description:String,amount:String}
#[derive(Default, Deserialize)]
pub struct Technology {
    country:String,foundation:Vec<Foundation>,public_country:String,public_foundation:Vec<Foundation>,
    project_active:bool,milestones:Vec<Milestone>,
}
#[derive(Deserialize)]
struct Foundation {title:String,description:String,kind:String}
#[derive(Deserialize)]
struct Milestone {title:String,kind:String,effect:String,date:String}
#[derive(Deserialize)]
pub struct Message {source:String,received_at:String,text:String,pub action:String}
#[derive(Clone, Deserialize, serde::Serialize)]
pub struct Slot {
    pub slot: u8,
    pub name: String,
    pub empty: bool,
    #[serde(default = "slot_readable_default")]
    pub can_read: bool,
    pub description: String,
    #[serde(default)]
    pub preview: Option<SlotPreview>,
    #[serde(default)]
    pub diagnostic: Option<SlotDiagnostic>,
}

#[derive(Clone, Deserialize, serde::Serialize)]
pub struct SlotPreview {
    pub game_time: String,
    pub polity: String,
    pub country: String,
    pub player_country: bool,
    pub build: Option<u64>,
}

#[derive(Clone, Deserialize, serde::Serialize)]
pub struct SlotDiagnostic {
    pub report: DiagnosticReport,
    pub report_path: Option<String>,
    #[serde(default)]
    pub report_write_errors: Vec<String>,
}

impl SlotDiagnostic {
    pub(crate) fn details(&self) -> String {
        let mut details = format!("存档槽位诊断；游戏可以继续运行。\n\n{}", self.report);
        match &self.report_path {
            Some(path) => details.push_str(&format!("\n本地诊断报告：{path}\n")),
            None => details.push_str("\n本地诊断报告未能保存。\n"),
        }
        for error in &self.report_write_errors {
            details.push_str(&format!("报告保存位置不可用：{error}\n"));
        }
        details
    }
}
#[derive(Deserialize)]
pub struct Relations {
    pub selected:String,pub rows:Vec<Relation>,
    #[serde(default)] pub drawer:String,
    #[serde(default)] has_work:bool,
    #[serde(default)] has_local:bool,
    #[serde(default)] work_title:String,
    #[serde(default)] work_feedback:String,
    #[serde(default)] pub work_revision:u64,
    #[serde(default)] pub work:Vec<WorkSummary>,
    #[serde(default)] pub confirmation:Option<WorkConfirmation>,
}
#[derive(Deserialize)]
pub struct Relation {pub id:String,label:String,role:String,kind:String,place:String,basis:String}
#[derive(Deserialize)]
pub struct WorkSummary {label:String,details:Vec<String>,#[serde(default)] pub actions:Vec<WorkAction>}
#[derive(Deserialize)]
pub struct WorkAction {label:String,pub id:String, pub enabled:bool}
#[derive(Deserialize)]
pub struct WorkConfirmation {title:String,body:String}
#[derive(Deserialize, serde::Serialize)]
pub struct Character {
    #[serde(flatten)] profile: wwo_character_core::PersonView,
    #[serde(default)] card: CharacterCard,
    settled_day: u32,
    #[serde(default)] location: Option<String>,
    #[serde(default)] in_transit: bool,
    #[serde(default)] assessment: Option<Assessment>,
    #[serde(default)] pub oral_contacts: Vec<String>,
    #[serde(default)] pub oral_referral: Option<OralReferral>,
}

impl Character {
    fn display_name(&self, english: bool) -> Option<&str> {
        let name = self.profile.name.trim();
        if !names::is_placeholder(name) && !names::is_machine_id(name) {
            return Some(name);
        }
        names::entity_ref("people", &self.profile.id, english)
            .or_else(|| names::entity_ref("people", &self.profile.id, !english))
    }
}

#[derive(Deserialize, serde::Serialize)]
pub struct OralReferral { pub id: String, label: String }
#[derive(Deserialize, serde::Serialize)]
struct Assessment { explanation: Vec<String> }

impl Session {
    pub fn valid(&self)->bool {
        let identity = if self.observer {
            self.player.is_empty() && self.polity.is_empty() && self.place.is_empty() && self.coordinates.is_empty()
        } else { self.player.starts_with("person:") };
        identity && self.hour<24 && self.minute<60 && (1..=4).contains(&self.speed)
            && (self.coordinates.is_empty() || (self.coordinates.len()==2 && self.coordinates[0].abs()<=180. && self.coordinates[1].abs()<=90.))
    }
}
pub(crate) const HUD_TYPE_WIDTH: u32 = 2048;
pub(crate) const HUD_TYPE_BASE_HEIGHT: u32 = 2048;
pub(crate) const PACKED_TYPE_HEIGHT: u32 = HUD_TYPE_BASE_HEIGHT + 160;
pub(crate) const HUD_TYPE_HEIGHT: u32 = PACKED_TYPE_HEIGHT + system_glyphs::CELL * system_glyphs::ROWS;
const HUD_FONT_EMS: [f32; 8] = [15., 20., 24., 13., 10., 13., 11., 12.];

#[derive(Clone, Copy)]
pub(crate) struct HudGlyph {
    rect: [f32; 4],
    pub(crate) advance: f32,
    scale: f32,
    baseline_shift: f32,
}

impl HudGlyph {
    fn at_em([u, v, w, h, advance]: [f32; 5], source_em: f32, target_em: f32) -> Self {
        let scale = target_em / source_em;
        // Both atlases use a 2px pen inset and an em + 2 baseline in source pixels.
        Self { rect: [u, v, w, h], advance: advance * scale, scale,
            baseline_shift: target_em + 2. - (source_em + 2.) * scale }
    }

    pub(crate) fn map_quad(self) -> ([f32; 4], [f32; 4]) {
        let [u, v, w, h] = self.rect;
        ([-2. * self.scale, self.baseline_shift, w * self.scale, h * self.scale],
         [u / HUD_TYPE_WIDTH as f32, v / HUD_TYPE_HEIGHT as f32,
          (u + w) / HUD_TYPE_WIDTH as f32, (v + h) / HUD_TYPE_HEIGHT as f32])
    }

    fn draw(self, mesh: &mut Mesh, [pen, top]: [f32; 2], scale: f32,
            [left, right]: [f32; 2], color: [u8; 4]) {
        let [u, v, w, h] = self.rect;
        let pixel = self.scale * scale;
        let x = pen - 2. * pixel;
        let y = top + self.baseline_shift * scale;
        let (x,y) = if pixel==1. { (x.round(),y.round()) } else { (x,y) };
        let start = x.max(left);
        let end = (x + w * pixel).min(right);
        if end <= start { return; }
        mesh.image([start, y, end - start, h * pixel], [
            (u + (start - x) / pixel) / HUD_TYPE_WIDTH as f32,
            v / HUD_TYPE_HEIGHT as f32,
            (u + (end - x) / pixel) / HUD_TYPE_WIDTH as f32,
            (v + h) / HUD_TYPE_HEIGHT as f32,
        ], color);
    }
}

pub struct Skin {
    art:HashMap<String,[f32;4]>,
    glyphs: HashMap<(usize, char), [f32; 5]>,
    resolved_glyphs: std::cell::RefCell<HashMap<(usize, char), HudGlyph>>,
    pub map_symbols:HashMap<String,MapSymbol>,
    english:bool,
    messages:HashMap<String,String>,
    fragments:Vec<(String,String)>,
    geography:GeographyNames,
}
#[derive(Default,Deserialize)]
struct GeographyNames {
    names:HashMap<String,LocalizedName>,
    directories:HashMap<String,Vec<String>>,
}
#[derive(Deserialize)]
struct LocalizedName {zh:String,en:String}
pub struct AdminRecord<'a> {
    pub name: &'a str,
    pub original: &'a str,
    pub boundary: Option<usize>,
    pub source: Option<&'a str>,
}
#[derive(Deserialize)]
pub struct MapSymbol {
    pub priority:u32,
    pub region_max_mpp:f64,
    pub world:bool,
    pub world_max_mpp:f64,
}


fn read_skin_json<T: serde::de::DeserializeOwned>(
    root: &Path, name: &str, module: &str, required: bool, report: &mut DiagnosticReport,
) -> Option<T> {
    let path = root.join(name);
    let result = File::open(&path)
        .and_then(|file| serde_json::from_reader(file).map_err(io::Error::from));
    match result {
        Ok(value) => Some(value),
        Err(error) if !required && error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => {
            report.push(Diagnostic::error(
                "ui.catalogue.read", module, "asset-load", "界面资料无法加载", error,
            ).with_path(&path).with_expected(format!("有效的 {name} JSON")));
            None
        }
    }
}

impl Skin {
    pub fn open(root:&Path)->io::Result<Self>{
        let mut report = DiagnosticReport::new("asset-load");
        let messages:HashMap<String,String> = read_skin_json(
            root, "messages-en-r68.json", "ui.localization", false, &mut report,
        ).unwrap_or_default();
        let mut fragments:Vec<_>=messages.iter().filter(|(key,_)|key.trim().chars().count()>=2&&!key.contains('%'))
            .map(|(key,value)|(key.clone(),value.clone())).collect();
        fragments.sort_by(|a,b|b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
        let art: Option<HashMap<String, [f32; 4]>> = read_skin_json(
            root, "hud-art.json", "ui.hud_art", true, &mut report,
        );
        let mut glyphs: Option<HashMap<String, [f32; 5]>> = read_skin_json(
            root, "hud-type.json", "ui.hud_text", true, &mut report,
        );
        match serde_json::from_str::<HashMap<String, [f32; 5]>>(
            include_str!("../../../data/character/hud-glyphs.json"),
        ) {
            Ok(supplemental) => {
                if let Some(glyphs) = &mut glyphs {
                    for (key, glyph) in supplemental { glyphs.entry(key).or_insert(glyph); }
                }
            }
            Err(error) => report.push(Diagnostic::error(
                "ui.hud_text.embedded_catalogue", "ui.hud_text", "asset-load",
                "程序内嵌补充字库无法加载，需要匹配的程序构建", error,
            ).embedded("data/character/hud-glyphs.json")),
        }
        let map_symbols: HashMap<String, MapSymbol> = read_skin_json(
            root, "map-symbols.json", "ui.map_symbols", false, &mut report,
        ).unwrap_or_default();
        let geography = read_skin_json(
            root, "hud-geography.json", "ui.geography", false, &mut report,
        ).unwrap_or_default();
        if let Some(art) = &art {
            let mut required: std::collections::BTreeSet<String> = [
                "clock", "portrait", "accounts", "belongings", "relations", "messages",
                "crest", "country_crest", "market_crest",
            ].into_iter().map(str::to_owned).collect();
            // Stations use map_markers::glyph; every other catalogue marker can
            // reach ui::place_symbols' map_{kind} sprite lookup.
            required.extend(map_symbols.keys().filter(|key| key.as_str() != "station")
                .map(|key| format!("map_{key}")));
            for key in required {
                if !art.contains_key(&key) {
                    report.push(Diagnostic::error(
                        "ui.hud_art.missing_sprite", "ui.hud_art", "asset-load",
                        "界面或地图图标无法绘制", "缺少必需图标键",
                    ).with_path(&root.join("hud-art.json")).with_record(key.clone())
                        .with_dependency(format!("Skin::tinted_sprite -> {key}")));
                }
            }
        }
        if let Some(glyphs) = &glyphs {
            // Other sizes intentionally contain only dates/settings text and
            // use size 0 or the system font before falling back to these keys.
            for font in 0..3 {
                let key = format!("{font}:?");
                if !glyphs.contains_key(&key) {
                    report.push(Diagnostic::error(
                        "ui.hud_text.missing_fallback", "ui.hud_text", "asset-load",
                        "遇到未收录文字时无法绘制替代字形", "缺少必需替代字形",
                    ).with_path(&root.join("hud-type.json")).with_record(key.clone())
                        .with_dependency(format!("Skin::glyph -> {key}")));
                }
            }
        }
        if report.has_errors() { return Err(report.into_io()); }
        let glyphs = glyphs.unwrap_or_default().into_iter().filter_map(|(key, glyph)| {
            let (font, character) = key.split_once(':')?;
            let number = font.parse::<usize>().ok()?;
            let mut characters = character.chars();
            let ch = characters.next()?;
            (number < HUD_FONT_EMS.len() && font.len() == 1 && characters.next().is_none())
                .then_some(((number, ch), glyph))
        }).collect();
        Ok(Self { art: art.unwrap_or_default(), glyphs, resolved_glyphs: Default::default(),
            map_symbols, geography, english: false, messages, fragments })
    }
    pub fn set_english(&mut self,value:bool){self.english=value;}
    pub fn english(&self)->bool {self.english}
    pub(crate) fn military_keys(&self)->&'static str {
        self.choose("J  征募 100 人      K  选择军团      M  行军", "J  Recruit 100      K  Select army      M  March")
    }
    pub fn choose<'a>(&self,zh:&'a str,en:&'a str)->&'a str {if self.english {en}else{zh}}
    pub(crate) fn geographic_name<'a>(&'a self,id:&str)->Option<&'a str>{
        let record=self.geography.names.get(id)?;
        [self.choose(&record.zh, &record.en), self.choose(&record.en, &record.zh)]
            .into_iter().find(|name| !names::is_placeholder(name) && !names::is_machine_id(name))
    }
    pub fn country_name<'a>(&'a self,p:&'a Polity)->&'a str {
        names::entity_ref("political_units", &p.id, self.english)
            .or_else(|| self.geographic_name(&p.map_id()))
            .unwrap_or_else(|| names::safe_label(self.choose(&p.name_zh, &p.name), true,
                names::safe_label(self.choose(&p.name, &p.name_zh), true, "")))
    }
    pub fn division_name<'a>(&'a self,admin:&'a Admin)->&'a str {
        names::entity_ref("admin1", &admin.id, self.english)
            .or_else(|| self.geographic_name(&admin.id))
            // Untranslated grassroots records keep their historical source names.
            .unwrap_or_else(|| names::safe_label(&admin.name, true, ""))
    }
    pub(crate) fn opening_name<'a>(&'a self, world: &'a World, id: &str, fallback: &'a str) -> &'a str {
        if let Some(name) = names::place_ref(id, self.english)
            .or_else(|| names::entity_ref("admin1", id, self.english))
            .or_else(|| self.geographic_name(id)) { return name; }
        if !self.english {
            if let Some(place) = world.places.iter().find(|place| place.id == id
                && !names::safe_label(&place.name_zh, false, "").is_empty()) {
                return &place.name_zh;
            }
        }
        names::safe_label(fallback, true, names::place_ref(id, !self.english).unwrap_or_default())
    }

    pub(crate) fn wrapped_lines(&self, text: &str, font: usize, width: f32, scale: f32) -> Vec<String> {
        let text = self.localized(text);
        self.wrapped_lines_raw(&text, font, width, scale)
    }

    pub(crate) fn wrapped_lines_raw(&self, text: &str, font: usize, width: f32, scale: f32) -> Vec<String> {
        let mut rest = text.trim();
        let mut lines = Vec::new();
        while !rest.is_empty() {
            let mut used = 0.;
            let mut end = 0;
            let mut word_end = 0;
            for (start, ch) in rest.char_indices() {
                let advance = self.glyph(font, ch).advance * scale;
                if ch.is_whitespace() && !rest[start..].trim_start().starts_with(cjk_closing_punctuation) { word_end = end; }
                if end > 0 && (ch == '\n' || used + advance > width) { break; }
                used += advance;
                end = start + ch.len_utf8();
                if cjk_character(ch) && !rest[end..].starts_with(cjk_closing_punctuation) { word_end = end; }
            }
            if end < rest.len() && word_end > 0 && !rest[end..].starts_with('\n') { end = word_end; }
            lines.push(rest[..end].trim().to_owned());
            rest = rest[end..].trim_start();
        }
        lines
    }

    fn admin_records<'a>(&'a self, world: &'a World, polity: &'a Polity)
        -> impl Iterator<Item = AdminRecord<'a>>
    {
        let boundaries = world.admin_for(polity).map(move |(index, record)| AdminRecord {
            name: self.division_name(record),
            original: &record.name,
            boundary: Some(index),
            source: record.registration().map(|registration| registration.source_title.as_str()),
        }).filter(|record| !record.name.is_empty());
        let names = self.geography.directories.get(&polity.id).into_iter().flatten()
            .filter_map(move |id| {
                if world.admin_for(polity).any(|(_, record)| record.id == *id) { return None; }
                let original = &self.geography.names.get(id)?.en;
                Some(AdminRecord { name: self.geographic_name(id)?, original, boundary: None, source: None })
            });
        boundaries.chain(names)
    }

    pub fn admin_count(&self, world: &World, polity: &Polity) -> usize {
        self.admin_records(world, polity).count()
    }

    pub fn admin_record<'a>(&'a self, world: &'a World, polity: &'a Polity, index: usize)
        -> Option<AdminRecord<'a>>
    {
        self.admin_records(world, polity).nth(index)
    }
    fn localized<'a>(&'a self,value:&'a str)->std::borrow::Cow<'a,str> {
        use std::borrow::Cow;
        if names::is_diagnostic_text(value) {return Cow::Borrowed(value);}
        if !self.english {return Cow::Owned(names::text(value, false));}
        if let Some(translated)=self.messages.get(value) {return Cow::Borrowed(translated);}
        if !value.chars().any(|c|('\u{3400}'..='\u{9fff}').contains(&c)){return Cow::Borrowed(value);}
        let mut result=value.to_owned();
        for (from,to) in &self.fragments {
            if result.contains(from){result=result.replace(from,to);}
        }
        Cow::Owned(result.replace('：',": ").replace('，',", ").replace('、',", ")
            .replace('。',".").replace('（'," (").replace('）',")").replace('／'," / "))
    }
    pub fn sprite(&self,mesh:&mut Mesh,name:&str,area:[f32;4]){
        self.tinted_sprite(mesh,name,area,[255;4]);
    }
    pub(crate) fn tinted_sprite(&self,mesh:&mut Mesh,name:&str,area:[f32;4],tint:[u8;4]){
        let [u,v,w,h]=self.art[name];
        mesh.image(area,[(u+0.5)/1024.,(v+0.5)/1024.,(u+w-0.5)/1024.,(v+h-0.5)/1024.],tint);
    }
    fn glyph(&self, font: usize, ch: char) -> HudGlyph {
        let key = (font, ch);
        // Layout and draw use the same resolved metrics, including fallback
        // font scale and baseline, without acquiring a second system glyph.
        if let Some(&glyph) = self.resolved_glyphs.borrow().get(&key) {
            return glyph;
        }
        let target = HUD_FONT_EMS[font];
        let packed = std::iter::once(font).chain([0, 1, 2].into_iter().filter(|&f| f != font))
            .find_map(|source| {
                self.glyphs.get(&(source, ch))
                    .map(|&entry| HudGlyph::at_em(entry, HUD_FONT_EMS[source], target))
            });
        if let Some(glyph) = packed.or_else(|| system_glyphs::lookup(ch)
            .map(|entry| HudGlyph::at_em(entry, system_glyphs::EM as f32, target)))
        {
            self.resolved_glyphs.borrow_mut().insert(key, glyph);
            return glyph;
        }
        let fallback = font.min(2);
        HudGlyph::at_em(self.glyphs[&(fallback, '?')], HUD_FONT_EMS[fallback], target)
    }

    pub(crate) fn width(&self, s: &str, font: usize) -> f32 {
        self.localized(s).chars().take_while(|&ch| ch != '\n').map(|ch| self.glyph(font, ch).advance).sum()
    }

    pub(crate) fn search_input(&self, query: &str, width: f32) -> String {
        // Measure literal input in the same font as text_raw. Keep the caret
        // and whole UTF-8 characters when the start scrolls out of view.
        let room=width-1.-self.glyph(1,'_').advance;
        let mut used=query.chars().map(|ch|self.glyph(1,ch).advance).sum::<f32>();
        if used<=room {return format!("{query}_");}
        used+=self.glyph(1,'…').advance;
        for (i,ch) in query.char_indices() {
            used-=self.glyph(1,ch).advance;
            if used<=room {return format!("…{}_",&query[i+ch.len_utf8()..]);}
        }
        "_".to_owned()
    }

    pub(crate) fn country_label_text<'a>(&'a self, name: &'a str) -> std::borrow::Cow<'a, str> {
        self.localized(name)
    }

    pub(crate) fn country_label_fallback_glyph(&self, ch: char) -> HudGlyph {
        self.glyph(0, ch)
    }

    pub(crate) fn text(&self, mesh: &mut Mesh, s: &str, font: usize,
                       position: [f32; 2], limit: f32, color: [u8; 4]) {
        self.text_raw(mesh, &self.localized(s), font, position, limit, color);
    }

    pub(crate) fn text_raw(&self, mesh: &mut Mesh, s: &str, font: usize,
                           [x, y]: [f32; 2], limit: f32, color: [u8; 4]) {
        self.draw_line(mesh, s, font, [x, y, limit], color, 1., false, false);
    }

    pub(crate) fn text_scaled(&self, mesh: &mut Mesh, s: &str, font: usize,
                              bounds: [f32; 3], color: [u8; 4], scale: f32, right: bool) {
        self.draw_line(mesh, &self.localized(s), font, bounds, color, scale, right, false);
    }

    pub(crate) fn tab_label(&self, mesh: &mut Mesh, label: &str, [x, y, w, h]: [f32; 4], color: [u8; 4]) {
        let width = self.width(label, 0).max(1.);
        let scale = ((w - 7.) / width).clamp(0., 1.);
        self.text_scaled(mesh, label, 0,
            [x + (w - width * scale) * 0.5, y + (h - 18. * scale) * 0.5, width * scale + 1.],
            color, scale, false);
    }

    fn draw_line(&self, mesh: &mut Mesh, s: &str, font: usize, [x, y, width]: [f32; 3],
                 color: [u8; 4], scale: f32, right: bool, more_lines: bool) {
        if !(width > 0. && scale > 0.) { return; }
        let (line, following) = s.split_once('\n').map_or((s, false), |(line, rest)| (line, !rest.is_empty()));
        let mut glyphs: Vec<_> = line.trim_end().chars().map(|ch| self.glyph(font, ch)).collect();
        let limit = width / scale;
        let mut used: f32 = glyphs.iter().map(|glyph| glyph.advance).sum();
        if more_lines || following || used > limit {
            let ellipsis = self.glyph(font, '…');
            let mut prefix = 0.;
            let count = glyphs.iter().take_while(|glyph| {
                prefix += glyph.advance;
                prefix + ellipsis.advance <= limit
            }).count();
            if ellipsis.advance > limit { return; }
            glyphs.truncate(count);
            glyphs.push(ellipsis);
            used = glyphs.iter().map(|glyph| glyph.advance).sum();
        }
        let left = if right { x - width } else { x };
        let end = left + width;
        let mut pen = if right { end - used * scale } else { left };
        for glyph in glyphs {
            glyph.draw(mesh, [pen, y], scale, [left, end], color);
            pen += glyph.advance * scale;
        }
    }

    /// Fit a complete name and any attached title into one or two lines.
    pub(crate) fn person_name(&self, mesh: &mut Mesh, value: &str, font: usize,
                             [x, y, width, height]: [f32; 4], color: [u8; 4], max_scale: f32) -> f32 {
        if width <= 1. || height <= 0. || max_scale <= 0. { return 0.; }
        let value = self.localized(value).replace(['\r', '\n'], " ");
        let name = value.trim();
        if name.is_empty() { return 0.; }
        let measure = |line: &str| line.chars().map(|ch| self.glyph(font, ch).advance).sum::<f32>();
        let total = measure(name);
        let available = width - 1.;
        let mut split = None;
        let em = HUD_FONT_EMS[font];
        let (line_height, step) = (em + 7., em + 5.);
        if total * max_scale.min(height / line_height) > available {
            let mut prefix = 0.;
            let mut preferred = (0, f32::INFINITY);
            let mut balanced = (0, f32::INFINITY);
            for (start, ch) in name.char_indices() {
                let advance = self.glyph(font, ch).advance;
                prefix += advance;
                let end = start + ch.len_utf8();
                if end == name.len() { break; }
                let left = if ch.is_whitespace() { prefix - advance } else { prefix };
                let span = left.max(total - prefix);
                if span < balanced.1 { balanced = (end, span); }
                if (ch.is_whitespace() || matches!(ch, '·' | '・' | '-' | '‐' | '‑' | '–'))
                    && span < preferred.1 {
                    preferred = (end, span);
                }
            }
            if balanced.0 != 0 {
                let end = if preferred.1 <= (available / max_scale).max(balanced.1 * 1.2) {
                    preferred.0
                } else {
                    balanced.0
                };
                split = Some((name[..end].trim_end(), name[end..].trim_start()));
            }
        }
        let (first, second) = split.unwrap_or((name, ""));
        let span = if second.is_empty() { total } else { measure(first).max(measure(second)) };
        let block_height = if second.is_empty() { line_height } else { line_height + step };
        let scale = max_scale.min(height / block_height).min(available / span.max(1.));
        self.draw_line(mesh, first, font, [x, y, width], color, scale, false, false);
        if !second.is_empty() {
            self.draw_line(mesh, second, font, [x, y + step * scale, width], color, scale, false, false);
        }
        block_height * scale
    }

    pub(crate) fn paragraph(&self, mesh: &mut Mesh, s: &str, font: usize,
                            [left, top, width, height]: [f32; 4], color: [u8; 4], scale: f32) {
        if !(width > 0. && scale > 0.) { return; }
        let em = HUD_FONT_EMS[font];
        let line_height = (em + 7.) * scale;
        let step = (em + 5.) * scale;
        if height < line_height { return; }
        let limit = 1 + ((height - line_height) / step).floor() as usize;
        let lines = self.wrapped_lines_raw(&self.localized(s), font, width, scale);
        for (index, line) in lines.iter().take(limit).enumerate() {
            self.draw_line(mesh, line, font, [left, top + index as f32 * step, width],
                color, scale, false, index + 1 == limit && lines.len() > limit);
        }
    }
}

fn cjk_character(ch: char) -> bool {
    matches!(ch, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'
        | '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{323af}')
}

fn cjk_closing_punctuation(ch: char) -> bool {
    "。，、；：？！）》」』】”’".contains(ch)
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum Page {#[default] Map,Finance,Technology,Market,Property,Relations,Character,Travel}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum Menu {#[default] None,System,Settings,Save,Load,Overwrite(u8),Departure}
impl Menu {
    pub fn modal(self)->bool {matches!(self,Self::Settings|Self::Save|Self::Load|Self::Overwrite(_)|Self::Departure)}
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum Tech {#[default] Capacity,Chronicle,Public}
// A quotation-book visit is local to this HUD, not to the saved market.
pub(crate) struct QuoteOrigin {
    pub scope:String, pub polity:String, pub market:String, pub region:String,
    pub good:String, pub first:usize,
}

#[derive(Default)]
pub struct Hud {
    pub(crate) quote_origin:Option<QuoteOrigin>,
    pub(crate) affairs: country_affairs::Cache,
    pub(crate) floating: crate::ui::floating::Layout,
    pub desk: gameplay::Desk,
    pub page:Page,pub menu:Menu,pub messages:bool,pub message_offset:usize,pub message_line:usize,pub tech:Tech,pub milestone:usize,
    pub(crate) compass:compass::Compass,
    pub clock_origin:Option<[f64;2]>,
    pub(crate) day_closing:bool,
    pub mechanical:crate::mechanical::Mechanical,
    pub waiting_slot:bool,pub fullscreen:bool,pub clock_drag:Option<f32>,pub military_grid:bool,
    pub market_offset:usize,pub market_chooser:Option<&'static str>,pub quantity:Option<String>,pub purchase_token:Option<u64>,
    pub contacts_open: bool,
    pub(crate) crisis_badge: std::cell::Cell<usize>,
    pub transport_detail_expanded: bool,
    pub transport_steps: bool,
    pub market_map: bool,
    pub market_search: Option<String>,
    pub transport_directory: Option<String>,
    pub transport_category: usize,
    pub lot_offset: usize,
    pub transport_lots_open: bool,
    pub volume:u8,pub english:bool,pub volume_drag:bool,
    pub reduce_opening_motion:bool,
    pub map_style_theme:crate::interface::MapStyleTheme,
}
impl Hud {
    pub(crate) fn drawer_kind(&self) -> crate::ui::floating::Kind {
        use crate::ui::floating::Kind;
        match self.desk.drawer {
            gameplay::Drawer::Region(_) => Kind::Drawer,
            drawer => Kind::Desk(drawer),
        }
    }
    pub(crate) fn page_kind(&self,session:Option<&Session>)->crate::ui::floating::Kind {
        if self.page==Page::Market {
            return crate::market_ui::panel_kind(session.and_then(|s|s.market.as_ref()));
        }
        crate::ui::floating::Kind::Page(self.page)
    }
    pub(crate) fn menu_kind(&self)->crate::ui::floating::Kind {
        crate::ui::floating::Kind::Menu(match self.menu {
            Menu::Overwrite(_)=>Menu::Overwrite(0),
            menu=>menu,
        })
    }
    fn register_bounds(&self, size: [u32;2]) -> [f32;4] {
        let kind=crate::ui::floating::Kind::Desk(gameplay::Drawer::Register);
        let mut rect=self.floating.bounds(kind,size,gameplay::drawer_rect(size));
        // Keep the title under the original grab point. Only borrow space
        // below it on short windows, clear of the portrait and bottom strip.
        let reserve=if rect[0]<154. {190.} else {96.};
        let room=size[1] as f32-rect[1].max(96.)-reserve;
        let target=66.+5.*gameplay::REGISTER_ROW_HEIGHT+51.;
        rect[3]=rect[3].max(room.min(target));
        rect
    }
    pub(crate) fn drawer_bounds(&self, size: [u32;2]) -> [f32;4] {
        if self.desk.drawer == gameplay::Drawer::Register {
            return self.register_bounds(size);
        }
        let mut rect = gameplay::drawer_rect(size);
        if self.desk.drawer == gameplay::Drawer::Council {
            let [width, height] = size.map(|n| n as f32);
            let w = (width - 44.).clamp(300., 956.);
            let h = (height - 162.).clamp(280., 744.);
            let origin_x = ((width - w) * 0.5).max(8.);
            let origin_y = ((height - h) * 0.5).max(8.);
            return self.floating.bounds(self.drawer_kind(), size, [origin_x, origin_y, w, h]);
        }
        if self.desk.drawer == gameplay::Drawer::Events {
            // Fit seven 24 px log lines on short windows, leaving the
            // default 96 px top offset and the lower map controls clear.
            let room=size[1] as f32-2.*96.;
            rect[3]=rect[3].max(room.min(66.+7.*24.+54.));
        }
        if self.desk.drawer == gameplay::Drawer::Forces {
            if let Some((_, needed)) = self.desk.forces_height.get().filter(|(screen, _)| *screen == size) {
                if needed<=rect[3] {
                    rect[3]=needed;
                } else {
                    // Check the old origin before growing. Do not move a
                    // dragged fleet sheet to make it fit over the map controls.
                    let [x,y,_,_]=self.floating.bounds(self.drawer_kind(),size,rect);
                    let reserve=if x<154. {190.} else {96.};
                    if y+needed<=size[1] as f32-reserve {rect[3]=needed;}
                }
            }
        }
        if self.desk.drawer == gameplay::Drawer::Commerce && rect[3] < 372. {
            // Leave the bottom navigation strip free on short windows.
            let available = [size[0], size[1].saturating_sub(96)];
            rect[3] = 372_f32.min(available[1] as f32);
            return self.floating.bounds(self.drawer_kind(), available, rect);
        }
        self.floating.bounds(self.drawer_kind(),size,rect)
    }
    pub(crate) fn country_bounds(&self, country: CountryPanel, size: [u32;2]) -> [f32;4] {
        self.floating.bounds(crate::ui::floating::Kind::Country,size,country.rect(size))
    }
}
#[derive(Clone,Copy)]
pub enum Command {
    Gameplay(gameplay::Control),
    Page(Page),Menu(Menu),Compass,MapSeal(Mode),Messages,MessageScroll(i32),Technology(Tech),Milestone(usize),
    FinancePage(usize),Clock(u32),Player,LocatePlayer,PlayerCountry,Slot(u8),SlotDiagnostic(u8),ConfirmSlot(u8),MessageLink(usize),
    Labels,Fullscreen,MilitaryGrid,Quit,PlayerMarker,Volume(u8),Language(bool),MapTheme(crate::interface::MapStyleTheme),
    Market(&'static str,usize),MarketScroll(i32),
    Transport(&'static str,usize),
    TransportDetail(usize),ToggleTransportDetail,CloseTransportDetail,
    TransportDirectory,TransportCategory(usize),TransportSteps,TransportLots,
    Training(&'static str),
    PortraitAction(usize),Relation(Option<usize>),RelationDrawer(&'static str),RelationCouncil,
    WorkAction(usize,usize,u64),OralWorkAction(u64),Contacts,OralReferral,WorkConfirm(bool),
    Consume(usize),
    PersonalActivity(PersonalActivity),
    Lobby(crate::lobby::Command),Departure(&'static str),
}
// Fixed contrast for drawing over the world, independent of panel materials.
pub(crate) const IVORY:[u8;4]=[237,227,202,255];

fn polity_status<'a>(skin:&Skin,p:&'a Polity)->&'a str {
    let (zh,en)=match p.status.as_str() {
        "sovereign"|"independent_state"=>("主权国家","Sovereign state"),
        "colony"=>("殖民地","Colony"),
        "protectorate"|"protected_territory"=>("保护地","Protectorate"),
        "dependency"=>("属地","Dependency"),
        "dominion"=>("自治领","Dominion"),
        "condominium"=>("共管领地","Condominium"),
        "contested"=>("争议地区","Disputed territory"),
        "occupied"=>("占领区","Occupied territory"),
        "COMPANY_ADMINISTRATION"=>("公司管理参考","Company administration"),
        "LOCAL_ADMINISTRATION"=>("地方行政参考","Local administration"),
        "LOCAL_DYNASTIC_ADMINISTRATION"=>("地方王朝行政参考","Local dynastic administration"),
        "MACRO_DISPLAY_AGGREGATE"=>("区域显示参考","Regional map reference"),
        "PROTECTED_LOCAL_AUTHORITIES"|"PROTECTED_LOCAL_AUTHORITY"=>("受保护地方政权","Protected local authority"),
        _=>("历史政治实体","Historical political entity"),
    };
    skin.choose(zh,en)
}

fn cornered([x,y,w,h]:[f32;4],c:f32)->[[f32;2];8] {
    [[x+c,y],[x+w-c,y],[x+w,y+c],[x+w,y+h-c],[x+w-c,y+h],[x+c,y+h],[x,y+h-c],[x,y+c]]
}
fn inset([x,y,w,h]:[f32;4],n:f32)->[f32;4] {[x+n,y+n,w-2.*n,h-2.*n]}
fn rim(m:&mut Mesh,area:[f32;4],r:f32,width:f32,color:[u8;4]){
    let points=cornered(area,r);
    for i in 0..8 {m.line(points[i],points[(i+1)%8],width,color);}
}
pub(crate) fn panel(m:&mut Mesh,area:[f32;4],_fill:[u8;4]){
    skin1900::panel(m,area);
}
pub(crate) fn close_button(m: &mut Mesh, hits: &mut Vec<Hit>, [right, top]: [f32; 2], action: Action) {
    let area = [right - 28., top, 28., 26.];
    skin1900::close(m,area,true);
    hits.push(Hit { area, action });
}
pub(crate) fn back_button(m: &mut Mesh, hits: &mut Vec<Hit>, area: [f32; 4], action: Action) {
    skin1900::back(m,area,true);
    hits.push(Hit { area, action });
}
pub(crate) fn status_plaque(size:[u32;2])->[f32;4] {
    let [_,top,_,_]=gameplay::drawer_rect(size);
    let height=top-18.;
    [10.,10.,height*2.,height]
}
fn clock_readings(date:crate::timeline::Date,session:&Session,english:bool)->[String;3] {
    let day=if english {format!("{:02}/{:02}",date.month,date.day)}
        else {format!("{:02}月{:02}日",date.month,date.day)};
    [format!("{:04}",date.year),day,format!("{:02}:{:02}",session.hour,session.minute)]
}
pub(crate) fn volume_track([x,y,w,h]:[f32;4])->[f32;4] {
    [x+42.,y+143.*h/596.-12.,w-84.,24.]
}
fn diamond(m:&mut Mesh,[x,y]:[f32;2],r:f32,color:[u8;4]) {
    m.shape(&[[x-r,y],[x,y-r],[x+r,y],[x,y+r]],color);
}
// Thin glaze over the common atlas art. Keep the engraved highlights and
// silhouettes, using the current finish on the face and a solid inset rim.
fn instrument_finish(hover: bool) -> ([u8;4], [u8;4], [u8;4]) {
    use crate::skin1900::{alpha,Style};
    let p=palette();
    let (face, rim)=match p.style {
        Style::Staff => (alpha(p.accent,82),p.gold),
        Style::Walnut => (alpha(p.raised,120),p.edge),
        Style::Enamel => (alpha(p.accent,83),p.muted),
    };
    if hover { (alpha(p.accent,102),p.accent,p.ivory) }
    else { (face,p.accent,rim) }
}
fn knob(m:&mut Mesh,[x,y]:[f32;2],r:f32,color:[u8;4]) {
    let points: [[f32;2];24]=std::array::from_fn(|i|{
        let (s,c)=(std::f32::consts::TAU*i as f32/24.).sin_cos();
        [x+c*r,y+s*r]
    });
    m.shape(&points,color);
}
fn arc(m:&mut Mesh,[x,y]:[f32;2],r:f32,a:f32,b:f32,width:f32,color:[u8;4]){
    let mut previous=[x+r*a.cos(),y+r*a.sin()];
    for i in 1..=40 {
        let t=a+(b-a)*i as f32/40.;
        let next=[x+r*t.cos(),y+r*t.sin()];
        m.line(previous,next,width,color);previous=next;
    }
}

#[derive(Clone,Copy)]
pub struct Display<'a> {
    pub skin:&'a Skin,pub hud:&'a Hud,pub session:Option<&'a Session>,pub date:crate::timeline::Date,
    pub camera:&'a Camera,pub size:[u32;2],pub mode:Mode,pub flags:Option<u8>,pub cursor:[f64;2],
    pub source:&'a str,pub feedback:&'a str,pub labels:bool,pub modern_terrain:bool,
    pub military_grid_km:Option<u8>,pub saved_battle_feedback:Option<&'a str>,
    pub surveyed_terrain:bool,
    pub sea_relation_visible: bool,
    pub resource_root: &'a std::path::Path,
    pub resource_warnings: &'a [String],
    pub city_sources: &'a [String],
    pub country:Option<(&'a World,CountryPanel,Option<u8>)>,
    pub native_session:bool,
    pub written_world: Option<&'a wwo_map_lab::formal_bootstrap::InitialWorld>,
    pub managed:bool,
    pub debug:Option<&'a crate::Diagnostics>,
    pub population_debug:bool,
    pub search_open:bool,
}
impl Display<'_> {
    // The crisis seal ends at y=59. The shortest dashboard header starts at
    // y=83. Keep the indicator in the gap, outside the clock's hit sector.
    fn close_badge(&self) -> [f32; 4] {
        let w = self.size[0] as f32;
        let width = if self.skin.english() { 104. } else { 72. };
        [w - clock_radius(w) - width - 5., 60., width, 21.]
    }

    fn history_rect(&self)->[f32;4] {
        let w=self.size[0] as f32;
        let left = if self.session.is_some_and(|s| !s.observer) {
            let [x,_,width,_]=status_plaque(self.size);
            x+width+18.
        } else {148.};
        let mut right = w - clock_radius(w) - 36.;
        if self.native_session && self.hud.page == Page::Map && self.hud.menu == Menu::None
            && self.hud.crisis_badge.get() > 0 {
            right = right.min(gameplay::crisis_badge_bounds(w)[0] - 12.);
        }
        let right = right.max(left + 80.);
        let width=(right-left).min(560.);
        [(left+right-width)*0.5,24.,width,20.]
    }
    pub fn clock_gears(&self)->Mesh {
        let mut mesh=Mesh::default();
        if self.session.is_some() && !self.hud.mechanical.hidden {
            let w=self.size[0] as f32;let r=clock_radius(w);
            let phase=(self.hud.mechanical.phase % (std::f64::consts::TAU*72.)) as f32;
            mesh.image([w-r,0.,r,r],[phase,0.,phase,0.],palette().edge);
        }
        mesh
    }
    pub fn history_light(&self)->Mesh {
        let mut mesh=Mesh::default();
        if self.session.is_none_or(|s| s.observer) || self.hud.menu.modal() {return mesh;}
        let [x,_,width,_]=self.history_rect();
        let sunlight=crate::camera::smooth(2400.,7000.,self.camera.mpp) as f32;
        mesh.image([x-width*0.12,0.,width*1.24,116.],[0.,0.,1.,1.],
            skin1900::alpha(palette().gold,(sunlight*255.) as u8));
        mesh
    }
    fn draw_clock(&self,art:&mut Mesh,clock:&mut Mesh,text:&mut Mesh,hits:&mut Vec<Hit>) {
        let w=self.size[0] as f32;
        let radius=clock_radius(w);
        let factor=radius/184.;
        let pivot=[w,0.];
        let p=palette();
        let metal=p.edge;
        let highlight=p.gold;
        let ivory=p.ivory;
        self.skin.tinted_sprite(art,"clock",[w-radius,0.,radius,radius],p.ivory);
        let active=self.hud.clock_drag.is_some() || (self.hud.menu==Menu::None
            && clock_hit(self.cursor,self.size[0],self.session,self.hud.mechanical.angle));
        let (wash,band,rim)=instrument_finish(active);
        // The pivot is at the viewport corner. Leave the engraved ticks clear.
        knob(clock,pivot,radius*0.80,wash);
        let quarter=std::f32::consts::FRAC_PI_2;
        arc(clock,pivot,radius-3.,quarter,quarter*2.,if active {4.} else {3.},band);
        arc(clock,pivot,radius-1.,quarter,quarter*2.,1.2,rim);
        let radial=|angle:f32,r:f32,t:f32|{
            let (dy,dx)=angle.to_radians().sin_cos();
            [w+dx*r-dy*t,dy*r+dx*t]
        };
        let angle=self.hud.clock_drag.or(self.hud.mechanical.angle).unwrap_or(CLOCK_ANGLES[clock_index(self.session)]);
        if self.session.is_some() {
            let blend=if self.hud.clock_drag.is_some(){0.65}else if clock_at(angle)==0{0.25}else{0.4};
            let hand_color=std::array::from_fn(|i|if i==3{255}else{(f32::from(metal[i])*(1.-blend)+f32::from(highlight[i])*blend).round() as u8});
            clock.image([w-radius,0.,radius,radius],[angle.to_radians(),-3.,angle.to_radians(),-3.],hand_color);
        }
        let gear_radius=34.*factor;
        let gear_active=matches!(self.hud.menu,Menu::System|Menu::Settings)||gear_hit(self.cursor,self.size[0]);
        if self.session.is_some() && !self.hud.mechanical.hidden {
            let phase=(self.hud.mechanical.phase % (std::f64::consts::TAU*72.)) as f32;
            clock.image([w-gear_radius-1.,0.,gear_radius+1.,gear_radius+1.],[phase,-2.,phase,-2.],if gear_active{highlight}else{metal});
        } else {
        let mut gear=vec![pivot];
        for i in 0..=32 {
            let angle=90.+90.*i as f32/32.;
            let reach=if matches!(i%4,1|2){1.}else{0.84};
            gear.push(radial(angle,gear_radius*reach,0.));
        }
        clock.shape(&gear,if gear_active{highlight}else{metal});
        arc(clock,pivot,gear_radius*0.59,std::f32::consts::FRAC_PI_2,std::f32::consts::PI,1.3,p.face);
        let circle=|mesh:&mut Mesh,center:[f32;2],r:f32|{
            let points: [[f32;2];16]=std::array::from_fn(|i|{
                let a=std::f32::consts::TAU*i as f32/16.;
                [center[0]+a.cos()*r,center[1]+a.sin()*r]
            });
            mesh.shape(&points,p.shade);
        };
        circle(clock,pivot,gear_radius*0.26);
        for angle in [105.,135.,165.] {circle(clock,radial(angle,gear_radius*0.51,0.),gear_radius*0.055);}
        }
        // The clock is a time control. Its readings are independent of access to written records.
        if let Some(session)=self.session {
            let [year,day,time]=clock_readings(self.date,session,self.skin.english());
            if self.hud.day_closing {
                let [x,y,width,height] = self.close_badge();
                let label = self.skin.choose("日结中…", "Closing day…");
                clock.rect(x,y,width,height,skin1900::alpha(p.shade,224));
                self.skin.tab_label(text,label,[x,y,width,height],palette().muted);
            }
            // The atlas is a quarter dial. Leave the top-right winding gear and the outer ticks clear.
            for (value,font,inset,top) in [(year,1,54.,4.),
                (day,3,46.,30.),(time,0,41.,49.)] {
                let x=w-inset*radius/116.;
                let y=top*radius/116.;
                for offset in [[-1.,0.],[1.,0.],[0.,-1.],[0.,1.]] {
                    self.center(text,&value,font,[x+offset[0],y+offset[1]],radius,p.shade);
                }
                self.center(text,&value,font,[x,y],radius,ivory);
            }
        }
        Self::hit(hits,[w-gear_radius,0.,gear_radius,gear_radius],Command::Menu(Menu::System));
    }
    fn player_flag(&self,flags:&mut Mesh,hits:&mut Vec<Hit>) {
        let Some(slot)=self.flags else {return;};
        let area=status_plaque(self.size);
        flags.flag_wave(area,slot,1.,255.);
        let command=if self.native_session {
            Command::Gameplay(gameplay::Control::Open(gameplay::Drawer::Register))
        } else {
            Command::PlayerCountry
        };
        Self::hit(hits,area,command);
    }
    pub fn draw(&self, panels:&mut Mesh, art:&mut Mesh, text:&mut Mesh, clock:&mut Mesh, flags:&mut Mesh, instrument:&mut Mesh, hits:&mut Vec<Hit>, hidden_topic:Option<&str>) -> Option<[f32; 4]> {
        let [w,h]=self.size.map(|v|v as f32);
        let radius=globe_radius(w);
        let cx=w*0.5;
        let s=self.session;
        let observer=s.is_some_and(|s|s.observer);
        let visual=self.skin;
        self.draw_clock(art,clock,text,hits);
        if self.hud.menu.modal(){self.menu(panels,text,hits);return None;}
        if s.is_some_and(|s| !s.observer) {
            self.player_flag(flags,hits);
        } else if let Some(slot)=self.flags {
            flags.flag_wave([14.,22.,88.,44.], slot, 1., 255.);
            if self.population_debug { hits.push(Hit {area: [14.,22.,88.,44.], action: Action::DeskSurface}); }
        }
        if self.hud.menu==Menu::None && clock_hit(self.cursor,self.size[0],self.session,self.hud.mechanical.angle) && self.hud.clock_drag.is_none() {
            let hint=visual.choose("拖动指针调节速度 · 顶端暂停，向下加快 · 空格开始或暂停",
                "Drag to set speed · Top to pause · Space to toggle");
            let width=visual.width(hint,0)+28.;
            let x=(w-clock_radius(w)-width-12.).max(12.);
            let mut y=(self.cursor[1] as f32+16.).min(h-48.);
            if self.hud.day_closing && y < 81. && y+34. > 60. { y=83.; }
            skin1900::panel(panels,[x,y,width,34.]);
            visual.text(text,hint,0,[x+14.,y+6.],width-28.,palette().ivory);
        }
        let [left,top,width,_]=self.history_rect();
        if observer {
            let title = visual.choose("观察者 · 只读", "Observer · Read only");
            let subtitle = visual.choose("世界运行总控台  ·  F6 / F7", "World dashboard  ·  F6 / F7");
            let width = visual.width(subtitle, 0).max(visual.width(title, 0)) + 26.;
            let x = if self.flags.is_some() { 110. } else { 12. };
            skin1900::panel(panels,[x,14.,width,54.]);
            if self.population_debug { hits.push(Hit {area: [x,14.,width,54.], action: Action::DeskSurface}); }
            visual.text(text,title,0,[x+13.,20.],width-24.,palette().ivory);
            visual.text(text,subtitle,0,[x+13.,42.],width-24.,palette().muted);
        } else {
            let area = [left-8.,top-17.,width+16.,51.];
            Self::hit(hits,area,Command::Page(Page::Technology));
            if s.is_some() && self.hud.menu == Menu::None && self.hud.page == Page::Map
                && !self.population_debug && !self.hud.market_map {
                let hover = crate::lobby::contains(area, self.cursor);
                let label = visual.choose("科技研发", "Research");
                let span = (visual.width(label, 0) + 24.).min(width);
                let badge = [left + (width-span)*0.5, top-5., span, 29.];
                skin1900::button_state(panels, badge, false, true, hover);
                visual.tab_label(text, label, badge, if hover { palette().ivory } else { palette().gold });
            }
        }
        self.draw_player_mirror(art,clock,hits);
        if !observer && self.page_rect().is_none_or(|[_,y,_,height]| y+height<h-168. || self.hud.page!=Page::Market) {
          for (i,(key,label,_)) in portrait_actions(self.native_session).into_iter().enumerate() {
            let [cx,cy]=portrait_action_center(i,h);
            let hover=portrait_action_hit(i,h,self.cursor);
            let (wash,band,rim)=instrument_finish(hover);
            knob(panels,[cx,cy],21.,rim);
            knob(panels,[cx,cy],20.,band);
            let tint=if hover {[255;4]} else {palette().ivory};
            visual.tinted_sprite(art,key,portrait_action_sprite(i,h),tint);
            knob(clock,[cx,cy],15.,wash);
            if hover {
                arc(clock,[cx,cy],19.,0.,std::f32::consts::TAU,1.7,rim);
            }
            Self::hit(hits,[cx-19.,cy-20.,38.,40.],Command::PortraitAction(i));
            if hover {
                let label = match label {
                    "商簿" => visual.choose(label, "Trade ledger"),
                    "关系与工作" => visual.choose(label, "Work & relations"),
                    _ => label,
                };
                let width=(visual.width(label,0)+28.).max(64.);
                skin1900::panel(panels,[156.,cy-17.,width,34.]);
                visual.text(text,label,0,[170.,cy-13.],width-22.,palette().ivory);
            }
          }
        }
        self.draw_compass_seals(panels,text,hits);
        instrument.rect(cx-radius,h-radius,radius*2.,radius,palette().raised);
        for (r,width,color) in [(radius+14.,8.,palette().edge),(radius+14.,4.,palette().gold),(radius+18.,1.3,palette().ivory),(radius+0.8,2.2,palette().gold)] {
            arc(panels,[cx,h],r,std::f32::consts::PI,std::f32::consts::TAU,width,color);
        }
        for i in 0..21 {
            let a=std::f32::consts::PI*(1.+i as f32/20.);
            panels.line([cx+a.cos()*(radius+11.),h+a.sin()*(radius+11.)],[cx+a.cos()*(radius+17.),h+a.sin()*(radius+17.)],1.1,palette().edge);
        }
        Self::hit(hits,[cx-radius-20.,h-radius-20.,2.*radius+40.,radius+20.],Command::Compass);
        let center=((116.+20.+h-120.)*0.5).max(190.);
        if !observer && !matches!(self.hud.menu,Menu::System|Menu::Settings|Menu::Save|Menu::Load|Menu::Overwrite(_)|Menu::Departure){
            let handle=[w-36.,center-61.,36.,122.];
            let hover=self.hud.menu==Menu::None && crate::lobby::contains(handle,self.cursor);
            let (wash,band,rim)=instrument_finish(hover);
            panels.shape(&[[w,center-61.],[w,center+61.],[w-32.,center+41.],[w-36.,center],
                [w-32.,center-41.]],band);
            visual.tinted_sprite(art,"messages",handle,if hover {[255;4]} else {palette().ivory});
            clock.shape(&[[w-7.,center-44.],[w-7.,center+44.],[w-28.,center+32.],
                [w-28.,center-32.]],wash);
            clock.rect(w-5.,center-47.,3.,94.,band);
            clock.rect(w-2.,center-47.,if hover {2.} else {1.},94.,rim);
            Self::hit(hits,handle,Command::Messages);
        }
        let target=self.camera.mpp*crate::camera::SCALE_TARGET_PIXELS;
        let magnitude=10_f64.powf(target.log10().floor());
        let metres=[5.,2.,1.].into_iter().map(|n|n*magnitude).find(|n|*n<=target).unwrap_or(magnitude);
        let scale=if metres>=1000.{format!("{} {}",metres/1000.,visual.choose("千米","km"))}
            else{format!("{metres} {}",visual.choose("米","m"))};
        let [lon,lat]=self.camera.coordinates();
        let coordinates=format!("{:.3}° {}  {:.3}° {}",lat.abs(),
            if lat<0. {visual.choose("南","S")}else{visual.choose("北","N")},
            lon.abs(),if lon<0. {visual.choose("西","W")}else{visual.choose("东","E")});
        let version=crate::build_identity::display();
        let label=if self.hud.page==Page::Map && self.hud.menu==Menu::None {
            match (self.resource_warnings.is_empty(),self.modern_terrain,self.sea_relation_visible) {
                (false, _, _) => visual.choose("部分资源不可用 · F10","Resource notice · F10"),
                (true, true, true) => visual.choose("地表参照 · 航线示意","Terrain reference · Sea links"),
                (true, true, false) => visual.choose("地表参照","Terrain reference"),
                (true, false, true) => visual.choose("航线示意","Sea links"),
                _ => "",
            }
        } else {""};
        let length=(metres/self.camera.mpp) as f32;
        let row=length+visual.width(&scale,0)+28.;
        let width=row.max(visual.width(&coordinates,0)+20.).max(visual.width(version,0)+20.)
            .max(visual.width(label,0)+20.).min((w-20.).max(1.));
        // Esc hides the legend but leaves district colouring active.
        let topic_line=hidden_topic.map(|title|format!("{} · {title}",visual.choose("专题","Layer")));
        let width=topic_line.as_deref().map_or(width,|line|width.max((visual.width(line,0)+20.).min(248.).min(w-20.)));
        let height=(if label.is_empty(){65.}else{85.}) + if topic_line.is_some(){20.}else{0.};
        let right=w-10.;
        let mut search=[cx+radius+23.,h-50.,42.,42.];
        if search[0]+search[2]+6.>right-width {
            search[0]=(cx+173.).min(w-49.);
            search[1]=h-height-54.;
        }
        self.map_search(panels,text,hits,search);
        let start=right-visual.width(&scale,0)-length-17.;
        let mut reference = [right-width-5.,h-height-10.,width+10.,height+6.];
        let mut strip=None;
        if self.population_debug {
            let [dx,dy,dw,dh]=crate::pop_debug_ui::placement(self.hud,self.size).rect;
            // Use the strip below the actual dashboard, clear of the search roundel.
            if dx+dw>reference[0] && dy+dh>reference[1] && dy+dh<=h-57. {
                let mut header=version.to_owned();
                for part in [Some(label),topic_line.as_deref()].into_iter().flatten() {
                    if !part.is_empty() {header.push_str(" · ");header.push_str(part);}
                }
                let run=visual.width(&header,0)+2.;
                let coords=visual.width(&coordinates,0)+2.;
                let left=(right-10.-run).min(start-12.-coords).floor()
                    .max(search[0]+search[2]+6.+12.);
                if right-10.-left>=run*0.68 && start-12.-left>=coords*0.68 {
                    reference=[left-12.,h-54.,right+17.-left,50.];
                    strip=Some(header);
                }
            }
        } else if self.hud.page==Page::Market {
            if let Some([px,py,pw,ph])=self.page_rect() {
                let left=px+pw+5.;
                if py+ph>reference[1] && left>reference[0] && left+12.<=start
                    && right-9.-left-12.>=(width-20.)*0.75 {
                    reference[0]=left;
                    reference[2]=right+5.-left;
                }
            }
        }
        skin1900::panel(panels,reference);
        if self.population_debug {
            hits.push(Hit {area: reference, action: Action::DeskSurface});
        }
        if strip.is_some() || reference[2]<width+10. {
            let mut fit=|value:&str,end:f32,top:f32,ink| {
                let span=end-reference[0]-12.;
                let factor=(span/(visual.width(value,0)+2.)).min(1.);
                visual.text_scaled(text,value,0,[end,top+9.*(1.-factor),span],ink,factor,true);
            };
            if let Some(header)=strip {
                fit(&header,right-10.,h-50.,palette().ivory);
                fit(&coordinates,start-12.,h-28.,palette().muted);
            } else {
                fit(version,right-9.,h-66.,palette().ivory);
                fit(&coordinates,right-9.,h-46.,palette().muted);
                if let Some(line)=topic_line { fit(&line,right-9.,h-height-3.,palette().gold); }
            }
        } else {
            let right_line=|label:&str|right-visual.width(label,0).min(width-16.)-9.;
            visual.text(text,version,0,[right_line(version),h-66.],width-16.,palette().ivory);
            visual.text(text,label,0,[right_line(label),h-86.],width-16.,palette().muted);
            if let Some(line)=topic_line {
                visual.tab_label(text,&line,[right-width+2.,h-height-3.,width-12.,20.],palette().gold);
            }
            visual.text(text,&coordinates,0,[right_line(&coordinates),h-46.],width-16.,palette().muted);
        }
        panels.line([start,h-17.],[start+length,h-17.],1.,palette().gold);
        for x in [start,start+length]{panels.line([x,h-21.],[x,h-14.],1.,palette().gold);}
        visual.text(text,&scale,0,[start+length+8.,h-28.],75.,palette().ivory);
        let settlement_error = self.feedback.starts_with("日结失败 · ") || self.feedback.starts_with("读取失败 · ");
        if settlement_error && self.hud.menu == Menu::None {
            let width = (w - 32.).min(960.);
            let x = (w - width) * 0.5;
            let lines = visual.wrapped_lines_raw(self.feedback, 0, width - 24., 1.);
            let notice = [x, 90., width, 14. + 22. * lines.len() as f32];
            skin1900::panel(panels, notice);
            if self.population_debug { hits.push(Hit {area: notice, action: Action::DeskSurface}); }
            for (row, line) in lines.iter().enumerate() {
                visual.text_raw(text, line, 0, [x + 12., 96. + 22. * row as f32], width - 24., palette().ivory);
            }
        }
        let feedback = [(!self.feedback.is_empty() && !settlement_error && !self.search_miss()).then_some(self.feedback), self.saved_battle_feedback];
        let count = feedback.iter().flatten().count();
        if count>0 && self.hud.menu==Menu::None && !self.military_notice_active() {
            let x=left.max((w-680.)*0.5);
            let right = if self.hud.day_closing { self.close_badge()[0] - 6. } else { w-clock_radius(w)-24. };
            let width=(right-x).min(680.);
            let surface = [x,59.,width,12.+20.*count as f32];
            skin1900::panel(panels,surface);
            if self.population_debug { hits.push(Hit {area: surface, action: Action::DeskSurface}); }
            for (row,line) in feedback.into_iter().flatten().enumerate() {
                visual.text(text,line,0,[x+12.,66.+20.*row as f32],width-24.,palette().ivory);
            }
        }
        if self.hud.page==Page::Map && self.hud.menu==Menu::None {
            let military_grid_label = self.military_grid_km.map(|km| {
                if visual.english() { format!("{km} km grid") } else { format!("{km} 公里格网") }
            });
            let shortcut=match self.mode {
                Mode::Economic if s.is_some()=>Some((visual.choose("打开市场","Market"),Command::Market("open",0),false)),
                Mode::Political if s.is_some() && !observer=>Some((visual.choose("国家概况","My country"),Command::PlayerCountry,false)),
                Mode::Military=>Some((military_grid_label.as_deref().unwrap_or_else(||visual.choose("军事格网","Military grid")),Command::MilitaryGrid,self.hud.military_grid)),
                _=>None,
            };
            if let Some((label,command,active))=shortcut {
                self.compass_plaque(panels,text,hits,[cx-radius-152.,h-47.,128.,36.],label,command,active);
            }
        }
        if let Some(s)=self.session.filter(|_|!self.native_session&&self.debug.is_some()&&self.hud.page==Page::Map&&self.hud.menu==Menu::None){
            let caption=match s.training.as_str(){
                "paused"=>"恢复隔离训练（R68）",
                "active"|"preparing"=>"训练在 R68 窗口",
                _=>"隔离坦克训练（R68）",
            };
            self.row(panels,text,hits,[w-186.,h-114.,170.,25.],caption,
                (!matches!(s.training.as_str(),"active"|"preparing")).then_some(Action::Hud(Command::Training("open"))),false);
            if s.training=="paused" {
                self.row(panels,text,hits,[w-280.,h-114.,87.,25.],"结束训练",Some(Action::Hud(Command::Training("end"))),false);
            }
        }
        // Reserve the painted panel for hover placement without intercepting map input.
        Some(reference)
    }

    pub(crate) fn search_miss(&self) -> bool {
        self.search_open && matches!(self.feedback,
            "没有匹配的地点、国家或专题" | "No matching place, country or layer")
    }

    pub(crate) fn search_default_top(&self) -> f32 {
        if !self.search_open {return 83.;}
        if self.feedback.starts_with("日结失败 · ") || self.feedback.starts_with("读取失败 · ") {
            let width=(self.size[0] as f32-32.).min(960.);
            return 110.+22.*self.skin.wrapped_lines_raw(self.feedback,0,width-24.,1.).len() as f32;
        }
        // Military notices already place themselves around floating windows.
        if self.military_notice_active() {return 83.;}
        let rows=usize::from(!self.feedback.is_empty() && !self.search_miss())
            +usize::from(self.saved_battle_feedback.is_some());
        (77.+20.*rows as f32).max(83.)
    }

    fn military_notice_active(&self) -> bool {
        self.mode==Mode::Military && self.hud.page==Page::Map && self.hud.menu==Menu::None
            && !self.population_debug && self.military_grid_km.is_some()
    }

    // Wait for the assembled windows, including the movable staff report and all desk pages.
    pub(crate) fn military_notice(&self, windows:&crate::ui::floating::Stack, layers:&mut Vec<(Mesh,crate::ui::Ink)>) {
        use crate::ui::Ink;
        if !self.military_notice_active() { return; }
        let visual=self.skin;
        let p=palette();
        let mut lines=Vec::new();
        let feedback=self.feedback;
        if !feedback.is_empty() && !self.search_miss() && !feedback.starts_with("日结失败 · ") && !feedback.starts_with("读取失败 · ") {
            lines.extend(feedback.lines().map(|line|(line,if line.starts_with("J  "){p.gold}else{p.ivory})));
        }
        if let Some(saved)=self.saved_battle_feedback {lines.push((saved,p.ivory));}
        if lines.is_empty() {return;}
        let [w,h]=self.size.map(|n|n as f32);
        let [margin,history_top,history_width,_]=self.history_rect();
        let research=self.session.is_some_and(|s|!s.observer) && !self.hud.market_map;
        // The visible research badge starts five pixels above the history
        // strip and is 29px tall. Its larger click target remains unchanged.
        let under_badge=history_top-5.+29.+2.;
        let right=if self.hud.day_closing {self.close_badge()[0]-6.}else{w-clock_radius(w)-24.};
        // Size the plaque to the longer of the selection and command rows.
        // Keep the remaining strip available when a floating panel crowds it.
        let natural=lines.iter().map(|(s,_)|visual.width(s,0)).fold(0_f32,f32::max)+30.;
        let available=(right-margin).min(680.);
        let width=natural.max(160.).min(available);
        if width<=24. {return;}
        let left=((w-width)*0.5).max(margin).min(right-width);
        let occupied:Vec<_>=windows.hits().filter_map(|hit|matches!(hit.action,Action::Floating(_)).then_some(hit.area)).collect();
        let free=|[x,y,b,a]:[f32;4]| occupied.iter().all(|&[i,j,u,v]| x+b+4.<=i || i+u+4.<=x || y+a+4.<=j || j+v+4.<=y);
        let mut area=[left,59.,width,(12.+21.*lines.len() as f32).min(h-59.-6.)];
        let mut inline=false;
        let mut step=21.;
        let mut inset=5.;
        if !free(area) {
            let compact_width=if lines.len()==2 {
                (visual.width(lines[0].0,0)+visual.width(lines[1].0,0)+46.).min(available)
            } else {width};
            let compact=[((w-compact_width)*0.5).max(margin).min(right-compact_width),59.,compact_width,32.];
            let tight_width=width.min(history_width);
            let tight=[left.min(margin+history_width-tight_width),under_badge,tight_width,42.];
            if lines.len()==2 && lines[1].0.starts_with("J  ") && free(compact)
                && (visual.width(lines[0].0,0)+visual.width(lines[1].0,0))*0.82+44.<=compact_width {
                inline=true;
                area=compact;
            } else if research && lines.len()==2 && lines[1].0.starts_with(visual.military_keys())
                && free(tight) {
                area=tight;
                step=19.;
                inset=1.;
            } else {
                let mut choices=Vec::new();
                for &[x,y,b,a] in &occupied {
                    let start=(x+b+6.).max(margin);
                    choices.extend([[start,59.,(right-start).min(width),area[3]],[margin,59.,(x-margin-6.).min(width),area[3]],
                        [left,y+a+6.,width,area[3]],[left,y-area[3]-6.,width,area[3]]]);
                }
                let min_top=if research {under_badge} else {2.};
                if let Some(best)=choices.into_iter().filter(|r|r[2]>=width.min(240.) && r[1]>=min_top && r[1]+r[3]<=h-90. && free(*r))
                    .min_by_key(|r|((r[1]-59.).abs()*3.+(width-r[2]).max(0.)
                        +if r[1]<59.{3000.}else{0.}) as i32) {area=best;}
            }
        }
        if !inline && lines.len()==2 && visual.width(lines[1].0,0)*0.94>area[2]-24. {
            let keys=visual.military_keys();
            if let Some(army)=lines[1].0.strip_prefix(keys).map(str::trim).filter(|s|!s.is_empty()) {
                let taller=[area[0],area[1],area[2],70.];
                if taller[1]+taller[3]<=h-56. && free(taller) {
                    area=taller;
                    step=20.;
                    inset=4.;
                    lines[1]=(keys,p.gold);
                    lines.push((army,p.ivory));
                }
            }
        }
        let [x,y,b,_]=area;
        let mut bg=Mesh::default();
        let mut text=Mesh::default();
        skin1900::panel(&mut bg,area);
        if inline {
            let used=visual.width(lines[0].0,0)+visual.width(lines[1].0,0)+2.;
            let scale=((b-44.)/used).min(1.);
            visual.text_scaled(&mut text,lines[0].0,0,[x+12.,y+5.,b-24.],p.ivory,scale,false);
            visual.text_scaled(&mut text,lines[1].0,0,[x+b-12.,y+5.,b-24.],p.gold,scale,true);
        } else {
            let fit=((area[3]-2.*inset)/(step*lines.len() as f32)).min(1.);
            for (i,(label,ink)) in lines.iter().enumerate() {
                let scale=((b-24.)/(visual.width(label,0)+1.)).min(fit);
                visual.text_scaled(&mut text,label,0,[x+12.,y+inset+step*fit*i as f32,b-24.],*ink,scale,false);
            }
        }
        layers.extend([(bg,Ink::Solid),(text,Ink::HudText)]);
    }

    pub(crate) fn draw_page(&self, panels:&mut Mesh, art:&mut Mesh, text:&mut Mesh, hits:&mut Vec<Hit>) {
        // Keep the market selection intact while its surface and controls are behind the dashboard.
        if self.population_debug && self.hud.page == Page::Market { return; }
        if let Some(area) = self.page_rect() {
            hits.push(Hit { area, action: Action::Floating(self.hud.page_kind(self.session)) });
        }
        match self.hud.page {
            Page::Map=>(),
            Page::Finance=>self.finance(panels,art,text,hits),
            Page::Character=>self.character(panels,art,text,hits),
            Page::Travel=>self.travel_page(panels,art,text,hits),
            Page::Technology=>self.technology(panels,art,text,hits),
            Page::Market=>self.market(panels,art,text,hits),
            Page::Relations=>self.relations(panels,text,hits),
            Page::Property=>self.property(panels,art,text,hits),
        }
    }

    pub(crate) fn draw_country(&self, panels:&mut Mesh, art:&mut Mesh, text:&mut Mesh, flags:&mut Mesh, hits:&mut Vec<Hit>) {
        if let Some((world,country,flag))=self.country {
            hits.push(Hit { area: self.hud.country_bounds(country,self.size),
                action: Action::Floating(crate::ui::floating::Kind::Country) });
            self.country(world,country,flag,panels,art,text,flags,hits);
        }
    }

    pub(crate) fn floating_menu(&self,windows:&mut crate::ui::floating::Stack,hits:&mut Vec<Hit>){
        use crate::ui::Ink;
        let size=self.size.map(|v|v as f32);
        let center=((size[1]+16.)*0.5).max(190.);
        if self.hud.messages {
            let (mut surface,mut text)=(Mesh::default(),Mesh::default());
            self.messages(&mut surface,&mut text,hits,center);
            windows.capture(vec![(surface,Ink::Solid),(text,Ink::HudText)],hits);
        }
        if self.hud.menu!=Menu::None {
            let (mut surface,mut text)=(Mesh::default(),Mesh::default());
            self.menu(&mut surface,&mut text,hits);
            windows.capture(vec![(surface,Ink::Solid),(text,Ink::HudText)],hits);
        }
    }

    pub(crate) fn diagnostics(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,left:f32,right:f32,
        finish:&mut impl FnMut(&mut Mesh,&mut Mesh,&mut Vec<Hit>)){
        use crate::ui::floating::Kind;
        if self.hud.page!=Page::Map || self.hud.menu!=Menu::None{return;}
        let [w,h]=self.size.map(|v|v as f32);
        if self.debug.is_none() && !self.resource_warnings.is_empty() {
            let count = self.resource_warnings.iter().filter(|text|
                !text.starts_with("诊断报告：") && !text.starts_with("诊断报告未能保存。")).count();
            let text = format!("运行诊断（{count}项） · F10 查看详情");
            let width = self.skin.width(&text,0).min((w-32.).max(0.)) + 16.;
            let x = (w-width-16.).max(8.);
            skin1900::panel(m,[x,right,width,29.]);
            self.skin.text(t,&text,0,[x+8.,right+5.],width-16.,palette().warning);
        }
        let Some(d)=self.debug else{return;};
        let width=(w*0.24).min(300.);
        let pos=self.camera.coordinates();
        let level=match self.camera.level{crate::Level::World=>"WORLD",crate::Level::Region=>"REGION",crate::Level::Local=>"LOCAL"};
        let state=self.session.map_or("Offline map".into(),|s|format!("R68 clock: {} min | {}",s.total_minutes,
            if s.paused{"paused".into()}else{format!("{}x",s.speed)}));
        let build=crate::build_identity::get();
        let left_rows=[self.skin.choose("世界与版本", "World and build").into(),crate::build_identity::display().into(),format!("Source: {}",build.state),
            build.commit.into(),state,format!("{level} / {}",self.mode.key()),
            format!("Center: {:.4}, {:.4}",pos[0],pos[1]),format!("Scale: {:.1} m/px",self.camera.mpp)];
        let mut right_rows=vec![self.skin.choose("资源与渲染", "Resources and renderer").into(),format!("Data: {}",self.resource_root.display())];
        right_rows.extend(self.resource_warnings.iter().cloned());
        right_rows.extend([format!("Present: {:.0} fps | CPU: {:.1} ms",d.rate,d.cpu_ms),
            format!("Tiles: {} visible / {} cached",d.visible,d.tiles),format!("Tile data: {:.1} MiB | I/O: {}",d.mib,if d.streaming{"busy"}else{"idle"}),self.source.into()]);
        if self.modern_terrain {
            right_rows.push(if self.surveyed_terrain { "Historical survey with modern terrain reference" } else { "Modern terrain reference" }.into());
        }
        if self.sea_relation_visible {
            right_rows.push("Dashed links show shipping service. Track unconfirmed.".into());
        }
        right_rows.extend(self.city_sources.iter().cloned());
        let right_x = w - width - 43.;
        let (left_x, left_width) = if self.native_session && self.hud.desk.drawer != gameplay::Drawer::Closed {
            let [x, _, drawer_width, _] = self.hud.drawer_bounds(self.size);
            let start = x + drawer_width + 16.;
            if x >= width+24. { (12., width) }
            else { (start, (right_x - start - 12.).clamp(24., width)) }
        } else { (12., width) };
        let lines=right_rows.iter().flat_map(|row|self.skin.wrapped_lines_raw(row,0,width-14.,1.)).collect::<Vec<_>>();
        let build_lines=left_rows.iter().flat_map(|row|self.skin.wrapped_lines_raw(row,0,left_width-14.,1.)).collect::<Vec<_>>();
        for (kind,x,y,span,bottom,rows) in [(Kind::BuildInfo,left_x,left,left_width,h-173.,build_lines.as_slice()),
            (Kind::RendererInfo,right_x,right,width,h-90.,lines.as_slice())] {
            if self.hud.floating.hidden(kind) {continue;}
            let y=y.min(bottom-46.);
            let count=(((bottom-y-12.)/17.).floor().max(0.) as usize).min(rows.len());
            if count<2 {continue;}
            let area @ [x,y,_,_]=self.hud.floating.bounds(kind,self.size,[x,y,span,12.+count as f32*17.]);
            hits.push(Hit{area,action:Action::Floating(kind)});
            skin1900::panel(m,area);
            for (i,row) in rows.iter().take(count).enumerate(){
                self.skin.text_raw(t,row,0,[x+7.,y+5.+i as f32*17.],span-14.,if i==0{palette().ivory}else{palette().muted});
            }
            finish(m,t,hits);
        }
    }

    fn hit(hits:&mut Vec<Hit>,area:[f32;4],command:Command){hits.push(Hit{area,action:Action::Hud(command)});}
    pub(crate) fn country(&self,world:&World,country:CountryPanel,flag:Option<u8>,
        m:&mut Mesh,art:&mut Mesh,t:&mut Mesh,flags:&mut Mesh,hits:&mut Vec<Hit>)
    {
        use CountryAction as Go;
        let skin=self.skin;
        let say=|zh,en|skin.choose(zh,en);
        let p=&world.polities[country.polity];
        let name=skin.country_name(p);
        let area=self.hud.country_bounds(country,self.size);
        let [x,y,w,h]=area;
        skin1900::panel(m,area);
        let heading=match country.view {
            CountryView::Summary=>say("国家简卡","Country summary"),
            CountryView::Record=>say("国家资料","Country record"),
            CountryView::Affairs{..}=>say("政务近况","Government affairs"),
            CountryView::Directory(_)=>say("历史行政名录","Historical administrative directory"),
            CountryView::Region{..}=>say("历史行政区资料","Historical division record"),
        };
        skin.text(t,heading,0,[x+18.,y+12.],w-72.,palette().gold);
        close_button(m, hits, [x + w - 15., y + 8.], Action::Country(Go::Close));
        let bottom=y+h-45.;
        match country.view {
            CountryView::Summary|CountryView::Record=>{
                let summary=matches!(country.view,CountryView::Summary);
                let [px,py,pw,ph]=status_plaque(self.size);
                let crest=x+w*0.5-103.;
                if !summary && (self.session.is_none_or(|s|s.observer) || crest>=px+pw || y-40.>=py+ph) {
                    skin.sprite(art,"country_crest",[crest,y-40.,206.,44.]);
                }
                skin.person_name(t,name,1,[x+18.,y+38.,w-36.,54.],palette().ivory,1.);
                let status=polity_status(skin,p);
                let capital=names::entity_ref("capitals", &p.id, skin.english())
                    .or_else(|| skin.geographic_name(&format!("name:{}",p.capital)))
                    .or_else(||world.places.iter().find(|place|place.name==p.capital &&
                        (place.coordinates[0]-p.capital_coordinates[0]).abs()<0.5 &&
                        (place.coordinates[1]-p.capital_coordinates[1]).abs()<0.5)
                        .and_then(|place|(!place.name_zh.is_empty()&&!skin.english()).then_some(place.name_zh.as_str())))
                    .unwrap_or_else(|| names::safe_label(&p.capital, true, ""));
                let width=w-if flag.is_some() && !summary {122.}else{36.};
                if let Some(slot)=flag {
                    let flag_y=if summary {bottom-15.}else{y+94.};
                    flags.flag_wave([x+w-92.,flag_y,70.,35.],slot,1.,255.);
                }
                let mut rows=vec![if summary {status.into()}else{format!("{} · {status}",say("历史身份","Historical status"))}];
                if !capital.is_empty() {rows.push(format!("{} · {capital}",say("首都","Capital")));}
                if !summary {
                    rows.push(format!("{} · {} — {}",say("资料有效期","Record dates"),p.from_date,p.to_date));
                    if let Some(controller)=world.polities.iter().find(|state|state.id==p.controller_id) {
                        let text = skin.country_name(controller);
                        rows.push(format!("{} · {text}",say("历史管辖","Historical authority")));
                    }
                    rows.push(format!("{} · {}",say("资料来源","Source"),if p.display_only && !p.authority_id.is_empty(){&p.authority_id}else{"WWO / CShapes 2.0"}));
                }
                for (i,row) in rows.iter().enumerate(){
                    let row_width=if i<2 {width} else {w-36.};
                    skin.person_name(t,row,0,[x+18.,y+96.+i as f32*23.,row_width,23.],palette().ivory,1.);
                }
                let affairs = self.native_session && !p.display_only;
                if summary {
                    self.row(m,t,hits,[x+18.,bottom,112.,29.],say("完整资料","Full record"),Some(Action::Country(Go::Record)),false);
                    if affairs {
                        self.row(m,t,hits,[x+135.,bottom,68.,29.],say("政务","Gov."),Some(Action::Country(Go::Affairs(0))),false);
                    }
                } else {
                    if p.display_only && !p.boundary_kind.is_empty() {
                        let boundary=if p.boundary_kind.starts_with("APPROXIMATE") {
                            say("近似历史边界","Approximate historical boundary")
                        }else{say("历史边界参考","Historical boundary reference")};
                        let source=format!("{boundary} · {}",p.source_geometry_date);
                        skin.text(t,&source,0,[x+18.,bottom-25.],w-36.,palette().muted);
                    }
                    if !p.authority_note.is_empty() {
                        let note=format!("{} · {}",say("史料原文","Source note"),p.authority_note);
                        let top=y+96.+rows.len() as f32*23.;
                        skin.paragraph(t,&note,0,[x+18.,top,w-36.,(bottom-28.-top).max(0.)],palette().muted,0.9);
                    }
                    if skin.admin_count(world,p)>0 {
                        self.row(m,t,hits,[x+18.,bottom,300.,29.],say("历史行政名录","Historical administrative directory"),Some(Action::Country(Go::Directory)),false);
                    }
                    if affairs {
                        self.row(m,t,hits,[x+326.,bottom,129.,29.],say("政务近况","Government"),Some(Action::Country(Go::Affairs(0))),false);
                    }
                    if self.session.is_none_or(|s|s.polity!=p.map_id()) {
                        back_button(m,hits,[x+w-67.,bottom,49.,29.],Action::Country(Go::Back));
                    }
                }
            }
            CountryView::Affairs{page,..}=>self.country_affairs(m,t,hits,p,area,page),
            CountryView::Directory(page)=>{
                let limit=country.rows(self.size);
                let count=skin.admin_count(world,p);
                let page=page.min(count.saturating_sub(1)/limit);
                let subtitle=format!("{name} · {}",say("1900 年公开史料","Public records, 1900"));
                skin.text(t,&subtitle,0,[x+18.,y+39.],w-36.,palette().muted);
                for (r,index) in (page*limit..count).take(limit).enumerate(){
                    if let Some(record)=skin.admin_record(world,p,index) {
                        self.row(m,t,hits,[x+18.,y+65.+r as f32*29.,w-36.,25.],record.name,
                            Some(Action::Country(Go::Region(index))),false);
                    }
                }
                if page>0 {
                    self.row(m,t,hits,[x+18.,bottom,110.,29.],say("上一页","Previous"),Some(Action::Country(Go::Page(-1))),false);
                }
                if (page+1)*limit<count {
                    self.row(m,t,hits,[x+138.,bottom,110.,29.],say("下一页","Next"),Some(Action::Country(Go::Page(1))),false);
                }
                back_button(m,hits,[x+w-67.,bottom,49.,29.],Action::Country(Go::Back));
            }
            CountryView::Region{index,..}=>{
                let Some(record)=skin.admin_record(world,p,index) else{return;};
                skin.paragraph(t,record.name,1,[x+18.,y+39.,w-36.,53.],palette().ivory,1.);
                skin.text(t,&format!("{name} · {}",say("1900 年","1900")),0,[x+18.,y+99.],w-36.,palette().ivory);
                if record.name!=record.original {
                    skin.text(t,&format!("{} · {}",say("历史原名","Historical name"),record.original),0,[x+18.,y+125.],w-36.,palette().muted);
                }
                let description=if let Some(source) = record.source {
                    format!("{} · {source}", say("边界资料", "Boundary source"))
                } else {
                    say("本条目为公开历史名称资料。","This entry is a public historical name record.").to_owned()
                };
                skin.paragraph(t,&description,0,[x+18.,y+157.,w-36.,68.],palette().muted,1.);
                if let Some(boundary)=record.boundary {
                    self.row(m,t,hits,[x+18.,bottom,174.,29.],say("查看地图边界","Show map boundary"),Some(Action::Country(Go::Boundary(boundary))),false);
                }
                back_button(m,hits,[x+w-67.,bottom,49.,29.],Action::Country(Go::Back));
            }
        }
    }
    fn center(&self,t:&mut Mesh,label:&str,font:usize,[x,y]:[f32;2],limit:f32,color:[u8;4]){
        self.skin.text(t,label,font,[x-self.skin.width(label,font).min(limit)*0.5,y],limit,color);
    }
    fn button_face(&self,m:&mut Mesh,a:[f32;4],active:bool,enabled:bool) {
        let hover=enabled && crate::lobby::contains(a,self.cursor);
        skin1900::button_state(m,a,active,enabled,hover);
    }

    pub(crate) fn row(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,a:[f32;4],label:&str,action:Option<Action>,active:bool){
        let [x,y,w,h]=a;
        self.button_face(m,a,active,action.is_some());
        let p=palette();
        let color=if action.is_some(){p.ivory}else{p.muted};
        let top=y+(h-21.)*0.5;
        if w<40. {
            self.center(t,label,0,[x+w*0.5,top],w,color);
        } else {
            self.skin.text(t,label,0,[x+9.,top],w-18.,color);
        }
        if let Some(action)=action{hits.push(Hit{area:a,action});}
    }

    pub(crate) fn slot_row(&self, m:&mut Mesh, t:&mut Mesh, hits:&mut Vec<Hit>,
        area:[f32;4], slot:&Slot, label:&str, action:Option<Action>) {
        let [x,y,w,h] = area;
        let p = palette();
        let preview = slot.preview.as_ref().filter(|_| slot.can_read && !slot.empty);
        // Translate only the exact system label for this slot, never a custom
        // name or the composed diagnostic caption.
        let label=if self.skin.english() && label==slot.name && slot.diagnostic.is_none() {
            match (slot.slot,label) {
                (0,"自动存档")=>"Autosave",
                (1,"手动存档 1")=>"Manual save 1",
                (2,"手动存档 2")=>"Manual save 2",
                (3,"手动存档 3")=>"Manual save 3",
                (4,"手动存档 4")=>"Manual save 4",
                _=>label,
            }
        } else {label};
        if let Some(preview) = preview {
            // Native saves always resume as a player. The header keeps the opening
            // country even when succession has changed the controlled character.
            let title = format!("{label} · {}",self.skin.choose("扮演","Player"));
            let color = if action.is_some() {p.ivory} else {p.muted};
            self.row(m,t,hits,area,"",action,false);
            let date_width = self.skin.width(&preview.game_time,0)+2.;
            let available = w-date_width-32.;
            let scale = ((available-1.)/self.skin.width(&title,0).max(1.)).clamp(0.,1.);
            self.skin.text_scaled(t,&title,0,[x+9.,y+3.+9.*(1.-scale),available],color,scale,false);
            self.skin.text_scaled(t,&preview.game_time,0,[x+w-9.,y+3.,date_width],p.gold,1.,true);
        } else {
            self.row(m,t,hits,area,label,action,false);
        }
        let top = y+h+2.;
        if slot.empty || !slot.can_read {
            let description=if slot.empty && slot.description=="空" && slot.diagnostic.is_none() {
                self.skin.choose("空","Empty")
            } else {slot.description.as_str()};
            self.skin.text(t,description,0,[x+8.,top],w-16.,p.muted);
            return;
        }
        let build = preview.and_then(|info|info.build).filter(|&n|n>0)
            .map(|n|format!("Build {n}"))
            .unwrap_or_else(||self.skin.choose("Build 未记录","Build unrecorded").into());
        let build_width = self.skin.width(&build,0)+2.;
        self.skin.text_scaled(t,&build,0,[x+w-9.,top,build_width],p.muted,1.,true);
        let role = if let Some(info) = preview {
            let country = names::entity_or("political_units",&info.polity,&info.country,self.skin.english());
            let label = if info.player_country { self.skin.choose("所属国","Player country") }
                else { self.skin.choose("开局国","Starting country") };
            format!("{label} · {country}")
        } else { slot.description.clone() };
        let space = w-build_width-36.;
        let scale = ((space-1.)/self.skin.width(&role,0).max(1.)).clamp(0.,1.);
        self.skin.text_scaled(t,&role,0,[x+9.,top+9.*(1.-scale),space],p.ivory,scale,false);
    }

    pub(crate) fn settings(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,a:[f32;4],back:Command,slider:bool){
        use crate::interface::MapStyleTheme::{OilAtlas,RealisticNatural};
        use skin1900::Style;
        let [x,y,width,height]=a;
        let p=palette();
        let say=|zh,en|self.skin.choose(zh,en);
        let left=x+40.;
        let span=width-80.;
        let half=(span-12.)*0.5;
        let scale=height/596.;
        let top=|offset:f32|y+scale*offset;
        let line_h=40.*scale;
        self.center(t,say("设置","Settings"),2,[x+width*0.5,top(57.)-15.],span-108.,p.ivory);
        back_button(m,hits,[left,top(57.)-15.,46.,30.],Action::Hud(back));
        skin1900::rule(m,left,top(88.),span);
        self.skin.text(t,say("主音量","Master volume"),0,[left,top(113.)-10.],span-90.,p.gold);
        let amount=format!("{}%",self.hud.volume);
        self.skin.text_scaled(t,&amount,0,[left+span,top(113.)-10.,86.],p.ivory,1.,true);
        let choice=|m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,col:f32,offset:f32,label:&str,cmd:Command,selected:bool| {
            let l=left+col*(half+12.);
            let a=[l,top(offset),half,line_h];
            self.button_face(m,a,selected,true);
            self.center(t,label,0,[l+half*0.5,top(offset)+line_h*0.5-10.],half-16.,p.ivory);
            // Display mode uses a toggle command. Only the other mode may flip it.
            if !selected || !matches!(cmd,Command::Fullscreen) {Self::hit(hits,a,cmd);}
        };
        let handle=|m:&mut Mesh,c:[f32;2],r:f32,active:bool| {
            knob(m,c,r,p.shade);
            knob(m,c,r-1.,if active {p.gold} else {p.muted});
            m.rect(c[0]-r*0.45,c[1]-r*0.55,r*0.9,1.,p.ivory);
        };
        if slider {
            let [l,track_y,w,h]=volume_track(a);
            let cy=track_y+h*0.5;
            let amount=w*f32::from(self.hud.volume)/100.;
            m.rect(l,cy-3.,w,6.,p.shade);
            m.rect(l,cy-2.,w,4.,p.line);
            m.rect(l,cy-2.,amount,4.,p.gold);
            handle(m,[l+amount,cy],9.,true);
        } else {
            choice(m,t,hits,0.,130.,"− 10%",Command::Volume(self.hud.volume.saturating_sub(10)),false);
            choice(m,t,hits,1.,130.,"＋ 10%",Command::Volume(self.hud.volume.saturating_add(10).min(100)),false);
        }
        let section=|t:&mut Mesh,offset:f32,label:&str| {
            self.skin.text(t,label,0,[left,top(offset)-24.],span,p.gold);
        };
        section(t,203.,say("显示模式","Display mode"));
        choice(m,t,hits,0.,203.,say("窗口","Windowed"),Command::Fullscreen,!self.hud.fullscreen);
        choice(m,t,hits,1.,203.,say("全屏","Fullscreen"),Command::Fullscreen,self.hud.fullscreen);
        let toggle=|m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,offset:f32,label:&str,cmd:Command,on:bool| {
            let cy=top(offset);
            let l=left+span-62.;
            let a=[left,cy-16.*scale,span,32.*scale];
            let state=if on {say("已开","On")} else {say("已关","Off")};
            let state_w=self.skin.width(state,0)+4.;
            let label_w=(l-left-state_w-20.).max(1.);
            let text_scale=(a[3]/20.).min(1.);
            let label_scale=(label_w/self.skin.width(label,0).max(1.)).min(text_scale);
            self.skin.text_scaled(t,label,0,[left,cy-10.*label_scale,label_w],p.ivory,label_scale,false);
            self.skin.text_scaled(t,state,0,[l-10.,cy-10.*text_scale,state_w],
                if on {p.gold} else {p.muted},text_scale,true);
            // The entire row remains clickable. A selected button face would
            // add a second indicator to the opposite end of the track.
            let h=(a[3]-2.).min(22.);
            let track=[l,cy-h*0.5,62.,h];
            let cut=h*match p.style {Style::Staff=>0.10,Style::Walnut=>0.24,Style::Enamel=>0.34};
            let rim=if crate::lobby::contains(a,self.cursor) {p.ivory} else if on {p.edge} else {p.line};
            m.shape(&cornered(track,cut),rim);
            m.shape(&cornered(inset(track,1.),cut-0.5),p.shade);
            m.shape(&cornered(inset(track,3.),(cut-1.5).max(0.)),if on {p.accent} else {p.face});
            let cx=if on {l+62.-h*0.5-2.} else {l+h*0.5+2.};
            handle(m,[cx,cy],h*0.5-1.,on);
            Self::hit(hits,a,cmd);
        };
        toggle(m,t,hits,275.,say("地图名称","Map labels"),Command::Labels,self.labels);
        if slider {
            toggle(m,t,hits,315.,say("减少开局动效","Reduce opening motion"),
                Command::Lobby(crate::lobby::Command::ToggleOpeningMotion),self.hud.reduce_opening_motion);
        }
        let language=if slider {371.} else {335.};
        section(t,language,say("语言","Language"));
        choice(m,t,hits,0.,language,"简体中文",Command::Language(false),!self.hud.english);
        choice(m,t,hits,1.,language,"English",Command::Language(true),self.hud.english);
        let style=language+88.;
        section(t,style,say("地图画风","Map style"));
        choice(m,t,hits,0.,style,say("油画地形图","Oil Atlas"),Command::MapTheme(OilAtlas),self.hud.map_style_theme==OilAtlas);
        choice(m,t,hits,1.,style,say("写实自然","Realistic Natural"),Command::MapTheme(RealisticNatural),self.hud.map_style_theme==RealisticNatural);
        let finish=match p.style {
            Style::Staff=>say("A · 总参谋部","A · General Staff"),
            Style::Walnut=>say("B · 条约火漆","B · Treaty Seal"),
            Style::Enamel=>say("C · 皇家珐琅","C · Royal Enamel"),
        };
        let note=format!("{}  {finish}",say("当前界面主题","Current interface theme"));
        let bottom=top(style+40.);
        let room=y+height-bottom;
        skin1900::rule(m,left+span*0.15,bottom+room*0.33,span*0.7);
        self.center(t,&note,0,[x+width*0.5,bottom+room*0.62-10.],span,p.muted);
    }
    pub(crate) fn folio(&self,m:&mut Mesh,art:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,a:[f32;4],title:&str){
        self.decorated_folio(m,art,t,hits,a,title,"crest");
    }
    pub(crate) fn decorated_folio(&self,m:&mut Mesh,art:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,a:[f32;4],title:&str,crest:&str){
        self.folio_frame(m,art,hits,a,crest);
        let [x,y,w,_]=a;
        self.center(t,title,1,[x+w*0.5,y+12.],w-118.,palette().ivory);
    }
    fn folio_frame(&self,m:&mut Mesh,art:&mut Mesh,hits:&mut Vec<Hit>,a:[f32;4],crest:&str){
        let [x,y,w,_]=a;
        skin1900::panel(m,a);
        skin1900::heading(m,a,52.);
        let [px,py,pw,ph]=status_plaque(self.size);
        let crest_x=x+w*0.5-97.;
        if y>=49. && (self.session.is_none_or(|s|s.observer) || crest_x>=px+pw || y-49.>=py+ph) {
            self.skin.sprite(art,crest,[crest_x,y-49.,194.,55.]);
        }
        skin1900::rule(m,x+20.,y+52.,w-40.);
        close_button(m, hits, [x + w - 25., y + 14.], Action::Hud(Command::Page(Page::Map)));
    }
    pub fn page_rect(&self)->Option<[f32;4]>{page_rect(self.hud,self.size,self.session)}
    fn relations(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>){
        let Some([x,y,w,height])=self.page_rect() else{return;};
        let say=|zh,en|self.skin.choose(zh,en);
        let view=self.session.and_then(|session|session.relations.as_ref());
        let selected=view.and_then(|view|view.rows.iter().find(|row|row.id==view.selected));
        skin1900::panel(m,[x,y,w,height]);
        skin1900::heading(m,[x,y,w,height],44.);
        skin1900::rule(m,x+20.,y+44.,w-40.);
        let selected_name=selected.map(|row| names::entity_or("civic_organizations", &row.id, &row.label, self.skin.english()));
        let council = self.written_world.is_some() && w>=430.;
        let heading = if council { w-236. } else { w-110. };
        self.skin.text(t,selected_name.as_deref().unwrap_or(say("组织与工作","Organisations and work")),1,[x+20.,y+14.],heading,palette().ivory);
        if council {
            self.row(m,t,hits,[x+w-212.,y+10.,128.,28.],say("组织议事","Councils"),
                Some(Action::Hud(Command::RelationCouncil)),false);
        }
        back_button(m,hits,[x+w-72.,y+12.,50.,28.],Action::Hud(
            if selected.is_some(){Command::Relation(None)}else{Command::Page(Page::Map)}));
        let Some(view)=view else {
            self.skin.text(t,say("正在读取组织关系","Loading relations"),0,[x+20.,y+72.],w-40.,palette().muted);
            return;
        };
        if let Some(row)=selected.filter(|_|!view.has_local) {
            let values=[names::label("organization_kinds", &row.kind, self.skin.english()),
                names::label("organization_roles", &row.role, self.skin.english()),
                names::entity_or("places", &row.place, &row.place, self.skin.english()), row.basis.clone()];
            for (i,value) in values.iter().filter(|v|!v.is_empty()).enumerate() {
                self.skin.text(t,value,0,[x+20.,y+74.+i as f32*29.],w-40.,palette().ivory);
            }
            return;
        }
        if !view.work_feedback.is_empty() {
            self.skin.text(t,&view.work_feedback,0,[x+20.,y+48.],w-40.,palette().ivory);
        } else if council && view.confirmation.is_none() && view.drawer=="work" {
            self.skin.text(t,say("当地卸货班可在「组织议事 → 概况」查询和报名。",
                "Local unloading shifts: Councils → Overview."),0,[x+20.,y+48.],w-40.,palette().muted);
        }
        let work_title=if view.work_title.is_empty(){say("工作与经营","Work and business")}
            else{say(view.work_title.as_str(),"Livelihood, work and travel")};
        if selected.is_none() {
            let tabs = [("relations",say("我的组织","My organisations"),true),
                ("local",say("当地组织","Local organisations"),view.has_local),
                ("work",work_title,view.has_work)];
            let n=tabs.iter().filter(|(_,_,visible)|*visible).count() as f32;
            let tab_width=(w-40.-(n-1.)*6.)/n;
            for (index,(drawer,label,_)) in tabs.into_iter().filter(|(_,_,visible)|*visible).enumerate() {
                self.row(m,t,hits,[x+20.+index as f32*(tab_width+6.),y+78.,tab_width,29.],label,
                    Some(Action::Hud(Command::RelationDrawer(drawer))),view.drawer==drawer);
            }
        }
        if view.drawer=="work" || selected.is_some() {
            let start=if selected.is_some(){y+83.}else{y+125.};
            if let Some(confirmation)=&view.confirmation {
                self.skin.text(t,&confirmation.title,1,[x+20.,start],w-40.,palette().ivory);
                self.skin.text(t,&confirmation.body,0,[x+20.,start+35.],w-40.,palette().muted);
                for (index,(label, confirmed)) in [(say("确认","Confirm"),true),(say("取消","Cancel"),false)].into_iter().enumerate() {
                    self.row(m,t,hits,[x+20.+index as f32*120.,start+71.,110.,26.],label,Some(Action::Hud(Command::WorkConfirm(confirmed))),false);
                }
                return;
            }
            let offset=self.hud.market_offset.min(view.work.len().saturating_sub(1));
            let mut next=offset;
            let mut top=start;
            for (index,row) in view.work.iter().enumerate().skip(offset) {
                let action_height=if row.actions.is_empty(){0.}else{29.};
                let detail_height=24.+row.details.len() as f32*21.+if row.actions.is_empty(){0.}else{6.};
                let row_height=detail_height+action_height;
                if top+row_height>y+height-41. {break;}
                self.skin.text(t,&row.label,1,[x+20.,top],w-40.,palette().ivory);
                for (i,line) in row.details.iter().enumerate() {
                    self.skin.text(t,line,0,[x+20.,top+24.+i as f32*21.],w-40.,palette().muted);
                }
                for (action_index, action) in row.actions.iter().enumerate() {
                    let span = if row.actions.len()==1 { (w-40.).min(260.) } else { 156. };
                    self.row(m,t,hits,[x+20.+action_index as f32*166.,top+detail_height,span,25.],&action.label,
                        action.enabled.then_some(Action::Hud(Command::WorkAction(index,action_index,view.work_revision))),false);
                }
                top+=row_height+7.;
                next=index+1;
            }
            if offset>0 || next<view.work.len() {
                for (index,(label, step, enabled)) in [(say("向上","Up"),-1,offset>0),
                    (say("向下","Down"),1,next<view.work.len())].into_iter().enumerate() {
                    self.row(m,t,hits,[x+w-164.+index as f32*74.,y+height-34.,70.,24.],label,
                        enabled.then_some(Action::Hud(Command::MarketScroll(step))),false);
                }
            }
            return;
        }
        if !matches!(view.drawer.as_str(),"relations"|"local") {return;}
        if view.rows.is_empty(){
            let label=if view.drawer=="local"{say("此地暂无已登记的组织。","No organisations registered here.")}
                else{say("暂无成员或任职记录。","No membership or position records.")};
            self.skin.text(t,label,0,[x+20.,y+127.],w-40.,palette().muted);
        }
        let offset=self.hud.market_offset.min(view.rows.len().saturating_sub(1));
        let capacity=((height-166.)/34.).max(1.) as usize;
        for (i,row) in view.rows.iter().enumerate().skip(offset).take(capacity) {
            self.row(m,t,hits,[x+20.,y+126.+(i-offset) as f32*34.,w-40.,29.],
                &format!("{} · {} · {}",names::entity_or("civic_organizations", &row.id, &row.label, self.skin.english()),
                    names::label("organization_kinds", &row.kind, self.skin.english()),
                    names::label("organization_roles", &row.role, self.skin.english())),Some(Action::Hud(Command::Relation(Some(i)))),false);
        }
        if offset>0 || offset+capacity<view.rows.len(){
            for (index,(label,step,enabled)) in [(say("向上","Up"),-1,offset>0),
                (say("向下","Down"),1,offset+capacity<view.rows.len())].into_iter().enumerate(){
                self.row(m,t,hits,[x+w-164.+index as f32*74.,y+height-34.,70.,24.],label,
                    enabled.then_some(Action::Hud(Command::MarketScroll(step))),false);
            }
        }
    }
    fn character(&self, m: &mut Mesh, art: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>) {
        let Some([x,y,w,h]) = self.page_rect() else { return; };
        let skin=self.skin;
        let say=|zh,en|skin.choose(zh,en);
        let character=self.session.and_then(|s|s.character.as_ref());
        let contacts=character.is_some_and(|c|!c.oral_contacts.is_empty() || c.oral_referral.is_some());
        let travel=self.session.is_some_and(|s|s.transport.is_some());
        let contacts_x=x+w-335.;
        let travel_x=x+w-202.;
        self.folio_frame(m,art,hits,[x,y,w,h],"crest");
        // Keep the title under the crest until its right edge reaches the
        // first visible action. The buttons and title drag area stay fixed.
        let title=say("人物资料","Character record");
        let end=if contacts {contacts_x} else if travel {travel_x} else {x+w-53.};
        let run=skin.width(title,1);
        let start=(x+(w-run)*0.5).min(end-18.-run).max(x+22.);
        skin.text(t,title,1,[start,y+12.],end-16.-start,palette().ivory);
        if travel {
            self.row(m,t,hits,[travel_x,y+14.,141.,26.],say("旅行与通勤","Travel & commute"),
                Some(Action::Hud(Command::Page(Page::Travel))),false);
        }
        let Some(character)=character else {return;};
        let has_contacts=!character.oral_contacts.is_empty();
        if contacts {
            let caption=if self.hud.contacts_open {say("人物资料","Profile")} else {say("工作介绍","Referrals")};
            self.row(m,t,hits,[contacts_x,y+14.,125.,26.],caption,Some(Action::Hud(Command::Contacts)),false);
        }
        if self.hud.contacts_open && contacts {
            if has_contacts {
                let offset=self.hud.market_offset.min(character.oral_contacts.len()-1);
                self.skin.paragraph(t,&character.oral_contacts[offset],0,[x+22.,y+87.,w-44.,53.],palette().ivory,1.);
                if character.oral_contacts.len()>1 {
                    for (i,(label,step,enabled)) in [
                        (say("向上","Up"),-1,offset>0),
                        (say("向下","Down"),1,offset+1<character.oral_contacts.len()),
                    ].into_iter().enumerate(){
                        self.row(m,t,hits,[x+22.+i as f32*74.,y+142.,70.,24.],label,
                            enabled.then_some(Action::Hud(Command::MarketScroll(step))),false);
                    }
                }
            }
            if let Some(office)=&character.oral_referral {
                let label=format!("{} · {}",office.label,say("请人介绍工作","Ask for a referral"));
                let top=if character.oral_contacts.len()>1 {174.} else if has_contacts {142.} else {92.};
                self.row(m,t,hits,[x+22.,y+top,(w-44.).min(410.),27.],&label,
                    Some(Action::Hud(Command::OralReferral)),false);
            }
            return;
        }
        let profile = &character.profile;
        let social = &profile.social;
        let mut caption=if skin.english(){
            format!("About {} years old · {}",profile.age_years,skin.localized(&profile.health_status))
        }else{format!("约 {} 岁 · {}",profile.age_years,profile.health_status)};
        if let Some(name) = character.display_name(skin.english()) {
            caption=format!("{} · {caption}",skin.localized(name));
        }
        let absent=say("暂无记录","No record");
        let location = if character.in_transit { Some(say("旅途中","In transit")) }
            else { character.location.as_deref().filter(|value| !names::is_placeholder(value)) };
        let day = character.settled_day + 1;
        let p = palette();
        let left = x+22.;
        let span = w-44.;
        let compact = h < 395.;
        let caption_height = skin.person_name(t,&caption,0,[left+9.,y+59.,span-9.,if compact {22.} else {42.}],p.gold,1.);
        m.rect(left,y+62.,3.,(caption_height-6.).max(14.),p.edge);
        let top = y+83.+(caption_height-22.).max(0.);
        // The first activity line may start at h-139, including an oral work offer.
        let room = (y+h-143.-top).max(1.);
        let portrait = self.player_likeness().filter(|_| span >= 650. && room >= 185.);
        let portrait_width = if let Some(face) = portrait {
            let ph = (room - 52.).clamp(124., 170.);
            let pw = ph * 0.75;
            face.draw_in(m, [left+span-pw-4., top, pw, ph]);
            pw+18.
        } else { 0. };
        let available = span-portrait_width;
        let column = self.draw_opening_details(t,character,[left,top,available,room.min(132.)]);
        if column < available {m.rect(left+column+4.,top,1.,room.min(132.),p.line);}
        let place = location.unwrap_or(absent);
        let place_day = if skin.english() { format!("{place} · Day {day}") }
            else {format!("{place} · 第 {day} 日")};
        let work = social.occupation.as_deref().filter(|s|!s.is_empty());
        let links = social.relationships.as_deref().unwrap_or_default();
        let shared = work.is_some_and(|job|links.iter().any(|org|org==job));
        let other = links.iter().map(String::as_str).filter(|org|Some(*org)!=work).collect::<Vec<_>>().join("、");
        let money = social.economic_situation.as_deref().unwrap_or(absent);
        let education = social.education.as_deref().unwrap_or(absent);
        let mut fields = vec![
            (say("所在地","Location"),place_day.as_str()),
            (if shared {say("工作与组织","Work & org.")} else {say("工作","Work")},work.unwrap_or(absent)),
        ];
        if !shared || !other.is_empty() {
            fields.push((if shared {say("其他组织","Other orgs")} else {say("组织","Organisation")},
                if other.is_empty() {absent} else {other.as_str()}));
        }
        fields.push((say("现金","Cash"),money.strip_prefix("现金 ").unwrap_or(money)));
        fields.push((say("家庭","Family"),social.family_background.as_deref().unwrap_or(absent)));
        fields.push(match education.strip_prefix("识字 · ") {
            Some(languages) => (say("识字语言","Reads"), languages),
            None => (say("教育","Education"),education),
        });
        let row = (room/(fields.len()+1) as f32).min(29.);
        let key = if skin.english() {108.} else {94.};
        let history = if profile.history.is_empty() { absent.to_owned() } else { profile.history.join("、") };
        let mut summary = format!("{} · {history}",say("经历","History"));
        let conditions = profile.traits.iter().filter(|value| !profile.history.contains(value)).map(String::as_str).collect::<Vec<_>>();
        if !conditions.is_empty() {
            summary.push_str(&format!("    {} · {}",say("特质","Traits"),conditions.join("、")));
        }
        // Share one row only when the full single-column body can return to native size.
        let paired_row = ((top+room-top.ceil())/fields.len() as f32).floor();
        let half = ((column-16.)*0.5).floor();
        let pair = if compact && column==span && row<21. && paired_row>=21.
            && !summary.contains('\n') && skin.width(&summary,0)+11.<=column
            && fields.iter().all(|&(label,value)| !value.contains('\n')
                && skin.width(label,0)+10.<=key && skin.width(value,0)+key+5.<=column) {
            fields.windows(2).enumerate().filter_map(|(i,items)| {
                let a=skin.width(items[0].1,0);
                let b=skin.width(items[1].1,0);
                (a.max(b)+key+5.<=half).then_some((i,a+b))
            }).min_by(|a,b|a.1.total_cmp(&b.1)).map(|(i,_)|i)
        } else {None};
        let (body_top,row) = if pair.is_some() {(top.ceil(),paired_row)} else {(top,row)};
        let scale = (row/21.).min(1.);
        for (i,(label,value)) in fields.iter().enumerate() {
            let index=i-usize::from(pair.is_some_and(|first|i>first));
            let second=index!=i && pair==Some(index);
            let line = body_top + index as f32*row;
            let baseline = |s:f32| {
                let pos=line+(row-20.*s)*0.5;
                if pair.is_some() {pos.round()} else {pos}
            };
            if !second {
                m.rect(left,line,column,row-1.,skin1900::alpha(if index%2==0 {p.raised} else {p.shade},79));
            } else {
                m.rect((left+half+8.).round(),line+4.,1.,row-9.,p.line);
            }
            let start=if pair.is_some() {left.round()+if second {half+16.} else {0.}} else {left};
            skin.text_scaled(t,label,0,[start+5.,baseline(scale),key-9.],p.muted,scale,false);
            let available = (if pair==Some(index) {half} else {column})-key-4.;
            let fit = scale.min(available/(skin.width(value,0)+1.));
            skin.text_scaled(t,value,0,[start+key,baseline(fit),available],
                if *value==absent {p.muted} else {p.ivory},fit,false);
        }
        let history_top = body_top + row*(fields.len()-usize::from(pair.is_some())) as f32;
        let history_width = if history_top < top+132. {column}
            else if history_top < top+170. {available} else {span};
        let remaining = top+room-history_top;
        if remaining>=43. {
            skin.paragraph(t,&summary,0,[left+5.,history_top+2.,history_width-9.,remaining-2.],p.ivory,1.);
        } else {
            let fit = scale.min((history_width-10.)/(skin.width(&summary,0)+1.));
            let start=if pair.is_some() {left.round()} else {left};
            skin.text_scaled(t,&summary,0,[start+5.,history_top,history_width-9.],p.ivory,fit,false);
        }
        let traits_y = y+h-155.;
        if self.session.is_some_and(|session| session.activities.is_some()) {
            self.personal_activities(m,t,hits,[x,y+h-151.,w,151.]);
        } else if let Some(assessment) = &character.assessment {
            for (index, line) in assessment.explanation.iter().skip(1).take(2).enumerate() {
                skin.text(t,line,0,[x+22.,traits_y+25.+index as f32*22.],w-44.,palette().muted);
            }
        }
        let councils = self.written_world.is_some() && self.session.is_some_and(|s| !s.observer);
        let stride = ((w-44.+11.) / if councils {4.} else {3.}).min(166.);
        for (index, (label, action)) in [
            (say("定位人物","Find player"), Command::LocatePlayer),
            (say("关系与工作","Work & relations"), Command::Page(Page::Relations)),
            (say("持有物","Inventory"), Command::Page(Page::Property)),
            (say("组织议事","Councils"), Command::Gameplay(gameplay::Control::Open(gameplay::Drawer::Council))),
        ].into_iter().take(if councils {4} else {3}).enumerate() {
            let enabled=!matches!(action,Command::LocatePlayer) || self.session.is_some_and(|session|!session.coordinates.is_empty());
            self.row(m,t,hits,[x+22.+index as f32*stride,y+h-45.,stride-11.,26.],label,enabled.then_some(Action::Hud(action)),false);
        }
    }
    fn personal_activities(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,[x,y,w,h]:[f32;4]) {
        let Some(activities) = self.session.and_then(|session| session.activities.as_ref()) else { return; };
        let say = |zh,en| self.skin.choose(zh,en);
        let rows = [
            (PersonalActivity::Lesson, say("学习识字", "Attend reading lesson"), activities.lesson),
            (PersonalActivity::ReadNotice, say("请教师代读", "Ask teacher to read the notice"), activities.read_notice),
            (PersonalActivity::Rest, say("安排休息", "Schedule rest"), activities.rest),
        ];
        let label = match activities.scheduled {
            Some(PersonalActivity::Lesson) => say("已安排课程，推进时间以完成。","Lesson scheduled. Advance time to attend.").to_owned(),
            Some(PersonalActivity::ReadNotice) => say("已约教师，推进时间以听取公告。","Teacher arranged. Advance time to hear the notice.").to_owned(),
            Some(PersonalActivity::Rest) => say("已安排休息。已食用的食物有助于恢复。","Rest scheduled. Food already eaten aids recovery.").to_owned(),
            None => activities.oral_notice.clone().unwrap_or_else(||
                say("休息与进食有助于恢复。","Rest and food aid recovery.").into()),
        };
        let offset = 48.;
        let top = y+h-91.-offset;
        if let Some(work) = &activities.oral_work {
            let employer = say(&work.employer, &work.employer_english);
            let polity = work.wage_polity.as_deref().or_else(|| self.session.map(|s| s.polity.as_str()));
            let wage = wwo_map_lab::display_currency::currency(polity.unwrap_or("")).localized(work.wage_per_hour, self.skin.english());
            let terms = if self.skin.english() {
                format!("{} h/shift · {} per hour · Pay in {} days", work.hours, wage, work.wage_delay)
            } else {
                format!("每班 {} 小时 · 时薪 {} · {} 日后发薪", work.hours, wage, work.wage_delay)
            };
            let (title, details, confirming, button) = match work.state {
                OralWorkState::Offer { vacancies, confirming } => {
                    let title = if matches!(activities.oral_work_feedback, Some(OralWorkFeedback::Unavailable)) {
                        say("当前无法申请", "Application unavailable")
                    } else {
                        if work.referred {say("联络员口述","Coordinator’s referral")} else {say("教师口述", "Teacher's notice")}
                    };
                    let details = format!("{} {vacancies} · {terms}", say("空缺", "Openings"));
                    let button = if vacancies > 0 { say("申请","Apply") } else { say("暂无空缺","No openings") };
                    (title, details, confirming, button)
                }
                OralWorkState::Contract { booked, present, can_book } => {
                    let button = if booked { say("已登记","Shift booked") }
                        else if !present { say("不在工作地点","Away from work") }
                        else if can_book { say("登记工作","Book shift") }
                        else { say("今日无法登记","Unavailable today") };
                    (say("劳动合同", "Employment contract"), terms, false, button)
                }
            };
            let title = format!("{title} · {employer}");
            let actions_width = if confirming { 188. } else { 136. };
            self.skin.text(t,&title,0,[x+22.,top],w-52.-actions_width,palette().ivory);
            self.skin.text(t,&details,0,[x+22.,top+18.],w-52.-actions_width,palette().muted);
            let button_x = x+w-22.-actions_width;
            if confirming {
                for (index,(label,confirm)) in [(say("确认申请","Confirm"),true),(say("取消","Cancel"),false)].into_iter().enumerate() {
                    self.row(m,t,hits,[button_x+index as f32*96.,top+3.,92.,29.],label,
                        Some(Action::Hud(Command::WorkConfirm(confirm))),false);
                }
            } else {
                let enabled = activities.oral_work_action(work.revision).is_some();
                self.row(m,t,hits,[button_x,top+3.,actions_width,29.],button,
                    enabled.then_some(Action::Hud(Command::OralWorkAction(work.revision))),false);
            }
        } else {
            let status = match activities.oral_work_feedback {
                Some(OralWorkFeedback::Signed) => say("劳动合同已签订。","Employment contract signed."),
                Some(OralWorkFeedback::Unavailable) => say("该岗位当前无法申请。","The job is no longer available."),
                None => &label,
            };
            self.skin.text(t,status,0,[x+22.,top+5.],w-44.,palette().ivory);
        }
        let button_width = (w-56.)/3.;
        for (index,(kind,label,enabled)) in rows.into_iter().enumerate() {
            self.row(m,t,hits,[x+22.+index as f32*(button_width+6.),y+h-52.-offset,button_width,29.],
                label,enabled.then_some(Action::Hud(Command::PersonalActivity(kind))),activities.scheduled==Some(kind));
        }
    }

    fn finance(&self,m:&mut Mesh,art:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>){
        let Some([x,y,w,h])=self.page_rect() else{return;};
        self.folio(m,art,t,hits,[x,y,w,h],"财务");
        let Some(s)=self.session else {
            self.skin.text(t,self.skin.choose("当前没有可用的账务记录。","No account records available."),0,[x+20.,y+69.],w-40.,palette().muted);return;
        };
        self.skin.text(t,&s.finance.summary,0,[x+18.,y+68.],w-36.,palette().ivory);
        if s.finance.rows.is_empty(){self.skin.text(t,"暂无账务记录。",0,[x+18.,y+108.],w-36.,palette().muted);}
        for (i,row) in s.finance.rows.iter().enumerate(){
            let top=y+110.+i as f32*28.;
            self.skin.text(t,&row.description,0,[x+18.,top],w*0.72,palette().ivory);
            let ink=if row.amount.starts_with('+'){palette().success}else{palette().warning};
            self.skin.text(t,&row.amount,0,[x+w-18.-self.skin.width(&row.amount,0),top],120.,ink);
        }
        for (i,(label,page,enabled)) in [("较新记录",s.finance.page.saturating_sub(1),s.finance.page>0),("较早记录",s.finance.page.saturating_add(1),s.finance.more)].into_iter().enumerate(){
            if s.finance.more || s.finance.page>0 {
                self.row(m,t,hits,[x+18.+i as f32*96.,y+h-52.,86.,25.],label,enabled.then_some(Action::Hud(Command::FinancePage(page))),false);
            }
        }
    }
    fn technology(&self,m:&mut Mesh,art:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>){
        let Some([x,y,w,h])=self.page_rect() else{return;};
        let technology=self.session.map(|s|&s.technology);
        let title=technology.map(|p|format!("{} · 科技",p.country)).unwrap_or_else(||"科技".into());
        self.folio(m,art,t,hits,[x,y,w,h],&title);
        let Some(p)=technology else{self.skin.text(t,self.skin.choose("暂无科技资料。","No technology records available."),0,[x+20.,y+69.],w-40.,palette().muted);return;};
        for (i,(section,label)) in [(Tech::Capacity,"工程与能力"),(Tech::Chronicle,"发展纪事"),(Tech::Public,p.public_country.as_str())].into_iter().enumerate(){
            if label.is_empty(){continue;}
            self.row(m,t,hits,[x+22.+i as f32*132.,y+60.,122.,29.],label,Some(Action::Hud(Command::Technology(section))),self.hud.tech==section);
        }
        let start=y+103.;
        if self.hud.tech==Tech::Chronicle {
            if p.milestones.is_empty(){self.skin.text(t,"本局还没有科技里程碑。",0,[x+22.,start+12.],w-44.,palette().muted);}
            for (i,row) in p.milestones.iter().enumerate().take(3){
                let top=start+i as f32*36.;
                self.skin.text(t,&row.date,0,[x+24.,top+3.],145.,palette().muted);
                self.row(m,t,hits,[x+173.,top,w-199.,28.],&names::entity_or("technologies", &row.title, &row.title, self.skin.english()),Some(Action::Hud(Command::Milestone(i))),self.hud.milestone==i);
            }
            if let Some(row)=p.milestones.get(self.hud.milestone).or_else(||p.milestones.last()){
                self.skin.text(t,&names::label("technology_categories", &row.kind, self.skin.english()),0,[x+22.,y+h-79.],w-44.,palette().muted);
                self.skin.text(t,&names::label("technology_modifiers", &row.effect, self.skin.english()),0,[x+22.,y+h-54.],w-44.,palette().ivory);
            }
            return;
        }
        let public=self.hud.tech==Tech::Public;
        let heading=if public{"公开的开局能力"}else{"1900 年 · 开局技术底册"};
        self.skin.text(t,heading,0,[x+22.,start],w-44.,palette().ivory);
        let plates=if public{&p.public_foundation}else{&p.foundation};
        if plates.is_empty(){self.skin.text(t,"尚无该国的科技基础资料。",0,[x+22.,start+48.],w-44.,palette().muted);}
        let width=(w-44.)/plates.len().max(1) as f32;
        for (i,entry) in plates.iter().enumerate(){
            let left=x+22.+i as f32*width;
            m.rect(left,start+28.,width,146.,palette().shade);
            let mut grid=palette().line;
            grid[3]=70;
            for j in 0..(width/16.) as usize {m.rect(left+j as f32*16.,start+28.,0.7,146.,grid);}
            for j in 0..10 {m.rect(left,start+28.+j as f32*16.,width,0.7,grid);}
            Self::engraving(m,[left+width*0.5,start+73.],&entry.kind);
            self.skin.text(t,&names::entity_or("technologies", &entry.title, &entry.title, self.skin.english()),0,[left+9.,start+99.],width-18.,palette().ivory);
            self.skin.text(t,&entry.description,0,[left+9.,start+123.],width-18.,palette().muted);
        }
        if !public && self.native_session {
            self.row(m,t,hits,[x+22.,y+h-48.,156.,28.],self.skin.choose("打开科技研发","Research"),
                Some(Action::Hud(Command::Gameplay(gameplay::Control::Open(gameplay::Drawer::Research)))),false);
        } else if !public {
            let status=if p.project_active {
                self.skin.choose("工程进行中，无法在此页变更。","Project in progress. Changes are unavailable here.")
            } else {
                self.skin.choose("本局暂无可查看的工程项目。","No projects to display.")
            };
            self.skin.text(t,status,0,[x+22.,y+h-48.],w-44.,palette().muted);
        }
    }
    fn engraving(m:&mut Mesh,[x,y]:[f32;2],kind:&str){
        match kind {
            "rail"=>{
                for dx in [-10.,-5.,0.,5.,10.] {m.rect(x+dx,y-10.,1.5,20.,palette().ivory);}
                for dy in [-7.,7.] {m.rect(x-13.,y+dy,26.,1.7,palette().ivory);}
            },
            "rollers"=>for dy in [-8.,0.,8.] {
                m.rect(x-13.,y+dy,26.,1.7,palette().ivory);rim(m,[x-10.,y+dy-2.,20.,5.],1.,0.8,palette().ivory);
            },
            _=>{
                arc(m,[x,y],10.,0.,6.283,1.8,palette().ivory);arc(m,[x,y],5.,0.,6.283,1.2,palette().ivory);
                m.rect(x-14.,y,28.,1.5,palette().ivory);m.rect(x-9.,y+11.,18.,1.5,palette().ivory);
            }
        }
    }
    fn messages(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,center:f32){
        let [w,h]=self.size.map(|v|v as f32);
        let kind=crate::ui::floating::Kind::Messages;
        let a @ [x,y,width,height]=self.hud.floating.bounds(kind,self.size,message_rect([w,h],center));
        hits.push(Hit{area:a,action:Action::Floating(kind)});
        let p=palette();
        let left=x+23.;
        let span=width-46.;
        skin1900::panel(m,a);
        skin1900::heading(m,a,51.);
        self.center(t,self.skin.choose("消息记录","Messages"),1,[x+width*0.5,y+17.],width-108.,p.ivory);
        close_button(m,hits,[x+width-21.,y+17.],Action::Hud(Command::Messages));
        skin1900::rule(m,left,y+51.,span);
        let Some(s)=self.session else {self.skin.text(t,self.skin.choose("暂无消息。","No messages."),0,[left,y+69.],span,p.muted);return;};
        if s.messages.is_empty() {
            self.center(t,self.skin.choose("暂无消息。","No messages."),0,[x+width*0.5,y+height*0.5],span,p.muted);
            return;
        }
        let offset=self.hud.message_offset.min(s.messages.len()-1);
        let mut top=y+64.;
        let bottom=y+height-20.;
        let mut visible=0;
        for (i,msg) in s.messages.iter().enumerate().skip(offset) {
            let action=!msg.action.is_empty();
            let command_h=if action {31.} else {0.};
            let available=bottom-top-23.-command_h;
            if available<22. {break;}
            let wrapped=self.skin.wrapped_lines(&msg.text,0,span,1.);
            let skip=if i==offset {self.hud.message_line.min(wrapped.len().saturating_sub(1))} else {0};
            let lines=wrapped.len().saturating_sub(skip).max(1);
            let body=(lines as f32*21.+2.).min(available);
            if visible>0 && body<lines as f32*21.+2. {break;}
            if visible>0 {m.rect(left,top-7.,span,1.,p.line);}
            let date_w=(self.skin.width(&msg.received_at,5)+2.).min(span*0.56);
            self.skin.text(t,&msg.source,5,[left,top],span-date_w-6.,p.gold);
            self.skin.text_scaled(t,&msg.received_at,5,[left+span,top,date_w],p.muted,1.,true);
            let count=(body/21.).floor() as usize;
            for (j,line) in wrapped.iter().skip(skip).take(count).enumerate() {
                self.skin.text_raw(t,line,0,[left,top+23.+21.*j as f32],span,p.ivory);
            }
            if lines>count {m.rect(left,top+23.+body,span,1.,p.edge);}
            top+=23.+body;
            if action {
                self.row(m,t,hits,[left,top+4.,78.,26.],self.skin.choose("查看","View"),
                    Some(Action::Hud(Command::MessageLink(i))),false);
            }
            top+=command_h+14.;
            visible+=1;
        }
        if let Some((track,thumb))=drawer_scrollbar([x+1.,y+60.,width,height-79.],visible,s.messages.len(),offset) {
            m.rect(track[0],track[1],1.,track[3],p.line);
            m.rect(thumb[0]-1.,thumb[1],3.,thumb[3],p.gold);
        }
    }
    fn map_search(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,area:[f32;4]) {
        let [x,y,w,h]=area;
        let hit=Hit{area,action:Action::Search};
        let hovered=compass::contains(&hit,self.cursor);
        let [cx,cy]=[x+w*0.5,y+h*0.5];
        compass::roundel(m,[cx,cy],w*0.5,self.search_open,hovered);
        let ink=compass::ink(self.search_open,hovered);
        arc(m,[cx-2.5,cy-2.5],6.75,0.,std::f32::consts::TAU,2.,ink);
        m.line([cx+2.,cy+2.],[cx+10.,cy+10.],2.75,ink);
        hits.push(hit);
        if hovered {
            let label=self.skin.choose("搜索地图","Search map");
            let width=self.skin.width(label,0)+20.;
            let left=(x+w*0.5-8.).min(self.size[0] as f32-width-8.);
            skin1900::panel(m,[left,y-33.,width,28.]);
            self.skin.text(t,label,0,[left+10.,y-30.],width-20.,palette().ivory);
        }
    }

    fn menu(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>){
        let [w,h]=self.size.map(|v|v as f32);
        let menu=self.hud.menu;
        if menu==Menu::None{return;}
        let area=menu_rect(self.hud,self.size);
        let [x,y,width,height]=area;
        if menu.modal(){
            m.rect(0.,0.,w,h,skin1900::alpha(palette().shade,144));hits.clear();
        }
        hits.push(Hit{area,action:Action::Floating(self.hud.menu_kind())});
        skin1900::panel(m,area);
        let title=match menu{
            Menu::System=>self.skin.choose("系统菜单","System menu"),Menu::Save=>"保存",Menu::Load=>"加载",
            Menu::Overwrite(_)=>"覆盖已有存档？",Menu::Departure=>"保存当前游戏？",
            Menu::Settings=>{
                self.settings(m,t,hits,area,Command::Menu(Menu::System),false);
                return;
            }
            Menu::None=>unreachable!(),
        };
        skin1900::heading(m,area,49.);
        self.center(t,title,1,[x+width*0.5,y+17.],width-116.,palette().ivory);
        skin1900::rule(m,x+28.,y+49.,width-56.);
        let action=|command|Some(Action::Hud(command));
        match menu {
            Menu::System=>{
                let connected=self.session.is_some();
                let slots=self.session.is_some_and(|s|!s.observer);
                close_button(m,hits,[x+width-23.,y+17.],Action::Hud(Command::Menu(Menu::None)));
                let p=palette();
                let rows=[(self.skin.choose("保存","Save"),slots.then_some(Command::Menu(Menu::Save))),
                    (self.skin.choose("加载","Load"),slots.then_some(Command::Menu(Menu::Load))),
                    (self.skin.choose("设置","Settings"),Some(Command::Menu(Menu::Settings))),
                    (self.skin.choose("返回主菜单","Return to main menu"),self.managed.then_some(Command::Departure("system:main_menu"))),
                    (self.skin.choose("退出","Quit"),(!connected||self.managed).then_some(Command::Quit))];
                for (i,(label,cmd)) in rows.into_iter().enumerate() {
                    let a=[x+32.,y+63.+i as f32*45.,width-64.,36.];
                    let color=if cmd.is_some(){p.ivory}else{p.muted};
                    self.button_face(m,a,false,cmd.is_some());
                    if i==3 {m.rect(a[0]+18.,a[1]-5.,a[2]-36.,1.,p.line);}
                    {
                        let (cx,cy)=(a[0]+23.,a[1]+18.);
                        let ink=if cmd.is_none(){p.line}else if i==4 {p.danger}else{p.gold};
                        if i<2 {
                            // Tray with an inward or outward arrow.
                            m.rect(cx-8.,cy+6.,16.,2.,ink);
                            for side in [-1.,1.] {
                                m.rect(cx+side*7.-1.,cy+2.,2.,5.,ink);
                            }
                            let dir=if i==0 {1.} else {-1.};
                            let tip=cy-2.5+dir*5.5;
                            m.rect(cx-1.,cy-8.,2.,11.,ink);
                            for side in [-1.,1.] {
                                m.line([cx,tip],[cx+side*4.5,tip-dir*4.5],2.,ink);
                            }
                        } else if i==2 {
                            arc(m,[cx,cy],5.5,0.,std::f32::consts::TAU,2.,ink);
                            for tooth in 0..8 {
                                let (s,c)=(tooth as f32*std::f32::consts::FRAC_PI_4).sin_cos();
                                m.line([cx+6.*c,cy+6.*s],[cx+9.*c,cy+9.*s],2.5,ink);
                            }
                            m.rect(cx-1.,cy-1.,2.,2.,ink);
                        } else if i==3 {
                            m.line([cx+7.,cy+6.],[cx+7.,cy-2.],2.,ink);
                            m.line([cx+8.,cy-2.],[cx-7.,cy-2.],2.,ink);
                            for dy in [-5.,5.] {m.line([cx-7.,cy-2.],[cx-2.,cy-2.+dy],2.,ink);}
                        } else {
                            arc(m,[cx,cy],7.,-0.94,4.08,2.,ink);
                            m.line([cx,cy-9.],[cx,cy+1.],2.,ink);
                        }
                    }
                    let space=a[2]-72.;
                    let text_width=self.skin.width(label,0);
                    let scale=(space/(text_width+1.)).min(1.);
                    self.skin.text_scaled(t,label,0,[x+(width-text_width*scale)*0.5,
                        a[1]+7.+10.*(1.-scale),space],color,scale,false);
                    if let Some(cmd)=cmd {Self::hit(hits,a,cmd);}
                }
            },
            Menu::Save|Menu::Load=>{
                if let Some(session)=self.session {
                    let mut top=y+61.;
                    for row in session.slots.iter().filter(|r|menu==Menu::Load||r.slot>0){
                        let show_diagnostic=menu==Menu::Load&&!row.can_read&&row.diagnostic.is_some();
                        let enabled=!self.hud.waiting_slot&&(menu==Menu::Save||row.can_read||show_diagnostic);
                        let command=if show_diagnostic {Command::SlotDiagnostic(row.slot)}else{Command::Slot(row.slot)};
                        let label=if show_diagnostic {format!("{} · 查看诊断",row.name)}else{row.name.clone()};
                        let side_diagnostic=menu==Menu::Save&&row.diagnostic.is_some();
                        let row_width=width-28.-if side_diagnostic {80.}else{0.};
                        self.slot_row(m,t,hits,[x+14.,top,row_width,28.],row,&label,enabled.then_some(Action::Hud(command)));
                        if side_diagnostic {
                            self.row(m,t,hits,[x+width-87.,top,73.,28.],"诊断",
                                (!self.hud.waiting_slot).then_some(Action::Hud(Command::SlotDiagnostic(row.slot))),false);
                        }
                        top+=55.;
                    }
                    let error = &session.slot_error;
                    self.skin.text(t,error,0,[x+14.,y+height-50.],width-140.,palette().ivory);
                }else{self.skin.text(t,self.skin.choose("当前无法读取存档。","Saved games unavailable."),0,[x+24.,y+61.],width-48.,palette().muted);}
                back_button(m,hits,[x+width-77.,y+height-49.,49.,29.],Action::Hud(Command::Menu(Menu::None)));
            },
            Menu::Overwrite(slot)=>{
                back_button(m,hits,[x+26.,y+65.,49.,28.],Action::Hud(Command::Menu(Menu::Save)));
                self.row(m,t,hits,[x+width-156.,y+65.,140.,28.],"覆盖",action(Command::ConfirmSlot(slot)),false);
            },
            Menu::Departure=>{
                let pending=self.session.is_some_and(|s|s.saving);
                for (i,(label,verb)) in [("取消","departure:cancel"),("不保存","departure:discard"),("保存并离开","departure:save")].into_iter().enumerate(){
                    self.row(m,t,hits,[x+14.+i as f32*137.,y+67.,128.,29.],label,(!pending).then_some(Action::Hud(Command::Departure(verb))),false);
                }
                if let Some(s)=self.session {
                    let error = &s.slot_error;
                    self.skin.text(t,error,0,[x+16.,y+107.],width-32.,palette().ivory);
                }
            },
            Menu::None|Menu::Settings=>(),
        }
    }
}
const CLOCK_ANGLES:[f32;5]=crate::mechanical::ANGLES;
const CLOCK_HAND_TIP:f32=165.; // Matches the hand tip in hud.wgsl.
fn clock_radius(width:f32)->f32 {116_f32.min(width*0.22)}
pub const CLOCK_SPEEDS:[u32;5]=[0,1,2,3,4];
pub fn clock_index(session:Option<&Session>)->usize {
    session.filter(|s|!s.paused).and_then(|s|CLOCK_SPEEDS.iter().position(|v|*v==s.speed)).unwrap_or(0)
}
pub fn clock_angle([x,y]:[f64;2],width:u32)->f32 {
    (y as f32).atan2(x as f32-width as f32).to_degrees().rem_euclid(360.)
        .clamp(CLOCK_ANGLES[CLOCK_ANGLES.len()-1],CLOCK_ANGLES[0])
}
pub fn clock_at(angle:f32)->usize {
    let spacing=CLOCK_ANGLES[0]-CLOCK_ANGLES[1];
    (((CLOCK_ANGLES[0]-angle)/spacing).round() as usize).min(CLOCK_ANGLES.len()-1)
}
pub fn clock_sector_hit([x,y]:[f64;2],width:u32,session:Option<&Session>)->bool {
    if session.is_none(){return false;}
    let width=width as f32;
    let [dx,dy]=[x as f32-width,y as f32];
    let radius=clock_radius(width);
    let factor=radius/184.;
    dx<=0. && dy>=0. && dx.hypot(dy)<=radius+4.*factor
}
pub fn clock_hit([x,y]:[f64;2],width:u32,session:Option<&Session>,display:Option<f32>)->bool {
    if session.is_none(){return false;}
    let width=width as f32;
    let [x,y]=[x as f32-width,y as f32];
    let radius=clock_radius(width);
    let factor=radius/184.;
    let distance=x.hypot(y);
    if distance<=34.*factor {return false;}
    if x<=0. && y>=0. && distance<=radius+4.*factor {return true;}
    let (dy,dx)=display.unwrap_or(CLOCK_ANGLES[clock_index(session)]).to_radians().sin_cos();
    let shaft=(x*dx+y*dy).clamp(32.*factor,CLOCK_HAND_TIP*factor);
    (x-dx*shaft).hypot(y-dy*shaft)<=10.
}
pub fn gear_hit([x,y]:[f64;2],width:u32)->bool {
    (x-f64::from(width)).hypot(y)<=f64::from(clock_radius(width as f32)*34./184.)
}
pub(crate) fn portrait_actions(native:bool)->[(&'static str,&'static str,Command);3] {
    [("accounts","财务",Command::Page(Page::Finance)),
     if native { ("belongings","商簿",Command::Gameplay(gameplay::Control::Open(gameplay::Drawer::Commerce))) }
     else { ("belongings","持有物",Command::Page(Page::Property)) },
     ("relations","关系与工作",Command::Page(Page::Relations))]
}
fn portrait_action_center(index:usize,height:f32)->[f32;2] {
    [12.+[23.,66.,109.][index],height-168.+[127.,135.,127.][index]]
}
fn portrait_action_sprite(index: usize, height: f32) -> [f32; 4] {
    let [cx, cy] = portrait_action_center(index, height);
    [cx - 19., cy - 21., 38., 42.]
}
pub fn portrait_action_hit(index:usize,height:f32,[x,y]:[f64;2])->bool {
    let [cx,cy]=portrait_action_center(index,height);
    (x-f64::from(cx)).hypot(y-f64::from(cy))<=19.
}
pub fn page_rect(hud:&Hud,size:[u32;2],session:Option<&Session>)->Option<[f32;4]>{
    let [w,h]=size.map(|v|v as f32);
    let rect=match hud.page {
        Page::Map=>None,
        Page::Finance=>{let a=(w-155.).min(900.);Some([(w-a)*0.5,106.,a,(h-150.).min(420.)])}
        Page::Character=>{let a=(w-155.).min(820.);Some([(w-a)*0.5,106.,a,(h-142.).min(460.)])}
        Page::Travel=>{
            let height=if hud.transport_lots_open || hud.transport_directory.is_some() {462.}
                else if hud.transport_steps {550.} else {367.};
            Some([18.,86.,(w-36.).min(502.),(h-142.).min(height)])
        },
        Page::Technology=>{
            let height=if hud.tech==Tech::Chronicle{318.}else{344.};
            Some([18.,((h-height)*0.48).min(h-168.-height-10.).max(84.),(w*0.58).min(615.),height])
        }
        Page::Property=>{
            let width=(w-36.).min(650.);
            let rows=session.map_or(0,|s|s.property.len());
            let height=(114.+rows as f32*33.).clamp(232.,420.).min(h-150.);
            Some([(w-width)*0.5,106.,width,height])
        }
        Page::Relations=>{
            let width=(w-clock_radius(w)-36.).min(900.);
            let right=((w+width)*0.5).min(w-clock_radius(w)-12.);
            let max_height=(h-144.).min(560.);
            let height=match session.and_then(|s|s.relations.as_ref()) {
                Some(v) if v.drawer=="work" || v.rows.iter().any(|r|r.id==v.selected)=>max_height,
                Some(v) if matches!(v.drawer.as_str(),"relations"|"local")=>max_height.min(202.+(v.rows.len() as f32*34.).max(24.)),
                _=>190.,
            };
            Some([right-width,106.,width,height])
        }
        Page::Market=>{
            let compact=hud.market_chooser.is_none() && hud.market_search.is_none()
                && session.and_then(|s|s.market.as_ref()).is_some_and(|v|v.quote.is_none()
                    && ((v.content=="activity" && v.orders.is_empty()) || (v.content=="transport" && v.logistics_len()==0)));
            // Keep both rows of tabs stationary when an empty ledger shrinks.
            let full_height=(h-118.).min(560.);
            let height=if compact {full_height.min(324.)} else {full_height};
            let width=(w-36.).min((w*0.54).clamp(570.,720.));
            Some([18.,((h-full_height)*0.5).max(64.),width,height])
        }
    }?;
    Some(hud.floating.bounds(hud.page_kind(session),size,rect))
}
pub fn menu_rect(hud:&Hud,size:[u32;2])->[f32;4]{
    let [w,h]=size.map(|v|v as f32);
    let rect=match hud.menu {
        Menu::System=>[(w-320.)*0.5,(h-312.)*0.5,320.,312.],
        Menu::Settings=>crate::lobby::settings_rect(size),
        Menu::Save|Menu::Load=>[(w-500.)*0.5,(h-408.)*0.5,500.,408.],
        Menu::Overwrite(_)=>[(w-430.)*0.5,(h-130.)*0.5,430.,130.],
        Menu::Departure=>[(w-440.)*0.5,(h-150.)*0.5,440.,150.],
        Menu::None=>[0.;4],
    };
    hud.floating.bounds(hud.menu_kind(),size,rect)
}
#[cfg(test)]
mod centered_system_test {
    use super::*;
    #[test]
    fn flag_and_clock_keep_controls() {
        let size=[1920,1080];
        let [_,y,w,h]=status_plaque(size);
        assert_eq!(w,2.*h);
        assert!(w>62. && y+h<gameplay::drawer_rect(size)[1]);
        let mut session=Session{hour:6,minute:9,paused:true,speed:2,..Session::default()};
        let date=crate::timeline::Date::new(1900,2,3);
        assert_eq!(clock_readings(date,&session,false),["1900","02月03日","06:09"]);
        assert_eq!(clock_index(Some(&session)),0);
        session.paused=false;
        session.minute=10;
        assert_eq!(clock_index(Some(&session)),2);
        assert_eq!(clock_readings(date,&session,false)[2],"06:10");
        assert!(gear_hit([1912.,8.],size[0]));
        assert!(clock_hit([1866.,44.],size[0],Some(&session),None));
    }
    #[test]
    fn commerce_uses_middle_brass_portrait_action() {
        let actions=portrait_actions(true);
        assert!(matches!(actions, [
            ("accounts",_,Command::Page(Page::Finance)),
            ("belongings","商簿",Command::Gameplay(gameplay::Control::Open(gameplay::Drawer::Commerce))),
            ("relations",_,Command::Page(Page::Relations)),
        ]));
        assert!(matches!(portrait_actions(false)[1].2,Command::Page(Page::Property)));
        for height in [720.,1080.] {
            for (index,[x,dy]) in [[35.,41.],[78.,33.],[121.,41.]].into_iter().enumerate() {
                let center=[x,height-dy];
                assert_eq!(portrait_action_center(index,height),center);
                for i in 0..actions.len() {
                    assert_eq!(portrait_action_hit(i,height,center.map(f64::from)),i==index);
                }
                assert!(!portrait_action_hit(index,height,center.map(|v|f64::from(v)+18.)));
                assert!(!portrait_action_hit(index,height,[151.,f64::from(height)-84.]));
            }
        }
    }
    #[test]
    fn system_panel_keeps_both_axes_centered_on_resize() {
        let hud=Hud{menu:Menu::System,..Hud::default()};
        for size in [[1280,720],[1177,813]] {
            let [x,y,w,h]=menu_rect(&hud,size);
            assert_eq!([2.*x+w,2.*y+h],size.map(|v|v as f32));
        }
    }
}

fn globe_radius(width:f32)->f32 {
    (width*0.056).clamp(52.,78.)
}
pub(crate) fn drawer_scrollbar([x,y,w,h]:[f32;4],visible:usize,rows:usize,offset:usize)->Option<([f32;4],[f32;4])> {
    let max=rows.saturating_sub(visible);
    if max==0 {return None;}
    let track=[x+w-15.,y,15.,h];
    let height=(h*visible as f32/rows as f32).max(16.);
    let dy=(h-height)*offset.min(max) as f32/max as f32;
    Some((track,[track[0],y+dy,track[2],height]))
}
pub(crate) fn last_message_line(skin:&Skin,size:[u32;2],msg:&Message)->usize {
    let [_,_,width,height]=message_rect(size.map(|v|v as f32),0.);
    let body=height-107.-if msg.action.is_empty(){0.}else{31.};
    skin.wrapped_lines(&msg.text,0,width-46.,1.).len().saturating_sub((body/21.).floor() as usize)
}
pub fn message_rect([w,h]:[f32;2],center:f32)->[f32;4]{
    let width=(w*0.34).min(320.);
    let height=(h-256.).clamp(200.,430.);
    [if w>=900. {w-width-376.} else {w-width-43.},center-height*0.5,width,height]
}
