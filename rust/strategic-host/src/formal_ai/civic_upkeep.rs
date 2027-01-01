//! Treasury-funded district maintenance uses the ordinary four-week review.
use super::*;
use crate::{
    formal_bootstrap::allocation::Claim,
    formal_clock::MINUTES_PER_DAY,
    formal_household::demand::precise_expense,
    formal_macro::civic_upkeep::{HEALTH_GOODS, HOUSING_GOODS, SERVICE_GOODS},
    transport::NodeKind,
};
use wwo_sim::p1_recovered_modules::{Housing, ServiceLoad, procurement_budget};

#[path = "municipal_works.rs"]
mod municipal_works;
#[path = "housing_works.rs"]
mod housing_works;
#[path = "civic_surveys.rs"]
mod civic_surveys;

type Residents = (u64, u64); // rural, urban

#[derive(Default)]
struct CivicQuote {
    gap: i64,
    offered: i64,
}

impl CivicQuote {
    fn add(&mut self, other: Self) {
        self.gap = self.gap.saturating_add(other.gap);
        self.offered = self.offered.saturating_add(other.offered);
    }

    fn claim(&self, item: &'static str) -> Claim<'static> {
        Claim::new(item, self.gap).offered(self.offered)
    }
}

fn district_households(
    population: &crate::formal_bootstrap::administration::MarketPopulation,
    payers: &BTreeMap<AdminId, String>,
) -> BTreeMap<String, Residents> {
    let mut assigned = BTreeMap::<String, Residents>::new();
    for (district, &count) in &population.district_residents {
        let Some(owner) = payers.get(district) else { continue; };
        let urban = population.district_urban_residents.get(district).copied().unwrap_or_default();
        let residents = assigned.entry(owner.clone()).or_default();
        residents.0 += count - urban;
        residents.1 += urban;
    }
    assigned
}

fn owned_residents(
    rural: u64, urban: u64, shares: BTreeMap<Option<String>, i64>,
) -> impl Iterator<Item = (String, Residents)> {
    let mut prefix = 0_u128;
    let total = shares.values().map(|&n| n as u128).sum::<u128>().max(1);
    shares.into_iter().filter_map(move |(owner, count)| {
        let previous = prefix;
        prefix += count as u128;
        let slice = |n| ((u128::from(n) * prefix / total) - (u128::from(n) * previous / total)) as u64;
        owner.map(|o| (o, (slice(rural), slice(urban))))
    })
}

impl InitialWorld {
    fn public_works_limits(&self,owner:&str)->[i64;2] {
        let appropriation=self.civic_appropriation(owner);
        let book=&self.org_registry.allocation;
        let asks=[Claim::new("housing",book.target(owner,"housing").limit(appropriation/8)),
            Claim::new("services",book.target(owner,"services").limit(appropriation/4))];
        let grants=book.split(owner,self.discretionary_cash(owner),&asks);
        [grants[0],grants[1]]
    }

    pub(in crate::formal_bootstrap) fn has_civic_work(&self,owner:&str,key:&str)->bool {
        self.ai_calendar.jurisdictions.values().any(|area| {
            let entitled = |d| self.administration().get(d).is_some_and(|s|
                !s.contested && self.fiscal_district_owner(d)==Some(owner));
            if area.districts.is_empty() {
                if self.customs_shares(&area.unit,None).get(&Some(owner.into())).copied().unwrap_or(0)<=0 {
                    return false;
                }
            } else if !area.districts.iter().copied().any(entitled) {return false;}
            if key=="services" {
                return self.civic_service_demand(owner,area).into_iter().any(|n| n>0);
            }
            self.administrative_market_book().map_or_else(
                ||self.population.population_total(&area.unit).is_some_and(|n|n>0),
                |book|book.nodes.values().filter(|n|n.unit==area.unit).any(|node| {
                    let p=&node.population;
                    if area.districts.is_empty() {p.residents>0}
                    else {p.district_residents.iter().any(|(&d,&n)| n>0 && entitled(d))}
                }))
        })
    }

