//! The neutral world is the schema for one opening. No patch depends on
//! another save, an in-memory session, or a previous day's ordering.
use super::*;
use crate::formal_bootstrap::MarketLayout;
use crate::transport::{RouteLeg, TransportNetwork};

fn bad() -> io::Error {
    invalid("invalid opening-relative native save")
}

// For an existing object, absent keys mean unchanged. A deleted key requires
// an explicit replacement. An equal-length array can use integer positions.
// Other trees (including newly created tables) are encoded directly.
fn changes(value: &mut Value, base: &Value) -> bool {
    if value == base {
        return false;
    }
    match (value, base) {
        (Value::Object(now), Value::Object(old)) if old.keys().all(|k| now.contains_key(k)) => {
            now.retain(|k, v| old.get(k).is_none_or(|b| changes(v, b)));
        }
        (v, Value::Object(_)) => *v = Value::Array(vec![v.take()]),
        (v, Value::Array(old)) if v.as_array().is_some_and(|a| a.len() == old.len()) => {
            let mut changed = serde_json::Map::new();
            for (i, (item, original)) in v.as_array_mut().unwrap().iter_mut().zip(old).enumerate() {
                if changes(item, original) {
                    changed.insert(i.to_string(), item.take());
                }
            }
            *v = Value::Object(changed);
        }
        (v, Value::Array(_)) if v.is_object() => *v = json!({"replace": v.take()}),
        _ => {}
    }
    true
}

fn expand(patch: Value, base: &Value) -> io::Result<Value> {
    match (patch, base) {
        (Value::Object(mut now), Value::Object(old)) => {
            for (k, original) in old {
                if let Some(v) = now.get_mut(k) {
                    *v = expand(v.take(), original)?;
                } else {
                    now.insert(k.clone(), original.clone());
                }
            }
            Ok(Value::Object(now))
        }
        (Value::Array(mut a), Value::Object(_)) if a.len() == 1 => Ok(a.pop().unwrap()),
        (_, Value::Object(_)) => Err(bad()),
        (Value::Object(mut now), Value::Array(_)) if now.len() == 1 && now.contains_key("replace") => {
            Ok(now.remove("replace").unwrap())
        }
        (Value::Object(now), Value::Array(old)) => {
            let mut rows = old.clone();
            for (key, update) in now {
                let i = key.parse::<usize>().map_err(|_| bad())?;
                if i.to_string() != key {
                    return Err(bad());
                }
                *rows.get_mut(i).ok_or_else(bad)? = expand(update, old.get(i).ok_or_else(bad)?)?;
            }
            Ok(Value::Array(rows))
        }
        (other, _) => Ok(other),
    }
}

// In a normal timetable the next leg starts when the previous one ends.
// A gap records its actual start time; a special duration keeps both ends.
// The timetable never needs to be replanned at load time.
fn schedule(reservation: &mut Value, loading: bool) -> io::Result<()> {
    let plan = reservation
        .get_mut("plan")
        .and_then(Value::as_object_mut)
        .ok_or_else(bad)?;
    let mut minute = plan.get("departure").and_then(Value::as_i64).ok_or_else(bad)?;
    let legs = plan
        .get("route")
        .and_then(|route| route["legs"].as_array())
        .ok_or_else(bad)?;
    let mut overrides = serde_json::Map::new();
    let mut windows = Vec::new();
    if loading {
        if let Some(value) = plan.get("windows") {
            overrides = value.as_object().ok_or_else(bad)?.clone();
        }
    } else if plan
        .get("windows")
        .and_then(Value::as_array)
        .is_none_or(|a| a.len() != legs.len())
    {
        return Err(bad());
    }
    for (i, leg) in legs.iter().enumerate() {
        let duration = leg["profile"]["travel_minutes"].as_i64().ok_or_else(bad)?;
        let key = i.to_string();
        if loading {
            let (start, end) = match overrides.remove(&key) {
                Some(Value::Array(a)) if a.len() == 2 => {
                    (a[0].as_i64().ok_or_else(bad)?, a[1].as_i64().ok_or_else(bad)?)
                }
                other => {
                    let start = match other {
                        Some(v) => v.as_i64().ok_or_else(bad)?,
                        None => minute,
                    };
                    (start, start.checked_add(duration).ok_or_else(bad)?)
                }
            };
            windows.push(json!({"starts":start,"ends":end}));
            minute = end;
        } else {
            let window = &plan["windows"][i];
            let start = window["starts"].as_i64().ok_or_else(bad)?;
            let end = window["ends"].as_i64().ok_or_else(bad)?;
            if start.checked_add(duration) != Some(end) {
                overrides.insert(key, json!([start, end]));
            } else if start != minute {
                overrides.insert(key, Value::from(start));
            }
            minute = end;
        }
    }
    if loading {
        if !overrides.is_empty() {
            return Err(bad());
        }
        plan.insert("windows".into(), Value::Array(windows));
    } else if overrides.is_empty() {
        plan.remove("windows");
    } else {
        plan.insert("windows".into(), Value::Object(overrides));
    }
    Ok(())
}

