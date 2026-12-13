use super::super::{FundPayment, OrganizationRole};
use super::*;
use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY};
use EmployerResponse::*;
use ReturnReason::*;
use UnionPhase::*;

const SHOP: &str = "organization:opening_paris_workshop";
const UNION: &str = "organization:union_shift";
const BASKET: LivingBasket = LivingBasket { food: 8, fuel: 2, clothing: 2 };

fn terms() -> LaborConditions<'static> {
    LaborConditions {
        basket: BASKET,
        law: UnionLaw::Legal,
        strike_margin_bp: 2000,
        delivered_input: 5,
        sale: 20,
        orders: 5,
        kits: 5,
        buyer: "firm:opening_paris_bakery",
    }
}

fn petition(world: &InitialWorld) -> UnionPetition {
    UnionPetition {
        enterprise: SHOP.into(),
        workers: 1,
        daily_wage: 6,
        signers: BTreeSet::from([world.player.clone()]),
    }
}

fn talks(bootstrap: &WorldBootstrap, dues: i64) -> InitialWorld {
    let mut world = bootstrap.create("country_fra").unwrap();
    world.apply_for_work("job:opening_paris_workshop").unwrap();
    let person = world.player.clone();
    let before = world.ledger.cash_conservation();
    let money = world.balance().unwrap().cash;
    let id = world.register_labor_union("shift", petition(&world), BASKET).unwrap();
    assert_eq!(id, UNION);
    assert_eq!(world.organization(UNION).unwrap().kind, OrganizationKind::LaborUnion);
    assert_eq!(world.player_organization_role(UNION), Some(OrganizationRole::Member));
    assert_eq!(world.organization_fund(UNION).unwrap().cash, 0);
    world.post_organization_payment("dues", UNION, &person, dues, FundPayment::Dues).unwrap();
    assert_eq!(world.balance().unwrap().cash, money - dues);
    assert_eq!(world.organization_fund(UNION).unwrap().cash, dues);
    assert_eq!(world.ledger.cash_conservation(), before);
    for phase in [Legal, Bargaining] {
        world.settle_union_shift(UNION, terms(), Refuse).unwrap();
        assert_eq!(world.labor_union(UNION).unwrap().phase, phase);
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    }
    world
}

#[test]
fn formation_requires_real_workers_a_shortfall_and_individual_dues() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("country_fra").unwrap();
    let old = world.ledger.snapshot();
    assert!(world.register_labor_union("shift", petition(&world), BASKET).is_err());
    world.apply_for_work("job:opening_paris_workshop").unwrap();
    for food in [2, -1, i64::MAX] {
        assert!(world.register_labor_union("shift", petition(&world), LivingBasket { food, ..BASKET }).is_err());
    }
    assert!(world.register_labor_union("shift", UnionPetition { workers: 0, ..petition(&world) }, BASKET).is_err());
    assert!(world.ledger.snapshot() == old);
    world.register_labor_union("shift", petition(&world), BASKET).unwrap();
    assert!(world.register_labor_union("duplicate", petition(&world), BASKET).is_err());
    let manager = world.organization(SHOP).unwrap().principal().unwrap().to_owned();
    assert!(world.post_organization_payment("invalid", UNION, &manager, 1, FundPayment::Dues).is_err());
    assert_eq!(world.organization_fund(UNION).unwrap().cash, 0);
    assert_eq!(world.industrial_plants().count(), 398);
}

#[test]
fn strike_relief_survives_restore_and_only_a_funded_offer_reopens_the_shift() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = talks(&bootstrap, 36);
    let manager = world.organization(SHOP).unwrap().principal().unwrap().to_owned();
    let offer = |daily_wage| Offer { representative: &manager, daily_wage };
    let before = world.ledger.cash_conservation();
    let cash = world.balance().unwrap().cash;
    let shift = world.settle_union_shift(UNION, terms(), offer(11)).unwrap();
    assert_eq!((shift.striking, shift.present(), shift.batch_limit(1), shift.relief), (1, 0, Some(0), 12));
    assert!(world.on_union_strike(&world.player));
    assert_eq!(world.union_shift(SHOP), Some(shift));
    assert_eq!(world.balance().unwrap().cash, cash + 12);
    assert_eq!(world.organization_fund(UNION).unwrap().cash, 24);
    assert!(world.settle_union_shift(UNION, terms(), Refuse).is_err());
    assert_eq!(world.ledger.cash_conservation(), before);
    let mut saved = world.snapshot();
    let mut world = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert!(world.snapshot() == saved);
    saved["organization_members"]["labor_unions"][UNION]["last_shift"]["relief"] = 13.into();
    assert!(bootstrap.restore_native(serde_json::from_value(saved).unwrap()).is_err());

    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(!world.on_union_strike(&world.player));
    assert_eq!(world.settle_union_shift(UNION, terms(), offer(15)).unwrap().striking, 1);
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let shift = world.settle_union_shift(UNION, terms(), offer(12)).unwrap();
    assert_eq!((shift.daily_wage, shift.working, shift.relief), (12, 1, 0));
    assert_eq!(world.labor_union(UNION).unwrap().phase, Return(Agreement));
    assert_eq!(world.organization_fund(UNION).unwrap().cash, 12);
}