    // Value the requested materials at the same capped local ask as the
    // invoice. Stock and the spot lot limit only constrain today's delivery.
    fn civic_quote(&self, center: &str, goods: &[&str], quantities: &[i64]) -> CivicQuote {
        let mut result = CivicQuote::default();
        let Some(node) = self.macro_economy.local.get(center) else { return result; };
        let Some(market) = self.macro_economy.markets().get(&node.unit) else { return result; };
        for (&good, &need) in goods.iter().zip(quantities) {
            if need <= 0 { continue; }
            let Some(local) = node.goods.get(good) else { continue; };
            let Some(national) = market.commodities.get(good) else { continue; };
            let ticks = local.ask_ticks_at(local.price_centimes);
            if ticks <= 0 || local.price_centimes <= 0 { continue; }
            let gap = precise_expense(need as u64, ticks as u64)
                .min(crate::formal_ledger::MAX_AMOUNT as u64) as i64;
            let units = need.min((local.inventory.min(national.inventory)*1000.).floor() as i64).min(1_000_000_000);
            let offered = if units > 0 {
                self.macro_economy.construction_input_quote(&node.unit,center,good,units).unwrap_or(0)
            } else { 0 };
            result.add(CivicQuote { gap, offered });
        }
        result
    }

    pub(super) fn review_civic_upkeep(&mut self, area: &Assessment, owners: &[String],
        stores:&mut BTreeMap<String,(&[AdminId],i64)>, shifts:&mut crate::formal_bootstrap::army::ShiftOffers,local:&mut BTreeMap<String,crate::formal_macro::LocalInputs>) -> io::Result<()> {
        let Some(book) = self.administrative_market_book() else { return Ok(()); };
        let allowed = owners.iter().collect::<BTreeSet<_>>();
        let payers = area.districts.iter().filter_map(|&district| {
            self.administration().get(district).filter(|s| !s.contested)?;
            let owner = self.fiscal_district_owner(district)?.to_owned();
            allowed.contains(&owner).then_some((district, owner))
        }).collect::<BTreeMap<_, _>>();
        let mut places = BTreeMap::<String, BTreeMap<String, Residents>>::new();
        for (center, node) in book.nodes.iter().filter(|(_, n)| n.unit == area.unit) {
            let population = &node.population;
            let households = if area.districts.is_empty() && population.district_residents.is_empty() {
                // Only a jurisdiction without district administration uses its statutory shares.
                let shares = self.customs_shares(&area.unit, None);
                let urban = population.urban_residents;
                owned_residents(population.residents - urban, urban, shares)
                    .filter(|(owner, _)| allowed.contains(owner)).collect()
            } else {
                // No payer for disputed districts or unlocated residents in a mapped area.
                district_households(population, &payers)
            };
            for (owner, residents) in households {
                places.entry(owner).or_default().insert(center.clone(), residents);
            }
        }
        let now = self.clock.snapshot().total_minutes;
        for (owner, areas) in places {
            self.org_registry.allocation.reviewed(&owner,"housing",self.clock.current_day());
            self.org_registry.allocation.reviewed(&owner,"services",self.clock.current_day());
            if self.org_registry.allocation.pending(&owner,"engineering_class"){
                self.org_registry.allocation.reviewed(&owner,"engineering_class",self.clock.current_day());
            }
            let book = &self.org_registry.allocation;
            let limit = |key:&str, q:i64| if book.stopped(&owner,key) { 0 } else { book.target(&owner,key).limit(q) };
            let service = self.civic_service_demand(&owner, area).map(|q| limit("services",q));
            let (budget,shared) = self.civic_authority(&owner);
            let character = self.government_decision_profile(&owner).unwrap_or_default();
            let anchor = areas.iter().max_by_key(|(id, (r, u))| (r + u, std::cmp::Reverse(*id)))
                .map(|(id, _)| id.clone()).expect("owned catchments");
            let mut loads = Vec::new();
            let mut housing = CivicQuote::default();
            for (center,(rural,urban)) in areas {
                let demand = self.civic_housing_demand(rural,urban).map(|q|limit("housing",q));
                let health = self.macro_economy.local.get(&center).map_or([0;4], |m| m.civic_health.requests(urban))
                    .map(|q|limit("housing",q));
                let mut local = self.civic_quote(&center, &HOUSING_GOODS, &demand);
                local.add(self.civic_quote(&center, &HEALTH_GOODS, &health));
                let weight = local.offered as u128;
                housing.add(local);
                loads.push((center,demand,health,weight));
            }
            self.compare_local_prices(&owner,&mut loads);
            let services = self.civic_quote(&anchor, &SERVICE_GOODS, &service);
            // Housing, health and existing school tenders keep their full
            // original offer. Only an additional funded section can use the
            // difference, within the same appropriation and treasury split.
            let ordinary=housing.offered.min(housing.gap);
            let class=self.plan_engineering_class(&owner,&area.unit)
                .filter(|q|q.cost<=character.instruction_budget(budget)
                    && ordinary.saturating_add(services.offered).saturating_add(q.cost)<=budget.min(shared));
            if let Some(q)=&class {housing.add(CivicQuote{gap:q.cost,offered:q.cost});}
            // Request only the difference remaining after every earlier
            // housing, sanitation, service and education offer.
            let mut prior=ordinary.saturating_add(class.as_ref().map_or(0,|q|q.cost));
            let mut clinics=Vec::new();
            for (center, ..) in &loads {
                let Some((who,v))=self.clinic_tender(&owner,center) else{continue};
                let cost=v.total();
                if limit("housing",cost)<cost || prior.saturating_add(services.offered)
                    .saturating_add(cost)>budget.min(shared){continue;}
                housing.add(CivicQuote{gap:cost,offered:cost});
                clinics.push((who,v,prior));
                prior+=cost;
            }
            let stay=loads.iter().filter(|(center,..)|!clinics.iter().any(|(_,v,_)|v.center()==center))
                .filter_map(|(center,..)|self.stay_tender(&owner,center))
                .find(|s|limit("housing",s.public())==s.public()
                    && prior.saturating_add(services.offered).saturating_add(s.public())<=budget.min(shared));
            if let Some(s)=&stay {
                housing.add(CivicQuote{gap:s.public(),offered:s.public()});
                prior+=s.public();
            }
            let ward=loads.iter().filter_map(|(center,..)|self.ward_tender(&owner,center))
                .find(|w|limit("housing",w.total())==w.total()
                    && prior.saturating_add(services.offered).saturating_add(w.total())<=budget.min(shared));
            if let Some(w)=&ward {housing.add(CivicQuote{gap:w.total(),offered:w.total()});}
            self.rank_statistical_return(&owner,&area.unit,&mut loads);
            let civic = [housing.claim("housing"), services.claim("services")];
            let grants=if let Some((districts,limit))=stores.remove(&owner) {
                self.settle_treasury_batch(&owner,Some((&area.unit,districts,limit,limit/4)),shared,budget,&civic,
                    shifts.remove(&owner).unwrap_or_default())?
            } else {
                let g=self.org_registry.allocation.split(&owner,budget,&civic);
                [g[0],g[1]]
            };
            // Warehouse orders have settled. Before committing the civic
            // envelopes, reconcile competing bids against the stock left.
            // Only a demonstrably unusable fraction may change departments.
            let [housing_cap,for_service] = if grants[0]>0 && grants[1]>0
                && self.technology_known_by(&owner,"executive_budget",self.clock.current_day()-1) {
                let remaining_service=self.civic_quote(&anchor,&SERVICE_GOODS,&service).offered.min(services.offered);
                let whole=|cap:i64| {
                    let mut bound=cap.min(ordinary);
                    if let Some(q)=&class {
                        let end=ordinary.saturating_add(q.cost);
                        if end<=cap {bound=end;}
                    }
                    for (_,v,start) in &clinics {
                        let end=start.saturating_add(v.total());
                        if end>cap {break;}
                        bound=end;
                    }
                    if stay.is_some() && prior<=cap {bound=prior;}
                    if let Some(w)=&ward {
                        let end=prior.saturating_add(w.total());
                        if end<=cap {bound=end;}
                    }
                    bound
                };
                let total=grants[0].saturating_add(grants[1]);
                let achievable=whole(total.saturating_sub(remaining_service.min(grants[1])));
                let capped=[civic[0].offered(achievable),civic[1].offered(remaining_service)];
                let revised=self.org_registry.allocation.split(&owner,total,&capped);
                // Preserve every funded complete lot and the original civic
                // and store ceilings, including a manually assigned priority.
                if revised[0]>=whole(grants[0]) && revised[1]>=remaining_service.min(grants[1])
                    && revised[0]==whole(revised[0]) {[revised[0],revised[1]]} else {grants}
            } else {grants};
            let mut free_weight = loads.iter().map(|load| load.3).sum::<u128>();
            let mut remaining = housing_cap.min(ordinary);
            let mut paid = [0i64;2];
            let mut paid_centers = Vec::new();
            let mut instruction_paid = 0i64;
            for (center,demand,health,weight) in loads {
                let share = (remaining as u128 * weight / free_weight.max(1)) as i64;
                free_weight -= weight;
                // Instruction is a competing claim within, not an addition to,
                // the settled fiscal appropriation. Missing evidence spends zero.
                let instruction = self.purchase_public_instruction(&center, &owner, character.instruction_budget(share))?;
                let (service_here, services_share) = if center == anchor {
                    (service, for_service)
                } else { ([0; 9], 0) };
                remaining -= instruction;
                instruction_paid += instruction;
                paid[0] += instruction;
                if demand.iter().chain(&service_here).chain(&health).all(|&n| n == 0) { continue; }
                let [housing_paid, services_paid] = self.macro_economy.settle_civic_health_and_upkeep(
                    &mut self.ledger, &center, &owner, now, [share - instruction, services_share], demand, service_here, health,
                )?;
                // Unspent service appropriation cannot be reused by another housing market.
                if housing_paid > 0 { paid_centers.push(center.clone()); }
                remaining -= housing_paid;
                paid[0] += housing_paid;
                paid[1] += services_paid;
                // The sponsor pays the local building-material supplier directly against the
                // outstanding physical requirement; no grant cheque or replacement stock is created.
                let sponsor = self.administrative_market_book().and_then(|book| book.nodes.get(&center))
                    .and_then(|n| {
                        let mut districts = n.population.district_residents.keys();
                        let first = *districts.next()?;
                        let (child, parent) = self.imperial_district(first)?;
                        (child.organization == owner && self.fiscal_affiliation(child, parent)
                            .is_some_and(|a| a.obligations.appropriation && a.control.get() > 0)
                            && districts.all(|&d| self.imperial_district(d)
                            .is_some_and(|(other,_)| other.anchor == child.anchor))).then(|| parent.organization.clone())
                    });
                if let Some(parent) = sponsor.filter(|p| !self.player_directs(p) && !self.org_registry.allocation.stopped(p,"housing")) {
                    let target=self.org_registry.allocation.target(&parent,"housing");
                    let gap = HOUSING_GOODS.map(|g| target.limit(self.macro_economy.civic_upkeep_at(&center, &owner)
                        .and_then(|r| r.unfilled_milli(g, true)).map_or(0, |(_, unfunded)| unfunded)));
                    if gap.iter().any(|&n| n > 0) {
                        let cap = self.civic_appropriation(&parent);
                        if cap > 0 {
                            self.macro_economy.settle_civic_upkeep(&mut self.ledger, &center, &parent, now,
                                [cap, 0], gap, [0; 9])?;
                        }
                    }
                }
            }
            if let Some(q)=class {
                let limit = housing_cap.saturating_sub(ordinary)
                    .min(character.instruction_budget(budget).saturating_sub(instruction_paid)).max(0);
                paid[0]+=self.settle_engineering_class(&owner,q,limit)?;
            }
            for (who,v,earlier) in clinics {
                let limit=housing_cap.saturating_sub(earlier);
                paid[0]+=self.settle_clinic(who,v,limit,local)?;
            }
            if let Some(s)=stay {
                let room=housing_cap.saturating_sub(prior-s.public());
                paid[0]+=self.pay_stay(s,room,local)?;
            }
            if let Some(w)=ward {paid[0]+=self.build_ward(w,housing_cap.saturating_sub(prior),local)?;}
            self.record_civic_receipts(&owner, &civic, paid);
            self.observe_municipal_review(&owner, &area.unit, &paid_centers);
            self.collect_schedules(&owner,&area.unit,&paid_centers);
        }
        Ok(())
    }