// Quotes can differ from today's network. Only inherit fields which exactly
// match the catalogued segment, including direction and the quoted profile.
fn route_legs(snapshot: &mut Value, network: &TransportNetwork, loading: bool) -> io::Result<()> {
    let Some(book) = snapshot
        .pointer_mut("/transport/reservations")
        .and_then(Value::as_object_mut)
    else {
        return Ok(());
    };
    for reservation in book.values_mut() {
        if !loading {
            schedule(reservation, false)?;
        }
        let legs = reservation
            .pointer_mut("/plan/route/legs")
            .and_then(Value::as_array_mut)
            .ok_or_else(bad)?;
        for leg in legs {
            if loading && leg.is_object() {
                continue;
            }
            let id = if loading { &leg[0] } else { &leg["segment_id"] }
                .as_str()
                .ok_or_else(bad)?;
            let Some(edge) = network.segment(id) else {
                if loading {
                    return Err(bad());
                }
                continue;
            };
            let reverse = if loading {
                leg[1].as_bool().ok_or_else(bad)?
            } else {
                leg["from"] == edge.to
            };
            let (from, to) = if reverse {
                (&edge.to, &edge.from)
            } else {
                (&edge.from, &edge.to)
            };
            let template = serde_json::to_value(RouteLeg {
                segment_id: edge.id.clone(),
                from: from.clone(),
                to: to.clone(),
                mode: edge.mode,
                profile: edge.profile,
                prototype_only: edge.prototype_only,
            })?;
            if loading {
                *leg = match leg.as_array().map(Vec::len) {
                    Some(2) => template,
                    Some(3) => expand(leg[2].take(), &template)?,
                    _ => return Err(bad()),
                };
            } else {
                let mut row = vec![Value::from(edge.id.as_str()), Value::from(reverse)];
                if changes(leg, &template) {
                    row.push(leg.take());
                }
                *leg = Value::Array(row);
            }
        }
        if loading {
            schedule(reservation, true)?;
        }
    }
    Ok(())
}

// The opening census is ordered by (source, record), regardless of later
// residence or a zero remaining headcount. Never index generated cohorts.
fn census(snapshot: &mut Value, population: &Population, loading: bool) -> io::Result<()> {
    let ids: Vec<_> = population.opening_cohort_keys().collect();
    let convert = |v: &mut Value| -> io::Result<()> {
        if loading {
            if let Some(i) = v.as_u64() {
                *v = serde_json::to_value(ids.get(usize::try_from(i).map_err(|_| bad())?).ok_or_else(bad)?)?;
            }
        } else if let (Some(source), Some(record)) = (v["source"].as_str(), v["record"].as_str()) {
            if let Ok(i) = ids.binary_search_by(|id| (id.source(), id.record()).cmp(&(source, record))) {
                *v = Value::from(i);
            }
        }
        Ok(())
    };
    if let Some(rows) = snapshot
        .pointer_mut("/population/rollup/counts")
        .and_then(Value::as_array_mut)
    {
        for row in rows {
            convert(row.pointer_mut("/0/1").ok_or_else(bad)?)?;
        }
    }
    if let Some(rows) = snapshot
        .pointer_mut("/population/journal")
        .and_then(Value::as_array_mut)
    {
        for row in rows {
            if let Some(v) = row.pointer_mut("/change/cohort") {
                convert(v)?;
            }
        }
    }
    Ok(())
}

