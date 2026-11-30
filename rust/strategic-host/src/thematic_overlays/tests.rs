use super::*;
use crate::formal_bootstrap::{
    dynamic_crises::{CrisisKind, Indicators, Occurrence, Scope, Signal},
    WorldBootstrap,
};
use crate::formal_clock::MINUTES_PER_DAY;
use std::{collections::BTreeMap, sync::Arc};

fn chinese_display(text: &str) {
    assert!(!text.chars().any(|c| c.is_ascii_alphabetic() || c == '_'), "界面残留英文编号：{text}");
    assert!(text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)), "缺少中文标签：{text}");
}

#[test]
fn thematic_color_normalization_and_legend_cover_all_basis_points() {
    assert_eq!(normalize_bps(f64::NAN), 0);
    assert_eq!(normalize_bps(f64::NEG_INFINITY), 0);
    assert_eq!(normalize_bps(f64::INFINITY), 10000);
    assert_eq!(normalize_bps(-50.), 0);
    assert_eq!(normalize_bps(10001.), 10000);
    for layer in [ThematicLayer::Unrest, ThematicLayer::MarketCapacity] {
        for value in 0..=10000u16 {
            let matching: Vec<_> = legend_for(layer).iter().filter(|r| (r.min_bps..=r.max_bps).contains(&value)).collect();
            assert_eq!(matching.len(), 1);
            let color = color_for(layer, f64::from(value));
            assert_eq!(color, matching[0].rgba);
            assert!(color.iter().all(|v| v.is_finite() && (0. ..=1.).contains(v)));
        }
        for value in [f64::NAN, f64::NEG_INFINITY, f64::INFINITY, -1e20, 1e20] {
            assert!(color_for(layer, value).iter().all(|v| v.is_finite() && (0. ..=1.).contains(v)));
        }
    }
    assert!(NO_DATA_RGBA.iter().all(|v| v.is_finite() && (0. ..=1.).contains(v)));
}

#[test]
fn thematic_weights_preserve_missingness_and_bounded_contributions() {
    assert_eq!(UNREST_WEIGHTS.iter().sum::<u16>(), 10000);
    assert_eq!(MARKET_WEIGHTS.iter().sum::<u16>(), 10000);
    let (missing, score, observed) = components(["甲项", "乙项"], [None, None], [3000, 7000]);
    assert_eq!((score, observed), (None, 0));
    assert!(missing.iter().all(|c| c.value_bps.is_none() && c.contribution_bps == 0));
    let (partial, score, observed) = components(["甲项", "乙项"], [Some(5000), None], [3000, 7000]);
    assert_eq!((score, observed), (Some(5000), 3000));
    assert_eq!(partial[0].contribution_bps, 5000);
    assert_eq!(partial[1].value_bps, None);
    let (bounded, score, observed) = components(["甲项", "乙项"], [Some(u16::MAX), Some(0)], [3000, 7000]);
    assert_eq!((score, observed), (Some(3000), 10000));
    assert_eq!(bounded[0].value_bps, Some(10000));
    for value in ["market:center:london", "London", "伦敦_market", "state:法国", ""] {
        assert_eq!(chinese_name(value, "译名待补"), "译名待补");
    }
    assert_eq!(chinese_name("伦敦", "译名待补"), "伦敦");
}

#[test]
fn thematic_core_market_names_preserve_source_chinese_and_translate_verified_shanghai_aliases() {
    let cities: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"), "/../../data/world_map/cities.json"
    ))).unwrap();
    for (id, expected) in [
        ("london", "伦敦"), ("paris", "巴黎"), ("berlin", "柏林"),
        ("new_york", "纽约"), ("tokyo", "东京"),
    ] {
        let source_name = cities["cities"].as_array().unwrap().iter()
            .find(|row| row["id"].as_str() == Some(id)).unwrap()["name"].as_str().unwrap();
        let actual = aggregate::market_place_name(&format!("place:{id}"), Some(source_name)).unwrap();
        assert_eq!(actual, expected);
        chinese_display(&actual);
    }
    for id in ["place:shanghai", "hub:qing_empire:shanghai"] {
        for source_name in [Some("Shanghai"), None] {
            let actual = aggregate::market_place_name(id, source_name).unwrap();
            assert_eq!(actual, "上海");
            chinese_display(&actual);
        }
    }
    // Similar labels at unrelated identities must not invent a Shanghai binding.
    assert_eq!(aggregate::market_place_name("place:unmapped", Some("Shanghai")).as_deref(),
        Some("中心市场（译名待补）"));
    assert_eq!(aggregate::market_place_name("place:unmapped", None), None);
}

