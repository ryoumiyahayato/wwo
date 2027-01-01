//! A chapter can advocate a rate. Its membership cannot levy the tax,
//! appropriate public funds or set national law by changing its platform.
use super::*;
use super::super::organization_registration::{lifecycle::CivicState, parties::Policy};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum PolicyAxis { Duty, DomesticTax, Labour, Spending }

impl PolicyAxis {
    pub const ALL: [Self; 4] = [Self::Duty, Self::DomesticTax, Self::Labour, Self::Spending];

    pub fn label(self) -> &'static str {
        match self {
            Self::Duty => "进口关税",
            Self::DomesticTax => "国内税",
            Self::Labour => "劳工保护",
            Self::Spending => "公共支出",
        }
    }

    fn favour(self, current: u16, proposed: u16) -> bool {
        match self {
            Self::Duty | Self::DomesticTax => proposed < current,
            Self::Labour | Self::Spending => proposed > current,
        }
    }
}

impl InitialWorld {
    pub(super) fn check_position(&self, id: &str, axis: PolicyAxis, value: u16) -> io::Result<()> {
        let chapter = self.civic_chapter(id).ok_or_else(|| invalid("尚无登记政纲"))?;
        if chapter.state != CivicState::Active || value > 10_000 || chapter.platform.program[axis as usize] == value {
            return Err(invalid("分会休止、数值越界或主张未变"));
        }
        Ok(())
    }

    // The legacy coordinator entry point now requests a hearing. It cannot
    // adopt a platform or act as an unasked representative of another faction.
    pub(in crate::formal_bootstrap) fn refer_civic_position(
        &mut self, raw: &str, actor: &str, proposal: Policy,
    ) -> io::Result<()> {
        let id = OrgId::new(raw)?;
        let row = self.meeting_body(&id)?;
        let current = self.civic_chapter(raw).ok_or_else(|| invalid("缺少分会登记"))?.platform.program;
        let mut changed = PolicyAxis::ALL.into_iter().filter(|&axis| current[axis as usize] != proposal[axis as usize]);
        let axis = changed.next().ok_or_else(|| invalid("议案未提出变更"))?;
        if changed.next().is_some() { return Err(invalid("同案只能调整一项主张")); }
        let measure = Measure::Position(axis, proposal[axis as usize]);
        self.check_local_decision(&id, &measure)?;
        let slots = 0..row.factions().len();
        let sponsor = slots.clone().find(|&s| self.represents_faction(&id, s, actor))
            .or_else(|| slots.filter(|&s| !self.represents_faction(&id, s, &self.player))
                .filter_map(|s| {
                    let interest = self.issue_preference(row, &Principal::Faction(s), &measure);
                    (interest >= 15).then_some((interest, s))
                }).max().map(|(_, slot)| slot))
            .ok_or_else(|| invalid("没有派系同意发起，须先争取支持"))?;
        self.file_motion(&id, sponsor, measure).map(|_| ())
    }

    pub(super) fn position_preference(&self, id: &OrgId, axis: PolicyAxis, value: u16, grassroots: bool) -> i32 {
        let Some(chapter) = self.civic_chapter(id.as_str()) else { return -40 };
        let Some(reg) = self.chapter_registration(id.as_str()) else { return -40 };
        let i = axis as usize;
        let now = chapter.platform.program[i];
        let base = reg.platform.program[i];
        let public = self.last_policy_session(reg.anchor).filter(|r| r.voting > 0).map(|r| r.policy[i]);
        let closer = |v: u16| value.abs_diff(v) < now.abs_diff(v);
        let distance = i32::from(now.abs_diff(value));
        if grassroots {
            // The member bloc wants cheaper staples, lighter taxation and
            // stronger protections. Other blocs defend the signed programme
            // and may compromise towards a previously represented platform.
            let stance = if axis.favour(now, value) { 38 } else { -27 };
            stance - (distance / 500).min(15)
        } else if closer(base) { 42 }
        else if public.is_some_and(closer) { 27 }
        else if distance <= 250 { 10 }
        else { -30 }
    }

    pub(super) fn competing_position(&self, id: &OrgId, slot: usize, axis: PolicyAxis, value: u16) -> Option<Measure> {
        let old = self.civic_chapter(id.as_str())?.platform.program[axis as usize];
        if old.abs_diff(value) <= 250 { return None; }
        let next = if old > value { old - 250 } else { old + 250 };
        let measure = Measure::Position(axis, next);
        let row = self.meeting_body(id).ok()?;
        (self.issue_preference(row, &Principal::Faction(slot), &measure)
            > self.issue_preference(row, &Principal::Faction(slot), &Measure::Position(axis, value))).then_some(measure)
    }

    pub(super) fn chapter_request(&self, row: &Org) -> Option<(usize, Measure)> {
        self.chapter_request_except(row,None)
    }

    pub(super) fn chapter_request_except(&self,row:&Org,except:Option<PolicyAxis>)->Option<(usize,Measure)> {
        self.chapter_request_among(row,PolicyAxis::ALL.into_iter().filter(|&a|Some(a)!=except))
    }

    pub(super) fn chapter_request_among(&self,row:&Org,axes:impl Iterator<Item=PolicyAxis>)->Option<(usize,Measure)> {
        let id = row.id().as_str();
        let chapter = self.civic_chapter(id)?;
        let reg = self.chapter_registration(id)?;
        let last = self.last_policy_session(reg.anchor)?;
        if chapter.state != CivicState::Active || last.voting == 0 || !last.support.contains_key(id) { return None; }
        let axis = axes
            .filter(|&axis| !self.under_review_or_recent(row.id(), &Measure::Position(axis, 0)))
            .max_by_key(|&axis| {
            let i = axis as usize;
            chapter.platform.program[i].abs_diff(last.policy[i])
        })?;
        let (now, goal) = (chapter.platform.program[axis as usize], last.policy[axis as usize]);
        if now.abs_diff(goal) < 500 { return None; }
        let new = if now > goal { now - 250 } else { now + 250 };
        Some((0, Measure::Position(axis, new)))
    }
}
