use super::*;

#[test]
fn physical_ore_oil_and_processing_across_three_continents() {
    use crate::formal_macro::resources::{Catchment, ResourceDay};
    let bootstrap = three_continent_bootstrap();
    let world = bootstrap.create("german_empire").unwrap();
    let oil = world
        .macro_economy
        .commodity_index("crude_petroleum")
        .unwrap();
    let iron = world.macro_economy.commodity_index("iron_ore").unwrap();
    let geography = &bootstrap.district_resources.districts;
    let day = |id, hours| {
        ResourceDay::new(
            world.clock().current_day(),
            &Arc::new(Catchment::from(vec![Arc::clone(
                &geography[&crate::administrative::AdminId::from_pixel(id).unwrap()],
            )])),
            hours as u64,
            1.,
            &BTreeMap::new(),
            |_| true,
        )
    };
    // Brandenburg, Tokyo, Rhode Island. New York now has both Mineville
    // magnetite and Allegany oil in the historical resource register.
    for district in [573, 9544, 9676] {
        let mut shifts = day(district, 1_000_000.);
        assert_eq!(shifts.extract(oil, 10., 1., None), 0.);
        assert_eq!(shifts.extract(iron, 10., 1., None), 0.);
    }
    for (district, good) in [(2463, iron), (9675, oil), (956, oil)] {
        let mut idle = day(district, 0.);
        assert_eq!(idle.extract(good, 10., 2., None), 0.);
        let mut staffed = day(district, 10.);
        assert_eq!(staffed.extract(good, 10., 2., None), 5.);
        assert_eq!(staffed.extract(good, 10., 2., None), 0.);
    }
    let mut daye = day(2463, 1_000_000.);
    assert_eq!(daye.extract(iron, 1_000_000., 1., None), 30_000.);
    assert_eq!(daye.extract(iron, 1., 1., None), 0.);
    // Commission native processors at three centers with empty input shelves. Give each
    // workshop its other inputs and exhaust its 28-batch opening material reserve.
    for (destination, deposit, firm, recipe, raw, product) in [
        (
            BERLIN,
            9675,
            "firm:bradford_oil_producers",
            "oil_refinery",
            "crude_petroleum",
            "kerosene",
        ),
        (
            TOKYO,
            9675,
            "firm:bradford_oil_producers",
            "oil_refinery",
            "crude_petroleum",
            "kerosene",
        ),
        (
            NEW_YORK,
            2463,
            "firm:daye_iron_mine",
            "blast_furnace",
            "iron_ore",
            "pig_iron",
        ),
    ] {
        let mut world = bootstrap.create("german_empire").unwrap();
        world
            .advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
            .unwrap();
        let (mine, batches) = world
            .industrial_plants()
            .find(|(p, _)| p.firm() == firm)
            .unwrap();
        assert!(
            batches > 0 && world.ledger.default_account(firm).unwrap().cash > 0,
            "{firm}"
        );
        let origin = mine.polity.clone();
        let source = world.administrative_market_book().unwrap().resource_centers
            [&crate::administrative::AdminId::from_pixel(deposit).unwrap()]
            .clone();
        let from = source
            .strip_prefix("market:center:")
            .or_else(|| world.transport.network().area_node(&origin))
            .unwrap()
            .to_owned();
        let to = world.market_unit_at(destination).unwrap().to_owned();
        let center = world.stock_center(&to, destination);
        let mut plant = world
            .industrial_plants()
            .find(|(p, _)| p.recipe == recipe)
            .unwrap()
            .0
            .clone();
        plant.polity = to.clone();
        let units = plant.inputs[raw] / 1000;
        let stock = world.macro_economy.local[&source].goods[raw];
        assert!(
            stock.produced >= units as f64 && stock.inventory >= units as f64,
            "{source} {raw}: {stock:?}"
        );
        let node = world.macro_economy.local.get_mut(&center).unwrap();
        for (id, milli) in &plant.inputs {
            let row = node.goods.get_mut(id).unwrap();
            row.inventory = if id == raw { 0. } else { *milli as f64 / 1000. };
            row.set_price(85.);
        }
        // Isolate the arriving feedstock. The refinery also makes
        // chemicals: a full co-product shelf blocks the entire joint run.
        for id in plant.outputs.keys() {
            node.goods.get_mut(id).unwrap().inventory = 0.;
        }
        node.goods.get_mut(product).unwrap().set_price(1000.);
        node.set_test_factory_order(product, plant.outputs[product] as f64 / 1000.);
        let process = |w: &mut InitialWorld, minute| {
            w.macro_economy
                .process_industrial_materials(
                    &plant,
                    &center,
                    28,
                    1,
                    plant.workers_per_batch,
                    &mut w.ledger,
                    minute,
                )
                .unwrap()
        };
        let now = world.clock.snapshot().total_minutes;
        assert_eq!(process(&mut world, now), 0);
        let before = world.macro_economy.local[&source].goods[raw].inventory;
        let mut arrival = now;
        for _ in 0..units {
            let plan = world
                .transport
                .quote_service(&from, destination, ModeSet::ALL, 1, now, Traffic::Trade)
                .unwrap();
            arrival = arrival.max(plan.arrival_minute());
            world
                .macro_economy
                .book_trade(
                    &origin,
                    &to,
                    raw,
                    1.,
                    85,
                    plan,
                    Some([from.clone(), destination.into()]),
                    Some([source.clone(), center.clone()]),
                    &mut world.transport,
                    &mut world.ledger,
                    world.clock.current_hour(),
                )
                .unwrap();
        }
        assert!(
            (world.macro_economy.local[&source].goods[raw].inventory - (before - units as f64))
                .abs()
                < 1e-8
        );
        assert_eq!(world.macro_economy.local[&center].goods[raw].inventory, 0.);
        world.transport.advance(arrival);
        world
            .macro_economy
            .settle_transport(&mut world.transport, &mut world.ledger, arrival)
            .unwrap();
        assert_eq!(
            world.macro_economy.local[&center].goods[raw].inventory,
            units as f64
        );
        // Even a funded buyer cannot commission a loss after an input price
        // spike. The paid shipment remains on the shelf.
        let market = &mut world.macro_economy;
        market.local.get_mut(&center).unwrap().goods.get_mut(raw).unwrap().set_price(50_000.);
        let firm_cash = world.ledger.default_account(&plant.firm()).unwrap().cash;
        assert_eq!(process(&mut world, arrival), 0);
        assert_eq!(world.ledger.default_account(&plant.firm()).unwrap().cash, firm_cash);
        assert_eq!(world.macro_economy.local[&center].goods[raw].inventory, units as f64);

        // Reprice the spot input, then use the booked landed costs and local
        // wages to isolate the producer's cash constraint on a profitable order.
        let market = &mut world.macro_economy;
        market.local.get_mut(&center).unwrap().goods.get_mut(raw).unwrap().set_price(85.);
        let inputs = plant.inputs.iter().map(|(good, milli)| {
            market.industrial_input_price(&center, good) * *milli as f64 / 1000.
        }).sum::<f64>();
        let output_units = plant.outputs[product] as f64 / 1000.;
        // Price the whole lot, including coproducts. Piece wages can
        // change with the output quote, so re-evaluate them after repricing.
        let other = plant.outputs.iter().filter(|(id, _)| id.as_str() != product)
            .map(|(id, qty)| market.local[&center].goods[id].unit_price() * *qty as f64 / 1000.)
            .sum::<f64>();
        for _ in 0..32 {
            let costs = inputs + market.industrial_wage_bill(&plant, &center, plant.workers_per_batch, 10_000);
            let stock = market.local.get_mut(&center).unwrap().goods.get_mut(product).unwrap();
            let previous = stock.unit_price();
            stock.set_price((costs + 100. - other) / output_units);
            if stock.unit_price() == previous { break; }
        }
        let node = market.local.get_mut(&center).unwrap();
        node.set_test_factory_order(product, output_units);
        let producer_cash = std::mem::replace(&mut node.producer_cash, 0.);
        assert_eq!(process(&mut world, arrival), 0);
        let node = world.macro_economy.local.get_mut(&center).unwrap();
        assert_eq!(node.goods[raw].inventory, units as f64);
        node.producer_cash = producer_cash;
        assert_eq!(process(&mut world, arrival), 1, "{recipe} at {destination}");
        assert!(world.ledger.default_account(&plant.firm()).unwrap().cash > firm_cash);
        assert_eq!(world.macro_economy.local[&center].goods[raw].inventory, 0.);
    }
}

