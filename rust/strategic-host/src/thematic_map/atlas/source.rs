//! Resolve only the selected topic. No monetary conversion, inferred parcel,
//! inherited national count or substitute weather observation.
use super::{tr, AtlasResidents, BTreeMap, InitialWorld, Observation, ThematicSnapshot, Topic};
use super::Topic::*;
use crate::world::Admin;
use wwo_map_lab::{
    administrative::{AdminId, Occupation},
    display_names,
    formal_bootstrap::organization_diplomacy::{Conflict, TreatyKind},
    l0_seasons::{CropPhase, Shock as CropShock},
    resource_geography::{district_natural_traits, ClimateZone, Coverage},
};

pub(super) struct Source<'a> {
    topic: Topic,
    world: &'a InitialWorld,
    snapshot: Option<&'a ThematicSnapshot>,
    residents: &'a BTreeMap<AdminId, AtlasResidents>,
    reference: Option<&'a str>,
    english: bool,
    plants: Option<BTreeMap<AdminId, u32>>,
    wars: BTreeMap<String, bool>,
}

impl<'a> Source<'a> {
    pub(super) fn new(topic: Topic, world: &'a InitialWorld, snapshot: Option<&'a ThematicSnapshot>,
                      residents: &'a BTreeMap<AdminId, AtlasResidents>, reference: Option<&'a str>,
                      english: bool) -> Self {
        let plants = match topic {
            Plants => Some(world.district_plant_counts()),
            Operating => world.district_operating_plant_counts(),
            _ => None,
        };
        let wars = if topic == WarStatus {
            world.atlas_governments().into_iter().map(|(id, _)| {
                let war = world.active_opponent(&id).is_some();
                (id, war)
            }).collect()
        } else { BTreeMap::new() };
        Self { topic, world, snapshot, residents, reference, english, plants, wars }
    }

    pub(super) fn name(&self, id: &str) -> Option<String> {
        let g = self.world.political_organization(id)?;
        Some(display_names::entity_or("civic_organizations", id, &g.identity.name, self.english))
    }

    fn group(&self, zh: &'static str, en: &'static str) -> Option<Observation> {
        Observation::category(tr((zh, en), self.english))
    }

    fn social(&self, id: AdminId) -> Option<Observation> {
        let row = self.residents.get(&id)?;
        let value = match self.topic {
            Residents => Observation::number(row.residents as f64),
            Urban => Observation::number(row.urban? as f64),
            UrbanShare => Observation::number(100. * row.urban? as f64 / row.residents as f64),
            Literacy => Observation::number(f64::from(row.literacy_bp?) / 100.),
            Culture | Religion | Language => Observation::category(row.leading_group.clone()?),
            _ => None,
        }?;
        let scope = if row.census_only { ("直属普查", "Census link") }
            else if row.allocated { ("土地权重分摊", "Land-weighted") }
            else { ("直接归区", "Assigned district") };
        let mut note = tr(scope, self.english).to_owned();
        if row.modelled {
            note.push_str(tr((" · 含上级分配或情景", " · allocation or scenario"), self.english));
        }
        Some(value.with(note))
    }

    fn diplomatic(&self, id: &str) -> Option<Observation> {
        let from = self.reference?;
        if id == from {
            return self.group("参照方", "Reference");
        }
        let pair = self.world.bilateral_relation(from, id)?;
        let conflict = match pair.conflict {
            Conflict::War => ("交战", "War"),
            Conflict::Armistice { .. } => ("停战", "Armistice"),
            Conflict::Peace => ("和平", "Peace"),
        };
        let mut status = vec![tr(conflict, self.english)];
        if let Some(overlord) = &pair.suzerain {
            status.push(tr(if overlord == from { ("属国", "Subject") } else { ("宗主", "Suzerain") }, self.english));
        }
        for treaty in &pair.treaties {
            let kind = match treaty.kind {
                TreatyKind::Alliance => ("同盟", "Alliance"),
                TreatyKind::NonAggression => ("互不侵犯", "Non-aggression"),
                TreatyKind::TradeAgreement => ("通商", "Trade"),
                TreatyKind::Embargo | TreatyKind::Blockade => continue,
            };
            status.push(tr(kind, self.english));
        }
        let details = status.join(" · ");
        match self.topic {
            Relations => Some(Observation::number(f64::from(pair.score))?.with(details)),
            Treaties => Some(Observation::category(details)?.with(format!("{}  {}",
                tr(("关系值", "Score"), self.english), pair.score))),
            Embargo => {
                let outward = self.world.trade_restrictions(from, id)?.embargo;
                let inward = self.world.trade_restrictions(id, from)?.embargo;
                match (outward, inward) {
                    (true, true) => self.group("互相禁运", "Mutual embargo"),
                    (true, false) => self.group("参照方对其禁运", "Embargoed by reference"),
                    (false, true) => self.group("对参照方禁运", "Embargo on reference"),
                    (false, false) => self.group("无禁运", "No embargo"),
                }
            }
            _ => None,
        }
    }

