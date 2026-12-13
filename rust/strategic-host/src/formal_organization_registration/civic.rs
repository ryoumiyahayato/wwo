//! Static opening identities. Estimates never materialize population, money or firms.
use super::*;
use crate::administrative::AdminId;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CivicLegality { Legal, SemiLegal, Underground }

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum CivicCareerTrack { PartyLeader, Industrialist, Revolutionary }

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CivicLocation {
    pub name: String,
    pub longitude: f64,
    pub latitude: f64,
    pub basis: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CivicSource { pub url: String, pub claim: String }

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CivicOrganization {
    pub id: String,
    pub name_zh: String,
    pub polity: String,
    pub continent: String,
    pub seat: Option<String>,
    pub district: String,
    pub district_basis: String,
    pub organization_kind: OrganizationKind,
    pub ideology_tag: String,
    pub legality: CivicLegality,
    pub career_track: Vec<CivicCareerTrack>,
    pub initial_members_estimate: u64,
    pub membership_basis: String,
    pub leader_person_id: Option<String>,
    pub leader_binding: String,
    pub location: CivicLocation,
    pub entity_form: String,
    pub opening_note: String,
    pub source: Vec<CivicSource>,
    #[serde(skip)]
    pub(crate) district_id: Option<AdminId>,
}

#[derive(Deserialize)]
struct Opening { schema_version: u32, snapshot_date: String, organizations: Vec<CivicOrganization> }

pub(super) fn load(world: &WorldSources, districts: &BTreeMap<String, AdminId>) -> io::Result<Vec<CivicOrganization>> {
    let source: Opening = serde_json::from_slice(include_bytes!(
        "../../../../data/world_map/historical/civic_organizations_1900.json"))?;
    if source.schema_version != 1 || source.snapshot_date != "1900-01-01" || source.organizations.is_empty() {
        return Err(invalid("invalid civic opening header"));
    }
    // Use the exact official JSON roster, not synthesized people or leaders of a later era.
    #[derive(Deserialize)]
    struct Roster { governments: Vec<Government> }
    #[derive(Deserialize)]
    struct Government { polity: String, seat: String, district: String, members: Vec<Person> }
    #[derive(Deserialize)]
    struct Person { person: String }
    let roster: Roster = serde_json::from_slice(include_bytes!(
        "../../../../data/world_map/historical/government_offices_1900.json"))?;
    let people: BTreeSet<_> = roster.governments.iter().flat_map(|g| g.members.iter().map(|p| p.person.as_str())).collect();
    let mut ids = BTreeSet::new();
    let mut rows = source.organizations;
    for row in &mut rows {
        row.district_id = Some(*districts.get(&row.district).ok_or_else(|| invalid(format!("unknown civic district {}", row.district)))?);
        let polity = world.polities().get(&row.polity).ok_or_else(|| invalid(format!("unknown civic polity {}", row.polity)))?;
        if !row.id.strip_prefix("organization:civic_").is_some_and(local_id)
            || !ids.insert(row.id.clone()) || row.name_zh.trim().is_empty() || !row.organization_kind.is_civic()
            || polity.valid_from.as_str() > "1900-01-01" || polity.valid_to.as_str() < "1900-01-01"
            || row.initial_members_estimate == 0 || row.career_track.is_empty()
            || row.career_track.iter().enumerate().any(|(i, t)| row.career_track[..i].contains(t))
            || row.leader_person_id.as_deref().is_some_and(|id| !people.contains(id))
            || (row.leader_person_id.is_some() != (row.leader_binding == "existing_historical_person"))
            || row.seat.as_ref().is_some_and(|seat| !roster.governments.iter().any(|g|
                g.seat == *seat && g.polity == row.polity && g.district == row.district))
            || row.source.is_empty() || row.source.iter().any(|s| !s.url.starts_with("https://") || s.claim.trim().is_empty())
            || !row.location.longitude.is_finite() || !(-180.0..=180.0).contains(&row.location.longitude)
            || !row.location.latitude.is_finite() || !(-90.0..=90.0).contains(&row.location.latitude)
        { return Err(invalid(format!("invalid civic organization {}", row.id))); }
    }
    Ok(rows)
}
