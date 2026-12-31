//! Player-facing projection. Every row has one registered owner. The viewer
//! comes from the live world, never from an opening country or a selected map cell.
use super::*;
use crate::tech_pm::{catalog, ProductionMethod};

pub struct OrganizationTechnology<'a> {
    pub owner: &'a str,
    pub known: Vec<(&'a str, &'a Technology)>,
    pub active: Option<(ResearchProgress<'a>, &'a Technology)>,
    pub observations: Vec<(&'a str, &'a Technology, usize, u32)>,
    pub methods: Vec<(&'static ProductionMethod, MethodStatus)>,
    pub order: Option<ResearchOrder>,
    pub autonomy: Option<ResearchOrder>,
    pub paused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MethodStatus {
    Installed,
    Produced { day: u32, batches: i64 },
    Converting,
    Mastered,
    Researching,
}

/// Keep undiscovered project identities out of the UI. A character can fund a
/// field of study at a quoted cost, then inspect the actual funded project.
#[derive(Clone)]
pub struct ResearchOrder {
    owner: String,
    project: Option<String>,
    previous: Option<String>,
    pub days: u16,
    was_paused: bool,
    toggle: bool,
}

impl ResearchOrder {
    pub fn confirmation(&self) -> &'static str {
        match (self.toggle, self.was_paused, self.project.is_some()) {
            (true, true, _) => "已恢复自主研究",
            (true, false, _) => "已暂停自主研究",
            (_, _, true) => "研究项目已启动",
            _ => "研究已取消，自主研究已暂停",
        }
    }
}

impl InitialWorld {
    fn may_direct_research(&self, owner: &str) -> bool {
        self.finance.private_credit.active_operator(owner) == Some(owner)
            && self.player_research_owner(owner).is_ok()
            && self.organization(owner).is_none_or(|o| !o.kind.accepts_members()
                || self.civic_research_limit(owner, 1).is_some())
    }
    // The 1900 baseline is a one-time source for an opening firm's trade.
    // No later government discovery or other firm's project is inherited.
    pub(in crate::formal_bootstrap) fn seed_enterprise_technology(&mut self) {
        if self.technology.dated_enterprise_opening { return; }
        let catalog = Arc::make_mut(&mut self.technology.catalog);
        // An old save references its own immutable opening era. Reconstruct only
        // those historical entitlements; never apply them to a new campaign.
        let mut trades = BTreeMap::<&str, BTreeSet<String>>::new();
        for method in crate::tech_pm::catalog().methods() {
            // New bills cannot widen an old enterprise's opening knowledge.
            if method.required_technologies().any(|id| crate::tech_pm::expansion::trial(id).is_some()) { continue; }
            let trade = trades.entry(&method.recipe).or_default();
            let mut pending: Vec<_> = method.required_technologies().map(str::to_owned).collect();
            while let Some(id) = pending.pop() {
                if trade.insert(id.clone()) {
                    pending.extend(catalog.technologies[&id].prerequisites.iter().cloned());
                }
            }
        }
        for plant in self.enterprise_opening.industry.values() {
            let Some(trade) = trades.get(plant.recipe.as_str()) else {
                continue;
            };
            let polity = format!("state:{}", plant.polity);
            let Some(seed) = self
                .organization_directory
                .governments
                .for_polity(&polity)
                .and_then(|owner| catalog.opening.get(owner))
            else {
                continue;
            };
            let unlocked = trade.intersection(&seed.unlocked).cloned().collect();
            catalog.opening.insert(
                plant.organization(),
                Opening {
                    unlocked,
                    agenda: Vec::new(),
                },
            );
        }
    }

    pub fn player_technology_name(&self, owner: &str, id: &str) -> Option<&str> {
        let owner = self.visible_technology_owner(owner)?;
        if !self.technology_known_by(owner, id, self.clock.current_day()) {
            return None;
        }
        Some(&self.technologies().get(id)?.name)
    }

    // Acquired sites retain their own books. Their current operator may
    // inspect them, but cannot issue orders on the former owner's account.
    fn visible_technology_owner(&self, owner: &str) -> Option<&str> {
        let owner = self.research_owner(owner)?;
        let operator = self.finance.private_credit.active_operator(owner)?;
        self.player_research_owner(operator).ok()?;
        Some(owner)
    }

    pub fn player_controls_research(&self, owner: &str) -> bool {
        self.visible_technology_owner(owner).is_some()
    }