    fn market(&self, id: AdminId) -> Option<Observation> {
        let snapshot = self.snapshot?;
        let d = snapshot.district(id)?;
        let key = d.market_id.as_deref()?;
        let label = super::market_label(self.world, key, &d.market_name_zh, self.english);
        if self.topic == Markets {
            let score = d.market_capacity_bps?;
            let note = if d.market_observed_weight_bps>0 {
                format!("{} {:.2}%",tr(("能力指数", "Capacity"), self.english),f32::from(score)/100.)
            } else { tr(("能力缺测", "No capacity data"), self.english).to_owned() };
            return Some(Observation { measure: super::Measure::Market(key.to_owned(),label), note });
        }
        if d.market_observed_weight_bps == 0 { return None; }
        let mut note = label;
        let value = match self.topic {
            Capacity => f64::from(d.market_capacity_bps?) / 100.,
            Reach => {
                note.push_str(tr((" · 模型估算", " · model"), self.english));
                f64::from(d.coverage_bps?) / 100.
            }
            Shortage => {
                if snapshot.day == 0 {
                    note.push_str(tr((" · 开局储粮风险", " · opening food reserve"), self.english));
                }
                f64::from(d.shortage_bps?) / 100.
            }
            Turnover => d.daily_turnover_centimes?,
            Firms => f64::from(d.active_enterprises),
            Credit => d.credit_outstanding_centimes as f64,
            _ => return None,
        };
        Some(Observation::number(value)?.with(note))
    }

    fn physical(&self, id: AdminId) -> Option<Observation> {
        let row = district_natural_traits(id)?;
        match row.coverage {
            Coverage::Resource | Coverage::ZeroMapped => {}
            // A point sample is not the area's observed mean.
            _ => return None,
        }
        let percent = |n: Option<f64>| Observation::number(n? * 100.);
        match self.topic {
            Climate => match row.climate_zone? {
                ClimateZone::Tropical => self.group("热带", "Tropical"),
                ClimateZone::Arid => self.group("干旱", "Arid"),
                ClimateZone::Temperate => self.group("温带", "Temperate"),
                ClimateZone::Continental => self.group("大陆性", "Continental"),
                ClimateZone::Polar => self.group("极地", "Polar"),
            },
            Rain => Observation::number(row.annual_precipitation_mm?),
            Elevation => Observation::number(row.mean_elevation_m?),
            Slope => Observation::number(row.mean_slope_deg?),
            Moisture => percent(row.water_availability_index),
            Soil => percent(row.soil_fertility_index),
            Desert => percent(row.desert_fraction),
            Frozen => percent(row.permafrost_fraction),
            Coast => percent(row.coastal_fraction),
            Forest => percent(row.forest_fraction),
            Grass => percent(row.natural_grassland_fraction),
            Fields => percent(row.cropland_fraction),
            Pasture => percent(row.pasture_fraction),
            _ => None,
        }
    }

    pub(super) fn read(&self, area: &Admin, id: AdminId) -> Option<Observation> {
        let world = self.world;
        let day = world.clock().current_day();
        if self.topic.section() == 0 { return self.social(id); }
        if self.topic.market_snapshot() { return self.market(id); }
        if self.topic.geography() { return self.physical(id); }
        let state = world.administration().get(id);
        let owner = state.and_then(|s| s.controlling_government_org_id.as_deref());
        if self.topic.diplomatic() { return self.diplomatic(owner?); }
        match self.topic {
            Jurisdiction => {
                let polity = state?.legal_polity_id.as_deref()?;
                let key = polity.strip_prefix("state:").unwrap_or(polity);
                let countries = world.sources().polities();
                let country = countries.get(polity).or_else(||countries.get(key))?;
                Observation::category(country.name_zh.clone())
            }
            Control => Observation::category(self.name(owner?)?),
            Borders => Observation::category(tr(area.coverage?.label(), self.english)),
            Occupied if state?.contested => self.group("争夺中", "Contested"),
            Occupied => match state?.occupation {
                Occupation::Occupied => self.group("占领中", "Occupied"),
                Occupation::Unoccupied => self.group("未占领", "Unoccupied"),
                Occupation::Unknown => None,
            },
            WarStatus => {
                if *self.wars.get(owner?)? { self.group("交战", "War") }
                else { self.group("未交战", "At peace") }
            }
            Fatigue | Draft | Antiwar => {
                let effects = world.district_war_effects(id)?;
                let bp = match self.topic {
                    Fatigue => effects.war_exhaustion,
                    Draft => effects.draft_pressure_bp,
                    _ => effects.antiwar_bp,
                };
                Observation::number(f64::from(bp) / 100.)
            }
            Plants | Operating => {
                let plants = self.plants.as_ref()?;
                // Zero means no entry in this registry, not absence of all local industry.
                if state.is_none() && !plants.contains_key(&id) { return None; }
                Observation::number(f64::from(plants.get(&id).copied().unwrap_or(0)))
            }
            Nutrition | Needs => {
                if day == 0 || world.macro_economy().last_settlement_hour() != day * 24 { return None; }
                let pop = world.administrative_market_population(id).filter(|p| p.residents > 0)?;
                let bp = if self.topic == Nutrition { pop.nutrition_bp } else { pop.basic_needs_fulfilled_bp };
                Observation::number(f64::from(bp) / 100.)
            }
            Health => {
                let (as_of, notice) = world.atlas_health_notice(id)?;
                if day != as_of { return None; }
                if notice { self.group("卫生公告生效", "Under notice") } else { self.group("无公告", "No notice") }
            }
            Phase => match world.district_crop_day(id, day)?.phase {
                CropPhase::Sowing => self.group("播种", "Sowing"),
                CropPhase::Growing => self.group("生长", "Growing"),
                CropPhase::Harvest => self.group("收获", "Harvest"),
                CropPhase::Dormant => self.group("休耕", "Dormant"),
            },
            Shock => match world.district_crop_day(id, day)?.shock {
                CropShock::None => self.group("无灾害", "None"),
                CropShock::Drought => self.group("干旱", "Drought"),
                CropShock::Flood => self.group("洪灾", "Flood"),
                CropShock::Frost => self.group("霜冻", "Frost"),
                CropShock::WeakMonsoon => self.group("季风偏弱", "Weak monsoon"),
            },
            _ => None,
        }
    }
}
