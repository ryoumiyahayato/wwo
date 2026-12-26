use super::{palette, skin1900, Command, Display, Hit, Mesh, Page};
use wwo_map_lab::formal_character::{traits::trait_def, GoldenFinger, StarterItem};

// Retain the published player fields when a settlement owns the live world.
#[derive(Default, serde::Deserialize, serde::Serialize)]
pub(crate) struct CharacterCard {
    tags: Vec<String>,
    starter: Option<StarterItem>,
    golden: Option<GoldenFinger>,
}

#[cfg(windows)]
impl CharacterCard {
    pub(crate) fn read(world: &wwo_map_lab::formal_bootstrap::InitialWorld) -> Self {
        let engine = world.character_engine();
        Self {
            tags: engine.player_tags.clone(),
            starter: engine.starter,
            golden: engine.golden_finger,
        }
    }
}

fn portrait_frame([x, _, w, _]: [f32; 4], height: f32) -> Option<[f32; 4]> {
    let [_, button_top, _, _] = super::portrait_action_sprite(1, height);
    let frame_height = 79.;
    (w >= 244.).then_some([x + 10., button_top - 3. - frame_height, 56., frame_height])
}

impl Display<'_> {
    fn character_card_bounds(&self) -> Option<[f32; 4]> {
        self.session.filter(|s| !s.observer)?.character.as_ref()?;
        if self.hud.page != Page::Map || self.hud.menu.modal() || self.population_debug {
            return None;
        }
        let [w, h] = self.size.map(|n| n as f32);
        // The drawer ends at h-180. Portrait shortcuts start at h-62.
        // Leave the compass seals their full travel even on a narrow viewport.
        let width = (w * 0.26).clamp(268., 326.).min(w * 0.5 - super::globe_radius(w) - 76.);
        if width < 180. || h < 266. { return None; }
        Some([12., h - 173., width, 104.])
    }

    pub(crate) fn reserve_character_card(&self, occupied: &mut Vec<[f32; 4]>) {
        let Some(area) = self.character_card_bounds() else { return; };
        occupied.push(area);
        occupied.extend(portrait_frame(area, self.size[1] as f32));
    }

    pub(super) fn draw_character_card(&self, panels: &mut Mesh, art: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>) {
        let Some(area @ [x, y, w, _]) = self.character_card_bounds() else { return; };
        let Some(character) = self.session.and_then(|s| s.character.as_ref()) else { return; };
        let card = &character.card;
        let (tags, starter, golden) = self.written_world.map(|world| {
            let engine = world.character_engine();
            (engine.player_tags.as_slice(), engine.starter, engine.golden_finger)
        }).unwrap_or((card.tags.as_slice(), card.starter, card.golden));
        let skin = self.skin;
        let say = |zh, en| skin.choose(zh, en);
        let p = palette();
        let height = self.size[1] as f32;
        let portrait = portrait_frame(area, height);
        let over_portrait = portrait.is_some_and(|rect| crate::lobby::contains(rect, self.cursor));
        let over_shortcut = over_portrait && (0..3).any(|i| super::portrait_action_hit(i, height, self.cursor));
        let hover = crate::lobby::contains(area, self.cursor) || (over_portrait && !over_shortcut);
        skin1900::panel(panels, area);
        if hover {
            panels.line([x+9., y+4.], [x+w-9., y+4.], 2., p.gold);
        }
        let left = if let Some(rect) = portrait {
            // Shortcuts are drawn and registered after the card, so their
            // visible brass and circular hit targets keep priority.
            skin.sprite(art, "portrait", rect);
            Self::hit(hits, rect, Command::Player);
            x+74.
        } else { x+12. };
        let span = x+w-12.-left;
        let name = character.profile.name.trim();
        let name = if name.is_empty() || name == "姓名未记录" { say("人物资料", "Character") } else { name };
        skin.text(text, name, 0, [left, y+7.], span-49., p.ivory);
        skin.text_scaled(text, say("详情", "Profile"), 0, [x+w-13., y+9., 46.], p.gold, 0.86, true);
        panels.line([left, y+30.], [x+w-12., y+30.], 1., if hover { p.gold } else { p.line });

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
        // Put selectable traits before inherited country tags in the compact line.
        let mut traits = tags.iter().filter_map(|id| trait_def(id)).collect::<Vec<_>>();
        traits.sort_by_key(|tag| !tag.opening_pickable);
        let labels = traits.iter().map(|tag| skin.choose(&tag.label_zh, &tag.label_en)).collect::<Vec<_>>();
        let trait_line = if labels.is_empty() { missing.to_owned() } else { labels.join(" · ") };
        let label_width = if skin.english() { 57. } else { 48. };
        // Use only the spare column. The three player fields and all hit targets stay put.
        if labels.is_empty() && starter.is_none() && golden.is_none() {
            let split=left+label_width+skin.width(missing,0)*0.94+14.;
            let available=x+w-12.-split;
            let recorded=|value:&&str| !value.trim().is_empty() && !super::names::is_placeholder(value)
                && !super::names::is_machine_id(value);
            let work=character.profile.social.occupation.as_deref().filter(recorded);
            let place=if character.in_transit {Some(say("旅途中","In transit"))}
                else {character.location.as_deref().filter(recorded)};
            if available>=68. && (work.is_some() || place.is_some()) {
                panels.line([split-7.,y+36.],[split-7.,y+94.],1.,p.line);
                if let Some(title)=work {
                    let title=title.rsplit_once(" · ").map_or(title,|(_,job)|job);
                    skin.person_name(text,title,0,[split,y+34.,available,39.],p.gold,0.9);
                }
                if let Some(location)=place {
                    let city=location.split(" · ").next().unwrap_or(location);
                    let scale=((available-1.)/skin.width(city,0).max(1.)).min(0.94);
                    skin.text_scaled(text,city,0,[split,y+75.,available],p.ivory,scale,false);
                }
            }
        }
        for (index, (label, value)) in [
            (say("特质", "Traits"), trait_line.as_str()),
            (say("起手物", "Starter"), item),
            (say("金手指", "Power"), power),
        ].into_iter().enumerate() {
            let top = y + 33. + index as f32 * 21.;
            skin.text_scaled(text, label, 0, [left, top, label_width-4.], p.muted, 0.9, false);
            skin.text_scaled(text, value, 0, [left+label_width, top, span-label_width], p.ivory, 0.94, false);
        }
        if hover && skin.width(&trait_line, 0)*0.94 > span-label_width {
            let width = (self.size[0] as f32 - 24.).min(440.);
            let lines = skin.wrapped_lines_raw(&skin.localized(&trait_line), 0, width-24., 1.).len();
            let height = (14. + 20. * lines as f32).min(y - 88.);
            skin1900::panel(panels, [x, y-height-5., width, height]);
            skin.paragraph(text, &trait_line, 0, [x+12., y-height+1., width-24., height-12.], p.ivory, 1.);
        }
        Self::hit(hits, area, Command::Player);
    }
}