#[test]
fn thematic_full_world_cache_chinese_labels_read_only_and_performance() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("german_empire").unwrap();
    let clock = world.clock().snapshot().total_minutes;
    let cash = world.ledger.cash_conservation();
    let inventories = serde_json::to_value(&world.macro_economy.local).unwrap();
    let administration = Arc::clone(world.administration());
    let mut cache = ThematicOverlayCache::default();
    assert!(cache.update(&world));
    let first = cache.stats();
    let snapshot = cache.snapshot().unwrap();
    // Real registry coverage; this is never a three-row fixture repeated 8,700 times.
    assert!(snapshot.districts.len() >= 8700, "实测政区数不足：{}", snapshot.districts.len());
    assert_eq!(snapshot.districts.len(), first.last_district_count);
    assert_eq!(snapshot.day, 0);
    assert_eq!(snapshot.date_zh, "1900年1月1日");
    assert!(u128::from(first.last_build_micros) < FULL_MAP_BUDGET_MS * 1000,
        "全图专题构建耗时 {} 微秒，基线 {} 毫秒", first.last_build_micros, FULL_MAP_BUDGET_MS);
    for row in &snapshot.districts {
        assert!(row.unrest_bps <= 10000 && row.market_capacity_bps.is_none_or(|v| v <= 10000));
        assert!(row.coverage_bps.is_none_or(|v| v <= 10000) && row.shortage_bps.is_none_or(|v| v <= 10000));
        assert!(row.unrest_rgba.iter().chain(&row.market_rgba).all(|v| v.is_finite() && (0. ..=1.).contains(v)));
        assert_eq!(snapshot.district(row.admin_id).unwrap().name_zh, row.name_zh);
        for text in [&row.name_zh, &row.country_name_zh, &row.main_cause_zh, &row.market_name_zh] { chinese_display(text); }
        for field in row.unrest_components.iter().chain(&row.market_components) {
            chinese_display(field.label_zh);
            assert!(field.value_bps.is_none_or(|v| v <= 10000) && field.contribution_bps <= 10000);
        }
        for layer in [ThematicLayer::Unrest, ThematicLayer::MarketCapacity] {
            for line in snapshot.hover(row.admin_id, layer) { chinese_display(&line); }
        }
        assert!(row.daily_turnover_centimes.is_none(), "开局不得伪造日销售流量");
        assert!(row.market_components.iter().take(2).all(|c| c.value_bps.is_none()));
        if row.market_observed_weight_bps == 0 {
            assert!(row.market_capacity_bps.is_none());
            assert_eq!(row.market_rgba, NO_DATA_RGBA);
        } else {
            assert!(row.market_capacity_bps.is_some(), "真实市场能力不应因位置缺失而丢弃");
            let center = world.administrative_market_book.as_ref().and_then(|book| {
                book.districts.get(&row.admin_id).map(|(id, _)| id.as_str())
                    .or_else(|| book.resource_centers.get(&row.admin_id).map(String::as_str))
            }).or_else(|| world.administration().get(row.admin_id)?.market_id.as_deref());
            let node = center.and_then(|id| id.strip_prefix("market:center:"))
                .and_then(|place| world.transport().routing_node(place));
            if node.is_none() {
                assert_eq!(row.market_components[3].value_bps, None,
                    "缺少可定位运输节点的汇总市场，不能声称铁路港口接入为零");
            }
        }
        assert!(row.enterprise_daily_coverage_bps.is_none(), "开局不得伪造企业日利用率");
        if row.coverage_bps.is_none() && row.market_capacity_bps.is_some() {
            assert!(snapshot.hover(row.admin_id, ThematicLayer::MarketCapacity).iter()
                .any(|line| line.contains("辐射位置资料未覆盖")));
        }
    }
    assert!(snapshot.districts.iter().any(|row| row.coverage_bps.is_none() && row.market_capacity_bps.is_some()),
        "真实汇总市场没有地理定位时仍应保留其能力底色");
    for hub in &snapshot.hubs {
        chinese_display(&hub.name_zh);
        assert!(hub.capacity_bps <= 10000 && hub.shortage_bps <= 10000);
        assert!(hub.coordinates.iter().all(|v| v.is_finite()));
    }
    for layer in [ThematicLayer::Unrest, ThematicLayer::MarketCapacity] {
        for row in snapshot.legend(layer) { chinese_display(row.label_zh); }
    }
    chinese_display(snapshot.no_data_legend().label_zh);
    for note in &snapshot.notes_zh { chinese_display(note); }
    for link in &snapshot.supply_links {
        let hub = &snapshot.hubs[link.hub_index];
        let book = world.administrative_market_book.as_ref().unwrap();
        let bound = book.districts.get(&link.admin_id).map(|(id, _)| id.as_str())
            .or_else(|| book.resource_centers.get(&link.admin_id).map(String::as_str))
            .or_else(|| world.administration().get(link.admin_id)?.market_id.as_deref());
        assert_eq!(bound, Some(hub.market_id.as_str()));
        assert_eq!(link.from, hub.coordinates);
        assert_eq!(Some(link.to), snapshot.district(link.admin_id).unwrap().coordinates);
    }
    assert_eq!(world.clock().snapshot().total_minutes, clock);
    assert_eq!(world.ledger.cash_conservation(), cash);
    assert_eq!(serde_json::to_value(&world.macro_economy.local).unwrap(), inventories);
    assert!(Arc::ptr_eq(world.administration(), &administration));
    for _ in 0..3600 { assert!(!cache.update(&world)); }
    assert_eq!(cache.stats().builds, 1);
    assert_eq!(cache.stats().hits, 3600);
    assert!(cache.stats().hit_rate() > 0.999);
    let warm_hit_rate = cache.stats().hit_rate();
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(cache.update(&world));
    assert_eq!(cache.snapshot().unwrap().day, 1);
    assert_eq!(cache.stats().builds, 2);
    assert!(!cache.update(&world));
    cache.invalidate();
    assert!(cache.update(&world));
    assert_eq!(cache.stats().builds, 3);
    assert!(!cache.update(&world));
    println!("专题全图性能：政区 {}；首建 {} 微秒；基线 {} 毫秒；连续三千六百帧命中率 {:.6}",
        first.last_district_count, first.last_build_micros, FULL_MAP_BUDGET_MS, warm_hit_rate);
}

