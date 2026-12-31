use std::{io,path::Path};
use wwo_map_lab::formal_bootstrap::WorldBootstrap;
fn main()->io::Result<()> {
    let a:Vec<_>=std::env::args().collect();
    if a.len()!=5{return Err(io::Error::other("usage: observer MODE DATA OUTPUT DAYS(0..7)"));}
    let data=Path::new(&a[2]);let water=data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg");
    let out=Path::new(&a[3]);let days:u32=a[4].parse().map_err(io::Error::other)?;
    if days>7{return Err(io::Error::other("limited to seven days"));}
    let b=match &*a[1]{"baseline"=>WorldBootstrap::load_from_with_water_geometry(data,&water)?,
        "paris"=>WorldBootstrap::load_paris_clichy_candidate(data,&water)?,
        "equipment"=>WorldBootstrap::load_registered_equipment_candidate(data,&water)?,
        "joint"=>WorldBootstrap::load_joint_industry_candidate(data,&water)?,
        _=>return Err(io::Error::other("unknown explicit industrial revision"))};
    std::fs::create_dir_all(out)?;let mut w=b.create("country_fra")?;
    for day in 0..=days { let start=std::time::Instant::now();
        if day>0{w.advance_migrated_domains(1440,&Default::default())?;}
        let elapsed=start.elapsed().as_secs_f64();
        let metrics=w.b3_industry_readonly()?;
        let write=|suffix:&str,x:&serde_json::Value|->io::Result<()>{
            let path=out.join(format!("{}-d{day}{suffix}.json",a[1]));
            let tmp=path.with_extension("tmp");std::fs::write(&tmp,serde_json::to_vec(x)?)?;
            std::fs::rename(tmp,path)
        };
        write("",&metrics)?;write("-elapsed-s",&serde_json::json!(elapsed))?;
        eprintln!("CHECKPOINT mode={} day={} duration_seconds={elapsed:.3}",a[1],day);
        if metrics["cash_difference_centimes"]!=0 || metrics["credit_difference_centimes"]!=0 {
            return Err(io::Error::other("conservation difference (checkpoint preserved)"));
        }
        if day==days{
            let save=out.join(format!("{}-d{day}.wwob",a[1]));
            wwo_map_lab::formal_save::write_native_slot(&save,&w)?;
            let again=wwo_map_lab::formal_save::read_native_slot(&save,&b)?;
            let restored=again.b3_industry_readonly()?;write("-restored",&restored)?;
            if restored!=metrics{return Err(io::Error::other("roundtrip industrial result differs"));}
            if &a[1]!="baseline" {
                let other=WorldBootstrap::load_from_with_water_geometry(data,&water)?;
                if wwo_map_lab::formal_save::read_native_slot(&save,&other).is_ok(){
                    return Err(io::Error::other("alternate save accepted by ordinary opening"));
                }
            }
        }
    }
    Ok(())
}
