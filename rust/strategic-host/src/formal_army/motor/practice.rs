// A driver receipt names the actual unloading contact or the trained
// bridge party at dispatch. Subsequent changes of command do not alter it.
use super::*;

const GUN:&str="motorized_artillery";
const WORK:&str="mechanized_engineers";
const COUNT:usize=5;

#[derive(Clone,Serialize,Deserialize,Debug)]
#[serde(deny_unknown_fields)]
pub(super) enum Contact {
    Guns { point:[f64;2], sets:u64, training:u16 },
    Crew { army:String, edge:String, training:u16, shifts:i64 },
}

impl Contact {
    fn topic(&self)->&'static str {match self {Self::Guns{..}=>GUN,Self::Crew{..}=>WORK}}
    fn personnel(&self)->u64 {match self {Self::Guns{sets,..}=>*sets,Self::Crew{..}=>6}}
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    slot:String,run:u32,day:u32,personnel:u64,
    movement:Option<(MilitaryCell,[f64;2])>,
}

#[derive(Default,Serialize,Deserialize)]
#[serde(transparent)]
pub(super) struct Log(BTreeMap<String,BTreeMap<String,Vec<Note>>>);

impl Log {
    pub(super) fn empty(&self)->bool {self.0.is_empty()}
    pub(super) fn retained(&self)->BTreeSet<(&str,u32)> {
        self.0.values().flat_map(|r|r.values().flatten().map(|n|(n.slot.as_str(),n.run))).collect()
    }
    fn series(&self,owner:&str,id:&str)->&[Note] {
        self.0.get(owner).and_then(|r|r.get(id)).map_or(&[],Vec::as_slice)
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn motor_mastered(&self,owner:&str,id:&str,day:i64)->bool {
        let v=self.armies.motors.practice.series(owner,id);
        v.len()==COUNT && i64::from(v[COUNT-1].day)<=day
    }

    pub(in crate::formal_bootstrap) fn motor_evidence(&self,owner:&str)->impl Iterator<Item=(&str,usize,u32)> {
        self.armies.motors.practice.0.get(owner).into_iter().flat_map(|r|r.iter())
            .filter_map(|(id,v)|Some((id.as_str(),v.len(),v.last()?.day)))
    }

    fn motor_note_run(&self,n:&Note)->Option<&Run> {
        self.armies.motors.fleet.get(&n.slot)?.trips().find(|r|r.day==n.run)
    }

    fn clear_motor_trip(&self,slot:&str,r:&Run)->bool {
        let Some(v)=self.armies.motors.fleet.get(slot) else {return false};
        [r,&v.purchase].into_iter().all(|ticket|{
            let id=ticket.batch();
            self.motor_valid_run(ticket,true,false)
                && ["oil","driver","set","order"].iter().all(|part|!self.ledger.disputed(&format!("{id}:{part}")))
                && ticket.build.as_ref().is_none_or(|b|!self.ledger.disputed(&b.receipt))
        })
    }

    pub(in crate::formal_bootstrap) fn pending_motor_acceptance(&self,owner:&str,id:&str,day:i64)->bool {
        let v=self.armies.motors.practice.series(owner,id);
        v.len()+1==COUNT && (0..=crate::formal_bootstrap::ai::REVIEW_DAYS).contains(&(day-i64::from(v[COUNT-2].day)))
            && v.iter().all(|n|self.motor_note_run(n).is_some_and(|r|self.clear_motor_trip(&n.slot,r)))
    }

    fn motor_interval(&self,id:&str,n:&Note)->i64 {
        i64::from(self.technologies()[id].research_days.div_ceil((COUNT-1) as u16))*if n.personnel==1 {2} else {1}
    }

    fn motor_learning_open(&self,owner:&str,id:&str,day:i64)->bool {
        let b=&self.armies.motors.practice;
        let v=b.series(owner,id);
        v.len()<COUNT && self.research_committed_from(owner,id).is_none()
            && self.service_observation_allowed(owner,id,day) && !self.technology_known_by(owner,id,day)
            && v.last().is_none_or(|n|day-i64::from(n.day)>=self.motor_interval(id,n))
            && b.0.get(owner).is_none_or(|r|r.values().all(|rows|rows.last().is_none_or(|n|i64::from(n.day)<day)))
            && v.iter().all(|n|self.motor_note_run(n).is_some_and(|r|self.clear_motor_trip(&n.slot,r)))
    }

    pub(super) fn motor_contact(&self,l:&Load)->Option<Contact> {
        let day=self.clock.current_day();
        let a=self.armies.units.get(&l.army)?;
        if matches!(l.good.as_str(),"ammunition"|"steel"|"machinery") && a.equipped_personnel().1>0
            && a.condition.organization_bp>=7500 && a.condition.arrears_centimes==0
            && self.motor_learning_open(&l.owner,GUN,day) {
            return Some(Contact::Guns{point:a.point,sets:a.equipped_personnel().1,training:a.condition.organization_bp});
        }
        if !matches!(l.good.as_str(),"steel"|"machinery") || !self.motor_learning_open(&l.owner,WORK,day) {return None;}
        self.armies.units.iter().find_map(|(army,crew)|{
            if crew.government!=l.owner || self.engineer_site(army,crew)!=Some(l.station.as_str()) {return None;}
            let (edge,shifts)=self.trained_bridge_crew(army,day)?;
            Some(Contact::Crew{army:army.clone(),edge:edge.into(),training:crew.condition.organization_bp,shifts})
        })
    }

    pub(super) fn valid_motor_contact(&self,r:&Run)->bool {
        let l=&r.load;
        match &r.contact {
            None=>true,
            Some(Contact::Guns{point,sets,training})=>matches!(l.good.as_str(),"ammunition"|"steel"|"machinery")
                && *sets>0 && (7500..=10000).contains(training) && point.iter().all(|x|x.is_finite())
                && self.place_coordinates(&l.station).is_some_and(|p|ground_distance_metres(p,*point).ceil() as i64==l.metres),
            Some(Contact::Crew{army,edge,training,shifts})=>matches!(l.good.as_str(),"steel"|"machinery")
                && !army.is_empty() && *army!=l.army && (7500..=10000).contains(training) && *shifts>=2
                && self.transport.network().segment(edge).is_some_and(|e|e.from==l.station || e.to==l.station),
        }
    }

    pub(super) fn observe_motor_crew(&mut self,slot:&str) {
        let v=&self.armies.motors.fleet[slot];
        let r=v.latest.as_ref().unwrap_or(&v.purchase);
        let Some(Contact::Crew{..})=&r.contact else {return};
        if !self.clear_motor_trip(slot,r) {return;}
        let note=Note{slot:slot.into(),run:r.day,day:r.day,personnel:6,movement:None};
        let owner=r.load.owner.clone();
        self.armies.motors.practice.0.entry(owner).or_default().entry(WORK.into()).or_default().push(note);
    }

    pub(in crate::formal_bootstrap::army) fn observe_motor_march(&mut self,id:&str,goal:MilitaryCell,from:[f64;2]) {
        let day=self.clock.current_day();
        let b=&self.armies.motors;
        if b.fleet.is_empty() {return;}
        let a=&self.armies.units[id];
        if a.point==from || a.condition.organization_bp<7500 || a.equipped_personnel().1==0
            || a.condition.arrears_centimes!=0 || !self.home_commands_army(a) || !self.army_supplied_by_home(a)
            || self.military_refuses_orders(id) {return;}
        let owner=a.government.clone();
        let Some(note)=b.fleet.iter().find_map(|(slot,v)|{
            let r=v.latest.as_ref().unwrap_or(&v.purchase);
            if r.load.owner!=owner || r.load.army!=id || i64::from(r.day)+1!=day {return None;}
            let Contact::Guns{point,sets,..}=r.contact.as_ref()? else {return None};
            if *point!=from || *sets>a.equipped_personnel().1 || !self.clear_motor_trip(slot,r)
                || !self.motor_learning_open(&owner,GUN,day) {return None;}
            Some(Note{slot:slot.clone(),day:day as u32,run:r.day,personnel:*sets,movement:Some((goal,a.point))})
        }) else {return};
        self.armies.motors.practice.0.entry(owner).or_default().entry(GUN.into()).or_default().push(note);
    }

    pub(super) fn validate_motor_learning(&self)->io::Result<()> {
        let bad=||invalid("军车勤务观察与付款、工班或课题不符");
        let mut used=BTreeSet::new();
        for (owner,topics) in &self.armies.motors.practice.0 {
            let mut days=BTreeSet::new();
            if topics.is_empty() {return Err(bad());}
            for (id,v) in topics {
                let paid=self.research_committed_from(owner,id);
                if ![GUN,WORK].contains(&id.as_str()) || v.is_empty() || v.len()>COUNT
                    || v.len()==COUNT && paid.is_some() {return Err(bad());}
                for (i,n) in v.iter().enumerate() {
                    let day=i64::from(n.day);
                    let r=self.motor_note_run(n).ok_or_else(bad)?;
                    let c=r.contact.as_ref().ok_or_else(bad)?;
                    if !used.insert((&n.slot,n.run)) || !days.insert(day) || r.load.owner!=*owner
                        || c.topic()!=id || c.personnel()!=n.personnel || day>self.clock.current_day()
                        || !self.motor_valid_run(r,true,false) || !self.service_observation_allowed(owner,id,day)
                        || !self.service_observation_allowed(owner,id,i64::from(n.run))
                        || paid.is_some_and(|d|d<day)
                        || i>0 && day-i64::from(v[i-1].day)<self.motor_interval(id,&v[i-1]) {return Err(bad());}
                    match (c,n.movement) {
                        (Contact::Crew{..},None) if n.day==n.run=>{},
                        (Contact::Guns{point,..},Some((goal,to))) if i64::from(n.run)+1==day && strategic(goal)
                            && point!=&to && to.iter().all(|x|x.is_finite())=>{},
                        _=>return Err(bad()),
                    }
                }
            }
        }
        Ok(())
    }
}
