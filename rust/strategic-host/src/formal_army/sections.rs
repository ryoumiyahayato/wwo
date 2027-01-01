//! The special issue is a subset of modern small arms, never another store.
//! Reserve one section in eight for each specialist role (simulation scale).
use super::*;
use super::rearm::Rapid;

pub(super) const SPECIAL:[&str;4]=["light_machine_guns","submachine_guns","anti_tank_rifles","infantry_anti_tank_weapons"];

#[derive(Clone,Copy,Default,Debug,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Sections {
    #[serde(skip_serializing_if="Rapid::empty")]
    pub(super) rapid:Rapid,
    #[serde(deserialize_with="section_array")]
    counts:[i64;4],
    #[serde(deserialize_with="section_array")]
    dates:[i64;4],
    #[serde(default,skip_serializing_if="Option::is_none")]
    heavy:Option<(i64,i64)>, // designation day, pairs of complete field sets
}

// The first two roles retain their original positions in saved issues.
fn section_array<'de,D:serde::Deserializer<'de>>(d:D)->Result<[i64;4],D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Array { Current([i64;4]), Three([i64;3]), Prior([i64;2]) }
    Ok(match Array::deserialize(d)? {
        Array::Current(v)=>v, Array::Three([a,b,c])=>[a,b,c,0], Array::Prior([a,b])=>[a,b,0,0],
    })
}

impl Sections {
    pub(super) fn empty(&self)->bool { self.counts==[0;4] && self.dates==[0;4] && self.heavy.is_none() && self.rapid.empty() }
    pub(super) fn total(&self)->i64 { self.counts.iter().copied().fold(self.rapid.total(),i64::saturating_add) }
    pub(super) fn valid(&self,rifles:i64,sets:i64)->bool {
        if self.heavy.is_some_and(|(d,n)|d<=0 || n<=0 || n>sets/4)
            || self.counts[3]>sets/2-self.heavy_count()*2 {return false;}
        self.total()<=rifles && self.counts.iter().zip(self.dates).all(|(&n,d)|
            (n==0 && d==0) || (n>0 && d>0 && n<=rifles))
    }
    pub(super) fn heavy_count(&self)->i64 {self.heavy.map_or(0,|(_,n)|n)}
    pub(super) fn reserved(&self)->i64 {self.heavy_count()*2+self.counts[3]}
    pub(super) fn retain(&mut self,mut rifles:i64,sets:i64) {
        if let Some((d,n))=self.heavy {
            self.heavy=(sets>=4).then_some((d,n.min(sets/4)));
        }
        self.counts[3]=self.counts[3].min(sets/2-self.heavy_count()*2);
        for (n,d) in self.counts.iter_mut().zip(&mut self.dates) {
            *n=(*n).min(rifles);
            rifles-=*n;
            if *n==0 {*d=0;}
        }
        self.rapid.retain(rifles);
    }
    fn fill(&mut self,mut quota:i64,day:i64,limits:[i64;4])->i64 {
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
    pub(super) fn section_strength(&self)->[u64;4] {
        let c=self.effective_composition();
        let issue=self.ordnance.pattern_issue;
        let mut available=(issue.rifles.max(0) as u64).saturating_sub(c.cavalry).min(c.infantry);
        let mut active=issue.sections.counts.map(|n|{
            let assigned=(n.max(0) as u64).min(c.infantry/8).min(available);
            available-=assigned;
            assigned
        });
        active[3]=active[3].min(self.complete_sets().saturating_sub(issue.sections.heavy_count() as u64*2));
        active
    }
}

impl InitialWorld {
    pub(super) fn section_knowledge(&self,owner:&str,day:i64)->[bool;4] {
        SPECIAL.map(|id|day>0 && self.technology_known_by(owner,id,day-1))
    }
    pub(super) fn valid_sections(&self,a:&StrategicArmy)->bool {
        let s=a.ordnance.pattern_issue.sections;
        s.rapid.valid(self,&a.government) && s.heavy.is_none_or(|(day,_)|day<=self.clock.current_day()
            && self.technology_known_by(&a.government,"heavy_howitzers",day-1))
            && s.dates.into_iter().zip(SPECIAL).all(|(day,id)|day==0 || day<=self.clock.current_day()
            && self.technology_known_by(&a.government,id,day-1))
    }
    pub(super) fn designate_sections(a:&mut StrategicArmy,day:i64,knows:[bool;4],quota:i64)->i64 {
        let c=a.effective_composition();
        let sets=a.complete_sets() as i64;
        let issue=&mut a.ordnance.pattern_issue;
        let eligible=(issue.rifles as u64).saturating_sub(c.cavalry).min(c.infantry) as i64;
        let room=(eligible-issue.sections.total()).max(0);
        let mut limits=knows.map(|yes|if yes {(c.infantry/8) as i64} else {0});
        limits[3]=limits[3].min((sets-issue.sections.heavy_count()*2).max(0));
        issue.sections.fill(quota.min(room),day,limits)
    }
}

impl StrategicArmy {
    pub(super) fn complete_sets(&self)->u64 {
        self.issued_field_sets().saturating_sub(u64::from(self.condition.mounted_job.is_some()))
    }

    pub(super) fn issued_field_sets(&self)->u64 {
        let o=&self.ordnance;
        let stock=|g:&str|o.equipment_milli.get(g).copied().unwrap_or(0).max(0);
        let sets=o.pattern_issue.field_sets.min(stock("machinery")).max(0)/2;
        self.effective_composition().artillery.min(sets.min(stock("steel")/30) as u64)
    }

    // Two artillery posts, four machinery and sixty steel per heavy battery.
    // Limit conversions to half the artillery, and only on new physical issue.
    pub(super) fn assign_heavy(&mut self,day:i64,issued:i64)->i64 {
        let sets=self.complete_sets() as i64;
        let limit=(self.effective_composition().artillery/4) as i64;
        let s=&mut self.ordnance.pattern_issue.sections;
        let n=(issued/4).min((sets-s.reserved())/2).min(limit-s.heavy_count());
        if n<=0 {return 0;}
        s.heavy=Some((day,s.heavy_count()+n));
        n*4
    }

    pub(super) fn deployed_heavy(&self,day:i64)->u64 {
        self.ordnance.pattern_issue.sections.heavy.filter(|(d,_)|*d<=day-2)
            .map_or(0,|(_,n)|(n as u64).min(self.complete_sets()/2))
    }
}
