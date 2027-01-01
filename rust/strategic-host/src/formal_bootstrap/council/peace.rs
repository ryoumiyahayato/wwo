// A public request to the declaring government. Neither the filing nor
// the resolution can issue a diplomatic order or touch military funds.
use super::*;
use crate::formal_bootstrap::organization_diplomacy::{Conflict,DiplomaticAction};
use crate::formal_bootstrap::organization_registration::CivicLegality;

impl InitialWorld {
    pub(super) fn peace_petition(&self,raw:&str)->Option<Measure> {
        let civic=self.civic_organization(raw)?;
        let district=civic.district_id?;
        let effects=self.district_war_effects(district)?;
        if effects.draft_pressure_bp==0 || effects.antiwar_bp==0
            || self.civic_legality(raw)!=Some(CivicLegality::Legal) || !self.organization_operating(raw)
            || !self.organization(raw)?.kind.accepts_members() {return None;}
        let year=crate::calendar::date_at_day(self.clock.current_day()).0;
        if i64::from(self.research_foundation().society.topics.get("pacifism")?.reference_year)>year {return None;}
        let host=self.jurisdiction_controller(district)?;
        let state=self.administration().get(district)?;
        let polity=self.political_organization(host)?.opening_polity_id.as_deref()?;
        if state.legal_polity_id.as_deref()!=Some(polity) || !state.occupied_sites.is_empty()
            || state.occupation==crate::administrative::Occupation::Occupied {return None;}
        let enemy=self.active_opponent(host)?;
        if self.land_battle_record().and_then(|b|b.active_parties()).is_some_and(|(_,defender,..)|defender==host)
            || self.administration().occupied_districts().any(|(_,s)|s.legal_polity_id.as_deref()==Some(polity)
                && s.controlling_government_org_id.as_deref()!=Some(host)) {return None;}

        // Keep the declaration, not just the parties. A subsequent war
        // cannot inherit an earlier mandate. Exclude parallel defensive wars.
        let mut seen=BTreeSet::new();
        let mut declaration=None;
        for event in self.diplomatic_events().iter().rev() {
            let o=&event.order;
            let other=if o.issuer==host {o.counterparty.as_str()}
                else if o.counterparty==host {o.issuer.as_str()} else {continue};
            if !matches!(o.decision,DiplomaticAction::DeclareWar|DiplomaticAction::DefendAlly{..})
                || !seen.insert(other) || !self.bilateral_relation(host,other).is_some_and(|r|r.conflict==Conflict::War)
                {continue;}
            if o.issuer!=host || !matches!(o.decision,DiplomaticAction::DeclareWar) {return None;}
            if other==enemy {declaration=Some((o.id.clone(),event.minute));}
        }
        let (declaration,declared)=declaration?;
        // Another active war with no surviving declaration may be defensive.
        if self.government_roster().any(|g|!seen.contains(g.identity.id.as_str())
            && self.bilateral_relation(host,&g.identity.id).is_some_and(|r|r.conflict==Conflict::War)) {return None;}
        Some(Measure::PeacePetition{government:host.into(),opponent:enemy.into(),declaration,declared})
    }

    // Expired diplomatic history cannot authorize a new action. Retain
    // old motions for inspection even after the declaration rolls out.
    pub(super) fn valid_petition_record(&self,host:&str,enemy:&str,order:&str,minute:i64,opened:i64)->bool {
        if host==enemy || minute<0 || minute/crate::formal_clock::MINUTES_PER_DAY>opened
            || !crate::formal_bootstrap::local_id(order) || order.len()>200
            || [host,enemy].iter().any(|id|self.political_organization(id).is_none_or(|g|g.founded_minute>minute))
            {return false;}
        let log=self.diplomatic_events();
        log.iter().any(|e|e.minute==minute && e.order.id==order && e.order.issuer==host
            && e.order.counterparty==enemy && matches!(e.order.decision,DiplomaticAction::DeclareWar))
            || log.len()==crate::formal_bootstrap::organization_diplomacy::DIPLOMACY_WINDOW
                && log.first().is_some_and(|e|e.minute>=minute)
    }

    pub(super) fn petition_preference(&self,raw:&str,grassroots:bool)->i32 {
        let Some(effect)=self.civic_organization(raw).and_then(|c|c.district_id)
            .and_then(|d|self.district_war_effects(d)) else {return -50};
        let military=self.organization_policy_bps(raw).map_or(0,|v|i32::from(v[4])/100);
        (i32::from(effect.antiwar_bp)+i32::from(effect.draft_pressure_bp).min(2000))/100
            + if grassroots {10} else {-10} - military
    }
}