    pub fn player_technology(&self, category: Category) -> Vec<OrganizationTechnology<'_>> {
        let mut owners = BTreeSet::new();
        if let Some(owner) = self.appointed_government() {
            owners.insert(owner);
        }
        // A commissioned branch can be signed for by an organization.
        // Use the detail view's live operator check even before its first project.
        owners.extend(self.organizations().filter(|o| o.firm.is_some()
            || o.kind.accepts_members() && self.civic_research_limit(&o.id, 1).is_some())
            .map(|o| o.id.as_str()));
        owners.extend(self.technology.research.keys().map(String::as_str));
        owners
            .into_iter()
            .filter_map(|id| self.player_organization_technology(id, category))
            .collect()
    }

    pub fn player_organization_technology(
        &self,
        owner: &str,
        category: Category,
    ) -> Option<OrganizationTechnology<'_>> {
        let owner = self.visible_technology_owner(owner)?;
        let tree = self.technologies();
        let known = tree
            .iter()
            .filter(|(id, row)| {
                row.category == category && self.technology_known_by(owner, id, self.clock.current_day())
            })
            .map(|(id, row)| (id.as_str(), row))
            .collect();
        let observations = self.local_study_evidence(owner).into_iter().filter_map(|(id, count, last)| {
            let row = tree.get(id)?;
            (row.category == category).then_some((id, row, count, last))
        }).collect();
        let progress = self.research_progress(owner);
        let current = progress.as_ref().map(|p| p.technology);
        let methods = self.organization_method_rows(owner, category, current);
        let active = progress
            .filter(|p| tree[p.technology].category == category)
            .map(|p| {
                let row = &tree[p.technology];
                (p, row)
            });
        let paused = self.autonomous_research_paused(owner);
        let authorized = self.may_direct_research(owner);
        let autonomy = (authorized && current.is_none()).then(|| ResearchOrder {
            owner: owner.into(), project: None, previous: None, days: 0,
            was_paused: paused, toggle: true,
        });
        let order = if !authorized {
            None
        } else if let Some((p, _)) = &active {
            Some(ResearchOrder {
                owner: owner.into(),
                project: None,
                previous: Some(p.technology.into()),
                was_paused: paused, toggle: false,
                days: 0,
            })
        } else if current.is_none() && self.research_slot_available(owner, false) {
            self.research_funding(owner).ok().and_then(|(_, _, cash)| {
                self.eligible_research(owner)
                    .filter(|(_, t, _)| t.category == category && i64::from(t.research_days) <= cash)
                    .min_by_key(|(id, t, rank)| (*rank, t.research_days, *id))
                    .map(|(id, t, _)| ResearchOrder {
                        owner: owner.into(),
                        project: Some(id.into()),
                        previous: None,
                        days: t.research_days,
                        was_paused: paused, toggle: false,
                    })
            })
        } else {
            None
        };
        Some(OrganizationTechnology {
            owner,
            known,
            active,
            methods,
            observations, order, autonomy, paused,
        })
    }

    fn organization_method_rows(&self, owner: &str, category: Category, current: Option<&str>)
        -> Vec<(&'static ProductionMethod, MethodStatus)> {
        let tree = self.technologies();
        let line = self
            .organization(owner)
            .and_then(|o| o.firm.as_deref())
            .and_then(|firm| self.production_method(firm));
        let own_plant=self.organization(owner).and_then(|o|o.firm.as_deref())
            .and_then(|firm|self.funded_site_base(firm));
        let upgrade = self.research_line(owner);
        catalog()
            .methods()
            .filter_map(|m| {
                if own_plant.is_none_or(|p|p.recipe!=m.recipe ||
                    !crate::tech_pm::industrial::installation_valid(p.registered_key(),&m.id)){return None;}
                if !m.required_technologies().any(|id| tree[id].category == category) {
                    return None;
                }
                let status = if line.is_some_and(|l| l.current_id() == m.id) {
                    self.last_production_close(owner).map_or(MethodStatus::Installed,
                        |(day, batches)| MethodStatus::Produced { day, batches })
                } else if line
                    .and_then(|l| l.retrofit())
                    .is_some_and(|j| j.target_id == m.id)
                {
                    MethodStatus::Converting
                } else {
                    if !upgrade.is_some_and(|(plant, from)| self.research_conversion(plant, from, m)) {
                        return None;
                    }
                    let researching = m.required_technologies().any(|id| current == Some(id));
                    if !m.unlocked(self.clock, |id| {
                        current == Some(id) || self.technology_known_by(owner, id, self.clock.current_day())
                    }) {
                        return None;
                    }
                    if researching {
                        MethodStatus::Researching
                    } else {
                        MethodStatus::Mastered
                    }
                };
                Some((m, status))
            })
            .collect()
    }

    pub fn submit_research_order(&mut self, order: &ResearchOrder) -> io::Result<()> {
        if !self.may_direct_research(&order.owner) {
            return Err(invalid("当前无权签署该组织研究命令"));
        }
        if self.autonomous_research_paused(&order.owner) != order.was_paused {
            return Err(invalid("自主研究状态已变更，请刷新"));
        }
        if self.research_progress(&order.owner).map(|p| p.technology) != order.previous.as_deref() {
            return Err(invalid("研究项目已变更，请刷新"));
        }
        if order.toggle {
            if order.previous.is_some() || order.project.is_some() {
                return Err(invalid("有在研项目时不能切换自主研究"));
            }
            self.technology.research.entry(order.owner.clone()).or_default()
                .autonomous_research_paused = !order.was_paused;
            return Ok(());
        }
        match &order.project {
            Some(id) => self.switch_research(&order.owner, id),
            None => self.cancel_research(&order.owner),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;
    use Category::{AgriculturePopulation as Agriculture, Industry};

    #[test]
    fn personal_tech_office_and_company_secrets_are_separate() -> io::Result<()> {
        let bootstrap = WorldBootstrap::load()?;
        let mut world = bootstrap.create("german_empire")?;
        let government = "organization:gov_german_empire";
        let shop = "organization:opening_berlin_merchant";
        assert!(!world.player_controls_research(government));
        assert!(world.player_organization_technology(shop, Industry).is_none());
        world.accept_organization_partnership(shop)?;
        world.fund_research_fixture(shop, 500);
        assert!(world.player_technology(Industry).iter().any(|r| r.owner == shop));
        assert!(world
            .player_organization_technology(shop, Industry)
            .unwrap()
            .known
            .is_empty());
        assert!(world
            .player_organization_technology(shop, Industry)
            .unwrap()
            .methods
            .is_empty());
        assert!(world.player_technology_name(government, "ironworks").is_none());
        assert!(world
            .player_technology_name("state:german_empire", "ironworks")
            .is_none());
        assert!(world.switch_research(government, "abrasive_wheels").is_err());
        assert!(world.switch_research(shop, "machine_tools").is_err());
        let before = world.player_organization_technology(shop, Industry).unwrap();
        let pause = before.autonomy.unwrap();
        let old_order = before.order.unwrap();
        let firm = world.organization(shop).unwrap().firm.clone().unwrap();
        let cash = |w: &InitialWorld| w.ledger.default_account(&firm).unwrap().cash;
        let initial = cash(&world);
        world.submit_research_order(&pause)?;
        assert!(world.submit_research_order(&pause).is_err());
        assert!(world.submit_research_order(&old_order).is_err());
        let paused = world.player_organization_technology(shop, Industry).unwrap();
        assert!(paused.paused);
        let resume = paused.autonomy.unwrap();
        world.submit_research_order(&resume)?;
        assert!(!world.autonomous_research_paused(shop));
        assert_eq!(cash(&world), initial);
        world.switch_research(shop, "metric_standards")?;
        assert!(world.submit_research_order(&pause).is_err());
        let record = world.player_organization_technology(shop, Industry).unwrap();
        assert_eq!(record.active.unwrap().0.technology, "metric_standards");
        assert!(record.methods.is_empty() && record.autonomy.is_none());
        let cancel = record.order.unwrap();
        let mut restored = bootstrap.restore_native(serde_json::from_value(world.snapshot())?)?;
        assert!(restored
            .player_organization_technology(shop, Industry)
            .unwrap()
            .active
            .is_some());
        restored.submit_research_order(&cancel)?;
        assert!(restored.submit_research_order(&cancel).is_err());
        assert!(restored
            .player_organization_technology(shop, Industry)
            .unwrap()
            .methods
            .is_empty());
        let order = restored
            .player_organization_technology(shop, Industry)
            .unwrap()
            .order
            .unwrap();
        restored.submit_research_order(&order)?;
        assert!(restored.submit_research_order(&order).is_err());
        restored.player = "person:formal_generated_british_isles_1900_0001".into();
        assert!(restored.player_organization_technology(shop, Industry).is_none());
        assert!(restored.cancel_research(shop).is_err());
        assert!(restored.research_progress(shop).is_some());
        Ok(())
    }

    #[test]
    fn personal_tech_only_shows_own_completed_or_active_work() -> io::Result<()> {
        let bootstrap = WorldBootstrap::load()?;
        for country in ["german_empire", "empire_of_japan", "united_states_1900"] {
            let mut world = bootstrap.create_sovereign(country)?;
            let owner = format!("organization:gov_{country}");
            let rival = "organization:gov_qing_empire";
            world.fund_research_fixture(rival, 500);
            world.start_research(rival, "vital_registers")?;
            assert!(world.player_organization_technology(rival, Agriculture).is_none());
            assert!(world
                .player_organization_technology("organization:standard_oil_nj", Industry)
                .is_none());
            let records = world.player_technology(Agriculture);
            let ours = records.iter().find(|r| r.owner == owner).unwrap();
            assert!(ours.known.iter().any(|(id, _)| *id == "field_trials"));
            assert!(ours.known.iter().all(|(id, _)| *id != "mendelian_breeding"));
            assert!(ours.methods.is_empty(), "the treasury owns no wheat farm");
            assert!(ours.methods.iter().all(|(m, _)| m.id != "farm_wheat.spring"));
            assert!(!records.iter().any(|r| r.owner == rival));
        }
        Ok(())
    }

    #[test]
    fn tech_panel_paid_refinery_project_only_reveals_its_own_method() -> io::Result<()> {
        let mut world = WorldBootstrap::load()?.create("german_empire")?;
        let owner = "organization:standard_oil_nj";
        let unauthorized = "organization:opening_berlin_merchant";
        let days = crate::calendar::year_start_day(1913) - crate::calendar::year_start_day(1900);
        world.clock.advance_minutes(days * MINUTES_PER_DAY)?;
        let rows = |w: &InitialWorld| w.organization_method_rows(owner, Industry,
            w.research_progress(owner).map(|r| r.technology));
        assert!(rows(&world).iter().all(|(m, _)| m.id != "oil_refinery.cracking"));
        world.start_research(owner, "refinery_cracking")?;
        assert!(world.player_organization_technology(owner, Industry).is_none());
        assert!(rows(&world).iter().any(|(m, s)| m.id == "oil_refinery.cracking" && *s == MethodStatus::Researching));
        assert!(world.organization_method_rows(unauthorized, Industry, None).is_empty());
        let duration = world.technologies()["refinery_cracking"].research_days;
        world.clock.advance_minutes(i64::from(duration) * MINUTES_PER_DAY)?;
        world.settle_research_day(world.clock);
        assert!(rows(&world).iter().any(|(m, s)| m.id == "oil_refinery.cracking" && *s == MethodStatus::Mastered));
        assert!(rows(&world).iter().any(|(m, s)| m.id == "oil_refinery" && *s == MethodStatus::Installed));
        Ok(())
    }

    #[test]
    fn personal_tech_restores_build_490_lines_without_masking_partial_loss() -> io::Result<()> {
        let bootstrap = WorldBootstrap::load()?;
        let world = bootstrap.create("united_states_1900")?;
        let firms: Vec<_> = world
            .industrial_plants()
            .filter(|(p, _)| p.recipe == "oil_refinery")
            .map(|(p, _)| p.firm())
            .collect();
        assert!(firms.len() >= 2);
        let mut legacy = world.snapshot();
        for (i, firm) in firms.iter().enumerate() {
            assert!(legacy["production_methods"]
                .as_object_mut()
                .unwrap()
                .remove(firm)
                .is_some());
            if i == 0 {
                assert!(bootstrap
                    .restore_native(serde_json::from_value(legacy.clone())?)
                    .is_err());
            }
        }
        let restored = bootstrap.restore_native(serde_json::from_value(legacy)?)?;
        for firm in firms {
            assert_eq!(
                restored.production_method(&firm).unwrap().current_id(),
                "oil_refinery"
            );
            assert!(restored.player_production_method(&firm).is_none());
        }
        Ok(())
    }

    #[test]
    fn personal_tech_new_discoveries_do_not_transfer_to_domestic_plants() -> io::Result<()> {
        let mut world = WorldBootstrap::load()?.create("german_empire")?;
        let gov = "organization:gov_german_empire";
        let mill = "organization:fried_krupp";
        assert!(world.technology_known_by(mill, "ironworks", 0));
        assert!(!world.technology_known_by(mill, "cream_separator", 0));
        assert!(world.technology_known_by(gov, "cream_separator", 0));
        world.fund_research_fixture(gov, 500);
        world.start_research(gov, "census_tabulation")?;
        let mut boundary = world.clock;
        boundary.advance_minutes(
            i64::from(world.technologies()["census_tabulation"].research_days) * MINUTES_PER_DAY,
        )?;
        world.settle_research_day(boundary);
        assert!(world.technology_known_by(gov, "census_tabulation", boundary.current_day()));
        assert!(!world.technology_known_by(mill, "census_tabulation", boundary.current_day()));
        Ok(())
    }
}
