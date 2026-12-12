//! Display state for the speed selector. The world owns time progression.
use std::time::Instant;
// The five interior major marks in the clock-face artwork.
pub const ANGLES:[f32;5]=[165.,150.,135.,120.,105.];
pub const ANIMATION_DURATION: f32 = 0.24;
#[derive(Default)]
pub struct Mechanical {
 pub angle:Option<f32>, pub phase:f64, pub hidden:bool, pub serial:u64,
 pending:Option<(u64,f32)>, target:f32, from:f32, elapsed:f32, last:Option<Instant>,
}
impl Mechanical {
 pub fn moving(&self)->bool {self.elapsed<ANIMATION_DURATION && self.from!=self.target || self.pending.is_some()}
 pub fn selected(&self,confirmed:usize)->usize {if self.pending.is_some(){ANGLES.iter().position(|a|*a==self.target).unwrap_or(confirmed)}else{confirmed}}
 pub fn request(&mut self,index:usize,drag:Option<f32>)->u64 {
  if let Some(a)=drag {self.angle=Some(a);}
  self.serial+=1;self.aim(ANGLES[index]);self.pending=Some((self.serial,0.));self.serial
 }
 fn aim(&mut self,target:f32){
  if self.angle.is_none(){self.angle=Some(target);}
  self.from=self.angle.unwrap();self.target=target;self.elapsed=0.;
 }
 pub fn update(&mut self,now:Instant,index:usize,ack:u64,drag:Option<f32>,speed:u32){
  let dt=self.last.replace(now).map_or(0.,|t|now.duration_since(t).as_secs_f32().min(0.1));
  self.serial=self.serial.max(ack);
  self.phase+=f64::from(dt)*f64::from(speed)*0.075;
  if self.angle.is_none(){self.aim(ANGLES[index]);}
  if let Some((id,age))=self.pending {
   if ack>=id || age>2. {self.pending=None;} else {self.pending=Some((id,age+dt));}
  }
  if let Some(a)=drag {self.angle=Some(a);self.from=a;self.elapsed=0.;return;}
  if self.pending.is_none() && self.target!=ANGLES[index]{self.aim(ANGLES[index]);}
  self.elapsed=(self.elapsed+dt).min(ANIMATION_DURATION);let t=self.elapsed/ANIMATION_DURATION;let ease=1.-(1.-t).powi(3);
  self.angle=Some(self.from+(self.target-self.from)*ease);
 }
}
#[cfg(test)] mod tests {
 use super::*;
 #[test] fn aligned_release_and_repeated_confirmation_never_move_the_hand(){
  let mut m=Mechanical::default();let t=Instant::now();m.update(t,0,0,None,0);
  m.update(t+std::time::Duration::from_millis(10),0,0,Some(ANGLES[1]),0);
  let id=m.request(1,Some(ANGLES[1]));
  for (ms,index,ack) in [(20,0,0),(60,0,0),(120,1,id),(200,1,id),(300,1,id)] {
   m.update(t+std::time::Duration::from_millis(ms),index,ack,None,1);
   assert_eq!(m.angle,Some(ANGLES[1]));
  }
 }
 #[test] fn release_stale_ack_pause(){
  let mut m=Mechanical::default();let t=Instant::now();
  m.update(t,0,0,None,0);let id=m.request(4,Some(108.));
  m.update(t+std::time::Duration::from_millis(60),0,0,None,0);
  assert!(m.angle.unwrap()<108. && m.angle.unwrap()>ANGLES[4]);
  assert!(m.moving());
  m.update(t+std::time::Duration::from_millis(160),4,id,None,4);
  m.update(t+std::time::Duration::from_millis(260),4,id,None,4);assert_eq!(m.angle,Some(ANGLES[4]));
  let p=m.phase;m.update(t+std::time::Duration::from_millis(310),0,id,None,0);assert_eq!(m.phase,p);
 }
 #[test] fn drag_and_rejection(){
  let mut m=Mechanical::default();let t=Instant::now();
  m.update(t,0,0,Some(110.),1);assert_eq!(m.angle,Some(110.));let id=m.request(3,Some(110.));
  for ms in [80,160,250] {m.update(t+std::time::Duration::from_millis(ms),0,id,None,0);}
  assert_eq!(m.angle,Some(ANGLES[0]));
 }
 #[test] fn newest_request_wins_during_rapid_changes(){
  let mut m=Mechanical::default();let t=Instant::now();m.update(t,0,0,None,0);
  let old=m.request(1,None);let newest=m.request(4,None);
  m.update(t+std::time::Duration::from_millis(90),1,old,None,1);
  let a=m.angle.unwrap();
  assert!(a<ANGLES[0] && a>ANGLES[4]);assert_eq!(m.selected(1),4);
  for ms in [180,260] {m.update(t+std::time::Duration::from_millis(ms),4,newest,None,4);}
  assert_eq!(m.angle,Some(ANGLES[4]));
 }
 #[test] fn cancel_drag_and_lost_request_restore_confirmed(){
  let mut m=Mechanical::default();let t=Instant::now();m.update(t,0,0,None,0);
  m.update(t+std::time::Duration::from_millis(10),0,0,Some(120.),0);
  for ms in [90,180,270] {m.update(t+std::time::Duration::from_millis(ms),0,0,None,0);}
  assert_eq!(m.angle,Some(ANGLES[0]));
  m.request(3,None);
  for i in 3..=26 {m.update(t+std::time::Duration::from_millis(i*100),0,0,None,0);}
  assert_eq!(m.angle,Some(ANGLES[0]));
 }
 #[test] fn discrete_speed_change_animates_with_cubic_ease_out(){
  let mut m=Mechanical::default();let t=Instant::now();m.update(t,0,0,None,0);
  let id=m.request(4,None);
  assert!(m.moving());
  m.update(t+std::time::Duration::from_millis(80),4,id,None,4);
  m.update(t+std::time::Duration::from_millis(120),4,id,None,4);
  let mid=m.angle.unwrap();
  // Halfway at t=0.5, cubic ease-out is past linear midpoint toward ANGLES[4].
  let linear_mid=(ANGLES[0]+ANGLES[4])*0.5;
  assert!(mid<linear_mid && mid>ANGLES[4]);
  m.update(t+std::time::Duration::from_millis(200),4,id,None,4);
  m.update(t+std::time::Duration::from_millis(260),4,id,None,4);
  assert!(!m.moving());
  assert_eq!(m.angle,Some(ANGLES[4]));
 }
 #[test] fn phase_speed_ratios_and_pause_resume(){
  let t=Instant::now();let mut m=Mechanical::default();m.update(t,0,0,None,0);
  m.update(t+std::time::Duration::from_millis(100),1,0,None,1);let one=m.phase;
  m.update(t+std::time::Duration::from_millis(200),2,0,None,2);assert!((m.phase-one*3.).abs()<1e-8);
  m.update(t+std::time::Duration::from_millis(300),3,0,None,3);assert!((m.phase-one*6.).abs()<1e-8);
  m.update(t+std::time::Duration::from_millis(400),4,0,None,4);assert!((m.phase-one*10.).abs()<1e-8);
  m.update(t+std::time::Duration::from_millis(500),0,0,None,0);assert!((m.phase-one*10.).abs()<1e-8);
  m.update(t+std::time::Duration::from_millis(600),1,0,None,1);assert!((m.phase-one*11.).abs()<1e-8);
 }

}
