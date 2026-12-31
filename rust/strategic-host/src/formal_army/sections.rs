//! The special issue is a subset of modern small arms, never another store.
//! Reserve one section in eight for each specialist role (simulation scale).
use super::*;

pub(super) const SPECIAL:[&str;3]=["light_machine_guns","submachine_guns","anti_tank_rifles"];

#[derive(Clone,Copy,Default,Debug,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Sections {
    #[serde(deserialize_with="section_array")]
    counts:[i64;3],
    #[serde(deserialize_with="section_array")]
    dates:[i64;3],
}

// The first two roles retain their original positions in saved issues.
fn section_array<'de,D:serde::Deserializer<'de>>(d:D)->Result<[i64;3],D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Array { Current([i64;3]), Prior([i64;2]) }
    Ok(match Array::deserialize(d)? {
        Array::Current(v)=>v, Array::Prior([a,b])=>[a,b,0],
    })
}

impl Sections {
    pub(super) fn empty(&self)->bool { self.counts==[0;3] && self.dates==[0;3] }
    pub(super) fn total(&self)->i64 { self.counts.iter().copied().fold(0,i64::saturating_add) }
    pub(super) fn valid(&self,rifles:i64)->bool {
        self.total()<=rifles && self.counts.iter().zip(self.dates).all(|(&n,d)|
            (n==0 && d==0) || (n>0 && d>0 && n<=rifles))
    }
    pub(super) fn retain(&mut self,mut rifles:i64) {
        for (n,d) in self.counts.iter_mut().zip(&mut self.dates) {
            *n=(*n).min(rifles);
            rifles-=*n;
            if *n==0 {*d=0;}
        }
    }
    fn fill(&mut self,mut quota:i64,day:i64,limits:[i64;3])->i64 {
        let original=quota;
        for (i,limit) in limits.into_iter().enumerate() {
            let add=quota.min((limit-self.counts[i]).max(0));
            if add>0 {
                self.counts[i]+=add;
                self.dates[i]=day;
                quota-=add;
            }
        }
        original-quota
    }
}

impl StrategicArmy {
    pub(super) fn section_strength(&self)->[u64;3] {
        let c=self.effective_composition();
        let issue=self.ordnance.pattern_issue;
        let mut available=(issue.rifles.max(0) as u64).saturating_sub(c.cavalry).min(c.infantry);
        issue.sections.counts.map(|n|{
            let assigned=(n.max(0) as u64).min(c.infantry/8).min(available);
            available-=assigned;
            assigned
        })
    }
}

impl InitialWorld {
    pub(super) fn section_knowledge(&self,owner:&str,day:i64)->[bool;3] {
        SPECIAL.map(|id|day>0 && self.technology_known_by(owner,id,day-1))
    }
    pub(super) fn valid_sections(&self,a:&StrategicArmy)->bool {
        let s=a.ordnance.pattern_issue.sections;
        s.dates.into_iter().zip(SPECIAL).all(|(day,id)|day==0 || day<=self.clock.current_day()
            && self.technology_known_by(&a.government,id,day-1))
    }
    pub(super) fn designate_sections(a:&mut StrategicArmy,day:i64,knows:[bool;3],quota:i64)->i64 {
        let c=a.effective_composition();
        let issue=&mut a.ordnance.pattern_issue;
        let eligible=(issue.rifles as u64).saturating_sub(c.cavalry).min(c.infantry) as i64;
        let room=(eligible-issue.sections.total()).max(0);
        issue.sections.fill(quota.min(room),day,knows.map(|yes|if yes {(c.infantry/8) as i64} else {0}))
    }
}