    fn record_civic_receipts(&mut self, owner: &str, civic: &[Claim<'_>; 2], paid: [i64; 2]) {
        for (claim, n) in civic.iter().zip(paid) {
            if claim.gap > 0 {
                self.org_registry.allocation.observe(owner,claim.item,self.clock.current_day(),claim.gap,n,"分");
            }
        }
    }

    fn civic_housing_demand(&self, rural: u64, urban: u64) -> [i64; HOUSING_GOODS.len()] {
        let grams = Housing { rural, urban }.annual();
        HOUSING_GOODS.map(|good| {
            let mass = self.macro_economy.household_catalogue_rate(good).expect("existing civic commodity").mass_kg;
            // 1 milli-unit weighs unit_mass_kg grams.
            (grams[good] * REVIEW_DAYS as u128 / (u128::from(mass) * 365))
                .min(crate::formal_ledger::MAX_AMOUNT as u128) as i64
        })
    }

    fn civic_service_demand(&self, owner: &str, area: &Assessment) -> [i64; SERVICE_GOODS.len()] {
        let (ours, total) = if area.districts.is_empty() {
            let shares = self.customs_shares(&area.unit, None);
            (shares.get(&Some(owner.into())).copied().unwrap_or_default() as u128,
                shares.values().sum::<i64>().max(1) as u128)
        } else {
            (area.districts.iter().filter(|&&id| self.administration().get(id).is_some_and(|state| {
                !state.contested && self.fiscal_district_owner(id) == Some(owner)
            })).count() as u128, area.districts.len() as u128)
        };
        let network = self.transport.network();
        let share = |n: u64| (u128::from(n) * ours / total) as u64;
        let stats = network.domestic_statistics(&area.unit);
        let (mut located, mut unlocated) = (0_u64, 0_u64);
        for node in network.nodes().filter(|n| n.kind == NodeKind::City && network.unit_at(&n.id) == Some(area.unit.as_str())) {
            if let Some(&district) = self.administrative_opening.places.get(&node.id) {
                if self.administration().get(district).is_some_and(|s| !s.contested
                    && self.fiscal_district_owner(district) == Some(owner)) { located += 1; }
            } else { unlocated += 1; }
        }
        // Mobile forces' administrative supply workloads follow their own
        // paying organization, never every jurisdiction it happens to tax.
        let home_account = self.organization(owner).is_some_and(|o| o.unit == area.unit);
        let personnel = self.armies().values().filter(|a| home_account && a.government == owner
            && self.army_supplied_by_home(a))
            .map(|a| a.strength).fold(0_u64, u64::saturating_add);
        let fleet_tonnes = self.naval_fleets().values()
            .filter(|f| home_account && f.government == owner && f.integrity_bp > 0)
            .map(|f| f.ships.tonnage()).fold(0_u64, u64::saturating_add);
        let plan = ServiceLoad { personnel, fleet_tonnes,
            rail_km: share(stats.map_or(0, |s| u64::from(s.rail_route_km))),
            ports: share(stats.map_or(0, |s| s.gateway_ports.len() as u64)),
            towns: located + share(unlocated),
        }.review();
        SERVICE_GOODS.map(|good| plan.iter().find(|(id, _)| *id == good).expect("existing public-service load").1
            .min(crate::formal_ledger::MAX_AMOUNT as u128) as i64)
    }

    pub(in crate::formal_bootstrap) fn executive_budget_site(&self,owner:&str)->bool {
        let book=&self.org_registry.allocation;
        let day=self.clock.current_day();
        ["housing","services"].iter().all(|key|!book.stopped(owner,key)
            && book.last_served(owner,key).is_some_and(|d|(0..=REVIEW_DAYS).contains(&(day-d))))
            && self.discretionary_cash(owner)>0
    }

    fn civic_appropriation(&self, owner: &str) -> i64 {
        self.civic_authority(owner).0
    }

    pub(super) fn civic_authority(&self,owner:&str)->(i64,i64) {
        let now = self.clock.snapshot().total_minutes;
        let since = now - REVIEW_DAYS * MINUTES_PER_DAY;
        let prior = self.ledger.carried_fiscal(owner, since);
        let (mut tax, mut subsidies) = (prior.income, prior.subsidies);
        // The ledger compacts old spot receipts to the general expense bucket.
        // Each center reviews at a 28-day cadence, so its latest posted review
        // provides the precise civic spend in the appropriation window.
        let spent = self.macro_economy.local.values().filter_map(|market| market.civic_upkeep.get(owner))
            .filter(|review| review.day * MINUTES_PER_DAY > since)
            .map(|review| review.paid_centimes).fold(0_i64, i64::saturating_add)
            .saturating_add(self.character_actions.care.spent(owner,since))
            .saturating_add(self.population.recent_instruction_spend(owner,
                self.clock.current_day(), self.clock.current_day() - REVIEW_DAYS));
        for row in self.ledger.personal_receipts(owner).take_while(|r| r.minute > since) {
            if row.incoming && matches!(row.kind, "market_levy" | "import_duty") {
                tax = tax.saturating_add(row.amount);
            } else if !row.incoming {
                if row.kind == "production_subsidy" { subsidies = subsidies.saturating_add(row.amount); }
            }
        }
        let outstanding = self.government_bonds(owner).fold(0_i64, |sum, bond| {
            let paid = self.bond_payments(&bond.id).map_or(0, |p| p.principal);
            sum.saturating_add((bond.principal - paid).max(0))
        });
        let liquid = self.ledger.default_account(owner).map_or(0, |a| a.available);
        let free=self.discretionary_cash(owner);
        let reserve=self.supply_subsidy_reserve(owner);
        let cap=procurement_budget(free as u64, liquid as u64, outstanding as u64,
            subsidies as u64, reserve as u64, tax as u64, spent as u64) as i64;
        (cap,free.min(liquid.saturating_sub(outstanding)).saturating_sub(subsidies.max(reserve)).max(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::bulk_trade::tests::three_continent_bootstrap;

    #[test]
    fn civic_partition_does_not_transfer_contested_population_to_the_treasury() {
        let shares = BTreeMap::from([(None, 1), (Some("a".into()), 1), (Some("b".into()), 1)]);
        assert_eq!(owned_residents(10, 8, shares).collect::<BTreeMap<_, _>>(),
            BTreeMap::from([("a".into(), (3, 3)), ("b".into(), (4, 3))]));
        let [a, b, disputed] = [1, 2, 3].map(|id| AdminId::from_pixel(id).unwrap());
        let mut population = crate::formal_bootstrap::administration::MarketPopulation::default();
        population.residents = 1_000;
        population.urban_residents = 300;
        population.district_residents = BTreeMap::from([(a, 700), (b, 20), (disputed, 200)]);
        population.district_urban_residents = BTreeMap::from([(a, 100), (b, 20), (disputed, 150)]);
        let payers = BTreeMap::from([(a, "a".into()), (b, "b".into())]);
        assert_eq!(district_households(&population, &payers),
            BTreeMap::from([("a".into(), (600, 100)), ("b".into(), (0, 20))]));
    }

    #[test]
    fn civic_short_supply_limits_payment_without_shrinking_the_claim() -> io::Result<()> {
        use crate::formal_bootstrap::allocation::{AllocationChange, AllocationPhase};
        let mut world = three_continent_bootstrap().create("country_fra")?;
        world.refresh_administrative_markets();
        let unit = "empire_of_japan";
        let owner = world.ai_calendar.jurisdictions[unit].opening[0].clone();
        let center = world.stock_center(unit, "place:tokyo");
        let district = world.administrative_opening.places["place:tokyo"];
        let payer = world.ledger.treasury_account(&owner)?;
        world.macro_economy.fund_scenario_treasury(unit, &mut world.ledger, &payer, 0, 10_000)?;
        let before = world.ledger.default_account(&owner).unwrap().cash;
        let slots = world.allocation_view(&owner)?.active;
        world.apply_player_allocation(&owner, AllocationChange::Start("housing".into()))?;
        let serial = world.allocation_serial(&owner,"housing").unwrap();
        let mut housing = [0; 5];
        housing[0] = 1000;
        let mut services = [0; 9];
        services[2] = 1000;
        for (good, supply) in [(HOUSING_GOODS[0], 0.25), (SERVICE_GOODS[2], 1.)] {
            world.macro_economy.set_test_local_inventory(&center, good, supply);
            world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(80.);
        }
        let civic = [world.civic_quote(&center, &HOUSING_GOODS, &housing).claim("housing"),
            world.civic_quote(&center, &SERVICE_GOODS, &services).claim("services")];
        assert_eq!(civic.map(|c|c.gap), [80,80]);
        assert_eq!(world.org_registry.allocation.split(&owner,30,&civic), [15,15]);
        assert_eq!(world.settle_treasury_batch(&owner,Some((unit,&[district],0,0)),30,30,&civic,vec![])?, [15,15]);
        let grants = world.settle_treasury_batch(&owner,Some((unit,&[district],0,0)),100,100,&civic,vec![])?;
        assert_eq!(grants, [20,80]);
        let paid = world.macro_economy.settle_civic_upkeep(&mut world.ledger,
            &center, &owner, 0, grants, housing, services)?;
        assert_eq!(paid, grants);
        world.record_civic_receipts(&owner, &civic, paid);
        assert_eq!(world.ledger.default_account(&owner).unwrap().cash, before - 100);
        let receipt = world.macro_economy.civic_upkeep_at(&center,&owner).unwrap();
        assert_eq!(receipt.unfilled_milli("timber",true), Some((750,0)));
        assert_eq!(world.allocation_phase(&owner,"housing",serial), Some(AllocationPhase::Waiting));
        assert_eq!(world.allocation_view(&owner)?.active, slots+1);
        Ok(())
    }

    #[test]
    fn civic_real_stock_and_cash_for_three_continents() -> io::Result<()> {
        let mut world = three_continent_bootstrap().create("country_fra")?;
        world.refresh_administrative_markets();
        for (place, unit) in [
            ("place:tokyo", "empire_of_japan"),
            ("place:berlin", "german_empire"),
            ("place:new_york", "united_states_1900"),
        ] {
            let center = world.stock_center(unit, place);
            let owner = world.ai_calendar.jurisdictions[unit].opening[0].clone();
            let payer = world.ledger.treasury_account(&owner)?;
            world.macro_economy.fund_scenario_treasury(unit, &mut world.ledger, &payer, 0, 10_000)?;
            let market = world.macro_economy.markets()[unit].id.clone();
            let ids = HOUSING_GOODS.iter().chain(&SERVICE_GOODS).copied().collect::<BTreeSet<_>>();
            let mut expected = BTreeMap::<_, i64>::new();
            for id in &ids {
                world.macro_economy.set_test_local_inventory(&center, id, 2.);
                let price = if *id == "steel" { 800. } else { 80. };
                world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(*id).unwrap().set_price(price);
            }
            for &id in HOUSING_GOODS.iter().chain(&SERVICE_GOODS) { *expected.entry(id).or_default() += 125; }
            let total = world.ledger.cash_conservation();
            let from = world.ledger.default_account(&owner).unwrap().cash;
            let to = world.ledger.market_cash(&market);
            let stocks = ids.iter().map(|&id| (id, world.macro_economy.markets()[unit].commodities[id].inventory))
                .collect::<BTreeMap<_, _>>();
            let [housing_paid, service_paid] = world.macro_economy.settle_civic_upkeep(&mut world.ledger,
                &center, &owner, 0, [200, 200], [125; 5], [125; 9])?;
            assert_eq!([housing_paid, service_paid], [140, 180]);
            assert_eq!(world.macro_economy.civic_upkeep_at(&center, &owner).unwrap().coverage(),
                [Some(10_000), Some(10_000)]);
            for (&id, qty) in &expected {
                let after = 2. - *qty as f64 / 1000.;
                assert!((world.macro_economy.local[&center].goods[id].inventory - after).abs() <= 1e-12);
                assert!((world.macro_economy.markets()[unit].commodities[id].inventory
                    - (stocks[id] - *qty as f64 / 1000.)).abs() <= 1e-12);
            }
            assert_eq!(world.ledger.default_account(&owner).unwrap().cash, from - 320);
            assert_eq!(world.ledger.market_cash(&market), to + 320);
            assert_eq!(world.ledger.cash_conservation(), total);
            assert_eq!(world.macro_economy.settle_civic_upkeep(&mut world.ledger,
                &center, &owner, 0, [200, 200], [125; 5], [125; 9])?, [0; 2]);
            assert_eq!(world.ledger.market_cash(&market), to + 320);
        }
        let center = world.stock_center("empire_of_japan", "place:tokyo");
        let owner = &world.ai_calendar.jurisdictions["empire_of_japan"].opening[0];
        let economy = &mut world.macro_economy;
        let mut forged = economy.local.clone();
        let review = forged.get_mut(&center).unwrap().civic_upkeep.get_mut(owner).unwrap();
        assert_eq!(review.paid_centimes, 320);
        review.paid_centimes = 1;
        let migration = crate::formal_macro::CatalogMigration::None;
        economy.restore_local(economy.local.clone(), migration, &world.ledger, 0)?;
        assert!(economy.restore_local(forged.clone(), migration, &world.ledger, 0).is_err());
        let after_week = 8 * MINUTES_PER_DAY;
        world.ledger.close_history(after_week, Default::default())?;
        economy.validate_civic_receipts(&economy.local, &world.ledger, after_week)?;
        assert!(economy.validate_civic_receipts(&forged, &world.ledger, after_week).is_err());
        let expired = REVIEW_DAYS * MINUTES_PER_DAY;
        world.ledger.close_history(expired, Default::default())?;
        assert!(world.ledger.civic_payment_ids_since(-1).is_empty());
        economy.validate_civic_receipts(&economy.local, &world.ledger, expired)?;
        Ok(())
    }

    #[test]
    fn civic_cash_cannot_replace_absent_material() -> io::Result<()> {
        let mut world = three_continent_bootstrap().create("country_fra")?;
        world.refresh_administrative_markets();
        let unit = "empire_of_japan";
        let center = world.stock_center(unit, "place:tokyo");
        let owner = world.ai_calendar.jurisdictions[unit].opening[0].clone();
        let payer = world.ledger.treasury_account(&owner)?;
        world.macro_economy.fund_scenario_treasury(unit, &mut world.ledger, &payer, 0, 10_000)?;
        let before = world.ledger.default_account(&owner).unwrap().cash;
        assert!(before >= 100);
        world.macro_economy.set_test_local_inventory(&center, "timber", 0.);
        assert_eq!(world.macro_economy.settle_civic_upkeep(&mut world.ledger, &center, &owner, 0,
            [100, 0], [50, 0, 0, 0, 0], [0; 9])?, [0; 2]);
        let state = world.macro_economy.civic_upkeep_at(&center, &owner).unwrap();
        assert_eq!(state.unfilled_milli("timber", true), Some((50, 0)));
        assert_eq!(state.coverage(), [Some(0), None]);
        assert_eq!(world.ledger.default_account(&owner).unwrap().cash, before);
        Ok(())
    }

    #[test]
    fn civic_stockout_and_fiscal_shortage_reduce_coverage_without_debt() -> io::Result<()> {
        let mut world = three_continent_bootstrap().create("country_fra")?;
        world.refresh_administrative_markets();
        let (place, unit) = ("place:tokyo", "empire_of_japan");
        let center = world.stock_center(unit, place);
        let owner = world.ai_calendar.jurisdictions[unit].opening[0].clone();
        let payer = world.ledger.treasury_account(&owner)?;
        let total = world.ledger.cash_conservation();
        world.macro_economy.set_test_local_inventory(&center, "cement", 2.);
        world.macro_economy.set_test_local_inventory(&center, "timber", 0.);
        // The payer cannot spend more than available, even with large nominal appropriations.
        let free = world.ledger.default_account(&owner).unwrap().available;
        if free > 0 { world.ledger.reserve("remaining-budget", &payer, free)?; }
        assert_eq!(world.macro_economy.settle_civic_upkeep(&mut world.ledger, &center, &owner, 0,
            [1_000, 1_000], [50, 0, 50, 0, 0], [0; 9])?, [0; 2]);
        let state = world.macro_economy.civic_upkeep_at(&center, &owner).unwrap();
        assert_eq!(state.unfilled_milli("timber", true), Some((50, 0)));
        assert_eq!(state.unfilled_milli("cement", true), Some((0, 50)));
        assert_eq!(state.coverage(), [Some(0), None]);
        assert_eq!(world.macro_economy.local[&center].goods["cement"].inventory, 2.);
        assert_eq!(world.ledger.cash_conservation(), total);
        Ok(())
    }
}
