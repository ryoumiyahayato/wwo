use super::{mirror_avatar, palette, Character, Command, Display, Hit, Mesh, Page};
use wwo_map_lab::formal_population::CohortSex;
use wwo_map_lab::formal_character::{traits::trait_def, GoldenFinger, StarterItem};

// Retain the published player fields when a settlement owns the live world.
#[derive(Default, serde::Deserialize, serde::Serialize)]
pub(crate) struct CharacterCard {
    #[serde(default)]
    sex: Option<CohortSex>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    costume: Option<u8>,
    tags: Vec<String>,
    starter: Option<StarterItem>,
    golden: Option<GoldenFinger>,
}

#[cfg(windows)]
impl CharacterCard {
    pub(crate) fn read(world: &wwo_map_lab::formal_bootstrap::InitialWorld) -> Self {
        let engine = world.character_engine();
        Self {
            sex: world.population().sex_for_person(&world.player().id),
            costume: mirror_avatar::costume(world, &world.player().id),
            tags: engine.player_tags.clone(),
            starter: engine.starter,
            golden: engine.golden_finger,
        }
    }
}

/// Derive all mirror geometry from the actual middle shortcut, including on resize.
fn portrait_frame(height: f32) -> [f32; 4] {
    let [left, top, width, _] = super::portrait_action_sprite(1, height);
    let (w, h) = (88., 124.);
    [left + (width - w) * 0.5, top - 3. - h, w, h]
}

impl Display<'_> {
    fn player_mirror_bounds(&self) -> Option<[f32; 4]> {
        self.session.filter(|s| !s.observer)?.character.as_ref()?;
        if self.hud.page != Page::Map || self.hud.menu.modal() || self.population_debug {
            return None;
        }
        let [width, height] = self.size.map(|x| x as f32);
        let frame = portrait_frame(height);
        // Leave the clock and the central globe unobstructed on tiny windows.
        (height >= 266. && frame[0] + frame[2] + 4. <= width * 0.5 - super::globe_radius(width))
            .then_some(frame)
    }

    pub(crate) fn reserve_character_card(&self, occupied: &mut Vec<[f32; 4]>) {
        occupied.extend(self.player_mirror_bounds());
    }

    pub(super) fn player_likeness(&self) -> Option<mirror_avatar::Likeness> {
        let session = self.session.filter(|s| !s.observer)?;
        let character = session.character.as_ref()?;
        let sex = character.card.sex.or_else(|| {
            self.written_world?.population().sex_for_person(&session.player)
        });
        let costume = character.card.costume.or_else(|| {
            mirror_avatar::costume(self.written_world?, &session.player)
        });
        mirror_avatar::Likeness::read(&character.profile, sex, costume)
    }

    pub(super) fn draw_player_mirror(&self, art: &mut Mesh, solid: &mut Mesh, hits: &mut Vec<Hit>) {
        let Some(bounds) = self.player_mirror_bounds() else { return; };
        let tint = if crate::lobby::contains(bounds, self.cursor) { [255; 4] } else { [241,235,225,255] };
        self.skin.tinted_sprite(art, "portrait", bounds, tint);
        match self.player_likeness() {
            Some(face) => face.mirror(solid, bounds),
            None => mirror_avatar::draw_unrecorded(solid, bounds),
        }
        Self::hit(hits, bounds, Command::Player);
    }

    /// Add the actual opening details to the right of the folio's five summary
    /// lines; leave the full text span to the other facts when no data exists.
    pub(super) fn draw_opening_details(&self, text: &mut Mesh, character: &Character, [x, y, w, h]: [f32; 4]) -> f32 {
        let card = &character.card;
        let (tags, starter, golden) = self.written_world.map(|world| {
            let engine = world.character_engine();
            (engine.player_tags.as_slice(), engine.starter, engine.golden_finger)
        }).unwrap_or((card.tags.as_slice(), card.starter, card.golden));
        let skin = self.skin;
        let say = |zh, en| skin.choose(zh, en);
        let mut traits = tags.iter().filter_map(|id| trait_def(id)).collect::<Vec<_>>();
        traits.sort_by_key(|tag| !tag.opening_pickable);
        if traits.is_empty() && starter.is_none() && golden.is_none() { return w; }
        let labels = traits.iter().map(|tag| skin.choose(&tag.label_zh, &tag.label_en)).collect::<Vec<_>>();
        let missing = say("未登记", "Unrecorded");
        let item = starter.map(|v| skin.choose(v.label_zh(), match v {
            StarterItem::Cash => "Cash",
            StarterItem::Referral => "Referral",
            StarterItem::Equity => "Equity",
            StarterItem::Leverage => "Leverage",
        })).unwrap_or(missing);
        let power = golden.map(|v| skin.choose(v.label_zh(), match v {
            GoldenFinger::InsightFulcrum => "Insight",
            GoldenFinger::AmplifyMobilization => "Mobilization",
            GoldenFinger::DampenCrisis => "Crisis relief",
            GoldenFinger::CrossOrgBroker => "Brokerage",
        })).unwrap_or(missing);
        let split = (w * 0.55).max(0.);
        let right = x + split + 10.;
        let avail = (w - split - 10.).max(0.);
        let p = palette();
        let rows = [
            format!("{} · {item}", say("起手物", "Starter")),
            format!("{} · {power}", say("金手指", "Power")),
        ];
        for (i, row) in rows.iter().enumerate() {
            skin.text_scaled(text, row, 0, [right,y+22.*i as f32,avail],p.ivory,0.94,false);
        }
        let trait_line = if labels.is_empty() { missing.to_owned() } else { labels.join(" · ") };
        skin.paragraph(text, &format!("{} · {trait_line}",say("特质","Traits")),0,
            [right, y+44., avail, h-44.],p.ivory,0.94);
        split
    }
}
