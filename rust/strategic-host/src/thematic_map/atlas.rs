//! One selected reading, one set of breaks and one district lookup. No camera-dependent
//! simulation queries. The map, the legend and the inspector share the same bands.
mod topics;
mod source;
pub(crate) use topics::Topic;
pub(crate) mod catalog;
use topics::{tr, Scale};
use std::collections::BTreeMap;
use wwo_map_lab::{
    administrative::AdminId,
    formal_bootstrap::{InitialWorld, atlas::AtlasResidents},
    thematic_overlays::ThematicSnapshot,
};

pub(crate) const UNKNOWN: [u8; 4] = [100, 107, 116, 231];
pub(crate) const FILTERED: [u8; 4] = [50, 57, 80, 244];
pub(crate) const MISSING_FILTERED: [u8; 4] = [157, 158, 156, 240];
const LOW_HIGH: [[u8; 3]; 5] = [
    [236, 222, 181], [183, 201, 139], [100, 171, 128], [55, 128, 111], [81, 66, 101],
];
const PRESSURE: [[u8; 3]; 5] = [
    [118, 172, 137], [195, 199, 129], [228, 170, 85], [204, 97, 58], [131, 44, 54],
];
const DIPLOMACY: [[u8; 3]; 5] = [
    [160, 63, 58], [216, 141, 81], [222, 213, 170], [106, 167, 147], [52, 102, 88],
];
const CLASSES: [[u8; 3]; 12] = [
    [71, 145, 150], [211, 143, 80], [128, 120, 172], [170, 182, 104],
    [179, 92, 93], [109, 160, 193], [197, 167, 116], [78, 120, 93],
    [209, 130, 153], [109, 102, 77], [154, 188, 171], [159, 94, 60],
];

pub(crate) struct Band {
    pub color: [u8; 4],
    pub label: String,
    key: String,
}

pub(crate) struct Reading {
    pub value: String,
    pub note: String,
    pub band: usize,
    shade: Option<[u8; 4]>,
}

pub(crate) struct Sheet {
    pub topic: Topic,
    pub date: String,
    pub reference: Option<String>,
    pub bands: Vec<Band>,
    pub charted: Vec<usize>,
    pub mapped: usize,
    pub rows: Vec<Option<Reading>>,
    pub range: Option<String>,
    pub within_band: bool,
    pub missing: usize,
    pub unavailable: &'static str,
}

enum Measure {
    Number(f64),
    Category(String),
    Market(String, String),
}

pub(crate) fn market_label(world: &InitialWorld, key: &str, fallback: &str, english: bool) -> String {
    if let Some(place) = key.strip_prefix("market:center:") {
        if english || fallback.contains("译名待补") {
            for language in [english, !english] {
                let name = world.place_display_name(place, language);
                if !name.is_empty() && name!=place && !name.contains("译名待补") {
                    return name.to_owned();
                }
            }
            if let Some([lon,lat]) = world.place_coordinates(place) {
                return format!("{} {lat:.2}° {lon:.2}°", tr(("市场","Market"),english));
            }
        }
    }
    fallback.to_owned()
}

struct Observation {
    measure: Measure,
    note: String,
}

impl Observation {
    fn number(value: f64) -> Option<Self> {
        value.is_finite().then(|| Self { measure: Measure::Number(value), note: String::new() })
    }
    fn category(label: impl Into<String>) -> Option<Self> {
        let label = label.into();
        (!label.is_empty()).then(|| Self { measure: Measure::Category(label), note: String::new() })
    }
    fn with(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }
}

fn ink([r, g, b]: [u8; 3]) -> [u8; 4] { [r, g, b, 249] }

// Both the legend and district fills interpolate between the same tint and
// shade of the original band. Alpha and the band used for filtering stay fixed.
pub(crate) fn band_shade([r,g,b,a]: [u8; 4], fraction: f64) -> [u8; 4] {
    let t = fraction.clamp(0., 1.);
    let channel = |v: u8| {
        let v = f64::from(v);
        let light = v + (255. - v) * 0.36;
        let dark = v * 0.68;
        (light + (dark - light) * t).round() as u8
    };
    [channel(r), channel(g), channel(b), a]
}

