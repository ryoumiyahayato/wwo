use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use super::{Error, Result};

const MARITIME: &str = include_str!("../../../../data/transport_v2/maritime_corridors_1900.json");
const GOODS: &str = include_str!("../../../../data/alpha/commodity_market_1900.json");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub ports: Vec<String>,
    pub decikm: u64,
}

#[derive(Debug)]
pub(crate) struct Opening {
    pub goods: BTreeSet<String>,
    graph: BTreeMap<String, BTreeMap<String, u64>>,
}

#[derive(Deserialize)]
struct Market {
    commodities: Vec<Commodity>,
}

#[derive(Deserialize)]
struct Commodity {
    commodity_id: String,
}

#[derive(Deserialize)]
struct CorridorBook {
    as_of: String,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    excluded: Vec<Closed>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
}

#[derive(Deserialize)]
struct Edge {
    from_node: String,
    to_node: String,
    via_gc_km: f64,
}

#[derive(Deserialize)]
struct Closed {
    id: String,
    status: String,
    opens_year: Option<u32>,
}

impl Opening {
    pub fn load() -> Result<Self> {
        let market: Market = serde_json::from_str(GOODS).map_err(|_| Error::OpeningData)?;
        let goods = market
            .commodities
            .into_iter()
            .map(|row| row.commodity_id)
            .collect::<BTreeSet<_>>();
        if goods.len() != 67 || goods.contains("") {
            return Err(Error::OpeningData);
        }
        let book: CorridorBook = serde_json::from_str(MARITIME).map_err(|_| Error::OpeningData)?;
        if book.as_of != "1900-01-01"
            || !book.excluded.iter().any(|row| {
                row.id == "panama_canal" && row.status == "not_open" && row.opens_year == Some(1914)
            })
        {
            return Err(Error::OpeningData);
        }
        let mut graph = BTreeMap::<String, BTreeMap<String, u64>>::new();
        for row in book.nodes {
            if row.id.is_empty() || graph.insert(row.id, BTreeMap::new()).is_some() {
                return Err(Error::OpeningData);
            }
        }
        for row in book.edges {
            let a = &row.from_node;
            let b = &row.to_node;
            if a == b
                || (a == "pa_colon" && b == "pa_panama_city")
                || (a == "pa_panama_city" && b == "pa_colon")
                || !row.via_gc_km.is_finite()
                || !(0.1..=15_000.0).contains(&row.via_gc_km)
            {
                return Err(Error::OpeningData);
            }
            // The opening catalogue gives kilometres to 0.1 km. Convert that input once;
            // the actual path weights and all state and ledger arithmetic are integers.
            let tenths = row.via_gc_km * 10.0;
            if (tenths - tenths.round()).abs() > 1e-7 {
                return Err(Error::OpeningData);
            }
            let distance = tenths.round() as u64;
            for (from, to) in [(a, b), (b, a)] {
                if graph
                    .get_mut(from)
                    .ok_or(Error::OpeningData)?
                    .insert(to.clone(), distance)
                    .is_some()
                {
                    return Err(Error::OpeningData);
                }
            }
        }
        Ok(Self { goods, graph })
    }

    pub fn is_port(&self, port: &str) -> bool {
        self.graph.contains_key(port)
    }

    pub fn is_cargo(&self, good: &str) -> bool {
        self.goods.contains(good) && !matches!(good, "electricity_service" | "freight_service")
    }

    pub fn route(&self, from: &str, to: &str) -> Result<Route> {
        if from == to || !self.is_port(from) || !self.is_port(to) {
            return Err(Error::NoRoute);
        }
        let mut open = BTreeSet::from([(0_u64, vec![from.to_owned()])]);
        let mut seen = BTreeSet::new();
        while let Some((decikm, ports)) = open.pop_first() {
            let last = ports.last().ok_or(Error::NoRoute)?;
            if last == to {
                return Ok(Route { ports, decikm });
            }
            if !seen.insert(last.clone()) {
                continue;
            }
            for (next, distance) in &self.graph[last] {
                if !seen.contains(next) {
                    let mut path = ports.clone();
                    path.push(next.clone());
                    open.insert((decikm.checked_add(*distance).ok_or(Error::Overflow)?, path));
                }
            }
        }
        Err(Error::NoRoute)
    }
}