#[test]
fn exhaustion_returns_residual_cash_once_without_erasing_employment() {
    let bootstrap = WorldBootstrap::load().unwrap();
    for dues in [11, 12, 15] {
        let mut world = talks(&bootstrap, dues);
        if dues >= 12 {
            assert_eq!(world.settle_union_shift(UNION, terms(), Refuse).unwrap().relief, 12);
            world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        }
        let before = world.ledger.cash_conservation();
        let person = world.player.clone();
        let cash = world.balance().unwrap().cash;
        let shift = world.settle_union_shift(UNION, terms(), Refuse).unwrap();
        assert_eq!((shift.refunded, shift.working, shift.relief), (dues % 12, 1, 0));
        assert_eq!(world.labor_union(UNION).unwrap().phase, Return(Exhaustion));
        assert!(world.organization_members(UNION).is_empty());
        assert!(world.employment().is_some());
        assert_eq!(world.organization_fund(UNION).unwrap().cash, 0);
        assert_eq!(world.balance().unwrap().cash, cash + dues % 12);
        assert!(world.post_organization_payment("again", UNION, &person, 1, FundPayment::Dues).is_err());
        assert!(world.settle_union_shift(UNION, terms(), Refuse).is_err());
        assert_eq!(world.ledger.cash_conservation(), before);
    }
}

#[test]
fn no_orders_materials_margin_or_funded_buyer_never_count_as_a_strike() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = talks(&bootstrap, 24);
    let before = world.ledger.snapshot();
    for conditions in [
        LaborConditions { orders: 0, ..terms() },
        LaborConditions { kits: 0, ..terms() },
        LaborConditions { delivered_input: 12, ..terms() },
        LaborConditions { buyer: "person:opening_london_merchant_manager", ..terms() },
        LaborConditions { basket: LivingBasket { food: 2, ..BASKET }, ..terms() },
    ] {
        let shift = world.settle_union_shift(UNION, conditions, Refuse).unwrap();
        assert_eq!((shift.striking, shift.relief), (0, 0));
        assert_eq!(world.labor_union(UNION).unwrap().phase, Return(StandDown));
        for _ in 0..2 {
            world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
            world.settle_union_shift(UNION, terms(), Refuse).unwrap();
        }
        world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    }
    assert!(world.ledger.snapshot() == before);
    let shift =
        world.settle_union_shift(UNION, LaborConditions { law: UnionLaw::Suppressed, ..terms() }, Refuse).unwrap();
    assert_eq!(shift.refunded, 24);
    assert_eq!(world.labor_union(UNION).unwrap().phase, Return(Suppression));
}

#[test]
fn invalid_terms_and_replayed_relief_cannot_change_the_strike_or_wallets() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = talks(&bootstrap, 24);
    let conflict = format!("union_shift:{UNION}:{}:{}", world.clock.current_day(), world.player);
    let payer = world.balance().unwrap().account_id.to_owned();
    let to = world.enterprise_account(SHOP).unwrap();
    world
        .ledger
        .transfer(&conflict, &payer, &to, 1, world.clock.snapshot().total_minutes, "service_fee", SHOP)
        .unwrap();
    let prior = world.ledger.snapshot();
    assert!(world.settle_union_shift(UNION, terms(), Offer { representative: "stranger", daily_wage: 12 }).is_err());
    assert!(world.settle_union_shift(UNION, LaborConditions { strike_margin_bp: 10_001, ..terms() }, Refuse).is_err());
    assert!(world.settle_union_shift(UNION, terms(), Refuse).is_err());
    assert_eq!(world.labor_union(UNION).unwrap().phase, Bargaining);
    assert!(world.ledger.snapshot() == prior);
}

