//! Map identities only. The dated city observations rank symbols, and never
//! create a simulation place, population, market or transport endpoint.
use super::{Place, World, POLITICAL_OPENING_DATE};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    io,
};
use wwo_map_lab::display_names::{self as names, opening_place_names};

const CITIES: &str =
    include_str!("../../../../data/world_map/historical/opening_cities_1900.jsonl");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct City<'a> {
    pub(crate) id: &'a str,
    #[serde(default)]
    name: &'a str,
    name_zh: Option<&'a str>,
    city_id: Option<&'a str>,
    pub(crate) capital_of: Option<&'a str>,
    pub(crate) coordinates: [f64; 2],
    pub(crate) population: Option<u64>,
}

impl City<'_> {
    fn chinese(&self) -> Option<&str> {
        self.city_id.and_then(|key| opening_place_names().get(key).map(String::as_str))
            .or_else(|| self.name_zh.filter(|name| !names::safe_label(name, false, "").is_empty()))
    }
}

// Use the same named rows for map symbols and the cold scene. A missing
// translation can use the historical source name without inventing a place.
pub(crate) fn named_rows() -> io::Result<Vec<City<'static>>> {
    let mut rows = Vec::new();
    for line in CITIES.lines() {
        let mut city: City<'static> = serde_json::from_str(line)?;
        if names::is_placeholder(city.id) { continue; }
        if names::safe_label(city.name, true, "").is_empty() || city.name == city.id {
            let Some(name) = names::place_label(city.id, true, [
                city.city_id.and_then(|key| names::place_ref(key, true)),
                city.name_zh,
            ]) else { continue };
            city.name = name;
        }
        rows.push(city);
    }
    Ok(rows)
}

pub(super) fn install(world: &mut World) -> io::Result<()> {
    let active: HashSet<_> = world
        .polities
        .iter()
        .filter(|p| !p.display_only && p.active(POLITICAL_OPENING_DATE))
        .map(|p| p.id.as_str())
        .collect();
    let existing: HashMap<_, _> = world
        .places
        .iter()
        .enumerate()
        .map(|(index, p)| (p.id.clone(), index))
        .collect();
    let mut seen = HashSet::new();
    for city in named_rows()? {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid opening city {}", city.id),
            )
        };
        let name_zh = city.chinese().unwrap_or(city.name);
        if !seen.insert(city.id) || city.capital_of.is_some_and(|id| !active.contains(id)) {
            return Err(invalid());
        }
        let capital = city.capital_of.is_some();
        let symbol = if capital { "capital" } else { "city" };
        if let Some(&index) = existing.get(city.id) {
            // Keep the release's coordinates, facilities, dates and object index.
            let place = &mut world.places[index];
            if place.reference
                || !matches!(
                    place.symbol.as_str(),
                    "settlement" | "admin_primary" | "city" | "capital"
                )
            {
                return Err(invalid());
            }
            place.symbol = symbol.into();
            place.display_symbol = true;
            place.city_population = city.population;
            if names::is_placeholder(&place.name) {
                place.name = city.name.into();
            }
            if names::is_placeholder(&place.name_zh) {
                place.name_zh = name_zh.into();
            }
        } else {
            world.places.push(Place {
                id: city.id.into(),
                name: city.name.into(),
                name_zh: name_zh.into(),
                coordinates: city.coordinates,
                city_population: city.population,
                symbol: symbol.into(),
                display_symbol: true,
                selectable: true,
                reference: false,
                facility: None,
                facility_active: None,
                military_facility_active: false,
                rank: if capital {
                    0
                } else if city.population >= Some(250_000) {
                    1
                } else {
                    2
                },
                max_mpp: if capital { 8000. } else { 6000. },
                from_date: POLITICAL_OPENING_DATE.into(),
                to_date: "1901-01-01".into(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod boundaries;
#[cfg(test)]
mod tests;
