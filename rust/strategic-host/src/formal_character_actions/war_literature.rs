use super::*;

#[derive(Clone,Copy,Serialize,Deserialize)]
pub(super) enum Voice { Mourning, Opposition, Valor }

impl Voice {
    pub(super) fn title(self)->&'static str {
        match self {
            Self::Mourning=>"悼念战友",
            Self::Opposition=>"反对继续战争",
            Self::Valor=>"记述战地英勇",
        }
    }
}

#[derive(Clone,Copy,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Memoir {
    pub(super) edition:i64,
    pub(super) signed:i64,
    pub(super) voice:Voice,
}

impl Memoir {
    pub(super) fn stamp(self)->String {format!("_war_{}_{}",self.signed,self.voice as u8)}
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn antiwar_reading_circle(&self,raw:&str)->bool {
        let Some((r,p))=self.current_reading(raw) else {return false};
        r.memoir.is_some_and(|m|matches!(m.voice,Voice::Opposition))
            && !p.closed && self.organization_operating(&p.organization)
            && self.civic_legality(&p.organization)==Some(CivicLegality::Legal)
            && self.seated_readers(raw,r,p).is_some_and(|v|v.len()>=2)
    }

    pub(super) fn memoir_open(&self,minute:i64)->bool {
        self.research_foundation().society.practices.get("war_literature").is_some_and(|r|
            i64::from(r.reference_year)<=crate::calendar::date_at_day(minute/MINUTES_PER_DAY).0
                && r.related_practices.is_empty() && r.related_research.is_empty())
    }

    pub(super) fn former_combat_editor(&self,p:&Publication)->bool {
        p.editor==self.player && self.player_service().is_none()
            && self.character_engine.field_career.as_ref().is_some_and(|r|
                r.person==p.editor && (r.wounded_retired || r.through_battle>0 && r.seniority>0))
            && self.news_editor(p) && self.character.system.literacy(&p.editor)
                .is_ok_and(|lit|lit.language().is_some_and(|lang|lit.can_write(lang)))
    }

    pub(super) fn memoir_valid(&self,p:&Publication,m:Memoir)->bool {
        m.signed>=p.founded_minute && m.signed>=0 && m.signed<m.edition
            && m.edition-m.signed<=ISSUE_INTERVAL && self.memoir_open(m.signed)
            && self.was_controller_at(&p.editor,m.signed)
    }

    pub(super) fn memoir_choice(&self,q:&Publication)->Vec<(String,String,Option<Memoir>)> {
        let signed=self.clock.snapshot().total_minutes;
        let edition=q.next_issue_minute;
        let id=q.action_id;
        if let Some(m)=self.pending_memoir(id,edition) {
            return vec![(format!("memoir:{id}:{edition}:withdraw{}",m.stamp()),
                format!("撤回下期个人战地回忆 · {}",m.voice.title()),None)];
        }
        if signed>=edition || edition-signed>ISSUE_INTERVAL || !self.memoir_open(signed)
            || !self.former_combat_editor(q) {return Vec::new();}
        [Voice::Mourning,Voice::Opposition,Voice::Valor].into_iter().map(|voice|
            (format!("memoir:{id}:{edition}:{}",voice as u8),
                format!("下期公刊 #{id} · 我的战地回忆 · {} · 个人署名，沿用原付印安排",voice.title()),
                Some(Memoir{edition,signed,voice}))).collect()
    }
}
