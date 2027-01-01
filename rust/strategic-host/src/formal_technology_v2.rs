//! One settled-day owner for physical technology facts. Money, commodities,
//! shifts, and freight remain owned by their existing formal ledgers.
use super::{invalid, GameClock, InitialWorld, WorldSources, MINUTES_PER_DAY};
use crate::{
    administrative::AdminId,
    tech_v2::{
        diffusion::{Activity, Contact, ContactChannel, DaySnapshot, Observation, Openness, Site, Thresholds},
        milestones::{MilestoneCatalog, Observation as MilestoneObservation, ObservedFact, Origin},
        learning_audit::{self, Metric},
        pm_expansion_audit::{self, Expansion},
        TechV2State,
    },
    transport::TransportMode,
};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io, num::NonZeroU32, sync::OnceLock};

#[path = "formal_technology_exchange.rs"]
mod exchange;
pub(super) use exchange::shift_present as tariff_shift_present;
#[path = "formal_technology_exchange/practice.rs"]
mod practice;
#[path = "formal_technology_exchange/member_audits.rs"]
mod member_audits;
#[path = "formal_technology_exchange/municipal.rs"]
mod municipal;
#[path = "formal_technology_exchange/classes.rs"]
mod classes;
#[path = "formal_technology_exchange/service.rs"]
mod service;
#[path = "formal_technology_exchange/naval.rs"]
mod naval;
#[path = "formal_technology_exchange/contacts.rs"]
mod contacts;
#[path = "formal_technology_exchange/standards.rs"]
mod standards;
#[path = "formal_technology_v2/aviation.rs"]
mod aviation;
#[path="formal_technology_v2/prefab.rs"]
mod prefab;
#[path="formal_technology_v2/reconstruction.rs"]
mod reconstruction;
#[path="formal_technology_v2/work_orders.rs"]
mod work_orders;
#[path="formal_technology_v2/statistics.rs"]
mod statistics;
#[path="formal_technology_v2/retrofit.rs"]
mod retrofit;
pub(super) use aviation::{AirBase,MailBag};

fn core_error(e: impl std::fmt::Debug) -> io::Error {
    invalid(format!("技术记录无法结算：{e:?}"))
}

