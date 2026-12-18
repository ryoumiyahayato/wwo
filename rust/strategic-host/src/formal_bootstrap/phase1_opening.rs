//! Test-only, read-only snapshot for the Build 489 opening reconciliation.
use super::InitialWorld;
use serde_json::json;

pub(crate) fn capture(game: &InitialWorld) {
    let book = game.administrative_market_book().expect("registered catchments");
    let economy = &game.macro_economy;
    let ledger = &game.ledger;
    let mut rows = vec![];
    let now = game.clock.snapshot().total_minutes;
    let debug = game.market_debug_snapshot(None).expect("opening money totals");
    let room = ledger.producer_budgets(now);
    let mut catchments = std::collections::BTreeMap::new();
    for (id,node) in &economy.local {
        let prior = node.class_accounts.unwrap_or_default().iter()
            .map(|a| a.unpaid_income.unwrap_or(a.income).ceil() as i64).sum::<i64>();
        let budget = room.get(id).copied().unwrap_or_default();
        catchments.insert(id, json!({"unit":node.unit,"producer_cash":node.producer_cash,
           "receipts_due":node.receipts_due,"clearing":budget,"prior":prior,
           "clearing_free":(budget-prior).max(0)}));
    }
    let mut markets = std::collections::BTreeMap::new();
    for (unit,market) in economy.markets() {
        markets.insert(unit, json!({"market":market.id,"market_cash":ledger.market_cash(&market.id),
            "convertible":market.convertible(),"import_budget":market.import_budget(),
            "staples":economy.any_staple_budget(unit,ledger),"trade_budget":economy.trade_budget(unit,ledger)}));
    }
    for (base, completed) in game.industrial_plants() {
        let firm = base.firm();
        let org = base.organization();
        let credit = &game.finance.private_credit;
        let site = credit.sites.get(&org);
        let operator = credit.active_operator(site.map_or(org.as_str(), |s| &s.operator));
        let company = operator.and_then(|key| game.organization_directory.rows.get(key));
        let operating_firm = company.and_then(|o| o.firm.as_deref()).unwrap_or(&firm);
        let sponsor = game.enterprises.construction.sponsor(&org);
        let plant = base.shift_stock(game.enterprises.material_stock(&firm), site);
        let payer = if site.is_some() {
            company.and_then(|o| o.account.clone()).unwrap_or_else(|| plant.account())
        } else { plant.account() };
        let domestic = &economy.markets()[&plant.polity].id;
        let center = book.plant_market(&plant, domestic).unwrap_or(domestic);
        let local = economy.local.get(center);
        let wages = economy.industrial_wage_bill(&plant, center, plant.workers_per_batch, 10_000);
        let mut goods = vec![];
        for (g, &q) in &plant.inputs {
            let stock = local.and_then(|l| l.goods.get(g));
            let producible = economy.commodity_index(g)
                .and_then(|i| book.nodes.get(center).map(|n| n.resources.produces(i)));
            let cost = ledger.payment(&format!("market_material:{firm}:{g}")).map(|p| p.amount);
            goods.push(json!({"good":g,"milli_per_batch":q,"stock_milli":plant.remaining_material_milli(g),
               "stock_base":base.remaining_material_milli(g),
               "prepaid":site.and_then(|s|s.prepaid_materials_milli.get(g)),
               "disposed":site.and_then(|s|s.disposed_materials_milli.get(g)),
               "subscription_purchase":cost,"input_price":stock.map(|s| s.input_price()),
               "spot_price":stock.map(|s| s.unit_price()),"shelf":stock.map(|s| s.inventory),
               "local_resource":producible,"target_days":economy.target_stock_days(g),
               "tonnes_per_unit":economy.freight_terms(g).map(|(m,_,_)| m.tonnes(1.))}));
        }
        let products = plant.outputs.iter().map(|(g,&q)| {
            json!({"good":g,"milli_per_batch":q,"target_days":economy.target_stock_days(g),
                "spot_price":local.and_then(|l| l.goods.get(g)).map(|s| s.unit_price())})
        }).collect::<Vec<_>>();
        let subscription = ledger.payment(&format!("market_subscription:{firm}")).map(|p| p.amount);
        let owner_balance = ledger.default_account(operating_firm);
        let compiled = json!({
            "site":plant.site(),"firm":firm,"organization":org,"operator":operator,"owner":operating_firm,
            "account":payer, "balance":owner_balance,"wages_unpaid":game.wages.unpaid_for(&payer),
            "operator_kind":company.map(|o| o.kind),"operator_name":company.map(|o| &o.name),
            "sponsor":sponsor,"sponsor_kind":sponsor.and_then(|id|game.organization(id)).map(|s|s.kind),
            "finance_status":site.map(|s|s.status),"equity":game.enterprises.equity.get(&org),"subscription":subscription
        });
        let definition = json!({
            "label":plant.name, "location":plant.site_name, "source":plant.source,
            "polity":plant.polity, "district":plant.district, "district_id":plant.district_id.index(),
            "labor":plant.labor_pool, "center":center, "aggregate":domestic,
            "market_opening":plant.is_market_opening(), "pm":plant.method.as_ref().map(|m| &m.id)
        });
        let capacity = json!({
            "recipe":plant.recipe,"daily_capacity":plant.daily_capacity,
            "shifts":plant.shifts_per_line(),"capacity":plant.shift_capacity(),"crew":plant.workers_per_batch,
            "hours":plant.shift_hours(),"wages_per_batch":wages,"inputs":goods,"outputs":products,
            "completed":completed
        });
        rows.push(json!({"book":compiled,"site":definition,"capacity":capacity}));
    }
    let totals = json!({"base_money":ledger.base_money(),
       "account_cash":ledger.cash_accounts().map(|(_,_,v)|v).sum::<i64>(),
       "minute":game.clock.snapshot().total_minutes,"units":economy.markets().len(),
       "centers":economy.local.len(),"plant_count":rows.len(), "shipments":economy.shipments().len()});
    let dest = std::fs::File::create(r"D:\programs\WWO\489-shadow-results\opening.json").unwrap();
    serde_json::to_writer(std::io::BufWriter::new(dest), &json!({"totals":totals,"rows":rows,
        "catchments":catchments,"markets":markets,"cash":debug.cash,"banking":debug.credit,
        "loans":game.finance.private_credit.loans().filter(|l|!l.closed).collect::<Vec<_>>(),
        "vouchers":ledger.monetary_vouchers()})).unwrap();
}
