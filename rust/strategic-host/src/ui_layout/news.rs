//! Newspaper and crisis geometry shared by native drawing and layout previews.
use super::{columns, Layout, Rect};

pub struct ReaderLayout {
    pub panel: Rect,
    pub title: Rect,
    pub close: Rect,
    pub filters: [Rect; 6],
    pub headlines: Rect,
    pub article: Rect,
    pub previous: Rect,
    pub next: Rect,
}
impl ReaderLayout {
    pub fn new(size: [u32; 2]) -> Self {
        let [x,y,w,h] = Layout::new(size).main;
        let gap = 14.; let pad = 16.;
        let body_y = y+92.; let body_h = (h-136.).max(0.);
        let left_w = (w-pad*2.-gap)*0.43;
        Self { panel: [x,y,w,h], title: [x+pad,y+12.,w-pad*2.-60.,28.], close: [x+w-pad-46.,y+10.,46.,28.],
            filters: std::array::from_fn(|i| columns([x+pad,y+49.,w-pad*2.,28.],6,5.,i)),
            headlines: [x+pad,body_y,left_w,body_h], article: [x+pad+left_w+gap,body_y,w-pad*2.-gap-left_w,body_h],
            previous: [x+pad,y+h-33.,86.,25.], next: [x+pad+left_w-86.,y+h-33.,86.,25.] }
    }
}

pub struct CrisisLayout {
    pub panel: Rect,
    pub title: Rect,
    pub later: Rect,
    pub status: Rect,
    pub summary: Rect,
    pub share_label: Rect,
    pub shares: [Rect; 4],
    pub option_buttons: Vec<Rect>,
    pub option_details: Vec<Rect>,
    pub message: Rect,
    pub locate: Rect,
    pub confirmation_title: Rect,
    pub confirmation_body: Rect,
    pub cancel: Rect,
    pub confirm: Rect,
    pub result: Rect,
}
impl CrisisLayout {
    pub fn new(size: [u32;2], money: bool, options: usize) -> Self {
        let [x,y,w,h]=Layout::new(size).modal([760.,580.]);
        let pad=18.; let inner=w-pad*2.;
        let shares=std::array::from_fn(|i| {
            let width=(inner-120.)/4.;
            [x+pad+102.+i as f32*(width+6.),y+134.,width,29.]
        });
        let yy=y+134.+if money {38.} else {0.};
        let option_h=((y+h-74.-yy)/options.max(1) as f32).clamp(0.,91.);
        Self {
            panel:[x,y,w,h], title:[x+pad,y+12.,inner-66.,28.], later:[x+w-pad-54.,y+10.,54.,27.],
            status:[x+pad,y+45.,inner,24.], summary:[x+pad,y+72.,inner,53.],
            share_label:[x+pad,y+140.,100.,24.], shares,
            option_buttons:(0..options).map(|i|[x+pad,yy+i as f32*option_h,inner,29.]).collect(),
            option_details:(0..options).map(|i|[x+pad+8.,yy+i as f32*option_h+33.,inner-16.,(option_h-37.).max(0.)]).collect(),
            message:[x+pad,y+h-42.,inner,30.], locate:[x+pad,y+h-38.,150.,26.],
            confirmation_title:[x+pad,y+140.,inner,30.], confirmation_body:[x+pad,y+179.,inner,(h-280.).max(0.)],
            cancel:[x+pad,y+h-80.,(inner-12.)/2.,32.], confirm:[x+pad+(inner+12.)/2.,y+h-80.,(inner-12.)/2.,32.],
            result:[x+pad,y+144.,inner,(h-232.).max(0.)],
        }
    }
}