struct Catalogs {
    expansions: pm_expansion_audit::Catalog,
    milestones: MilestoneCatalog,
    learning: learning_audit::Catalog,
}
fn catalogs() -> io::Result<&'static Catalogs> {
    static CATALOGS: OnceLock<Result<Catalogs, String>> = OnceLock::new();
    CATALOGS.get_or_init(|| Ok(Catalogs {
        // Load and audit all 51 immutable bills against the 67-good market.
        expansions: pm_expansion_audit::load()?,
        milestones: MilestoneCatalog::historical()?,
        learning: learning_audit::Catalog::opening()?,
    })).as_ref().map_err(|e| invalid(e.clone()))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HostTechnology {
    #[serde(default)]
    signatures:Option<retrofit::Signatures>,
    #[serde(default,skip_serializing_if="aviation::Hangars::empty")]
    air:aviation::Hangars,
    #[serde(default,skip_serializing_if="prefab::Book::empty")]
    prefab:prefab::Book,
    #[serde(default,skip_serializing_if="reconstruction::Book::empty")]
    rebuilding:reconstruction::Book,
    #[serde(default,skip_serializing_if="work_orders::Orders::empty")]
    paid_works:work_orders::Orders,
    #[serde(default,skip_serializing_if="statistics::Office::empty")]
    statistics:statistics::Office,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_closed_day: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_workshop_shift_day: Option<u32>,
    state: TechV2State,
    #[serde(default, skip_serializing_if="standards::Registry::empty")]
    standards: standards::Registry,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    workshops: BTreeMap<String, exchange::Workshop>,
    #[serde(default, skip_serializing_if = "practice::Practice::empty")]
    practice: practice::Practice,
    #[serde(default, skip_serializing_if = "member_audits::Records::empty")]
    records: member_audits::Records,
    #[serde(default, skip_serializing_if = "municipal::Reviews::empty")]
    municipal: municipal::Reviews,
    #[serde(default, skip_serializing_if="BTreeMap::is_empty")]
    reports: BTreeMap<String,municipal::Return>,
    #[serde(default, skip_serializing_if="BTreeMap::is_empty")]
    pub(super) measured: BTreeMap<String,(u64,i64)>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    pub(super) train_lessons:BTreeMap<String,BTreeMap<String,Vec<(u64,i64)>>>,
    #[serde(default,skip_serializing_if="crate::formal_bootstrap::freight::MarketContacts::empty")]
    pub(super) dealings:crate::formal_bootstrap::freight::MarketContacts,
    #[serde(default, skip_serializing_if = "classes::Classes::empty")]
    classes: classes::Classes,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) field_studies: BTreeMap<String,BTreeMap<String,crate::formal_macro::ag_modernization::FieldStudy>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) field_orders: BTreeMap<crate::administrative::AdminId,crate::formal_macro::ag_modernization::FieldOrder>,
    #[serde(default,skip_serializing_if="crate::formal_macro::ag_modernization::seed::Book::empty")]
    pub(super) varieties: crate::formal_macro::ag_modernization::seed::Book,
    #[serde(default,skip_serializing_if="super::ai::asset_depreciation::alloy::Book::empty")]
    pub(super) alloy:super::ai::asset_depreciation::alloy::Book,
    #[serde(default,skip_serializing_if="super::ai::asset_depreciation::refining::Book::empty")]
    pub(super) refining:super::ai::asset_depreciation::refining::Book,
    #[serde(default,skip_serializing_if="super::ai::asset_depreciation::freezing::Book::empty")]
    pub(super) freezing:super::ai::asset_depreciation::freezing::Book,
    #[serde(default,skip_serializing_if="super::finance::corridor_works::rail_loads::Book::empty")]
    pub(super) rail:super::finance::corridor_works::rail_loads::Book,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    pub(super) plate_returns:BTreeMap<String,Vec<(u32,String)>>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    pub(super) yard_trials:BTreeMap<String,BTreeMap<String,Vec<(u32,usize,usize)>>>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    pub(super) road_samples:BTreeMap<String,BTreeMap<String,Vec<(u32,String,bool)>>>,
    #[serde(default,skip_serializing_if="super::ai::asset_depreciation::sampling::Book::empty")]
    pub(super) spares:super::ai::asset_depreciation::sampling::Book,
    #[serde(default,skip_serializing_if="super::ai::industrial_grid::Grid::empty")]
    pub(super) grid:super::ai::industrial_grid::Grid,
    #[serde(default,skip_serializing_if="super::ai::Tariffs::empty")]
    pub(super) tariffs:super::ai::Tariffs,
    #[serde(default, skip_serializing_if = "service::Drills::empty")]
    drills: service::Drills,
    #[serde(default,skip_serializing_if="naval::Log::empty")]
    sea_trials: naval::Log,
    #[serde(default,skip_serializing_if="super::freight::Comparisons::empty")]
    pub(super) comparisons:super::freight::Comparisons,
    // Exact already-paid conversion contracts, not additional organization
    // knowledge. Only admitted when importing a genuine pre-witness slot.
    #[serde(default,skip_serializing_if="Option::is_none")]
    legacy_pm_cutoff: Option<i64>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    legacy_paid_pm: BTreeMap<String,LegacyPaidPM>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(super) license_offers: BTreeSet<String>,
    #[serde(default,skip_serializing_if="exchange::LicenseDesk::empty")]
    licenses:exchange::LicenseDesk,
    // Saturating values and a small, stable set of connected stations, never
    // one row per delivery or clock tick. Omit sites that have no evidence.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    rail_evidence: BTreeMap<String, RailEvidence>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    furnace_remainder_kg: BTreeMap<String, u16>,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyPaidPM { target:String, missing:BTreeSet<String> }

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RailEvidence {
    regions: BTreeSet<AdminId>,
    accepted: u32,
}

const REGION_TARGET: usize = 3;
const RAIL_RECEIPT_TARGET: u32 = 5;
fn rail_observation(origin: Origin, subject: &str, observed: &RailEvidence) -> MilestoneObservation {
    MilestoneObservation {
        origin,
        subject_id: subject.to_owned(),
        fact: ObservedFact::InterregionalRailNetwork {
            regions_on_connected_rail_network: observed.regions.len() as u32,
            completed_scheduled_interregional_freights: observed.accepted,
        },
    }
}