fn sequence(topic: Topic) -> [[u8; 3]; 5] {
    use Topic::*;
    match topic {
        Relations => DIPLOMACY,
        Rain => [
            [242, 214, 155], [192, 199, 142], [108, 185, 164], [44, 149, 171], [32, 99, 160]],
        Frozen => [
            [226, 210, 185], [158, 202, 226], [98, 161, 211], [83, 110, 189], [77, 57, 145]],
        Residents | Urban | UrbanShare => [
            [250, 222, 187], [241, 179, 119], [226, 127, 78], [190, 76, 53], [127, 42, 38]],
        Soil => [
            [239, 204, 181], [211, 164, 134], [176, 125, 97], [139, 88, 68], [99, 58, 48]],
        Forest => [
            [175, 222, 210], [121, 195, 177], [73, 163, 143], [40, 131, 115], [24, 98, 83]],
        Fields => [
            [248, 221, 150], [234, 187, 100], [213, 149, 65], [180, 110, 45], [137, 76, 34]],
        Pasture => [
            [193, 224, 161], [151, 199, 116], [105, 168, 81], [69, 136, 64], [42, 100, 54]],
        Grass => [
            [232, 228, 143], [204, 197, 94], [168, 164, 64], [132, 132, 45], [95, 102, 36]],
        Elevation => [[143, 178, 131], [191, 187, 121], [201, 150, 91], [155, 101, 77], [235, 218, 206]],
        Shortage | Fatigue | Draft | Antiwar | Desert | Slope => PRESSURE,
        _ => LOW_HIGH,
    }
}

// Market sheets exceed the 48 swatches used by smaller topics. Step through
// 61 hues in a non-adjacent order, then vary lightness and saturation.
// Use the original band index, never the camera-sorted legend position.
fn market_rgb(index: usize) -> [u8; 3] {
    let hue = ((index % 61 * 23 + 31) % 61) as f32 * 6. / 61.;
    let high = [175., 213., 144.][(index / 61) % 3];
    let low = high * [0.43, 0.63, 0.30][(index / 183) % 3];
    let mid = low + (high - low) * (1. - (hue % 2. - 1.).abs());
    match hue as u8 {
        0 => [high, mid, low], 1 => [mid, high, low],
        2 => [low, high, mid], 3 => [low, mid, high],
        4 => [mid, low, high], _ => [high, low, mid],
    }.map(|c| c.round() as u8)
}

fn category_color(topic: Topic, label: &str, index: usize) -> [u8; 4] {
    use Topic::*;
    let rgb = match (topic, label) {
        (Markets, _) => market_rgb(index),
        (Language, "波兰语" | "Polish") => CLASSES[1],
        (Language, "俄语" | "Russian") => CLASSES[2],
        (Climate, "热带" | "Tropical") => [67, 134, 93],
        (Climate, "干旱" | "Arid") => [213, 157, 86],
        (Climate, "温带" | "Temperate") => [176, 191, 120],
        (Climate, "大陆性" | "Continental") => [87, 137, 183],
        (Climate, "极地" | "Polar") => [212, 228, 226],
        (Phase, "播种" | "Sowing") => [155, 100, 66],
        (Phase, "生长" | "Growing") => [74, 154, 80],
        (Phase, "收获" | "Harvest") => [236, 192, 76],
        (Phase, "休耕" | "Dormant") => [201, 183, 149],
        (Shock, "干旱" | "Drought") => [215, 126, 52],
        (Shock, "洪灾" | "Flood") => [57, 104, 182],
        (Shock, "霜冻" | "Frost") => [168, 225, 243],
        (Shock, "季风偏弱" | "Weak monsoon") => [167, 123, 173],
        (Shock, "无灾害" | "None") | (Health, "无公告" | "No notice")
        | (Occupied, "未占领" | "Unoccupied") | (WarStatus, "未交战" | "At peace") => PRESSURE[0],
        (Treaties | WarStatus, "交战" | "War") | (Health, "卫生公告生效" | "Under notice")
        | (Occupied, "争夺中" | "Contested") => PRESSURE[4],
        (Occupied, "占领中" | "Occupied") => PRESSURE[2],
        (Relations | Treaties | Embargo, "参照方" | "Reference") => [243, 196, 81],
        _ => {
            // Vary value after each turn of the hue set. The picker also isolates
            // a named class so the player need not distinguish every polity by hue.
            // The two fixed language swatches must never be assigned again by
            // the generic cycle. Keep the assignment independent of legend order.
            let index = if topic == Language {
                let slot = index % (CLASSES.len() * 4 - 2);
                if slot == 0 { 0 } else { slot + 2 }
            } else { index };
            let base = CLASSES[index % CLASSES.len()];
            let factor = [1., 0.76, 1.16, 0.9][(index / CLASSES.len()) % 4];
            base.map(|c| (f32::from(c) * factor).round() as u8)
        }
    };
    ink(rgb)
}

