use crate::formal_population::CohortSex;
use serde::Deserialize;
use std::{io, sync::OnceLock};

#[derive(Clone, Copy)]
pub(crate) struct OpeningOffice {
    pub person: &'static str,
    pub name: &'static str,
    pub birth_year: u16,
    pub sex: CohortSex,
    pub organization: &'static str,
    pub organization_name: &'static str,
    pub title: &'static str,
    pub polity: &'static str,
    pub seat: &'static str,
    pub source: &'static str,
    pub residence_pool: Option<&'static str>,
    pub district: &'static str,
    pub literacy: Option<OpeningLiteracy<'static>>,
}

#[derive(Clone, Copy, Deserialize)]
pub(crate) struct OpeningLiteracy<'a> {
    pub language: wwo_character_core::Language,
    pub source: &'a str,
}

// Officeholders on 1900-01-01. Seats are the opening simulation locations.
pub(super) const OPENING_OFFICES: &[OpeningOffice] = &[
    OpeningOffice {
        person: "person:historical_salisbury",
        name: "罗伯特·加斯科因-塞西尔",
        birth_year: 1830,
        organization: "organization:historical_uk_government",
        organization_name: "英国政府",
        title: "英国首相",
        polity: "british_isles_1900",
        seat: "place:london",
        sex: CohortSex::Male,
        residence_pool: None,
        district: "administrative_region:gb_historic_surrey",
        source: "https://www.gov.uk/government/history/past-prime-ministers/robert-gascoyne-cecil",
        literacy: None,
    },
    OpeningOffice {
        person: "person:historical_yamagata_aritomo",
        name: "山县有朋",
        birth_year: 1838,
        organization: "organization:historical_japanese_cabinet",
        organization_name: "日本内阁",
        title: "内阁总理大臣",
        polity: "empire_of_japan",
        seat: "place:tokyo",
        sex: CohortSex::Male,
        residence_pool: None,
        district: "administrative_region:codh_jp_13",
        source: "https://japan.kantei.go.jp/past_cabinet/009.html",
        literacy: None,
    },
    OpeningOffice {
        person: "person:historical_william_mckinley",
        name: "威廉·麦金莱",
        birth_year: 1843,
        organization: "organization:historical_us_administration",
        organization_name: "美国联邦政府",
        title: "美国总统",
        polity: "united_states_1900",
        seat: "place:washington",
        sex: CohortSex::Male,
        residence_pool: None,
        district: "administrative_region:newberry_us_dc",
        source: "https://guides.loc.gov/william-mckinley/introduction",
        literacy: None,
    },
];

#[derive(Deserialize)]
struct Government<'a> {
    polity: &'a str,
    organization: &'a str,
    organization_name: &'a str,
    seat: &'a str,
    district: &'a str,
    residence_pool: Option<&'a str>,
    source: &'a str,
    #[serde(borrow)]
    members: Vec<Incumbent<'a>>,
}

#[derive(Deserialize)]
struct Incumbent<'a> {
    person: &'a str,
    name: &'a str,
    title: &'a str,
    birth_year: u16,
    sex: CohortSex,
    #[serde(borrow)]
    literacy: Option<OpeningLiteracy<'a>>,
}

pub(crate) fn historical_offices() -> io::Result<&'static [OpeningOffice]> {
    #[derive(Deserialize)]
    struct Roster<'a> {
        date: &'a str,
        #[serde(borrow)]
        governments: Vec<Government<'a>>,
    }
    static ROSTER: OnceLock<Result<Vec<OpeningOffice>, String>> = OnceLock::new();
    ROSTER
        .get_or_init(|| {
            let roster: Roster = serde_json::from_str(include_str!(
                "../../../../data/world_map/historical/government_offices_1900.json"
            ))
            .map_err(|e| e.to_string())?;
            if roster.date != super::super::START_DATE {
                return Err("historical office date differs from opening".into());
            }
            let mut offices = OPENING_OFFICES.to_vec();
            for gov in roster.governments {
                if gov.organization != format!("organization:gov_{}", gov.polity)
                    || gov.members.is_empty()
                {
                    return Err(format!("invalid government roster for {}", gov.polity));
                }
                offices.extend(gov.members.into_iter().map(|m| OpeningOffice {
                    person: m.person,
                    name: m.name,
                    birth_year: m.birth_year,
                    title: m.title,
                    sex: m.sex,
                    polity: gov.polity,
                    organization: gov.organization,
                    organization_name: gov.organization_name,
                    seat: gov.seat,
                    district: gov.district,
                    residence_pool: gov.residence_pool,
                    source: gov.source,
                    literacy: m.literacy,
                }));
            }
            Ok(offices)
        })
        .as_deref()
        .map_err(|e| crate::formal_save::invalid(e.as_str()))
}

pub(crate) fn opening_office_for(person: &str) -> Option<&'static OpeningOffice> {
    historical_offices()
        .ok()?
        .iter()
        .find(|office| office.person == person)
}
