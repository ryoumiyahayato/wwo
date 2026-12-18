use std::{collections::BTreeMap,io::{Write,BufWriter},fs::File,sync::{LazyLock,Mutex,atomic::{AtomicBool,Ordering}}};
pub(crate) static REPLAY:AtomicBool=AtomicBool::new(false);
static LOGS: LazyLock<Mutex<BTreeMap<&'static str,BufWriter<File>>>>=LazyLock::new(||Mutex::new(BTreeMap::new()));
pub(crate) fn log(file:&'static str, args:std::fmt::Arguments<'_>) {
    if REPLAY.load(Ordering::Relaxed){return;}
    let mut guard=LOGS.lock().unwrap();
    let out=guard.entry(file).or_insert_with(||{
        let dir=std::path::PathBuf::from(std::env::var_os("WWO_P73_SCRATCH").unwrap());
        BufWriter::with_capacity(1024*1024,File::create(dir.join(format!("{file}.csv"))).unwrap())
    });
    writeln!(out,"{args}").unwrap();
}
pub(crate) fn flush(){for o in LOGS.lock().unwrap().values_mut(){o.flush().unwrap();}}
pub(crate) static QUOTA:LazyLock<bool>=LazyLock::new(||std::env::var("AB_QUOTA").unwrap()=="1");
pub(crate) static DUTY:LazyLock<bool>=LazyLock::new(||std::env::var("AB_DUTY").unwrap()=="1");

pub(crate) static OBS:LazyLock<bool>=LazyLock::new(||std::env::var("AB_OBS").as_deref()==Ok("1"));
