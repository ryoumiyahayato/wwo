//! Dependency-free visual preview of the actual Rust component, not a second animation.
//! rustc --edition=2021 examples/negotiation-balance-preview.rs -o balance-preview
//! ./balance-preview > balance-preview.html
#![allow(dead_code)]
#[path = "../src/negotiation_balance/mod.rs"]
mod negotiation_balance;
use negotiation_balance::{drawing::{self, Canvas, Color, Labels}, Balance, Chip, ChipKind, Pan};
use std::{fmt::Write, io::{self, Write as IoWrite}};

#[derive(Default)]
struct Commands(String);
fn quoted(value:&str)->String {
    let mut out=String::from("\"");
    for c in value.chars() {
        match c { '"'=>out.push_str("\\\""), '\\'=>out.push_str("\\\\"),
            '<'=>out.push_str("\\u003c"), c if c.is_control()=>{write!(out,"\\u{:04x}",c as u32).unwrap();},
            c=>out.push(c) }
    }
    out.push('"');out
}
fn color([r,g,b,a]:Color)->String {format!("\"rgba({r},{g},{b},{:.3})\"",f64::from(a)/255.)}
impl Canvas for Commands {
    fn polygon(&mut self,points:&[[f32;2]],c:Color) {
        write!(self.0,"[0,{},[",color(c)).unwrap();
        for (i,p) in points.iter().enumerate() {
            if i>0 {self.0.push(',');}
            write!(self.0,"{:.1},{:.1}",p[0],p[1]).unwrap();
        }
        self.0.push_str("]],");
    }
    fn line(&mut self,a:[f32;2],b:[f32;2],w:f32,c:Color) {
        write!(self.0,"[1,{},{:.1},{:.1},{:.1},{:.1},{:.2}],",color(c),a[0],a[1],b[0],b[1],w).unwrap();
    }
    fn text(&mut self,s:&str,p:[f32;2],size:f32,width:f32,c:Color) {
        write!(self.0,"[2,{},{:.1},{:.1},{:.1},{:.1},{}],",color(c),p[0],p[1],size,width,quoted(s)).unwrap();
    }
}

fn main()->io::Result<()> {
    let mut out=io::BufWriter::new(io::stdout().lock());
    write!(out,"{}",include_str!("negotiation-balance-preview.html"))?;
    write!(out,"<script>const clips=[")?;
    let kinds=[ChipKind::Material,ChipKind::PowerPromissory,ChipKind::IdeologyResonance,ChipKind::LeverageThreat];
    let names=["黄金 · 物质筹码","委任状 · 权力期票","共同理念 · 理念共鸣","把柄 · 威胁施压"];
    for clip in 0..5 {
        if clip>0 {write!(out,",")?;}
        write!(out,"[")?;
        let mut balance=Balance::new();
        let mut handle=None;
        let frames=if clip==4 {360} else {138};
        for frame in 0..frames {
            if clip<4 && frame==9 {
                balance.add(Pan::Left,Chip{kind:kinds[clip],weight:80.,label:names[clip].into()}).unwrap();
            }
            if clip==4 {
                let beat=match frame {9=>Some((0,Pan::Left,75.)),78=>Some((1,Pan::Right,90.)),
                    165=>Some((2,Pan::Left,50.)),234=>Some((3,Pan::Right,45.)),_=>None};
                if let Some((kind,pan,weight))=beat {
                    let id=balance.add(pan,Chip{kind:kinds[kind],weight,label:names[kind].into()}).unwrap();
                    if kind==0 {handle=Some(id);}
                }
                if frame==294 {balance.transfer(handle.unwrap(),Pan::Right).unwrap();}
            }
            if frame>0 {balance.advance(1./30.);}
            let mut commands=Commands::default();
            drawing::draw(&balance,&mut commands,[0.,0.,860.,520.],&Labels::default());
            if frame>0 {write!(out,",")?;}
            write!(out,"[{}]",commands.0.trim_end_matches(','))?;
        }
        write!(out,"]")?;
    }
    write!(out,"];start(clips);</script></body></html>")?;
    Ok(())
}
