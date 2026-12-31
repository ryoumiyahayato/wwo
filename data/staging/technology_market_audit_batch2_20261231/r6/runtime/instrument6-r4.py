from pathlib import Path
import shutil
root=Path(__file__).resolve().parent
repo=root/'candidate-r6'
obs=repo/'rust/r4observer'
p=obs/'src/formal_macro/local.rs'
s=(repo/'rust/strategic-host/src/formal_macro/local.rs').read_text()
def once(a,b):
 global s
 assert s.count(a)==1,(s.count(a),a)
 s=s.replace(a,b)
once('        let work_minute = match &checkout {','''        let r4center=match &checkout {Some(Checkout::Planned{center,..})=>*center,_=>"unknown_center"};
        let work_minute = match &checkout {''')
once('        let mut household = Vec::with_capacity(goods.len());','''        let r4named:Vec<_>=plant.iter().filter(|(_,q)|**q>0).map(|(g,q)|(g.clone(),*q)).collect();
        if !r4named.is_empty(){r4_event(serde_json::json!({"k":"named","u":self.unit,"c":r4center,"o_milli":r4named,"h":plant_hours,"gross_payroll":plant_wages}));}
        let mut household = Vec::with_capacity(goods.len());''')
once('self.produce(catalog, &processes, pop, rows, &orders, plant_hours, plant_wages, &mut rations, equipment);','self.produce(catalog, &processes, pop, rows, &orders, plant_hours, plant_wages, &mut rations, equipment, r4center);')
once('        equipment: f64,\n    ) -> (f64, Vec<f64>', '        equipment: f64, r4center: &str,\n    ) -> (f64, Vec<f64>')
once('            rows[i].produced += book.direct;', '''            if book.direct>0. {r4_event(serde_json::json!({"k":"direct","u":self.unit,"c":r4center,"g":id,"q":book.direct}));}
            rows[i].produced += book.direct;''')
once('                let mut lift_value = 0.;','''                let mut r4inputs=Vec::<(String,f64,f64,f64,f64,&str)>::new();
                let mut r4outputs=Vec::<(String,f64,f64,f64,f64,f64)>::new();
                let mut lift_value = 0.;''')
once('                            rows[i].inventory = (stock - q).max(0.);','''                            rows[i].inventory = (stock - q).max(0.);
                            if q>0. {r4inputs.push((goods[i].commodity_id.clone(),q,stock,rows[i].inventory,rows[i].unit_price(),"lift"));}''')
once('                    rows[i].inventory = (rows[i].inventory - actual * q).max(0.);','''                    let r4prev=rows[i].inventory;
                    rows[i].inventory = (rows[i].inventory - actual * q).max(0.);
                    if actual>0.{r4inputs.push((goods[i].commodity_id.clone(),actual*q,r4prev,rows[i].inventory,rows[i].unit_price(),"recipe"));}''')
once('                    let output = actual * q;\n                    #[cfg(test)]','''                    let output = actual * q;
                    let r4stock=rows[i].inventory;
                    #[cfg(test)]''')
once('                    rows[i].produced += output;','''                    if output>0.{r4outputs.push((goods[i].commodity_id.clone(),output,saleable,r4stock,rows[i].inventory,rows[i].unit_price()));}
                    rows[i].produced += output;''')
once('                wages += payroll;','''                if actual>0. {r4_event(serde_json::json!({"k":"batch","u":self.unit,"c":r4center,"r":process.recipe,"src":if process.inputs.is_empty(){"resource"}else{"workshop"},"pass":retry as u8,"completed_before":*completed,"b":actual,"i":r4inputs,"o":r4outputs,"h":worked,"gross_payroll":payroll,"input_value":materials,"saleable_value":added_value,"pool_before":self.producer_cash,"h_budget":pop.hours,"named_hours":plant_hours,"district_draw":if process.inputs.is_empty()||process.recipe==Some(SUGAR_REFINERY){resources.last_draw.iter().map(|(id,q)|(format!("{:?}",id),*q)).collect::<Vec<_>>()}else{vec![]}}));}
                wages += payroll;''')
once('            let rate = if booked > 0. { self.income / booked } else { 0. };','''            let rate = if booked > 0. { self.income / booked } else { 0. };
            r4_event(serde_json::json!({"k":"fund","c":r4center,"u":self.unit,"m":minute,"gross_available":gross,"workshop_assessed":smallholder_wages,"named_assessed":plant_wages,"funded_rate":rate,"withholding":withholding,"prior_till":self.producer_cash+gross,"residents":pop.people}));''')
s += '''
fn r4_event(mut v:serde_json::Value){
    use std::io::Write;
    use std::sync::{Mutex,OnceLock};
    static OUT:OnceLock<Mutex<std::io::BufWriter<std::fs::File>>>=OnceLock::new();
    if std::env::var_os("WWO_R4_TRACE").is_none(){return;}
    v["day"]=serde_json::json!(std::env::var("WWO_R4_DAY").unwrap_or_default());
    let mut out=OUT.get_or_init(||Mutex::new(std::io::BufWriter::new(std::fs::File::create(std::env::var_os("WWO_R4_TRACE").unwrap()).unwrap()))).lock().unwrap();
    serde_json::to_writer(&mut *out,&v).unwrap();out.write_all(b"\\n").unwrap();out.flush().unwrap();
}
'''
p.write_text(s)
f=obs/'observer.rs'
f.write_text('''use std::io;
use wwo_map_lab::formal_bootstrap::WorldBootstrap;
fn main()->io::Result<()>{
let args:Vec<_>=std::env::args().collect();
let limit:u64=args[1].parse().unwrap();
let out=std::path::PathBuf::from(&args[2]);std::fs::create_dir_all(&out)?;
let b=WorldBootstrap::load_from(std::path::Path::new("data"))?;
let mut w=if args.len()>3{wwo_map_lab::formal_save::read_native_slot(std::path::Path::new(&args[3]),&b)?}else{b.create("country_fra")?};
let start=w.clock().current_day() as u64;
for day in start..=limit{
std::env::set_var("WWO_R4_DAY",day.to_string());
let st=std::time::Instant::now();
if day>start{w.advance_migrated_domains(1440,&Default::default())?;}
let wall=st.elapsed().as_secs_f64();
std::fs::write(out.join(format!("day{day}.json")),serde_json::to_vec(&w.r1_readonly())?)?;
wwo_map_lab::formal_save::write_native_slot(&out.join(format!("day{day}.wwob")),&w)?;
eprintln!("DONE day={day} advance_wall_s={wall:.6}");
}
Ok(())}
''')
