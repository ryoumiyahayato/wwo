//! Shared screen geometry for the native HUD and the CPU layout preview.
//! All rectangles are in window pixels; no widget may extend outside `safe`.
pub type Rect = [f32; 4];

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub safe: Rect,
    pub top: Rect,
    pub navigation: Rect,
    pub bottom: Rect,
    pub content: Rect,
    pub main: Rect,
    pub ticker: Rect,
}

impl Layout {
    pub fn new([width, height]: [u32; 2]) -> Self {
        let w = width.max(1) as f32;
        let h = height.max(1) as f32;
        let margin = (w * 0.009).clamp(8., 18.).min(w * 0.04);
        let gap = (h * 0.009).clamp(6., 12.);
        let safe = [margin, margin, (w - margin * 2.).max(1.), (h - margin * 2.).max(1.)];
        let top_h = (h * 0.063).clamp(48., 64.);
        let nav_h = (h * 0.042).clamp(32., 40.);
        let bottom_h = (h * 0.047).clamp(36., 46.);
        let top = [margin, margin, safe[2], top_h];
        let navigation = [margin, margin + top_h + gap, safe[2], nav_h];
        let bottom = [margin, h - margin - bottom_h, safe[2], bottom_h];
        let content_y = navigation[1] + nav_h + gap;
        let content = [margin, content_y, safe[2], (bottom[1] - gap - content_y).max(1.)];
        let main_w = (safe[2] * 0.59).clamp(600., 900.).min(safe[2]);
        let ticker_h = 52_f32.min(content[3] * 0.2);
        let ticker = [margin, bottom[1] - gap - ticker_h, main_w.min(680.), ticker_h];
        let main = [margin, content_y, main_w, (ticker[1] - gap - content_y).max(1.)];
        Self { safe, top, navigation, bottom, content, main, ticker }
    }

    pub fn modal(self, preferred: [f32; 2]) -> Rect {
        let w = preferred[0].min(self.content[2]);
        let h = preferred[1].min(self.content[3]);
        [self.content[0] + (self.content[2] - w) * 0.5,
            self.content[1] + (self.content[3] - h) * 0.5, w, h]
    }

    pub fn blocks_map(self, point: [f64; 2]) -> bool {
        contains(self.safe, point)
            && [self.top, self.navigation, self.bottom, self.ticker].into_iter().any(|r| contains(r, point))
    }
}

pub fn contains([x,y,w,h]: Rect, point: [f64;2]) -> bool {
    point[0] >= f64::from(x) && point[0] < f64::from(x+w)
        && point[1] >= f64::from(y) && point[1] < f64::from(y+h)
}

pub fn inset([x,y,w,h]: Rect, pad: f32) -> Rect {
    [x+pad, y+pad, (w-pad*2.).max(0.), (h-pad*2.).max(0.)]
}

pub fn columns(area: Rect, count: usize, gap: f32, index: usize) -> Rect {
    let n = count.max(1) as f32;
    let width = ((area[2] - gap * (n-1.)) / n).max(0.);
    [area[0] + index as f32 * (width+gap), area[1], width, area[3]]
}

/// A single scroll unit for mouse wheels, touchpads and list arrow controls.
pub const SCROLL_ROWS: isize = 3;

#[derive(Clone, Copy, Debug)]
pub struct ListLayout {
    pub panel: Rect,
    pub title: Rect,
    pub close: Rect,
    pub body: Rect,
    pub message: Rect,
    pub previous: Rect,
    pub next: Rect,
}

impl ListLayout {
    pub fn new(panel: Rect, message: bool) -> Self {
        let [x,y,w,h] = panel;
        let pad = (w*0.025).clamp(12.,20.);
        let message_h = if message { 46. } else { 0. };
        let footer = 38.;
        let body_y = y+48.;
        let bottom = y+h-footer-message_h;
        Self {
            panel,
            title: [x+pad,y+12.,(w-pad*2.-58.).max(0.),28.],
            close: [x+w-pad-46.,y+10.,46.,28.],
            body: [x+pad,body_y,(w-pad*2.).max(0.),(bottom-body_y).max(0.)],
            message: [x+pad,bottom+2.,w-pad*2.,message_h-4.],
            previous: [x+pad,y+h-32.,90.,26.],
            next: [x+w-pad-90.,y+h-32.,90.,26.],
        }
    }

    pub fn rows(self, heights: &[f32], offset: usize) -> Vec<(usize, Rect)> {
        let offset = offset.min(heights.len().saturating_sub(1));
        let mut y = self.body[1];
        let bottom = y+self.body[3];
        let mut rows = Vec::new();
        for (i, height) in heights.iter().copied().enumerate().skip(offset) {
            if y+height > bottom { break; }
            rows.push((i,[self.body[0],y,self.body[2],height]));
            y += height;
        }
        rows
    }
}

pub const NAV_LABELS: [&str;8] = ["个人行动", "政务与继承", "陆海军指挥", "银行与企业", "世界电讯报", "事件与危机", "市场交易", "政务簿"];
pub const MAP_LABELS: [&str;10] = ["地理", "政治", "经济", "军事", "自然资源", "在途货运", "政区动荡", "市场能力", "军事网格", "搜索"];

#[path = "ui_layout/news.rs"]
pub mod news;

#[derive(Clone, Copy, Debug)]
pub struct ChromeLayout {
    pub flag: Rect, pub identity: Rect, pub money: Rect, pub date: Rect,
    pub clock: [Rect;5], pub shortcuts: [Rect;4], pub navigation: [Rect;8], pub modes: [Rect;10],
}
impl ChromeLayout {
    pub fn new(size:[u32;2])->Self {
        let layout=Layout::new(size);
        let [x,y,w,h]=layout.top;
        let flag_w=(h-16.)*1.4;
        let left_x=x+flag_w+20.;
        let left_w=w*0.32-flag_w-30.;
        let clock=[x+w*0.33,y+h-25.,w*0.34,22.];
        let shortcuts=[x+w*0.69,y+(h-30.)*0.5,w*0.31-10.,30.];
        Self {
            flag:[x+10.,y+10.,flag_w,h-20.],
            identity:[left_x,y+6.,left_w,20.],money:[left_x,y+h-24.,left_w,20.],
            date:[x+w*0.33,y+3.,w*0.34,20.],
            clock:std::array::from_fn(|i|columns(clock,5,5.,i)),
            shortcuts:std::array::from_fn(|i|columns(shortcuts,4,5.,i)),
            navigation:std::array::from_fn(|i|columns(inset(layout.navigation,5.),8,6.,i)),
            modes:std::array::from_fn(|i|columns(inset(layout.bottom,5.),10,6.,i)),
        }
    }
}

pub const TEXT_ROW_HEIGHT:f32=25.;
pub const CONTROL_ROW_HEIGHT:f32=38.;
pub const DISABLED_ROW_HEIGHT:f32=54.;
