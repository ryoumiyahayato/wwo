//! Volatile instrumentation of one native date rollover. No world/save state.
use crate::{build_identity, timeline::Date};
use std::{sync::{Arc, OnceLock, atomic::{AtomicU64, Ordering}}, time::{Instant, SystemTime, UNIX_EPOCH}};
use wwo_map_lab::{formal_clock::GameClock, runtime_perf};
static NEXT: AtomicU64 = AtomicU64::new(1);
static RUN: OnceLock<u128> = OnceLock::new();

#[derive(Default)]
pub(crate) struct Work {
    pub enter: OnceLock<Instant>,
    pub publish_done: OnceLock<Instant>,
    pub ready_notice: OnceLock<Instant>,
}
#[derive(Default)]
pub(crate) struct Panel {
    pub enter: OnceLock<Instant>,
    pub leave: OnceLock<Instant>,
}
struct Sample {
    seq: u64, generation: u64, from: i64, target: i64, old: Date, new: Date, speed: i64,
    sent: Instant, work: Arc<Work>, received: Option<Instant>, adopted_minute: Option<u64>, published: Option<Instant>,
    badge: Option<Instant>, frame: Option<Instant>, panel: Option<Arc<Panel>>,
    panels: u32, results: u32, flags: u16, misses: u32,
}
#[derive(Default)]
pub(crate) struct Trace(Option<Sample>);
pub(crate) const PAUSE:u16=1;
pub(crate) const FOCUS:u16=2;
pub(crate) const HIDDEN:u16=4;
pub(crate) const CLOSE:u16=8;
pub(crate) const SAVE:u16=16;
pub(crate) const LOAD:u16=32;
pub(crate) const PREVIEW:u16=64;
pub(crate) const SURFACE:u16=128;
pub(crate) const RENDER_ERROR:u16=256;
pub(crate) const CANCEL:u16=512;