#[test]
fn class_income_bid_price_and_native_legacy() {
    let bootstrap = three_continent_bootstrap();
    let opening = bootstrap.create("german_empire").unwrap();
    let mut old_opening = opening.snapshot();
    // An older slot can lack a newly registered extractor's empty account.
    // Keep any accounts already used by opening payments.
    let new_accounts: BTreeSet<_> = opening
        .industrial_plants()
        .filter(|(p, _)| p.inputs.is_empty()
            && opening.ledger.default_account(&p.firm()).is_some_and(|a| a.cash == 0)
            && opening.ledger.personal_receipts(&p.firm()).next().is_none())
        .map(|(p, _)| p.account())
        .collect();
    assert!(!new_accounts.is_empty());
    entry(&mut old_opening["ledger"], "accounts")[1]
        .as_array_mut()
        .unwrap()
        .retain_mut(|row| !new_accounts.contains(entry(row, "account_id").as_str().unwrap()));
    let mut rich = bootstrap
        .restore_native(serde_json::from_value(old_opening).unwrap())
        .unwrap();
    assert!(
        rich.snapshot() == opening.snapshot(),
        "legacy industry accounts were not restored at opening balances"
    );
    let mut poor = bootstrap.create("german_empire").unwrap();
    let centers =
        [BERLIN, TOKYO, NEW_YORK].map(|p| rich.stock_center(rich.market_unit_at(p).unwrap(), p));
    // Live checkout reads the five ledger wallets. Changing only the local
    // cash mirror leaves both fixtures with identical purchasing power.
    let set_savings = |w: &mut InitialWorld, id: &str, per_person: f64| {
        let node = w.macro_economy.local.get_mut(id).unwrap();
        let minute = w.clock.snapshot().total_minutes;
        let wallets = w.ledger.household_wallets(id, minute).unwrap();
        let target = (per_person * node.residents_served).round() as i64;
        let mut total = 0;
        for (c, wallet) in wallets.iter().enumerate() {
            let account = format!("account:cohort:producers:{id}:{c}");
            let voucher = format!("test:savings:{id}:{c}:{minute}");
            let amount = (target as f64 * wallet.cash as f64 / node.household_cash.max(1.)).round() as i64;
            if amount > wallet.cash {
                w.ledger.issue_currency(&voucher, &account, amount - wallet.cash, minute).unwrap();
            } else if amount < wallet.cash {
                w.ledger.retire_currency(&voucher, &account, wallet.cash - amount, minute).unwrap();
            }
            node.class_accounts.as_mut().unwrap()[c].cash = amount as f64;
            total += amount;
        }
        node.household_cash = total as f64;
    };
    for (w, wealth) in [(&mut rich, 100.), (&mut poor, 0.)] {
        for id in &centers {
            set_savings(w, id, wealth);
            let node = w.macro_economy.local.get_mut(id).unwrap();
            node.producer_cash = node.residents_served * 10.;
            // Identical physical survival stocks. Only the producer receipts and family savings differ.
            for good in [
                "salt",
                "flour",
                "wheat",
                "rice",
                "rye",
                "maize",
                "potatoes",
                "pulses",
                "vegetable_oil",
                "clothing",
                "coal",
                "timber",
            ] {
                node.goods.get_mut(good).unwrap().inventory += node.residents_served * 0.002;
            }
            node.goods.get_mut("bread").unwrap().inventory = 0.;
            node.goods.get_mut("silk_goods").unwrap().inventory = node.residents_served * 0.000001;
            node.sales = wealth * node.residents_served;
        }
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
            .unwrap();
    }
    for id in &centers {
        let high = &rich.macro_economy.local[id];
        let low = &poor.macro_economy.local[id];
        let silk = high.goods["silk_goods"];
        assert!(
            silk.demanded > low.goods["silk_goods"].demanded && silk.consumed > 0.,
            "{id} silk {silk:?}"
        );
        assert!(silk.price_centimes > low.goods["silk_goods"].price_centimes);
        assert!(
            high.income > low.income
                && high
                    .class_accounts
                    .unwrap()
                    .iter()
                    .filter(|a| a.income > 0.)
                    .count()
                    >= 2,
            "{id}: high {} low {}, class incomes {:?}",
            high.income,
            low.income,
            high.class_accounts.unwrap().map(|a| a.income)
        );
    }
    let snapshot = rich.snapshot();
    let mut restored = bootstrap
        .restore_native(serde_json::from_value(snapshot.clone()).unwrap())
        .unwrap();
    assert_eq!(
        serde_json::to_value(&restored.macro_economy.local).unwrap(),
        serde_json::to_value(&rich.macro_economy.local).unwrap()
    );
    // Next shift: remove finished silk and the raw-silk buffer in both economies.
    // Previous funded retail orders must reach the locally quoted input market.
    let low_bid = centers
        .each_ref()
        .map(|id| poor.macro_economy.local[id].goods["silk_goods"].demanded);
    for w in [&mut restored, &mut poor] {
        for id in &centers {
            let node = w.macro_economy.local.get_mut(id).unwrap();
            for good in ["raw_silk", "silk_goods"] {
                node.goods.get_mut(good).unwrap().inventory = 0.;
            }
        }
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
            .unwrap();
    }
    for id in &centers {
        let high = &restored.macro_economy.local[id];
        let low = &poor.macro_economy.local[id];
        let high_order = high.input_orders.get("raw_silk").copied().unwrap_or(0.);
        let low_order = low.input_orders.get("raw_silk").copied().unwrap_or(0.);
        assert!(
            high_order > low_order,
            "{id} upstream {high_order} vs {low_order}"
        );
        // The transmitted order enters the stock market's funded requirements.
        // Absolute quotes also respond to filled volume and landed costs.
        assert!(high.funded_daily_orders("raw_silk") > low.funded_daily_orders("raw_silk"));
    }
    let mut old = snapshot;
    for n in old["local_markets"].as_object_mut().unwrap().values_mut() {
        n.as_object_mut().unwrap().remove("class_accounts");
    }
    let mut legacy = bootstrap
        .restore_native(serde_json::from_value(old).unwrap())
        .unwrap();
    for id in &centers {
        assert_eq!(
            legacy.macro_economy.local[id].household_cash,
            rich.macro_economy.local[id].household_cash
        );
    }
    legacy
        .advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
    for id in &centers {
        assert!(legacy.macro_economy.local[id].class_accounts.is_some());
    }
    for id in &centers {
        set_savings(&mut rich, id, 0.);
        let n = rich.macro_economy.local.get_mut(id).unwrap();
        n.sales = 0.;
        n.household_cash = 0.;
        n.producer_cash = 0.;
        n.class_accounts = None;
    }
    rich.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
    for (id, before) in centers.iter().zip(low_bid) {
        assert!(rich.macro_economy.local[id].goods["silk_goods"].demanded <= before);
    }
}

