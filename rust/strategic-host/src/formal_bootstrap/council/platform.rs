//! A personal campaign pays the existing time, contact and exposure costs.
//! Its result is a faction's willingness to bring one question to the body.
//! Earlier personal actions remain replayable before the first adoption.
use super::*;
use crate::formal_bootstrap::character_actions::shift_ideology;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Adoption {
    day: i64,
    previous: [u16;5],
    axis: Ideology,
    enacted: [u16;5],
}

impl Adoption {
    pub(super) fn validate(&self, today: i64) -> io::Result<()> {
        if !(0..=today).contains(&self.day) || self.previous == self.enacted
            || shift_ideology(self.previous,self.axis,250)? != self.enacted {
            return Err(invalid("组织纲领变化与原始份额不符"));
        }
        Ok(())
    }
}

impl Ideology {
    pub fn council_label(self) -> &'static str {
        match self {
            Self::Conservative => "保守", Self::Liberal => "自由", Self::Nationalist => "民族",
            Self::Socialist => "社会主义", Self::Militarist => "军国",
        }
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn enacted_programme(&self, raw: &str) -> Option<[u16;5]> {
        let id = OrgId::new(raw).ok()?;
        self.org_registry.councils.sessions.get(&id)?.programme.as_ref().map(|p| p.enacted)
    }

    pub(super) fn next_programme(&self, id: &OrgId, axis: Ideology) -> io::Result<Adoption> {
        let previous = self.organization_policy_bps(id.as_str())
            .ok_or_else(|| invalid("该组织没有独立登记的政治纲领"))?;
        let enacted = shift_ideology(previous, axis, 250)?;
        if previous == enacted { return Err(invalid("本项已达上限")); }
        Ok(Adoption { day: self.clock.current_day(), previous, axis, enacted })
    }

    pub(super) fn adopt_programme(&mut self, id: &OrgId, axis: Ideology) -> io::Result<()> {
        let updated = self.next_programme(id,axis)?;
        self.chamber_mut(id).programme = Some(updated);
        Ok(())
    }

    pub(super) fn programme_preference(&self, id: &OrgId, axis: Ideology, grassroots: bool) -> i32 {
        let Some(bps) = self.organization_policy_bps(id.as_str()) else { return -50 };
        let index = IDEOLOGIES.iter().position(|a| *a == axis).unwrap();
        let continuity = i32::from(bps[index]) / 100 - 12;
        let alignment = match axis {
            Ideology::Socialist => if grassroots { 28 } else { -12 },
            Ideology::Conservative => if grassroots { -8 } else { 23 },
            Ideology::Liberal => 14,
            Ideology::Nationalist => 6,
            Ideology::Militarist => if grassroots { -22 } else { 5 },
        };
        continuity + alignment
    }

    pub(in crate::formal_bootstrap) fn secure_civic_hearing(
        &mut self, org: &str, actor: &str, measure: Measure
    ) -> io::Result<u64> {
        let id = OrgId::new(org)?;
        let row = self.meeting_body(&id)?;
        if !self.council_member(&id, actor) || !self.can_propose_faction_policy(org,actor) {
            return Err(invalid("会员资格或动员基础已经丧失"));
        }
        let influence = i32::from(self.organization_control_bps(org,actor)) / 200;
        let seats = row.factions().len();
        let mut eligible = Vec::new();
        for i in 0..seats {
            let value = self.preference(row,&Principal::Faction(i),(i+1)%seats,&measure);
            let score = if self.represents_faction(&id,i,actor) { 100 }
                else { value + influence - i32::from(row.factions()[i].discontent.get()) / 4 };
            if value > -25 && score >= 10 {
                eligible.push((std::cmp::Reverse(score),i));
            }
        }
        eligible.sort_unstable();
        if eligible.is_empty() { return Err(invalid("未获任何派系接纳")); }
        let mut message = invalid("本期无可提交议案");
        for (_,slot) in eligible {
            match self.draft_date(&id,slot,&measure) {
                Ok(date) => return Ok(self.commit_motion(&id,slot,measure,date)),
                Err(e) => message = e,
            }
        }
        Err(message)
    }

    pub(super) fn publish_election_result(&mut self, id: &OrgId, n: u64, person: &str) {
        let action = self.character_action_records()
            .find(|a| a.council_motion == Some(n) && a.actor == person)
            .map(|a| (a.id,a.place.clone()));
        if let Some((action_id,place)) = action {
            self.report_campaign(action_id,person,id.as_str(),&place,true);
        }
    }
}
