use super::*;
use crate::formal_bootstrap::WorldBootstrap;
use std::io;

#[test]
#[ignore = "requires installed formal map"]
fn subpopulation_full_map_opening() -> io::Result<()> {
    let path = std::env::var_os("WWO_FORMAL_MAP_DATA").expect("installed WWO_FORMAL_MAP_DATA");
    let bootstrap = WorldBootstrap::load_from(std::path::Path::new(&path))?;
    let mut world = bootstrap.create("british_isles_1900")?;
    world.refresh_administrative_markets();
    let book = world.administrative_market_book().unwrap();
    assert_eq!(world.administrative_opening.market_regions.len(), 9058);
    assert_eq!(world.population.totals().len(), 151);
    assert_eq!(world.macro_economy.local.len(), 344);
    let mut markets = BTreeMap::<_, u64>::new();
    for (center, node) in &book.nodes {
        *markets.entry(node.unit.as_str()).or_default() += node.population.residents;
        assert!(node.population.district_residents.values().sum::<u64>() <= node.population.residents);
        assert!(node.population.district_hours.values().sum::<u64>() <= node.population.annual_civilian_labor_hours);
        for (&district, &n) in &node.population.district_residents {
            assert_eq!(&book.resource_centers[&district], center);
            assert!(world.administrative_opening.market_regions.contains_key(&district));
            assert_eq!(
                world.sources.polity_population_bindings()[&world.district_resources.districts[&district].polity],
                node.unit
            );
            if n > 0 {
                assert!(crate::resource_geography::district_natural_traits(district).is_some());
            }
        }
    }
    let mut plain_count = 0;
    let mut plain_residents = 0;
    for (unit, &value) in world.population.totals() {
        assert_eq!(value, markets[unit.as_str()], "{unit}");
        if world.population.partitions(unit).next().is_none() {
            plain_count += 1;
            plain_residents += value;
            assert!(book.district_shares.contains_key(unit), "no district plan for {unit}");
            assert_eq!(world.resident_counts_by_district(unit).unwrap().values().sum::<u64>(), value, "{unit}");
        }
    }
    assert_eq!(markets.values().sum::<u64>(), world.population.global_total());
    assert_eq!((plain_count, plain_residents), (115, 228_523_312));
    // With no anonymous residents, even a split pool has one social weight.
    let (split, _) = book.pool_shares.iter().find(|(_, row)| row.len() > 1).expect("cross-market pool");
    let primary = &book.pool_markets[split];
    assert_eq!(book.resident_portions(split, primary, 7, 7)
        .filter(|(_, residents, _)| *residents > 0).collect::<Vec<_>>(), [(primary, 7, 0)]);
    for (pool, account) in &book.settlement_centers {
        let projected = &book.pool_markets[pool];
        assert_ne!(projected, account);
        assert_eq!(book.settlement_market(pool), Some(account));
        assert_eq!(book.nodes[account].unit, book.nodes[projected].unit);
    }
    let mut rows = 0;
    let mut projected_residents = 0;
    let mut regional = BTreeMap::<&str, u64>::new();
    for (pool, plan) in &book.district_shares {
        let n = world.population.resident_pool(pool).unwrap();
        let primary = &book.pool_markets[pool];
        let named = world.population.named_in_pool(pool);
        let mut assigned = 0;
        for (center, background) in book.portions(pool, primary, n - named) {
            let count = background + if center == primary { named } else { 0 };
            for (id, people) in alignment::district_portions(count, &plan[center]) {
                assert_eq!(&book.resource_centers[&id], center, "{pool}: {id:?}");
                assert!(world.administrative_opening.market_regions.contains_key(&id));
                rows += usize::from(people > 0);
                assigned += people;
            }
        }
        assert_eq!(assigned, n, "{pool}");
        projected_residents += assigned;
        let unit = world.population.parent_unit(pool).unwrap();
        if alignment::GAP_UNITS.contains(&unit) {
            *regional.entry(unit).or_default() += assigned;
            println!("SUBPOP GAP {pool} {n} -> {assigned}, district rows={}", plan.values().map(Vec::len).sum::<usize>());
        }
    }
    // Berar's separate railway enumeration specifies no district of
    // residence and the atlas has no confirmed Berar boundary. Preserve the
    // full balance without assigning these people a false home district.
    let railway = "raj_berar_railway_passengers";
    assert_eq!(world.population.resident_pool(railway), Some(52));
    assert!(!book.district_shares.contains_key(railway));
    let expected = [23_342_689, 13_841_367 - 52, 5_511_725, 16_271_347];
    for (unit, count) in alignment::GAP_UNITS.into_iter().zip(expected) {
        assert_eq!(regional.get(unit), Some(&count), "gap {unit}");
    }
    assert_eq!(projected_residents, plain_residents + expected.iter().sum::<u64>());
    let cash = world.ledger.cash_conservation();
    assert_eq!(cash.0, cash.1);
    println!("SUBPOP TOTAL polities={} population={} plain_count={plain_count} plain_residents={plain_residents} projected_residents={projected_residents} rows={rows}",
        markets.len(), world.population.global_total());
    let snapshot = world.snapshot();
    let mut restored = bootstrap.restore_native(serde_json::from_value(snapshot.clone()).unwrap())?;
    restored.refresh_administrative_markets();
    assert!(restored.snapshot() == snapshot, "D0 snapshot differs after reading");
    assert!(restored.administrative_market_book().unwrap().district_shares == book.district_shares,
        "D0 district projection differs after reading");
    assert_eq!(restored.administrative_market_book().unwrap().settlement_centers, book.settlement_centers);
    Ok(())
}

#[test]
fn subpopulation_integer_district_shares_close_at_full_width() {
    let a = AdminId::from_pixel(1).unwrap();
    let b = AdminId::from_pixel(2).unwrap();
    let districts = [(a, 17), (b, 100_000)];
    for n in [0, 1, 9, 17, 40_000_000, u64::MAX] {
        let rows: Vec<_> = alignment::district_portions(n, &districts).collect();
        assert_eq!(rows.iter().map(|&(_, count)| count).sum::<u64>(), n);
        assert_eq!(rows[0].0, a);
        assert_eq!(rows[1].0, b);
        assert_eq!(rows[0].1 as u128, n as u128 * 17 / 100_017);
    }
}
