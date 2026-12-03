//! The opt-in screenshot scenario. Its inputs are confined to the disposable audit world.
use super::{
    dynamic_crises::{CrisisKind, Indicators, Scope, Signal},
    organization_diplomacy::{DiplomaticAction, DiplomaticOrder, ProposalAssessment, TreatyKind},
    organization_registration::OrganizationRole,
    InitialWorld, WorldBootstrap,
};
use std::{collections::BTreeSet, io};

const FRANCE: &str = "country_fra";
const FRENCH_OFFICEHOLDER: &str = "person:historical_emile_loubet";
const FRENCH_GOVERNMENT: &str = "organization:gov_country_fra";
const BRITISH_GOVERNMENT: &str = "organization:gov_british_isles_1900";

pub struct AuditContent {
    pub deferred_events: BTreeSet<usize>,
    pub draft: io::Result<(DiplomaticOrder, ProposalAssessment)>,
    pub briefing: io::Result<()>,
}

pub fn prepare(bootstrap: &WorldBootstrap) -> io::Result<(InitialWorld, AuditContent)> {
    let mut world = bootstrap.create_sovereign(FRANCE)?;
    if world.player().id != FRENCH_OFFICEHOLDER
        || !world.can_read_opening_language()
        || !world.can_read_language(wwo_character_core::Language::French)
        || world.player_organization_role(FRENCH_GOVERNMENT) != Some(OrganizationRole::Officeholder)
    {
        return Err(io::Error::other("the visual audit requires the literate French officeholder"));
    }

    let briefing = prepare_briefing(&mut world);
    let mut deferred_events = BTreeSet::new();
    while let Some(index) = world.pending_player_event_index(&deferred_events) {
        deferred_events.insert(index);
    }

    let order = DiplomaticOrder {
        id: "visual_audit_france_britain_trade".into(),
        issuer: FRENCH_GOVERNMENT.into(),
        counterparty: BRITISH_GOVERNMENT.into(),
        decision: DiplomaticAction::Conclude { treaty: TreatyKind::TradeAgreement, until_day: None },
    };
    let draft = world.assess_proposal(&order).map(|assessment| (order, assessment));
    Ok((world, AuditContent { deferred_events, draft, briefing }))
}

fn prepare_briefing(world: &mut InitialWorld) -> io::Result<()> {
    // Declared scenario inputs for a steel monopoly, using a registered producer.
    // No clock advance, market modification or diplomatic decision is required.
    let producer = world.industrial_plants().find(|(plant, _)| {
        plant.polity == FRANCE && plant.outputs.contains_key("steel")
            && plant.organization() == "organization:schneider_cie"
    }).ok_or_else(|| io::Error::other("the audit steel producer is missing"))?.0.organization();
    world.install_audit_crisis(Signal {
        kind: CrisisKind::IndustrialMonopoly,
        scope: Scope::Commodity { unit: FRANCE.into(), good: "steel".into() },
        government: FRENCH_GOVERNMENT.into(),
        center: None,
        leader: Some(producer),
        indicators: Indicators { concentration_bp: 7200, price_bp: 14_000, ..Default::default() },
        stressed: true,
        recovered: false,
    })?;
    let crisis = world.player_active_crises().find(|row| row.signal.kind == CrisisKind::IndustrialMonopoly)
        .ok_or_else(|| io::Error::other("the audit crisis is not visible to the French officeholder"))?;
    if !world.world_telegraph().query(Default::default()).any(|row| row.source_id == crisis.reference()) {
        return Err(io::Error::other("the audit crisis did not publish a formal dispatch"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn french_opening_has_capture_ready_content() {
        let (world, audit) = prepare(&WorldBootstrap::load().unwrap()).unwrap();
        audit.briefing.unwrap();
        assert_eq!(world.player().id, FRENCH_OFFICEHOLDER);
        assert!(world.can_read_opening_language());
        assert!(world.can_read_language(wwo_character_core::Language::French));
        assert_eq!(world.clock().snapshot().total_minutes, 0);
        let crisis = world.player_active_crises().next().unwrap();
        assert!(world.player_crisis_options(crisis.id, 2500).iter()
            .any(|option| option.decision.is_some() && option.disabled_reason.is_none()));
        assert!(world.world_telegraph().query(Default::default())
            .any(|dispatch| dispatch.source_id == crisis.reference()));
        assert_eq!(world.pending_player_event_index(&audit.deferred_events), None);
        let (order, assessment) = audit.draft.unwrap();
        assert_eq!(order.issuer, FRENCH_GOVERNMENT);
        assert_eq!(order.counterparty, BRITISH_GOVERNMENT);
        assert_eq!(assessment.chips.len(), 4);
    }
}