// One atomic payment typically occupies a consecutive range of the ordered
// postings. Derive the minute and transaction IDs from that range. Split or
// encumbered batches continue to carry their explicit membership.
fn batches(fields: &mut serde_json::Map<String, Value>, loading: bool) -> io::Result<()> {
    let Some(mut batches) = fields.remove("payment_batches") else {
        return Ok(());
    };
    let rows = fields
        .get("transactions")
        .and_then(|v| v[1].as_array())
        .ok_or_else(bad)?;
    let indices = if loading {
        BTreeMap::new()
    } else {
        rows.iter()
            .enumerate()
            .filter_map(|(i, r)| Some((r[1][0][1].as_str()?, i)))
            .collect()
    };
    let mut total = 0;
    for pair in batches.get_mut(1).and_then(Value::as_array_mut).ok_or_else(bad)? {
        let val = pair.get_mut(1).ok_or_else(bad)?;
        if loading {
            if !val[0].is_u64() {
                continue;
            }
            let (first, n): (usize, usize) = serde_json::from_value(val.take())?;
            if n == 0 || n > rows.len() - total {
                return Err(bad());
            }
            total += n;
            let range = rows.get(first..first.checked_add(n).ok_or_else(bad)?).ok_or_else(bad)?;
            let ids = range.iter().map(|r| r[1][0][1].clone()).collect::<Vec<_>>();
            *val = json!([
                "map",
                [
                    ["transactions", ["array", ids]],
                    ["releases", ["map", []]],
                    ["minute", range[0][1][5][1]]
                ]
            ]);
        } else {
            let f = &val[1];
            if f.as_array().is_none_or(|a| a.len() != 3)
                || f[0][0] != "transactions"
                || f[0][1][0] != "array"
                || f[1][0] != "releases"
                || f[1][1][0] != "map"
                || f[1][1][1].as_array().is_none_or(|a| !a.is_empty())
                || f[2][0] != "minute"
            {
                continue;
            }
            let Some(ids) = f[0][1][1].as_array() else {
                continue;
            };
            let Some(&first) = ids.first().and_then(Value::as_str).and_then(|s| indices.get(s)) else {
                continue;
            };
            if f[2][1] == rows[first][1][5][1]
                && ids
                    .iter()
                    .enumerate()
                    .all(|(i, id)| rows.get(first + i).is_some_and(|r| r[1][0][1] == *id))
            {
                *val = json!([first, ids.len()]);
            }
        }
    }
    fields.insert("payment_batches".into(), batches);
    Ok(())
}

// WWOB v2 can omit every unchanged catchment. Keep the opening and its
// commercial owners explicit even before the first quote publication.
// Only the neutral comparison tree is pruned. Legacy deltas stay unchanged.
pub(crate) fn prepare(mut neutral: Value, layout: MarketLayout) -> io::Result<Value> {
    // A topology tag is a format discriminator, never an inherited default.
    // Even an unchanged EdgeV2 world must store it in the WWOB delta body.
    neutral.as_object_mut().ok_or_else(bad)?.remove("military_grid_topology");
    // The baseline must not seed a new generation or daily checkpoint into an old slot.
    neutral.as_object_mut().ok_or_else(bad)?.remove("research_opening_basis");
    neutral.as_object_mut().ok_or_else(bad)?.remove("p114_committed_day");
    neutral.as_object_mut().ok_or_else(bad)?.remove("p114_savings_version");
    let transport = neutral.get_mut("transport").and_then(Value::as_object_mut).ok_or_else(bad)?;
    for key in ["migration_journey_version", "migration_audit_from", "migration_legacy_paid"] {
        transport.remove(key);
    }
    // A pre-armory delta must reach Finance with None so itemized payments
    // can establish stock. An explicit empty book still requires reconciliation.
    neutral.get_mut("finance").and_then(Value::as_object_mut).ok_or_else(bad)?
        .remove("treasury_armories");
    if layout != MarketLayout::Legacy {
        neutral.as_object_mut().and_then(|root| root.remove("opening")).ok_or_else(bad)?;
        for id in layout.centers() {
            neutral["local_markets"].get_mut(&id).and_then(Value::as_object_mut)
                .and_then(|row| row.remove("unit")).ok_or_else(bad)?;
        }
    }
    // Legacy deltas omitted the trailing fertility state. Do not fill in
    // the opening averages for them: restore seeds from the saved market.
    if let Some(markets) = neutral["local_markets"].as_object_mut() {
        for market in markets.values_mut().filter_map(Value::as_object_mut) {
            market.remove("fertility_conditions");
        }
    }
    prepare_snapshot(neutral)
}