fn display(n: f64) -> String {
    if n.fract() == 0. {
        let mut s = format!("{n:.0}");
        let mut split = s.len();
        while split > 3 + usize::from(n<0.) {
            split -= 3;
            s.insert(split, ',');
        }
        s
    }
    else if n.abs() > 0. && n.abs() < 0.01 { format!("{n:.4}") }
    else { format!("{n:.2}") }
}

fn reading_number(n: f64, unit: &str) -> String {
    if unit != "%" || n.fract() == 0. { return display(n); }
    if n > 0. && n < 0.0001 { return "<0.0001".into(); }
    if n > 99.9999 && n < 100. { return ">99.9999".into(); }
    let s = if n.abs() < 0.01 || (100. - n).abs() < 0.01 {
        format!("{n:.4}")
    } else {
        format!("{n:.2}")
    };
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

impl Sheet {
    fn new(topic: Topic, world: &InitialWorld, size: usize, english: bool) -> Self {
        let now = world.clock().current_date();
        let date = if topic.geography() || topic == Topic::Borders {
            tr(("1900 开局资料", "1900 opening atlas"), english).into()
        } else {
            format!("{:04}-{:02}-{:02}", now.year, now.month, now.day)
        };
        let mut bands = Vec::new();
        if let Scale::Number(breaks, unit) = topic.scale() {
            let unit = tr(unit, english);
            for (i, rgb) in sequence(topic).into_iter().enumerate() {
                let label = match (i.checked_sub(1).and_then(|j| breaks.get(j)), breaks.get(i)) {
                    (None, Some(hi)) if *hi==1. && matches!(topic,Topic::Plants|Topic::Operating|Topic::Firms) => format!("0{unit}"),
                    (None, Some(hi)) => format!("< {}{unit}",display(*hi)),
                    (Some(lo), Some(hi)) if matches!(topic,Topic::Plants|Topic::Operating|Topic::Firms|Topic::Relations) => {
                        if *hi-*lo==1. {format!("{lo}{unit}")} else {format!("{lo} – {}{unit}",*hi-1.)}
                    }
                    (Some(lo), Some(hi)) => format!("{} – <{}{unit}",display(*lo),display(*hi)),
                    (Some(lo), None) => format!("≥ {}{unit}",display(*lo)),
                    _ => continue,
                };
                bands.push(Band { color: ink(rgb), label, key: i.to_string() });
            }
        }
        use Topic::*;
        let unavailable=tr(match topic {
            Operating | Turnover | Nutrition | Needs | Health if world.clock().current_day()==0 =>
                ("尚未日结 · 暂无当日记录","No daily record before first close"),
            Operating => ("没有当日班次记录","No current shift report"),
            Occupied => ("占领状态未知","Occupation status unknown"),
            Fatigue | Draft | Antiwar => ("暂无政区战争影响记录","No district war effects recorded"),
            Health => ("缺少当日市政卫生记录","No current municipal record"),
            Nutrition | Needs => ("缺少有效的住户日结记录","No current household close"),
            Phase | Shock => ("未记录当日种植区农事","No record for active crops"),
            Culture | Language | Religion => ("缺少当地人口分类记录","No local identity record"),
            UrbanShare => ("缺少城镇分类或常住人口为零","Missing split or zero residents"),
            Control => ("本区未登记实控政府", "No registered controller"),
            Jurisdiction => ("本区未登记法理归属", "No registered legal polity"),
            Residents => ("未取得本区人口记录", "No district population record"),
            Relations | Treaties | Embargo => ("缺实控政府或双边记录", "No controller or bilateral record"),
            Reach => ("市场或距离资料不全","Missing market or distance"),
            _ if topic.geography() => ("缺少政区面统计","No district area statistics"),
            _ => ("未取得本级记录","No record at this level"),
        },english);
        Self {
            topic, date, reference: None, bands, rows: (0..size).map(|_| None).collect(),
            range: None, within_band: false, missing: 0, mapped: 0, charted: Vec::new(), unavailable,
        }
    }

    fn build(topic: Topic, map: &crate::world::World, world: &InitialWorld,
             snapshot: Option<&ThematicSnapshot>, residents: &BTreeMap<AdminId, AtlasResidents>,
             reference: Option<&str>, english: bool) -> Self {
        let mut sheet = Self::new(topic, world, map.fixed_admin_slots(), english);
        let source = source::Source::new(topic, world, snapshot, residents, reference, english);
        if topic.diplomatic() {
            sheet.reference = reference.and_then(|id| source.name(id));
            if sheet.reference.is_none() {
                sheet.unavailable=tr(("请先选择外交参照政府","Choose a reference government"),english);
            }
        }
        let mut groups = BTreeMap::new();
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        let mut numbers = Vec::new();
        let mut charted = std::collections::BTreeSet::new();
        for area in &map.admin {
            let Some(id) = area.admin_id else { continue; };
            let Some(slot) = sheet.rows.get_mut(id.index()) else { continue; };
            let mapped = map.atlas_anchors.is_empty() || map.atlas_anchors.get(id.index()).is_some_and(Option::is_some);
            if mapped { sheet.mapped += 1; }
            let Some(obs) = source.read(area, id) else {
                if mapped { sheet.missing += 1; }
                continue;
            };
            let (band, value) = match (obs.measure, topic.scale()) {
                (Measure::Number(n), Scale::Number(breaks, unit)) => {
                    if mapped {
                        min = min.min(n);
                        max = max.max(n);
                        numbers.push((id.index(), n));
                    }
                    let unit = tr(unit, english);
                    (breaks.partition_point(|&b| n >= b), format!("{}{unit}", reading_number(n, unit)))
                }
                (group, _) => {
                    let (key, label) = match group {
                        Measure::Category(label) => (label.clone(), label),
                        Measure::Market(id, label) => (id, label),
                        Measure::Number(_) => continue,
                    };
                    let band = *groups.entry(key.clone()).or_insert_with(|| {
                        let i = sheet.bands.len();
                        sheet.bands.push(Band { color: category_color(topic, &label, i), label: label.clone(), key });
                        i
                    });
                    (band, label)
                }
            };
            if mapped { charted.insert(band); }
            *slot = Some(Reading { band, value, note: obs.note, shade: None });
        }
        if let Scale::Number(_, unit) = topic.scale() {
            if min.is_finite() {
                let unit = tr(unit, english);
                let low = reading_number(min, unit);
                let high = reading_number(max, unit);
                sheet.range = Some(if min==max {format!("{low}{unit}")}
                    else {format!("{low} – {high}{unit}")});
                // Integer and decimal formatting can express the same endpoint
                // differently (e.g. 1 versus 1.00). Keep those sheets flat.
                let visible_value = |s: &str| s.replace(',', "").parse::<f64>().ok();
                let distinct = low != high && match (visible_value(&low), visible_value(&high)) {
                    (Some(lo), Some(hi)) => lo < hi,
                    _ => true,
                };
                if charted.len()==1 && min < max && distinct {
                    sheet.within_band = true;
                    for (index, n) in numbers {
                        if let Some(row) = &mut sheet.rows[index] {
                            row.shade = Some(band_shade(sheet.bands[row.band].color, (n-min)/(max-min)));
                        }
                    }
                }
            }
            if min==max && charted.len()==1 {
                if let Some(&i)=charted.first() {
                    if i<5 { sheet.bands[i].label=sheet.range.clone().unwrap_or_default(); }
                }
            }
        }
        sheet.charted = charted.into_iter().collect();
        sheet
    }

    pub(crate) fn read(&self, id: AdminId) -> Option<&Reading> {
        self.rows.get(id.index())?.as_ref()
    }

    pub(crate) fn reading_color(&self, reading: &Reading) -> [u8; 4] {
        reading.shade.unwrap_or(self.bands[reading.band].color)
    }

    pub(super) fn paint(&self, bytes: &mut [u8], isolate: Option<usize>) {
        use super::{paint_row, ADMIN_PALETTE_ROW_BYTES, LEGACY_PALETTE_BYTES};
        let table = bytes[LEGACY_PALETTE_BYTES..].chunks_exact_mut(ADMIN_PALETTE_ROW_BYTES);
        for (row, observation) in table.zip(&self.rows).skip(1) {
            let color = match observation {
                Some(r) if isolate.is_some_and(|i| r.band != i) => FILTERED,
                Some(r) => self.reading_color(r),
                None if isolate.is_some() => MISSING_FILTERED,
                None => UNKNOWN,
            };
            paint_row(row, color.map(|c| f32::from(c) / 255.), true, false);
            row[2] |= (super::ATLAS >> 16) as u8;
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Choice {
    Network(crate::transport_scene::logistics::network::Lens),
    Toggle, Root(crate::ui::Mode), Section(catalog::Group), Read(Topic), Clear, Resources, Governments, Government(usize),
    RosterPage(usize), LegendPage(usize), Isolate(usize),
}

#[derive(Default)]
pub(crate) struct Atlas {
    pub open: bool,
    pub root: Option<crate::ui::Mode>,
    pub section: Option<catalog::Group>,
    pub picking: bool,
    pub roster_page: usize,
    pub selected: Option<Topic>,
    pub sheet: Option<Sheet>,
    pub governments: Vec<(String, String)>,
    pub reference: Option<String>,
    pub isolate: Option<usize>,
    pub legend_page: usize,
    stamp: Option<(i64, usize, bool)>,
    people: Option<(Option<&'static str>, BTreeMap<AdminId, AtlasResidents>)>,
}

impl Atlas {
    pub(super) fn choose(&mut self, choice: Choice) {
        match choice {
            Choice::Toggle => { self.open = !self.open; self.picking = false; }
            Choice::Root(mode) => { self.open = true; self.picking = false; self.root = Some(mode); self.section = None; }
            Choice::Section(group) => { self.section = Some(group); self.picking = false; }
            Choice::Read(topic) => {
                self.select(Some(topic));
                self.open = false;
                self.picking = false;
            }
            Choice::Clear | Choice::Resources | Choice::Network(_) => { self.select(None); self.open = false; self.picking = false; }
            Choice::Governments => {
                self.open = true;
                self.picking = !self.picking;
                self.roster_page = 0;
            }
            Choice::Government(index) => {
                if let Some((key, _)) = self.governments.get(index) {
                    self.reference = Some(key.clone());
                    self.select(self.selected);
                }
                self.open = false;
                self.picking = false;
            }
            Choice::RosterPage(page) => self.roster_page = page,
            Choice::LegendPage(page) => self.legend_page = page,
            Choice::Isolate(i) => self.isolate = (self.isolate != Some(i)).then_some(i),
        }
    }
    pub(super) fn invalidate(&mut self) {
        self.stamp = None;
        self.people = None;
    }
    pub(super) fn select(&mut self, topic: Option<Topic>) {
        self.selected = topic;
        self.sheet = None;
        self.isolate = None;
        self.legend_page = 0;
    }
    pub(super) fn update(&mut self, map: &crate::world::World, world: &InitialWorld,
                        snapshot: Option<&ThematicSnapshot>, english: bool) -> bool {
        let Some(topic) = self.selected else { return false; };
        let stamp = (world.clock().current_day(), world as *const InitialWorld as usize, english);
        if self.stamp == Some(stamp) && self.sheet.is_some() { return false; }
        if self.stamp != Some(stamp) {
            self.people = None;
            self.governments.clear();
        }
        if topic.diplomatic() && self.governments.is_empty() {
            self.governments = world.atlas_governments().into_iter().map(|(id, name)| {
                let label = wwo_map_lab::display_names::entity_or("civic_organizations", &id, &name, english);
                (id, label)
            }).collect();
            let eligible = |id: &str| self.governments.iter().any(|(k, _)| k == id);
            self.reference = self.reference.take().filter(|id| eligible(id))
                .or_else(|| world.appointed_government().filter(|id| eligible(id)).map(str::to_owned))
                .or_else(|| world.government_scaffold_for_polity(&world.player().polity_id)
                    .map(|gov| &gov.organization).filter(|id| eligible(id)).cloned());
        }
        if topic.section() == 0 && self.people.as_ref().is_none_or(|(axis, _)| *axis != topic.axis()) {
            self.people = Some((topic.axis(), world.atlas_residents(topic.axis())));
        }
        let empty = BTreeMap::new();
        let rows = self.people.as_ref().map_or(&empty, |(_, rows)| rows);
        let sheet = Sheet::build(topic, map, world, snapshot, rows, self.reference.as_deref(), english);
        // Keep an isolated class through the daily rollover even if rankings changed.
        self.isolate = self.isolate.and_then(|i| self.sheet.as_ref()?.bands.get(i))
            .and_then(|old| sheet.charted.iter().copied().find(|&i| sheet.bands[i].key==old.key));
        self.sheet = Some(sheet);
        self.stamp = Some(stamp);
        true
    }
}