#[test]
fn wave3_resource_bindings_and_old_class_accounts_round_trip() {
    let bootstrap = three_continent_bootstrap();
    let mut world = bootstrap.create("german_empire").unwrap();
    let book = world.administrative_market_book().unwrap();
    for site in &crate::resource_geography::endowments::calibration().minerals {
        let id = crate::administrative::AdminId::from_pixel(site.admin_id).unwrap();
        if let Some(unit) = world.sources.polity_population_bindings().get(&site.market_polity) {
            let center = book.resource_centers.get(&id).expect("registered economy receives its resource slot");
            assert_eq!(&world.macro_economy.local[center].unit,unit);
        } else {
            // Existing colony geography without a statistical market must stay
            // dormant, never be assigned to an unrelated metropolitan population.
            assert!(!book.resource_centers.contains_key(&id));
        }
    }
    let oman = world.sources.polity_population_bindings().get("sultanate_of_muscat_oman").unwrap();
    let id = crate::administrative::AdminId::from_pixel(6686).unwrap();
    let center = &book.resource_centers[&id];
    assert_eq!(&world.macro_economy.local[center].unit,oman);
    let opening = world.snapshot();
    let restored = bootstrap.restore_native(serde_json::from_value(opening.clone()).unwrap()).unwrap();
    assert_eq!(restored.snapshot(),opening);
    world.advance_migrated_domains(MINUTES_PER_DAY,&BTreeMap::new()).unwrap();
    assert!(world.macro_economy.household_demand_scales(Some("german_empire")).is_some());
    let mut old = world.snapshot();
    for node in old["local_markets"].as_object_mut().unwrap().values_mut() {
        if let Some(accounts) = node["class_accounts"].as_array_mut() {
            for account in accounts {account.as_object_mut().unwrap().remove("basic_cost_centimes");}
        }
    }
    let mut old_world = bootstrap.restore_native(serde_json::from_value(old).unwrap()).unwrap();
    assert!(old_world.macro_economy.household_demand_scales(Some("german_empire")).is_none());
    for current in [&mut world,&mut old_world] {
        current.advance_migrated_domains(MINUTES_PER_DAY,&BTreeMap::new()).unwrap();
    }
    assert_eq!(world.snapshot(),old_world.snapshot());
}