// Variant maps preserve pair order. Separate the top-level order from
// values so that adding the first carry or removing a batch cannot force
// every opening account and its owner metadata back onto disk.
fn prepare_snapshot(mut value: Value) -> io::Result<Value> {
    value["character"] = serde_json::from_str(value["character"].as_str().ok_or_else(bad)?)?;
    let mut fields = serde_json::Map::new();
    let mut order = Vec::new();
    for pair in value["ledger"][1].as_array_mut().ok_or_else(bad)? {
        let key = pair[0].as_str().ok_or_else(bad)?.to_owned();
        let mut data = pair[1].take();
        if key == "accounts" {
            let mut accounts = serde_json::Map::new();
            for row in data[1].as_array_mut().ok_or_else(bad)? {
                let id = row[1][0][1].as_str().ok_or_else(bad)?.to_owned();
                accounts.insert(id, row.take());
            }
            data = Value::Object(accounts);
        }
        order.push(Value::String(key.clone()));
        fields.insert(key, data);
    }
    batches(&mut fields, false)?;
    value["ledger"] = Value::Object(fields);
    value["ledger_order"] = Value::Array(order);
    Ok(value)
}

fn restore_fields(value: &mut Value) -> io::Result<()> {
    value["character"] = Value::String(serde_json::to_string(&value["character"])?);
    let order = value
        .as_object_mut()
        .ok_or_else(bad)?
        .remove("ledger_order")
        .ok_or_else(bad)?;
    let fields = value.get_mut("ledger").and_then(Value::as_object_mut).ok_or_else(bad)?;
    batches(fields, true)?;
    let mut pairs = Vec::new();
    for name in order.as_array().ok_or_else(bad)? {
        let key = name.as_str().ok_or_else(bad)?;
        let mut data = fields.remove(key).ok_or_else(bad)?;
        if key == "accounts" {
            let Value::Object(map) = data else {
                return Err(bad());
            };
            let mut rows = Vec::with_capacity(map.len());
            for (id, row) in map {
                if row[1][0][1] != id {
                    return Err(bad());
                }
                rows.push(row);
            }
            data = Value::Array(vec!["array".into(), Value::Array(rows)]);
        }
        pairs.push(Value::Array(vec![name.clone(), data]));
    }
    if !fields.is_empty() {
        return Err(bad());
    }
    value["ledger"] = Value::Array(vec!["map".into(), Value::Array(pairs)]);
    Ok(())
}

pub(super) fn pack(world: &InitialWorld) -> io::Result<Value> {
    let mut snapshot = prepare_snapshot(world.snapshot())?;
    let place = snapshot["opening_place"].clone();
    let version = snapshot["population"]["opening_version"].clone();
    let office = snapshot.get("opening_appointment").is_some();
    let research_basis=snapshot["research_opening_basis"].as_u64().ok_or_else(bad)?;
    route_legs(&mut snapshot, world.transport(), false)?;
    census(&mut snapshot, world.population(), false)?;
    if !changes(&mut snapshot, &world.native_opening) {
        snapshot = Value::Object(Default::default());
    }
    let mut body=vec![place, version, Value::Bool(office), snapshot, Value::from(11403)];
    body.push(Value::from(research_basis));
    Ok(Value::Array(body))
}

fn explicit_topology(patch: &serde_json::Map<String, Value>) -> io::Result<GridTopology> {
    saved_grid_topology(patch.get("military_grid_topology"))
}

