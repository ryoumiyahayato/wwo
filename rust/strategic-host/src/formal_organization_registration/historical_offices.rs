pub(crate) struct OpeningOffice {
    pub person: &'static str,
    pub name: &'static str,
    pub birth_year: u16,
    pub organization: &'static str,
    pub organization_name: &'static str,
    pub title: &'static str,
    pub polity: &'static str,
    pub seat: &'static str,
    pub source: &'static str,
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
        source: "https://www.gov.uk/government/history/past-prime-ministers/robert-gascoyne-cecil",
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
        source: "https://japan.kantei.go.jp/past_cabinet/009.html",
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
        source: "https://guides.loc.gov/william-mckinley/introduction",
    },
];

pub(crate) fn opening_office_for(person: &str) -> Option<&'static OpeningOffice> {
    OPENING_OFFICES.iter().find(|office| office.person == person)
}
