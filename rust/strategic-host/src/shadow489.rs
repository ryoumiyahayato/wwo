//! Test-only passive ledger observer. No mutation of the simulation.
use std::{cell::RefCell, collections::BTreeMap, fs::File, io::{Write,BufWriter}, path::PathBuf};
#[derive(Default)]
struct Sink {
    posted489:u64,
    dir:PathBuf,
    day:i64,
    phase:&'static str,
    operator:String,
    files:BTreeMap<&'static str,BufWriter<File>>,
}
thread_local! { static S: RefCell<Option<Sink>>=RefCell::new(None); }
pub fn start(dir:PathBuf){S.with(|s|*s.borrow_mut()=Some(Sink{dir,..Sink::default()}))}
pub fn posted489()->u64{S.with(|s|s.borrow().as_ref().map_or(0,|v|v.posted489))}
pub fn enabled()->bool{S.with(|s|s.borrow().is_some())}
pub fn day(day:i64){S.with(|s|if let Some(s)=s.borrow_mut().as_mut(){s.day=day;s.phase="tick"})}
pub fn phase(p:&'static str){S.with(|s|if let Some(s)=s.borrow_mut().as_mut(){s.phase=p})}
pub fn current()->&'static str{S.with(|s|s.borrow().as_ref().map_or("",|s|s.phase))}
pub fn set_operator(o:&str){S.with(|s|if let Some(s)=s.borrow_mut().as_mut(){s.operator=o.to_string()})}
pub fn operator()->String{S.with(|s|s.borrow().as_ref().map_or_else(String::new,|s|s.operator.clone()))}
pub fn emit(file:&'static str,head:&str,args:std::fmt::Arguments<'_>){
    S.with(|s|{
        let mut state=s.borrow_mut();
        if file=="payments"{ if let Some(v)=state.as_mut(){v.posted489+=1;} }
        if let Some(Sink{dir,files,day,..})=state.as_mut(){
            let file=files.entry(file).or_insert_with(||{
                let mut w=BufWriter::with_capacity(256*1024,File::create(dir.join(format!("{file}.tsv"))).unwrap());
                writeln!(w,"day\t{head}").unwrap();
                w
            });
            writeln!(file,"{day}\t{args}").unwrap();
        }
    });
}
pub fn finish(){
    S.with(|s|if let Some(mut s)=s.borrow_mut().take(){for f in s.files.values_mut(){f.flush().unwrap();}})
}