pub(super) fn load(
    mut body: Value,
    bootstrap: &WorldBootstrap,
    header: &NativeSlotSummary,
    admission: NativeAdmission,
) -> io::Result<InitialWorld> {
    let generation = match body.as_array().map(Vec::as_slice) {
        Some([_,_,_,_,g,b]) if g.as_u64()==Some(11403) && matches!(b.as_u64(),Some(0 | 1)) => 11403,
        Some([_, _, _, _]) => 0, // Genuine pre-P1-14 delta
        Some([_, _, _, _, g]) if matches!(g.as_u64(), Some(114 | 11403)) => g.as_u64().unwrap(),
        _ => return Err(bad()),
    };
    let place: Option<String> = serde_json::from_value(body[0].take())?;
    let version: Option<u32> = serde_json::from_value(body[1].take())?;
    let office = body[2].as_bool().ok_or_else(bad)?;
    // changes() wraps a replacement object in a one-element array. An
    // unchanged R4 opening was always inherited from the header's base.
    fn object(value: &Value) -> Option<&serde_json::Map<String, Value>> {
        value.as_object().or_else(|| value.get(0)?.as_object())
    }
    let patch = object(&body[3]).ok_or_else(bad)?;
    if patch.get("research_opening_basis") != body.as_array().and_then(|b|b.get(5)) {return Err(bad());}
    if patch.contains_key("p114_committed_day") != (generation != 0)
        || patch.contains_key("p114_savings_version") != (generation == 11403)
        || generation == 11403 && patch.get("p114_savings_version").and_then(Value::as_u64) != Some(3) {
        return Err(invalid("存档格式代际与人口完成标记不符。"));
    }
    // Read the explicit tag before reconstructing the neutral opening and
    // any geometry-dependent state. Null and unknown strings are invalid.
    let topology = explicit_topology(patch)?;
    admission.validate(topology)?;
    let markets = patch.get("local_markets").and_then(object);
    // A three-city opening can already own other Wave1 warehouses. A stock
    // change there does not make the warehouse an explicit commercial owner.
    let layout = MarketLayout::from_centers(|id| markets.and_then(|m| m.get(id))
        .and_then(object).is_some_and(|row| row.contains_key("unit")));
    // The neutral opening predates publication. The first quote frame, when
    // present, must independently identify the same layout.
    let quotes = patch.get("market_quotes").and_then(|frames| frames[0]["nodes"].as_object())
        .map(|nodes| MarketLayout::from_centers(|id| nodes.contains_key(id)));
    if patch.get("opening").is_some_and(|source| source.as_str() != Some(header.opening.as_str()))
        || quotes.is_some_and(|quoted| quoted != layout)
        || (body[3].is_object() && patch.contains_key("opening") != (layout != MarketLayout::Legacy))
    {
        return Err(bad());
    }
    let opening = bootstrap.native_opening_for_slot_with_topology(&header.opening, place.as_deref(), version, office,
        layout, header.economic_opening, topology)?;
    let mut snapshot = expand(body[3].take(), &opening.native_opening)?;
    if snapshot["opening_place"].as_str() != place.as_deref()
        || snapshot["population"]["opening_version"] != json!(version)
        || snapshot.get("opening_appointment").is_some() != office
    {
        return Err(bad());
    }
    route_legs(&mut snapshot, opening.transport(), true)?;
    census(&mut snapshot, opening.population(), true)?;
    restore_fields(&mut snapshot)?;
    let base = opening.native_opening;
    bootstrap.restore_using_opening(
        serde_json::from_value(snapshot)?,
        Some(header.written_access.unwrap_or(true)),
        Some((layout, topology, base)),
        header.economic_opening,
    )
}

#[cfg(test)]
#[test]
fn treasury_armory_delta_preserves_absent_and_explicit_books() -> io::Result<()> {
    let neutral = json!({
        "character": "{}", "ledger": ["map", []], "local_markets": {},
        "finance": {"treasury_armories": {}, "other": 1},
        "p114_committed_day": 0, "p114_savings_version": 3,
        "transport": {"migration_journey_version": 2, "migration_audit_from": 1,
            "migration_legacy_paid": [], "next_id": 1}
    });
    let base = prepare(neutral, MarketLayout::Legacy)?;
    assert!(base.get("p114_committed_day").is_none());
    assert!(base.get("p114_savings_version").is_none());
    assert_eq!(base["transport"], json!({"next_id": 1}));
    let old = expand(json!({"finance": {"other": 2}}), &base)?;
    assert!(old["finance"].get("treasury_armories").is_none());
    for book in [json!({}), json!({"owner": {"small_arms": {"center": {
        "on_hand": 50, "issues": {"army": {"muster": 200, "supply": 0, "dispatched": 0}}
    }}}})] {
        let mut current = base.clone();
        current["finance"]["treasury_armories"] = book.clone();
        assert!(changes(&mut current, &base));
        assert_eq!(expand(current, &base)?["finance"]["treasury_armories"], book);
    }
    Ok(())
}

#[cfg(test)]
mod military_topology_tests {
    use super::*;

    #[test]
    fn delta_tag_is_not_inherited_and_unknown_tags_are_rejected() {
        let legacy = json!({"other": 3});
        assert_eq!(explicit_topology(legacy.as_object().unwrap()).unwrap(), GridTopology::Legacy);

        let v2 = json!({"other": 3, "military_grid_topology": GridTopology::EdgeV2});
        let mut patch = v2.clone();
        assert!(changes(&mut patch, &legacy));
        assert_eq!(patch, json!({"military_grid_topology": "edge_v2"}));
        assert_eq!(explicit_topology(patch.as_object().unwrap()).unwrap(), GridTopology::EdgeV2);
        assert_eq!(expand(patch, &legacy).unwrap(), v2);

        for tag in [json!(null), json!(5), json!("future_grid")] {
            let patch = json!({"military_grid_topology": tag});
            assert!(explicit_topology(patch.as_object().unwrap()).is_err());
        }
    }
}