fn countries(sources: &WorldSources) -> impl Iterator<Item = (u16, &str)> {
    // The append-only local AdminId identifies the locality. Diffusion's
    // country number is bound against this opening's source polity registry.
    sources.polities.keys().enumerate().filter_map(|(i, stable)| {
        Some((u16::try_from(i + 1).ok()?, stable.as_str()))
    })
}

impl HostTechnology {
    pub(super) fn opening(sources: &WorldSources) -> io::Result<Self> {
        catalogs()?;
        let mut state = TechV2State::from_opening_1900().map_err(core_error)?;
        for (i, stable) in countries(sources) {
            state.bind_country(i, stable).map_err(core_error)?;
        }
        Ok(Self { last_closed_day: None, last_workshop_shift_day: None, state, standards: Default::default(), workshops: BTreeMap::new(), practice: Default::default(), records: Default::default(), municipal: Default::default(), reports: Default::default(), measured: Default::default(), classes: Default::default(), tariffs: Default::default(), drills: Default::default(), comparisons: Default::default(), license_offers: BTreeSet::new(), licenses: Default::default(), rail_evidence: BTreeMap::new(),
            field_studies: Default::default(),
            air:Default::default(),
            prefab:Default::default(),
            rebuilding:Default::default(),
            paid_works:Default::default(),
            statistics:Default::default(),
            train_lessons:Default::default(),
            dealings:Default::default(),
            sea_trials: Default::default(),
            field_orders: Default::default(),
            varieties: Default::default(),
            alloy: Default::default(),
            refining:Default::default(),
            freezing:Default::default(),
            rail:Default::default(),
            plate_returns:Default::default(),
            yard_trials:Default::default(),
            road_samples:Default::default(),
            spares: Default::default(),
            grid: Default::default(),
            signatures:Some(Default::default()),
            furnace_remainder_kg: BTreeMap::new(), legacy_pm_cutoff:None,legacy_paid_pm:BTreeMap::new() })
    }

    pub(super) fn validate_clock(&self, clock: GameClock, sources: &WorldSources) -> io::Result<()> {
        if !self.standards.valid(clock, sources) || self.last_closed_day.is_some_and(|d| i64::from(d) != clock.current_day())
            || self.last_workshop_shift_day.is_some_and(|d| Some(d) != self.last_closed_day)
            || !self.state.closed_on(self.last_closed_day)
            || !self.state.matches_countries(countries(sources))
            || self.rail_evidence.values().any(|r| r.regions.len() > REGION_TARGET
                || r.accepted == 0 || r.accepted > RAIL_RECEIPT_TARGET)
            || self.furnace_remainder_kg.values().any(|q| !(1..1000).contains(q))
        {
            return Err(invalid("存档的技术日结与世界时间不符。"));
        }
        Ok(())
    }
}

// Collected from already-paid deliveries; consumed by this same day's close.
pub(super) struct DailyRailEvidence(BTreeMap<String, Origin>, contacts::Contacts);

impl InitialWorld {
    /// Immutable native v2 history, including actual completed trials and milestones.
    pub fn live_technology_v2(&self) -> &TechV2State { &self.technology_v2.state }

