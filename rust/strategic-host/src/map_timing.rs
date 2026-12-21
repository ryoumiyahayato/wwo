//! Passive, bounded CPU-side counters for the existing map observation profile.
//! No files, timers, GPU fences, redraw or scheduling changes in ordinary play.
use crate::terrain::Key;
use serde::Serialize;
use std::{cell::RefCell, time::Instant};

#[derive(Serialize)]
#[serde(tag="event",rename_all="snake_case")]
pub(crate) enum Event {
    Select { cpu_ms:f64, center:[f64;2], mpp:f64, selected:usize },
    Readiness { wanted:usize, missing:usize, visible_missing:usize, blended_missing:usize, inflight:Option<Key>, selected_ready:bool },
    Decode { kind:&'static str, key:Key, queue_ms:f64, worker_ms:f64, delivery_ms:f64, ok:bool },
    LayerUpload { layer:&'static str, cpu_ms:f64, bytes:usize, levels:u32 },
    WaterDispatch { groups:[u32;2] },
    Wake { cause:&'static str, waited_ms:f64, requested_ms:Option<f64> },
    Frame { index:usize },
    Input { kind:&'static str, mpp:f64 },
    Commands { upload_ms:f64, upload_bytes:usize, bind_ms:f64, binds:usize },
    CpuStage { stage:&'static str, cpu_ms:f64 },
}

#[derive(Serialize)]
struct Sample { t_ms:f64, #[serde(flatten)] detail:Event }
struct Run { start:Instant, samples:Vec<Sample>, dropped:usize }
thread_local! {
    static RUN: RefCell<Option<Run>> = const {RefCell::new(None)};
    static COMMANDS:RefCell<(f64,usize,f64,usize)>=const {RefCell::new((0.,0,0.,0))};
}

pub(crate) fn upload(start:Option<Instant>,bytes:usize) {
    if let Some(t)=start {
        COMMANDS.with(|c|{let mut a=c.borrow_mut();a.0+=t.elapsed().as_secs_f64()*1000.;a.1+=bytes;});
    }
}
pub(crate) fn pipeline(pass:&mut wgpu::RenderPass<'_>,pipeline:&wgpu::RenderPipeline) {
    let start=timer();
    pass.set_pipeline(pipeline);
    if let Some(t)=start {
        COMMANDS.with(|c|{let mut a=c.borrow_mut();a.2+=t.elapsed().as_secs_f64()*1000.;a.3+=1;});
    }
}
pub(crate) fn frame_commands() {
    let (upload_ms,upload_bytes,bind_ms,binds)=COMMANDS.with(|c|c.take());
    sample(|_|Event::Commands{upload_ms,upload_bytes,bind_ms,binds});
}

pub(crate) fn begin() {
    COMMANDS.with(|c|c.take());
    RUN.with(|r| *r.borrow_mut()=Some(Run{start:Instant::now(),samples:Vec::with_capacity(1024),dropped:0}));
}
pub(crate) fn finish() -> Option<serde_json::Value> {
    RUN.with(|r|r.borrow_mut().take()).map(|run|serde_json::json!({
        "samples":run.samples, "dropped":run.dropped, "clock":"host monotonic ms since timing start"
    }))
}
pub(crate) fn timer() -> Option<Instant> { RUN.with(|r|r.borrow().is_some().then(Instant::now)) }
pub(crate) fn stage_end(label:&'static str,start:Option<Instant>) {
    if let Some(start)=start {sample(|end|Event::CpuStage{stage:label,cpu_ms:delta_ms(end,start)});}
}
pub(crate) fn timed<T>(label:&'static str, f:impl FnOnce()->T)->T {
    let start=timer(); let out=f(); stage_end(label,start); out
}
pub(crate) fn delta_ms(later:Instant, earlier:Instant) -> f64 {
    later.saturating_duration_since(earlier).as_secs_f64()*1000.
}
pub(crate) fn sample(f:impl FnOnce(Instant)->Event) {
    RUN.with(|r| {
        let mut r=r.borrow_mut();
        if let Some(run)=r.as_mut() {
            if run.samples.len()>=32768 {run.dropped+=1; return;}
            let at=Instant::now();
            run.samples.push(Sample{t_ms:delta_ms(at,run.start),detail:f(at)});
        }
    });
}

// Times are captured on the actual sender/worker. Ignore completions enqueued
// before this profile (or before a previous one was stopped).
pub(crate) type DecodeStamp = Option<(Instant,Instant,Instant)>;
pub(crate) fn decode(kind:&'static str,key:Key,stamps:DecodeStamp,ok:bool) {
    if let Some((sent,started,finished))=stamps {
        if RUN.with(|r|r.borrow().as_ref().is_some_and(|run| sent>=run.start)) {
            sample(|received| Event::Decode{kind,key,ok,queue_ms:delta_ms(started,sent),
                worker_ms:delta_ms(finished,started),delivery_ms:delta_ms(received,finished)});
        }
    }
}
