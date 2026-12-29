use super::*;

#[path = "organization_finance.rs"]
mod organization_finance;
use crate::org_core::{Charter, Distribution, Faction, Holdings, Kind, Org, Percent, Power, Succession};

fn command_organization(id: OrgId, kind: Kind) -> io::Result<Org> {
    let half = Percent::new(50)?;
    let faction = Faction {
        control: half, discontent: Percent::default(), traits: Default::default(),
    };
    Org::new(Holdings::Organization(id), kind, Charter {
        power: Power::Command,
        succession: Succession::Appointment,
        distribution: Distribution::Budget { law: None },
        openness: Percent::new(100)?,
    }, vec![faction; 2])
}

impl ArmyBook {
    pub(super) fn on_tactical_loss(&mut self, organizations: &mut Organizations, event: TacticalLoss) {
        Self::react_to_losses(organizations, &event);
        const MAX_NOTICES: usize = 128;
        if self.tactical_losses.len() >= MAX_NOTICES { self.tactical_losses.pop_front(); }
        self.tactical_losses.push_back(event);
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn change_military_parent(&mut self, unit: &OrgId, government: &OrgId) -> io::Result<()> {
        self.ensure_military_parent(government)?;
        self.org_registry.reparent_military(unit, government)?;
        self.org_registry.withdraw_superior_office(unit, self.clock.current_day());
        Ok(())
    }
    pub(super) fn ensure_military_parent(&mut self, parent: &OrgId) -> io::Result<()> {
        if self.org_registry.get(parent).is_err() {
            self.org_registry.insert(command_organization(parent.clone(), Kind::CentralGovernment)?, None)?;
            if self.regime_government(parent.as_str()).is_some() {
                self.initialize_organization_office(parent.as_str());
            }
        }
        Ok(())
    }

    pub(super) fn register_military_org(&mut self, id: &str, government: OrgId) -> io::Result<OrgId> {
        let unit = OrgId::military_unit(id);
        self.ensure_military_parent(&government)?;
        self.org_registry.insert(command_organization(unit.clone(), Kind::MilitaryUnit)?,
            Some((&government, Percent::new(100)?)))?;
        self.initialize_organization_office(id);
        Ok(unit)
    }
}

impl InitialWorld {
    pub fn military_organization(&self, id: &OrgId) -> Option<&Org> {
        self.org_registry.live(id).ok().filter(|row| row.kind() == Kind::MilitaryUnit)
    }

    pub(in crate::formal_bootstrap) fn migrate_legacy_army_organizations(&mut self) -> io::Result<()> {
        let legacy: Vec<_> = self.armies.units.iter()
            .filter(|(_, army)| army.organization.as_str().is_empty())
            .map(|(id, army)| (id.clone(), army.government.clone())).collect();
        for (id, government) in legacy {
            let owner = self.military_parent_id(&government)?;
            let unit = self.register_military_org(&id, owner)?;
            if self.political_successor(&government).is_some() {
                self.org_registry.set_parent_control(&unit, Percent::default())?;
                self.armies.pending.retain(|key| key != &id);
                self.armies.units.get_mut(&id).unwrap().destination = None;
            }
            self.armies.units.get_mut(&id).expect("listed army").organization = unit;
        }
        // Old slots recorded both underground and announced guerrillas as
        // Guerrilla. The saved charter is the only evidence of which was
        // visible. Keep it intact and remember that projection separately.
        if self.armies.field_visibility.is_empty() {
            for (id, order) in &self.armies.directives {
                if order.posture != ArmyPosture::Guerrilla { continue; }
                let army = self.armies.units.get(id).ok_or_else(|| invalid("unknown directive unit"))?;
                let row = self.org_registry.live(&army.organization)?;
                let state = if row.charter().openness.get() < 50 {
                    FieldVisibility::Concealed
                } else {
                    FieldVisibility::Announced
                };
                self.armies.field_visibility.insert(id.clone(), state);
            }
        }
        Ok(())
    }
}