#[test]
fn industrial_petitions_use_staffed_local_pools_across_three_continents() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("empire_of_japan").unwrap();
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let mut petitions = BTreeMap::new();
    for (plant, _) in world.industrial_plants() {
        if plant.polity == "country_fra"
            || world.enterprises.stopped.contains(&plant.firm())
            || !world.enterprises.industry_staffed_positions.contains_key(&plant.firm())
            || world.ledger.default_account(&plant.firm()).unwrap().available < 11
        {
            continue;
        }
        let Some(civic) = world.organization_directory.civic.values().find(|c| c.polity == plant.polity) else {
            continue;
        };
        let signers = world
            .named_people()
            .filter(|&p| {
                world.population.pool_in_scope(world.population.unit_for_person(p).unwrap(), &plant.labor_pool)
                    && !world.work.has_contract(p)
                    && world.eligible_for_civil_work(p)
                    && world.person_age_years(p).is_ok_and(|age| age >= 18)
                    && world.ledger.default_account(p).is_some()
            })
            .take(2)
            .map(str::to_owned)
            .collect::<BTreeSet<_>>();
        if !signers.is_empty() {
            petitions.entry(civic.continent.clone()).or_insert(UnionPetition {
                enterprise: plant.organization(),
                workers: signers.len() as u64,
                signers,
                daily_wage: 6,
            });
        }
    }
    assert!(petitions.len() >= 3, "{:?}", petitions.keys());
    let before = world.ledger.cash_conservation();
    let mut locals = Vec::new();
    for (i, petition) in petitions.into_values().take(3).enumerate() {
        let workers = petition.workers;
        let id = world.register_labor_union(&format!("local_{i}"), petition, BASKET).unwrap();
        locals.push((id, workers));
    }
    let government = world.government_scaffold_for_polity(world.opening_source()).unwrap();
    let anchor = government.anchor;
    let officer = world.government_cabinet(&government.organization).unwrap().members().next().unwrap().to_owned();
    let claims: BTreeMap<_, _> = locals.iter().map(|(id, workers)| (id.clone(), *workers as i64 * 12)).collect();
    let budget = claims.values().sum();
    // Opening cash also covers official subsistence. Post a real levy before voting the grant.
    let government = government.organization.clone();
    let payer = world.balance().unwrap().account_id.to_owned();
    let treasury = world.ledger.treasury_account(&government).unwrap();
    let now = world.clock.snapshot().total_minutes;
    world.ledger.transfer("local_levy", &payer, &treasury, 200, now, "market_levy", &government).unwrap();
    assert!(world.discretionary_cash(&government) >= budget);
    assert_eq!(world.grant_organization_funds("support", anchor, &officer, budget, &claims).unwrap(), claims);
    let underground = LaborConditions { law: UnionLaw::Underground, ..terms() };
    for phase in [Underground, Bargaining, Strike] {
        for (id, workers) in &locals {
            let shift = world.settle_union_shift(id, underground, Refuse).unwrap();
            assert_eq!(world.labor_union(id).unwrap().phase, phase);
            if phase == Strike {
                assert_eq!((shift.striking, shift.relief), (*workers, *workers as i64 * 12));
                assert_eq!(world.organization_fund(id).unwrap().cash, 0);
            }
        }
        world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    }
    assert_eq!(world.ledger.cash_conservation(), before);
    assert_eq!(world.industrial_plants().count(), 398);
}

#[test]
fn quorum_nonmember_attendance_and_rotation_use_whole_workers() {
    let mut union = LaborUnion {
        enterprise: SHOP.into(),
        workers: 5,
        signers: BTreeSet::from(["a".into(), "b".into(), "c".into()]),
        phase: Legal,
        last_shift: None,
        daily_wage: 6,
        roster_carry: 0,
    };
    assert!(union.quorum(UnionLaw::Legal));
    assert!(!union.quorum(UnionLaw::Underground));
    let mut staffed = 0;
    for day in 0..5 {
        let (shift, carry) = union.schedule(day, Legal, 6, 1, 0);
        assert_eq!(shift.idle + shift.working + shift.striking, union.workers);
        staffed += shift.signer_shifts;
        union.roster_carry = carry;
        let (held, retained) = union.schedule(day, Strike, 6, 5, 36);
        assert_eq!((held.working, held.signer_shifts, held.striking, retained), (2, 0, 3, carry));
    }
    assert_eq!((staffed, union.roster_carry), (3, 0));
    union.workers = 6;
    assert!(!union.quorum(UnionLaw::Legal));
    union.signers.insert("d".into());
    assert!(union.quorum(UnionLaw::Underground));
}
