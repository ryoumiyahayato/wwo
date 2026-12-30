use crate::{formal_ui::MapSymbol, map_markers, overlay::Mesh, ui::{active, Mode}, world::Place};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Facility { Industrial, Mining, Government, MilitaryBase, Aviation }

impl Facility {
    fn category(place: &Place) -> Option<Self> {
        place.facility.or(match place.symbol.as_str() {
            "industrial" | "industrial_facility" => Some(Self::Industrial),
            "mining" | "mine" => Some(Self::Mining),
            "government" | "government_building" => Some(Self::Government),
            "military_base" => Some(Self::MilitaryBase),
            "aviation" | "airfield" => Some(Self::Aviation),
            _ => None,
        })
    }

    pub fn at(place: &Place, date: &str) -> Option<Self> {
        let facility = Self::category(place)?;
        if !active(date, &place.from_date, &place.to_date) || place.facility_active == Some(false) {
            return None;
        }
        match facility {
            Self::MilitaryBase if !place.military_facility_active => None,
            Self::Aviation if place.from_date.is_empty() => None,
            _ => Some(facility),
        }
    }

    pub fn mode(self) -> Mode {
        match self {
            Self::Industrial | Self::Mining | Self::Aviation => Mode::Economic,
            Self::Government => Mode::Political,
            Self::MilitaryBase => Mode::Military,
        }
    }

    pub fn symbol(self) -> MapSymbol {
        let (priority, region_max_mpp) = match self {
            Self::Industrial => (51,400.),
            Self::Mining => (54,550.),
            Self::Government => (57,350.),
            Self::MilitaryBase => (60,650.),
            Self::Aviation => (52,600.),
        };
        MapSymbol{priority,region_max_mpp,world:false,world_max_mpp:0.}
    }

    pub fn draw(self, mesh: &mut Mesh, [x,y,px,_]: [f32;4], selectable:bool) {
        let name = match self {
            Self::Industrial => "industrial",
            Self::Mining => "mining",
            Self::Government => "government",
            Self::MilitaryBase => "military_base",
            Self::Aviation => "aviation",
        };
        let mut ink = map_markers::GOLD;
        if !selectable { ink[3] = 158; }
        map_markers::glyph(mesh, name, [x + px * 0.5, y + px * 0.5], px, ink);
    }
}

pub fn military(place: &Place) -> bool {
    place.military_facility_active && place.facility_active != Some(false)
        && Facility::category(place) != Some(Facility::Aviation)
}

// The catalogue calls these monuments government buildings. Only the
// registered resident can identify the site without a facility icon.
pub(crate) fn geographic_palace(mode: Mode, place: &Place, facility: Option<Facility>) -> bool {
    mode == Mode::Geographic && facility == Some(Facility::Government)
        && place.reference && place.display_symbol && place.facility.is_none()
        && !military(place) && crate::cold_scene::registered_palace(&place.id)
}

pub fn visible(mode: Mode, place: &Place, kind: &str, facility: Option<Facility>) -> bool {
    // Never fall back to the underlying town/fort sprite for an inactive facility.
    if facility.is_none() && Facility::category(place).is_some() { return false; }
    if facility == Some(Facility::Aviation) { return mode == Mode::Economic; }
    if military(place) {
        return mode == Mode::Military || mode == Mode::Political
            && (facility == Some(Facility::MilitaryBase) || kind == "fort");
    }
    let transport = matches!(kind, "station" | "bridge" | "port");
    match mode {
        Mode::Geographic => facility.is_none() && !transport,
        Mode::Political => !transport || kind == "port",
        Mode::Economic => transport || matches!(facility, Some(Facility::Industrial | Facility::Mining))
            || facility.is_none() && matches!(kind, "capital" | "city" | "town" | "admin_primary"),
        Mode::Military => facility.is_none()
            && matches!(kind, "capital" | "admin_primary" | "admin_secondary" | "city"),
    }
}

pub fn symbol(kind: &str) -> &str {
    match kind {
        "religious_temple" | "religious_dome" => "religious",
        kind => kind,
    }
}