    /// The actual validated commissioned-asset and operating bills, exposed
    /// separately from the legacy production methods. They confer no inventory.
    pub fn technology_expansion(&self, id: &str) -> Option<&'static Expansion> {
        catalogs().ok()?.expansions.get(id)
    }

    /// Registry and knowledge eligibility for a request, not a commission.
    /// An evidenced service/asset installer must still settle the declared
    /// inputs, site equipment and named specialty before crediting any work.
    pub fn technology_expansion_candidate(&self, organization: &str, id: &str) -> Option<&'static Expansion> {
        let org = self.organization(organization)?;
        let row = self.technology_expansion(id)?;
        let state = &self.technology_v2.state;
        let country = self.sources.place_polity(&org.place).map_or(org.unit.as_str(), |p| p.id.as_str());
        // A contact in the district is an opportunity, not this firm's skill.
        let knows = |tech:&str| self.technology_known_by(organization,tech,self.clock.current_day())
            || state.blueprints().knowledge_eligibility(organization,country,tech).is_ok_and(|k|k.may_adopt());
        (i64::from(row.available_from) <= self.clock.current_date().year
            && knows(id) && row.requires.iter().all(|id| knows(id)))
            .then_some(row)
    }

    /// A paid PM contract needs dated authority, including after a save is loaded.
    /// Held papers and regional exposure are not retrospective commissioning evidence.
    pub(super) fn site_pm_known_on(&self, org: &str, polity: &str, recipe: &str, tech: &str, day: i64) -> bool {

        if !self.technology_known_by(org,tech,day) {return false;}
        if !matches!(tech,"continuous_rolling"|"synthetic_fibres"|"automatic_regulators") {return true;}
        let Some(plant)=self.organization(org).and_then(|o|o.firm.as_deref())
            .and_then(|firm|self.funded_site_base(firm)) else {return false};
        let Some(t)=crate::tech_pm::expansion::trial(tech) else {return false};
        plant.polity==polity && plant.recipe==recipe && plant.organization()==org
            && crate::tech_pm::catalog().method(t.method).is_ok_and(|m|
                m.recipe==recipe && self.extension_market_ready(plant,m,true))
    }

    /// Only an existing, validated paid conversion can use pre-witness
    /// workshop evidence. No new quote, study or construction learns from it.
    pub(super) fn contracted_pm_known_on(&self, plant:&crate::formal_enterprise::IndustrialPlant,
        job:&crate::tech_pm::Retrofit,tech:&str)->bool {
        self.retrofit_authority(plant,job).is_some_and(|operator|
            self.contracted_pm_known_by(&operator,plant,job,tech))
    }

    pub(super) fn contracted_pm_known_by(&self,operator:&str,plant:&crate::formal_enterprise::IndustrialPlant,
        job:&crate::tech_pm::Retrofit,tech:&str)->bool {
        if self.retrofit_authority(plant,job).as_deref()!=Some(operator) {return false;}
        let day=job.started_minute/MINUTES_PER_DAY;
        self.technology_known_by(operator,tech,day) ||
            plant.organization()==operator &&
            self.technology_v2.legacy_pm_cutoff.is_some_and(|minute|job.started_minute<=minute) &&
            self.technology_v2.legacy_paid_pm.get(&job.receipt(&plant.site())).is_some_and(|v|
                v.target==job.target_id && v.missing.contains(tech) &&
                self.technology_v2.workshop_verified(operator,tech,day))
    }

    /// Call only after restoring all PM states and their original payments.
    /// Fresh saves do not have this import privilege. Restoring a saved
    /// legacy declaration never widens its original exact-contract set.
    pub(super) fn admit_legacy_paid_pm(&mut self, original_wire:bool)->io::Result<()> {
        let now=self.clock.snapshot().total_minutes;
        if original_wire {
            if self.technology_v2.legacy_pm_cutoff.is_some() || !self.technology_v2.legacy_paid_pm.is_empty(){
                return Err(invalid("old save contains modern PM migration evidence"));
            }
            let mut records=BTreeMap::new();
            for line in self.enterprises.lines.values() {
                let plant=&line.plant;
                let org=plant.organization();
                let site=plant.site();
                for job in line.state.contracts() {
                    let day=job.started_minute/MINUTES_PER_DAY;
                    let method=crate::tech_pm::catalog().method(&job.target_id)?;
                    let missing:BTreeSet<_>=method.required_technologies().filter(|id|
                        !self.technology_known_by(&org,id,day) &&
                        self.technology_v2.workshop_verified(&org,id,day))
                        .map(str::to_owned).collect();
                    if !missing.is_empty() {
                        records.insert(job.receipt(&site),LegacyPaidPM{target:job.target_id.clone(),missing});
                    }
                }
            }
            self.technology_v2.legacy_paid_pm=records;
            self.technology_v2.legacy_pm_cutoff=Some(now);
        }
        let book=&self.technology_v2;
        if self.technology.dated_enterprise_opening && (book.legacy_pm_cutoff.is_some() || !book.legacy_paid_pm.is_empty()) ||
            book.legacy_pm_cutoff.is_some_and(|minute|!(0..=now).contains(&minute)) ||
            book.legacy_pm_cutoff.is_none() && !book.legacy_paid_pm.is_empty(){
            return Err(invalid("invalid legacy PM migration boundary"));
        }
        let mut count=0;
        for line in self.enterprises.lines.values() {
            let plant=&line.plant;
            let org=plant.organization();
            for job in line.state.contracts() {
                let Some(r)=book.legacy_paid_pm.get(&job.receipt(&plant.site())) else {continue;};
                let method=crate::tech_pm::catalog().method(&r.target)?;
                if job.target_id!=r.target || r.missing.is_empty() ||
                    book.legacy_pm_cutoff.is_none_or(|m|job.started_minute>m) ||
                    r.missing.iter().any(|id|!method.required_technologies().any(|required|required==id)
                        || !book.workshop_verified(&org,id,job.started_minute/MINUTES_PER_DAY)) {
                    return Err(invalid("invalid legacy paid factory authorization"));
                }
                count+=1;
            }
        }
        if count!=book.legacy_paid_pm.len(){return Err(invalid("orphan legacy paid factory authorization"));}
        Ok(())
    }

    pub(super) fn industrial_observations_started(&self,owner:&str,id:&str)->bool {
        self.technology_v2.practice.observations(owner).any(|(key,v)|key==id && !v.is_empty())
    }

    pub(super) fn dated_holder_learning(&self, org:&str, tech:&str, day:i64) -> bool {
        if day<0 {return false;}
        if self.technology_v2.comparisons.mastered(org,tech,day)
            || self.reading_mastered(org,tech,day)
            || self.technology_v2.records.mastered(org,tech,day)
            || self.technology_v2.municipal.mastered(org,tech,day)
            || self.classes_mastered(org,tech,day)
            || self.field_study_mastered(org,tech,day)
            || self.technology_v2.spares.mastered(org,tech,day)
            || self.cutter_mastered(org,tech,day)
            || self.technology_v2.tariffs.mastered(org,tech,day)
            || self.technology_v2.drills.mastered(org,tech,day)
            || self.motor_mastered(org,tech,day)
            || self.plate_mastered(org,tech,day)
            || self.fitting_mastered(org,tech,day)
            || self.yard_mastered(org,tech,day)
            || self.road_mastered(org,tech,day)
            || self.technology_v2.paid_works.learned(org,tech,day)
            || self.lorry_mastered(org,tech,day)
            || self.rubber_learned(org,tech,day)
            || self.train_mastered(org,tech,day)
            || self.technology_v2.dealings.learned(org,tech,day)
            || self.learned_station_time(org,tech,day)
            || self.postal_practice_mastered(org,tech,day)
            || self.refinery_mastered(org,tech,day)
            || self.technology_v2.sea_trials.mastered(org,tech,day)
            || self.technology_v2.practice.mastered(org,tech,day) || self.exchange_verified_on(org,tech,day) {return true;}
        let Some(holder)=self.organization(org) else {return false;};
        let polity=self.sources.place_polity(&holder.place).map_or(holder.unit.as_str(), |p|p.id.as_str());
        let state = &self.technology_v2.state;
        if !state.blueprints().remembers_at(org, polity, tech) { return false; }
        if state.verified_trial_day(org, tech).is_some_and(|d| i64::from(d) <= day) {
            return true;
        }
        // Keep the immutable opening register out of each save. Never seed a
        // resumed world again or confuse a country's knowledge with its firms'.
        static OPENING: OnceLock<Option<crate::tech_v2::blueprints::BlueprintRegistry>> = OnceLock::new();
        OPENING.get_or_init(|| crate::tech_v2::opening_loader::load_opening().ok().map(|o| o.registry))
            .as_ref().is_some_and(|r| r.remembers_at(org, polity, tech))
    }

    /// An arsenal contract belongs to a local producer, never to every army
    /// after a global announcement. The paid factory conversion remains mandatory.
    pub(super) fn arsenal_pattern_eligible(&self, org: &str, field: bool) -> bool {
        let Some(holder)=self.organization(org) else {return false};
        let country=self.sources.place_polity(&holder.place).map_or(holder.unit.as_str(), |p|p.id.as_str());
        let has=|tech: &str| self.technology_v2.state.blueprints().knowledge_eligibility(org,country,tech)
            .is_ok_and(|v|v.may_adopt())
            || self.technology_known_by(org,tech,self.clock.current_day());
        has("metric_standards") && (!field || has("abrasive_wheels") && has("machine_tools"))
    }

    fn technology_site_at(&self, place: &str, polity: &str,
        lookup: &BTreeMap<&str, u16>,
    ) -> Option<(AdminId, Site)> {
        let district = self.administrative_opening.station_district(self.transport.network(), place)?;
        let registered_country = self.administration().get(district)
            .and_then(|row| row.legal_polity_id.as_deref())
            .map(|id| id.strip_prefix("state:").unwrap_or(id))
            .and_then(|id| lookup.get(id))
            .copied();
        let country = registered_country.or_else(|| self.sources.place_polity(place)
            .and_then(|p| lookup.get(p.id.as_str()).copied()))
            .or_else(|| lookup.get(polity).copied())?;
        Some((district, Site { country, locality: district.index() as u32 }))
    }

    fn constitutional_technology_facts(&self, minute: i64) -> Vec<MilestoneObservation> {
        use super::regime::{GovernmentAction, GovernmentProposal};
        if self.technology_v2.state.chronicle().entries().iter()
            .any(|entry| entry.milestone_id == "constitutional_settlement")
        {
            return Vec::new();
        }
        self.government_roster().filter_map(|owner| {
            let id = owner.identity.id.as_str();
            if self.political_successor(id).is_some() { return None; }
            let government = self.regime_government(id)?;
            // Only the last actual change in regime type can start an
            // unbroken duration. Cabinet reallocations alone do not restart it.
            let change = government.records.iter().rev().find(|r| matches!(&r.action,
                GovernmentAction::Ratified { name_before, name_after, .. }
                    if name_before != name_after))?;
            let GovernmentAction::Ratified { motion, .. } = &change.action else { return None };
            if !matches!(&motion.proposal, GovernmentProposal::Amend(_)) { return None; }
            let elapsed = minute.checked_sub(change.minute)?.div_euclid(MINUTES_PER_DAY);
            if elapsed <= 0 { return None; }
            let polity = self.sources.polities.get(owner.opening_polity_id.as_deref()?.strip_prefix("state:")?)?;
            let capital = polity.capital.as_ref()?;
            Some(MilestoneObservation {
                origin: Origin {
                    site_id: format!("capital:{}", polity.id),
                    longitude_e6: (capital.lon * 1_000_000.0).round() as i32,
                    latitude_e6: (capital.lat * 1_000_000.0).round() as i32,
                },
                subject_id: id.to_owned(),
                fact: ObservedFact::ConstitutionalSettlement {
                    enacted_regime_changing_amendments: 1,
                    consecutive_days_new_regime_in_force: u32::try_from(elapsed).ok()?,
                },
            })
        }).collect()
    }

    // At the opening of production, only completed and duty-assessed delivery
    // receipts may spread knowledge. Today's shift is not evidence yet.
    pub(super) fn settle_technology_v2_contacts(&mut self, boundary: GameClock) -> io::Result<DailyRailEvidence> {
        let day = u32::try_from(boundary.current_day()).map_err(core_error)?;
        let minute = boundary.snapshot().total_minutes;
        let catalog = catalogs()?;
        if self.technology_v2.last_closed_day.is_some_and(|closed| closed >= day) {
            return Err(invalid("技术日结不可重复。"));
        }
        self.technology_v2.reports.retain(|_,r|i64::from(day)-r.review_day()<28);
        self.technology_v2.measured.retain(|_,(_,d)|i64::from(day)-*d<28);
        let mut comparisons = contacts::Contacts::default();
        comparisons.open_spot(self,minute);
        self.receive_exchange_equipment(boundary, &mut comparisons)?;
        self.settle_exhibitions(boundary, &mut comparisons)?;
        let steam = &catalog.expansions["steam_railway"];
        // A paid rail leg can prove a geographic contact; a timetable or
        // a blueprint alone cannot. Do not treat this as commissioning the
        // expansion passenger train or as prepaying its listed operating bill.
        let rail_contact_live = steam.operate.condition == "operating_rail_leg"
            && i64::from(steam.available_from) <= boundary.current_date().year;
        let mut contacts = Vec::new();
        let mut paid_rail = Vec::new();
        let mut rail_origins = BTreeMap::new();
        let list = countries(&self.sources).map(|(i, id)| (id, i)).collect::<BTreeMap<_, _>>();
        let rail_witnessed = !self.technology_v2.state.chronicle().entries().iter()
            .any(|entry| entry.milestone_id == "interregional_rail_network");
        // begin_settlement has collected the just-closed day's actual arrivals.
        // Interval partitions are disjoint, even if last_arrivals retains old data.
        for delivery in self.macro_economy.last_arrivals() {
            let Some(freight) = delivery.carriage.as_ref() else { continue };
            if freight.arrival_minute <= minute - MINUTES_PER_DAY
                || freight.arrival_minute > minute
                || freight.held || freight.returning || freight.fare_centimes <= 0
                || delivery.received_units() <= 0.0
            {
                continue;
            }
            let Some(destination)=self.macro_economy.markets().get(&delivery.destination) else {continue};
            let Some(payer)=freight.settlement.payer(&destination.id) else {continue};
            if !self.ledger.has_payment(&format!("carriage:{}",freight.reservation),&payer,
                crate::formal_ledger::TRANSPORT_ACCOUNT,freight.fare_centimes,"freight",&delivery.id) {continue;}
            let Some(segment) = self.transport.network().segment(&delivery.route_id) else { continue };
            let (channel, technique) = match segment.mode {
                TransportMode::Rail if rail_contact_live => (ContactChannel::RailCaravan, "steam_railway"),
                _ => continue,
            };
            // Observe the actual contracted send/receive sites, not national
            // average stock or whatever route happens to be open when read.
            let Some([from, to]) = &freight.centers else { continue };
            let Some(from) = from.strip_prefix("market:center:") else { continue };
            let Some(to) = to.strip_prefix("market:center:") else { continue };
            let Some((a, from_site)) = self.technology_site_at(from, &delivery.origin, &list) else { continue };
            let Some((b, to_site)) = self.technology_site_at(to, &delivery.destination, &list) else { continue };
            if a == b { continue; }
            // Imported objects do not count as hands-on reverse engineering.
            // A rail or ocean contact can teach the freight practice only
            // where a real same-mode service has actually taken place.
            contacts.push((from_site, to_site, channel, technique));
            if rail_witnessed && matches!(channel, ContactChannel::RailCaravan)
                && from_site.country == to_site.country
                && (segment.from == from && segment.to == to || segment.from == to && segment.to == from)
            {
                // A star rooted at one real station is a connected railway
                // subnetwork, without inferring links between unrelated stations.
                for (root, next) in [(from, b), (to, a)] {
                    let Some([lon, lat]) = self.transport.network().node_coordinates(root) else { continue };
                    let Some(root_id) = self.administrative_opening.station_district(self.transport.network(), root) else { continue };
                    rail_origins.entry(root.to_owned()).or_insert(Origin {
                        site_id: root.to_owned(),
                        longitude_e6: (lon * 1_000_000.0).round() as i32,
                        latitude_e6: (lat * 1_000_000.0).round() as i32,
                    });
                    paid_rail.push((root.to_owned(), root_id, next));
                }
            }
        }
        let book = &mut self.technology_v2;
        for (station, here, there) in paid_rail {
            let row = book.rail_evidence.entry(station).or_default();
            for region in [here, there] {
                if row.regions.len() < REGION_TARGET { row.regions.insert(region); }
            }
            row.accepted = (row.accepted + 1).min(RAIL_RECEIPT_TARGET);
        }
        let mut snapshot = DaySnapshot::default();
        // Milestone/learning entries are based on completed transport, so
        // contact already cleared the boundary's physical and policy gates.
        let practice_threshold = NonZeroU32::new(2).expect("two observed contacts");
        let rules: BTreeMap<_, _> = ["steam_railway"].into_iter().map(|id| (
            id.to_owned(),
            Thresholds { independent: practice_threshold, reverse: practice_threshold, contact: practice_threshold },
        )).collect();
        for (index, (from, to, channel, technique)) in contacts.into_iter().enumerate() {
            // The physical dispatch attests the sending site's operating
            // practice; mere inventory or an expired timetable does not.
            book.state.attest_local_practice(from, technique);
            snapshot.events.insert(index as u64, Observation {
                tech: technique.to_owned(),
                at: to,
                activity: Activity::Encounter(Contact {
                    from,
                    channel,
                    encounters: 1,
                    link_capacity: Openness::OPEN,
                    local_demand: true,
                    can_adopt_locally: true,
                }),
            });
        }
        book.state.advance_diffusion(day, &rules, &snapshot, &[]).map_err(core_error)?;
        Ok(DailyRailEvidence(rail_origins, comparisons))
    }

    // Close only after production posts actual paid batch counts and while
    // the shift's installed method is still intact (before PM conversion).
    pub(super) fn close_technology_v2_evidence(
        &mut self,
        boundary: GameClock,
        DailyRailEvidence(rail_origins, mut contacts): DailyRailEvidence,
    ) -> io::Result<()> {
        let day = u32::try_from(boundary.current_day()).map_err(core_error)?;
        let minute = boundary.snapshot().total_minutes;
        let catalog = catalogs()?;
        let introductions=contacts.employees(self,minute);
        let previous_shift=self.technology_v2.last_workshop_shift_day;
        let returns=self.pending_workshop_returns(i64::from(day));
        self.verify_exchange_shifts(day,&introductions);
        if self.technology_v2.last_workshop_shift_day!=previous_shift {
            self.close_workshop_research(i64::from(day),&returns);
        }
        self.review_delivered_licenses(minute,introductions)?;

        contacts.named_materials(self,minute);
        contacts.close_spot(self,minute);
        contacts.commissioning(self,minute);
        self.observe_industrial_practice(day, &contacts);
        self.observe_field_work(i64::from(day));
        let mut milestone_facts = self.constitutional_technology_facts(minute);
        milestone_facts.extend(self.flight_facts(minute));
        // The furnace's installed recipe, paid batch counter and issued
        // pig iron attest operational practice. Ordinary ore inventory alone
        // is not an assay or a specialized research crew.
        let mut furnace_practice = BTreeMap::<String, (&str, u64)>::new();
        let tonne = self.macro_economy.freight_mass("pig_iron")?.tonnes(1.0);
        for (firm, &batches) in &self.enterprises.industry_daily_batches {
            let Some(line) = self.enterprises.lines.get(firm) else { continue };
            let p = &line.plant;
            if batches <= 0 || p.recipe != "blast_furnace"
                || !p.method.as_ref().is_some_and(|m| m.primary_output == "pig_iron")
                || !["iron_ore", "coke", "limestone"].iter().all(|g| p.inputs.get(*g).is_some_and(|&q| q > 0))
            {
                continue;
            }
            let Some(milli) = p.outputs.get("pig_iron").and_then(|q| q.checked_mul(batches))
                .and_then(|q| u64::try_from(q).ok())
            else { continue };
            // Thousandths of a catalog unit times tonnes per unit are kg.
            // Record only exact integer kg and preserve the fractional tonne.
            let kg = milli as f64 * tonne;
            if !kg.is_finite() || kg.fract() != 0.0 || kg >= u64::MAX as f64 { continue; }
            let country = self.administrative_state.get(p.district_id)
                .and_then(|row| row.legal_polity_id.as_deref())
                .map(|id| id.strip_prefix("state:").unwrap_or(id))
                .unwrap_or(&p.polity);
            furnace_practice.insert(p.organization(), (country, kg as u64));
        }
        let furnace_rule = catalog.learning.learning_by_doing.iter().find_map(|r| match &r.evidence {
            Metric::MetricTonnes { activity, commodity }
                if r.blueprint == "ironworks" && commodity == "pig_iron" => Some(activity.as_str()),
            _ => None,
        }).ok_or_else(|| invalid("缺少已登记的高炉试制观察规则。"))?;
        let book = &mut self.technology_v2;
        for (holder, (country, kg)) in furnace_practice {
            let total = kg.checked_add(u64::from(book.furnace_remainder_kg.remove(&holder).unwrap_or_default()))
                .ok_or_else(|| invalid("高炉实绩结算超过账本上限。"))?;
            let remainder = (total % 1000) as u16;
            if remainder != 0 { book.furnace_remainder_kg.insert(holder.clone(), remainder); }
            if total >= 1000 {
                book.state.record_furnace_work(&holder, country, day, furnace_rule, total / 1000).map_err(core_error)?;
            }
        }
        milestone_facts.extend(rail_origins.into_iter().filter_map(|(station, origin)| {
            Some(rail_observation(origin, &station, book.rail_evidence.get(&station)?))
        }));
        book.state.close_milestone_day(i32::try_from(day).map_err(core_error)?, &milestone_facts, &catalog.milestones)
            .map_err(core_error)?;
        if book.state.chronicle().entries().iter().any(|entry| entry.milestone_id == "interregional_rail_network") {
            book.rail_evidence.clear();
        }
        book.last_closed_day = Some(day);
        Ok(())
    }
}