#[test]
fn thematic_active_crisis_has_independent_warning_and_resolved_crisis_clears() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("german_empire").unwrap();
    let district = *world.district_resources.districts.keys().next().unwrap();
    let mut cache = ThematicOverlayCache::default();
    cache.update(&world);
    let baseline = cache.snapshot().unwrap().district(district).unwrap().unrest_bps;
    // This narrowly scoped unit fixture verifies warning publication/recovery.
    // The independent 180-day acceptance exporter uses native triggers, never injected logs.
    world.dynamic_crises.log.push(Occurrence {
        id: 1000000, opened_day: 0, resolved_day: None, choice: None,
        response_government: None,
        signal: Signal {
            kind: CrisisKind::Famine, scope: Scope::District(district), government: String::new(),
            center: None, leader: None,
            indicators: Indicators { stock_days: 0.5, price_bp: 19000, nutrition_bp: 5000, ..Indicators::default() },
            stressed: true, recovered: false,
        },
    });
    cache.invalidate();
    assert!(cache.update(&world));
    let row = cache.snapshot().unwrap().district(district).unwrap();
    assert_eq!(row.active_crises.len(), 1);
    assert_eq!(row.active_crises[0].name_zh, "饥荒");
    assert!(row.active_crises[0].cause_zh.contains("触发时"));
    assert!(row.unrest_bps > baseline);
    for line in cache.snapshot().unwrap().hover(district, ThematicLayer::Unrest) { chinese_display(&line); }
    world.dynamic_crises.log.last_mut().unwrap().resolved_day = Some(0);
    cache.invalidate();
    assert!(cache.update(&world));
    let row = cache.snapshot().unwrap().district(district).unwrap();
    assert!(row.active_crises.is_empty());
    assert_eq!(row.unrest_bps, baseline);
}
