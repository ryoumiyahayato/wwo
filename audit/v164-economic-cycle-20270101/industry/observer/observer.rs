use std::{path::Path,io,time::Instant};
use wwo_map_lab::formal_bootstrap::WorldBootstrap;
fn main()->io::Result<()> {
    let args:Vec<_>=std::env::args().collect();
    let data=Path::new(&args[1]);let out=Path::new(&args[2]);let days:u32=args[3].parse().map_err(io::Error::other)?;
    assert!(days<=7);
    let b=WorldBootstrap::load_current_game(data,&data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg"))?;
    let mut w=b.create("country_fra")?;
    for day in 0..=days {
        let t=Instant::now(); if day>0{w.advance_migrated_domains(1440,&Default::default())?;}
        let dt=t.elapsed().as_secs_f64(); let state=w.cycle_observe()?;
        let tmp=out.join(format!("d{day}.staging")); let slot=out.join(format!("d{day}.wwob"));
        wwo_map_lab::formal_save::write_native_slot(&tmp,&w)?; std::fs::rename(tmp,slot)?;
        std::fs::write(out.join(format!("d{day}.json")),serde_json::to_vec(&state)?)?;
        eprintln!("CHECKPOINT {day} {dt} {} {} {} {} {}",state["minute"],state["economic_opening"],state["cash_difference_centimes"],state["credit_difference_centimes"],state["market_debug"]["industry"]);
        if state["cash_difference_centimes"]!=0||state["credit_difference_centimes"]!=0 {return Err(io::Error::other("conservation difference"));}
    }
    Ok(())
}