#[test]
fn household_wealth_report_preserves_regional_staples_and_service_identity() {
    let mut world = three_continent_bootstrap().create("german_empire").unwrap();
    world.advance_migrated_domains(MINUTES_PER_DAY,&BTreeMap::new()).unwrap();
    let mut survival = Vec::new();
    for rich in [false,true] {
        for node in world.macro_economy.local.values_mut() {
            if let Some(accounts) = &mut node.class_accounts {
                for account in accounts {
                    account.cash = if rich {100_000.} else {0.};
                    account.income = if rich {500.} else {0.};
                    account.spending = 0.;
                    account.basic_cost_centimes = Some(100);
                }
            }
        }
        let mut rice = Vec::new();
        for scope in ["empire_of_japan","united_states_1900"] {
            let report = world.inspect_population_brief(scope).unwrap();
            let needs = world.population_household_needs(&report).unwrap();
            assert!(needs.basis.contains("income and savings"));
            let get = |id| needs.needs.iter().find(|r| r.id == id).unwrap();
            rice.push(get("rice").quantity / needs.residents as f64);
            for id in ["household_furnishings","cultural_visits"] {
                assert_eq!(get(id).commodity_id,None);
                assert_eq!(get(id).quantity > 0.,rich);
            }
            assert_eq!(get("fine_clothing").quantity > 0.,rich);
            survival.push(get("rice").quantity);
        }
        assert!(rice[0] > 8. * rice[1]);
    }
    assert_eq!(&survival[..2],&survival[2..]);
}

#[test]
fn household_aggregate_uses_its_country_means_instead_of_world_wealth() {
    let mut world = three_continent_bootstrap().create("german_empire").unwrap();
    world.advance_migrated_domains(MINUTES_PER_DAY,&BTreeMap::new()).unwrap();
    let scope = "ar_census_represented_opening";
    let parent = world.inspect_population_brief(scope).unwrap().parent_id.unwrap().to_owned();
    assert!(world.population().parent_unit(scope).is_none());
    for country_rich in [false,true] {
        for node in world.macro_economy.local.values_mut() {
            let rich = (node.unit == parent) == country_rich;
            if let Some(accounts) = &mut node.class_accounts {
                for account in accounts {
                    account.cash = if rich {100_000.} else {0.};
                    account.income = if rich {500.} else {0.};
                    account.spending = 0.;
                    account.basic_cost_centimes = Some(100);
                }
            }
        }
        let report = world.inspect_population_brief(scope).unwrap();
        let needs = world.population_household_needs(&report).unwrap();
        assert!(needs.basis.contains("income and savings"));
        let affluent = needs.needs.iter().find(|n| n.id == "fine_clothing").unwrap();
        assert_eq!(affluent.quantity > 0.,country_rich);
    }
}