fn date(clock:GameClock)->Option<Date> {
    let d=clock.current_date(); Some(Date::new(d.year.try_into().ok()?,d.month,d.day))
}
impl Trace {
    pub fn active(&self)->bool { self.0.is_some() }
    pub fn begin(&mut self,before:GameClock,target:GameClock,speed:i64,generation:u64)->Option<Arc<Work>> {
        self.end("superseded"); if !runtime_perf::rollover_enabled(){return None}
        let (old,new)=(date(before)?,date(target)?);
        RUN.get_or_init(||SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos());
        let work=Arc::new(Work::default());
        self.0=Some(Sample{seq:NEXT.fetch_add(1,Ordering::Relaxed),generation,from:before.snapshot().total_minutes,
            target:target.snapshot().total_minutes,old,new,speed,sent:Instant::now(),work:work.clone(),
            received:None,adopted_minute:None,published:None,badge:None,frame:None,panel:None,panels:0,results:0,flags:0,misses:0});
        Some(work)
    }
    pub fn dispatch(&mut self) {if let Some(s)=&mut self.0{s.sent=Instant::now();}}
    pub fn flag(&mut self, flag:u16) {if let Some(s)=&mut self.0{s.flags|=flag;}}
    pub fn received(&mut self,matching_job:bool,clock:GameClock,success:bool) {
        let Some(s)=&mut self.0 else{return};
        s.results=s.results.saturating_add(1);
        if matching_job && s.received.is_none(){
            s.received=Some(Instant::now());
            s.adopted_minute=clock.snapshot().total_minutes.try_into().ok();
            if success && date(clock)!=Some(s.new){self.end("date_not_reached");}
        } else if s.received.is_some() && s.published.is_none(){
            self.end("publication_not_observed");
        }
    }
    pub fn published(&mut self,d:Date,minute:Option<u64>) {
        if let Some(s)=&mut self.0 {
            if s.received.is_some() && s.published.is_none() && d==s.new
                && minute.is_some() && minute==s.adopted_minute{s.published=Some(Instant::now());}
        }
    }
    // Track only the first actual read's execution interval; count extra reads separately.
    pub fn new_panel(&self)->Option<Arc<Panel>> {
        let s=self.0.as_ref()?; s.received?;
        s.panel.is_none().then(||Arc::new(Panel::default()))
    }
    pub fn panel_accepted(&mut self,p:Option<Arc<Panel>>) {
        if let Some(s)=self.0.as_mut().filter(|s|s.received.is_some()){
            s.panels=s.panels.saturating_add(1);
            if p.is_some(){s.panel=p;}
        }
    }
    pub fn missing_frame(&mut self,flags:u16) {
        if let Some(s)=&mut self.0{s.flags|=flags;s.misses=s.misses.saturating_add(1);}
    }
    pub fn presented(&mut self,drawn:Option<(Date,u64,bool)>,at:Instant) {
        let Some(s)=&mut self.0 else{return};let Some((d,minute,badge))=drawn else{return};
        if d==s.old && minute/1440==s.from as u64/1440 && badge && s.badge.is_none(){s.badge=Some(at);}
        if d==s.new && minute/1440==s.target as u64/1440 && s.published.is_some_and(|t|at>=t) {
            s.frame=Some(at);self.end("presented");
        }
    }
    pub fn end(&mut self,status:&'static str) {
        let Some(s)=self.0.take() else{return};
        let ms=|a:Option<Instant>,b:Option<Instant>| b.zip(a).and_then(|(b,a)|b.checked_duration_since(a))
            .map_or_else(||"-".to_owned(),|v|format!("{:.3}",v.as_secs_f64()*1000.));
        let t=|v:Option<Instant>|ms(Some(s.sent),v);
        let enter=s.work.enter.get().copied();let done=s.work.publish_done.get().copied();
        let notice=s.work.ready_notice.get().copied();
        let p=s.panel.as_ref();let pe=p.and_then(|p|p.enter.get().copied()).filter(|i|s.frame.is_none_or(|f|*i<=f));
        let raw_leave=pe.and_then(|_|p.and_then(|p|p.leave.get().copied()));
        let pl=raw_leave.filter(|i|s.frame.is_none_or(|f|*i<=f));
        let panel_overlap=match (s.frame,pe,raw_leave){
            (Some(f),Some(_),Some(end)) if end<=f=>"ended_before_frame",
            (Some(_),Some(_),Some(_))=>"crossed_frame",
            (Some(_),Some(_),None)=>"end_not_observed_at_frame",
            (Some(_),None,_) if s.panels>0=>"not_started_before_frame",
            (Some(_),None,_)=>"none",_=>"unknown"};
        let b=build_identity::get();
        runtime_perf::day_rollover_ui(s.from,format!(concat!(
            "build={} source={} source_state={} run={}-{} generation={} seq={} from={} target_minute={} target_date={} speed={} status={} ",
            "advance_enter_ms={} snapshot_sent_ms={} ready_notice_ms={} receive_ms={} publish_ms={} first_badge_ms={} first_frame_ms={} badge_wait_ms={} ",
            "dispatch_to_advance_ms={} callback_envelope_ms={} snapshot_to_receive_ms={} receive_to_publish_ms={} publish_to_frame_ms={} ",
            "preframe_panel_jobs={} first_read_enter_ms={} first_read_leave_ms={} first_read_overlap={} received_jobs={} ",
            "flags={} missed_surfaces={}"),b.number,b.commit,b.state,std::process::id(),RUN.get().unwrap_or(&0),
            s.generation,s.seq,s.from,s.target,s.new,s.speed,status,t(enter),t(done),t(notice),t(s.received),
            t(s.published),t(s.badge),t(s.frame),ms(s.badge,s.frame),t(enter),ms(enter,done),ms(done,s.received),
            ms(s.received,s.published),ms(s.published,s.frame),s.panels,t(pe),t(pl),panel_overlap,s.results,s.flags,s.misses));
    }
}
impl Drop for Trace {fn drop(&mut self){self.end("session_dropped");}}
