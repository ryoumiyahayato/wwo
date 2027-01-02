use super::*;
use wwo_map_lab::negotiation_balance::drawing::{self, Canvas, Color};

struct Instrument<'a>(&'a mut Mesh);
impl Canvas for Instrument<'_> {
    fn polygon(&mut self, points: &[[f32; 2]], color: Color) { self.0.shape(points, color); }
    fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: Color) {
        self.0.line(a, b, width, color);
    }
    fn text(&mut self, _: &str, _: [f32; 2], _: f32, _: f32, _: Color) {}
}

struct Book<'a,'b> {
    screen: &'a Display<'b>,
    m: &'a mut Mesh,
    ink: &'a mut Mesh,
    hits: &'a mut Vec<Hit>,
}

fn choice(c: Input) -> Action { act(Control::Council(c)) }

impl Book<'_,'_> {
    fn label(&mut self, text: &str, [x,y,w,h]: [f32;4], color: Color, size: f32, right: bool) {
        let skin = self.screen.skin;
        let scale = size.min(w / skin.width(text,0).max(1.)).max(0.);
        // text_scaled takes the right edge as its anchor for right-aligned text.
        let anchor = if right { x + w } else { x };
        skin.text_scaled(self.ink,text,0,[anchor,y+(h-20.*scale)*0.5,w+0.3],color,scale,right);
    }

    fn button(&mut self, r @ [x,y,w,h]: [f32;4], label: &str, action: Option<Action>, active: bool) {
        let p = palette();
        let face = if active { p.accent } else if action.is_some() { p.raised } else { p.shade };
        self.m.rect(x,y,w,h,face);
        if active { self.m.rect(x,y+h-2.,w,2.,p.gold); }
        else if action.is_some() { self.m.rect(x,y+h-1.,w,1.,p.line); }
        let tint = if active { p.gold } else if action.is_some() { p.ivory } else { p.muted };
        self.screen.skin.tab_label(self.ink,label,r,tint);
        if let Some(action) = action { self.hits.push(Hit { area: r, action }); }
    }

    fn search_field(&mut self, [x,y,w,h]: [f32;4]) {
        let state = &self.screen.hud.desk.council;
        let skin = self.screen.skin;
        let p = palette();
        let selection = state.range();
        let composing = !state.preedit.is_empty();
        let composed;
        let (text, caret, mark) = if composing {
            composed = format!("{}{}{}", &state.query[..selection.start], state.preedit, &state.query[selection.end..]);
            let end = selection.start + state.preedit.len();
            (composed.as_str(), end, selection.start..end)
        } else { (state.query.as_str(), state.caret, selection) };
        // Measure literal glyphs. Translating a partial name would desynchronize
        // the highlight, hit regions and the UTF-8 selection.
        let room = w - 12.;
        let mut start = caret;
        let mut left = 0.;
        for (i, ch) in text[..caret].char_indices().rev() {
            let next = left + skin.glyph(1, ch).advance;
            if next > room { break; }
            left = next;
            start = i;
        }
        let base = x + 5.;
        let mut pen = base;
        let mut edge = x;
        let mut end = start;
        for (i, ch) in text[start..].char_indices() {
            let next = pen + skin.glyph(1, ch).advance;
            if next > base + room { break; }
            let index = start+i;
            if mark.contains(&index) {
                if composing { self.m.rect(pen,y+h-4.,next-pen,1.,p.gold); }
                else { self.m.rect(pen,y+3.,next-pen,h-6.,p.accent); }
            }
            let mid = (pen+next)*0.5;
            self.hits.push(Hit { area: [edge,y,mid-edge,h], action: choice(Input::Caret(index)) });
            edge = mid;
            pen = next;
            end = index + ch.len_utf8();
        }
        self.hits.push(Hit { area: [edge,y,x+w-edge,h], action: choice(Input::Caret(end)) });
        self.m.rect(base+left,y+4.,1.5,h-8.,p.gold);
        state.ime_position.set([base+left,y+3.]);
        skin.text_raw(self.ink, &text[start..end], 1, [base,y+4.], room+1.,p.ivory);
    }

    fn directory(&mut self, sheet: &Sheet, [x,y,w,h]: [f32;4]) {
        let p = palette();
        self.m.rect(x,y,w,h,skin1900::alpha(p.shade,170));
        let state = &self.screen.hud.desk.council;
        let edit = state.searching;
        let active = !state.query.is_empty();
        if edit || active {
            let field = [x+5.,y+3.,w-44.,29.];
            self.m.rect(field[0],field[1],field[2],field[3],p.raised);
            self.m.rect(field[0],field[1]+28.,field[2],1.,if edit { p.gold } else { p.line });
            if edit {
                self.search_field(field);
            } else {
                let query = format!("{}  ·  {}", state.query, sheet.total);
                self.hits.push(Hit { area: field, action: choice(Input::Search) });
                self.label(&query,[x+10.,y+3.,w-54.,29.],p.ivory,0.91,false);
            }
            self.button([x+w-34.,y+3.,29.,29.],"×", Some(choice(Input::Clear)),false);
        } else {
            self.label(&format!("名录    {}",sheet.total),[x+11.,y+3.,w-74.,30.],p.gold,0.94,false);
            self.button([x+w-59.,y+3.,54.,29.],"检索",Some(choice(Input::Search)),false);
        }
        let mut top = y+37.;
        for (label,desc,active,index) in &sheet.visible {
            let area = [x+5.,top,w-10.,51.];
            if *active {
                self.m.rect(x+5.,top,w-10.,51.,p.raised);
                self.m.rect(x+5.,top,3.,51.,p.gold);
            } else { self.m.rect(x+13.,top+50.,w-26.,1.,p.line); }
            self.label(label,[x+14.,top+2.,w-27.,25.],if *active {p.gold} else {p.ivory},1.,false);
            self.label(desc,[x+14.,top+25.,w-27.,21.],p.muted,0.78,false);
            self.hits.push(Hit { area, action: choice(Input::Row(sheet.generation,*index)) });
            top += 54.;
        }
        let count = sheet.total.div_ceil(sheet.per_page).max(1);
        let current = sheet.start / sheet.per_page;
        let bar = y+h-35.;
        let arrow = (w*0.18).min(42.);
        for (x0, label, to) in [
            (x+4.,"«",current.saturating_sub(10)), (x+7.+arrow,"‹",current.saturating_sub(1)),
            (x+w-7.-2.*arrow,"›",(current+1).min(count-1)), (x+w-4.-arrow,"»",(current+10).min(count-1))
        ] {
            self.button([x0,bar,arrow,29.], label,
                (current != to).then(|| choice(Input::DirectoryPage(to*sheet.per_page))),false);
        }
        let label = format!("{} / {}",current+1,count);
        self.screen.skin.tab_label(self.ink,&label,[x+10.+2.*arrow,bar,w-20.-4.*arrow,29.],p.muted);
    }

    fn scale(&mut self, b: &Balance, given: f64, asked: f64, ok: bool, [x,y,w,h]: [f32;4]) {
        let p = palette();
        self.m.rect(x,y,w,h-6.,p.shade);
        let side = (w*0.23).min(138.);
        drawing::draw_instrument(b,&mut Instrument(self.m),[x+side,y+1.,w-2.*side,h-12.],
            wwo_map_lab::formal_bootstrap::council::AGREEMENT_MARGIN);
        for (a, text, val) in [(x,"我方给出",given),(x+w-side,"对方要求",asked)] {
            self.screen.skin.tab_label(self.ink,text,[a,y+14.,side,27.],p.muted);
            self.screen.center(self.ink,&format!("{val:.1}"),1,[a+side/2.,y+53.],side-4.,p.gold);
        }
        self.screen.skin.tab_label(self.ink,if ok {"接受"} else {"待议"},
            [x,y+h-45.,side,27.],if ok {p.success} else {p.warning});
        let difference = (given - asked).abs();
        let remaining = if ok && difference < 0.05 { "达到要求".into() }
            else if ok { format!("超出 {:.1}", difference) }
            else if difference < 0.1 { "还差 < 0.1".into() }
            else { format!("还差 {:.1}", difference) };
        self.screen.skin.tab_label(self.ink,&remaining,[x+w-side,y+h-45.,side,27.],
            if ok {p.success} else {p.warning});
    }

    fn content(&mut self, sheet: &Sheet, [x,y,w,h]: [f32;4]) {
        let p = palette();
        let d = self.screen;
        let desk = &d.hud.desk;
        let tab_width = (w-15.)/6.;
        for (i,(tab, label)) in Tab::ALL.into_iter().enumerate() {
            self.button([x+i as f32*(tab_width+3.),y,tab_width,33.],label,Some(choice(Input::Switch(i))),
                desk.council.forming.is_none() && desk.council.tab == tab);
        }
        let mut top = y+41.;
        let message = &desk.message;
        let extra = if message.is_empty() { 0. } else { 40. };
        let limit = y+h-42.-extra;
        let width = w-9.;
        let line_height = |line: &Line| -> f32 {
            match line {
                Line::Section(_) => 34.,
                Line::Fact(..) | Line::Bar(..) => 28.,
                Line::Officeholder(..) => 94.,
                Line::Note(s) | Line::Text(s) => {
                    let scale = if matches!(line,Line::Text(_)) { 0.94 } else { 0.84 };
                    d.skin.wrapped_lines(s,0,width-10.,scale).len().max(1) as f32 * 23. + 5.
                }
                Line::Options(_) => 38.,
                Line::Scale(..) => 132.,
            }
        };
        let n = sheet.rows.len();
        desk.row_count.set(n);
        let mut start = desk.offset.min(n.saturating_sub(1));
        let mut used = 0.;
        let mut end = start;
        while end < n {
            let height = line_height(&sheet.rows[end]);
            if end > start && top + used + height > limit+1. { break; }
            used += height;
            end += 1;
        }
        // On the last page, moving the wheel cannot leave the entire panel
        // empty below a single line. Keep the previous context in view.
        if end == n {
            while start > 0 && top + used + line_height(&sheet.rows[start-1]) <= limit+1. {
                start -= 1;
                used += line_height(&sheet.rows[start]);
            }
        }
        for line in &sheet.rows[start..end] {
            let height = line_height(line).min((limit-top).max(0.));
            if height < 12. { break; }
            match line {
                Line::Section(s) => {
                    self.m.rect(x,top+7.,3.,19.,p.gold);
                    self.label(s,[x+12.,top,width-18.,height],p.gold,1.,false);
                    let left = d.skin.width(s,0) + 27.;
                    if left < width { self.m.rect(x+left,top+15.,width-left,1.,p.line); }
                }
                Line::Text(s) | Line::Note(s) => {
                    let strong = matches!(line,Line::Text(_));
                    let scale = if strong {0.94} else {0.84};
                    for (i, text) in d.skin.wrapped_lines(s,0,width-10.,scale).iter().enumerate() {
                        if i as f32*23.+19. > height { break; }
                        self.label(text,[x+5.,top+i as f32*23.,width-9.,23.],if strong {p.ivory} else {p.muted},scale,false);
                    }
                }
                Line::Officeholder(face, title, name) => {
                    self.m.rect(x+3.,top+2.,width-7.,height-4.,skin1900::alpha(p.shade,140));
                    face.draw_in(self.m,[x+12.,top+5.,64.,height-10.]);
                    self.label(title,[x+94.,top+17.,width-108.,24.],p.muted,0.9,false);
                    self.label(name,[x+94.,top+44.,width-108.,29.],p.ivory,1.16,false);
                }
                Line::Fact(k,v) => {
                    let lab = (width*0.29).min(156.);
                    self.label(k,[x+5.,top,lab-8.,height],p.muted,0.9,false);
                    self.label(v,[x+lab,top,width-lab-6.,height],p.ivory,0.96,true);
                    self.m.rect(x+4.,top+height-1.,width-8.,1.,skin1900::alpha(p.line,108));
                }
                Line::Bar(k,amount,total) => {
                    let value = *amount as f32 / (*total).max(1) as f32;
                    self.label(k,[x+5.,top,width*0.43-8.,height],p.muted,0.9,false);
                    let bx = x+width*0.43;
                    let bw = (width*0.57-73.).max(12.);
                    self.m.rect(bx,top+10.,bw,7.,p.shade);
                    self.m.rect(bx,top+10.,bw*value.clamp(0.,1.),7.,p.edge);
                    self.label(&format!("{:.1}%",value*100.),[x+width-71.,top,67.,height],p.ivory,0.91,true);
                }
                Line::Options(items) => {
                    let cell = (width+5.)/items.len() as f32;
                    for (i,(label,button,active)) in items.iter().enumerate() {
                        self.button([x+i as f32*cell,top+2.,cell-5.,height-6.],label,
                            button.map(|key| choice(Input::Row(sheet.generation,key))),*active);
                    }
                }
                Line::Scale(b,given,asked,ok) => self.scale(b,*given,*asked,*ok,[x,top,width,height]),
            }
            top += height;
        }
        if n > end-start && n > 0 {
            let extent = (limit-y-42.).max(1.);
            self.m.rect(x+w-4.,y+42.,3.,extent,p.shade);
            self.m.rect(x+w-4.,y+42.+extent*start as f32/n as f32,3.,extent*(end-start) as f32/n as f32,p.edge);
        }
        if !message.is_empty() {
            self.m.rect(x,limit+2.,w,35.,p.shade);
            self.m.rect(x,limit+2.,3.,35.,p.gold);
            self.label(message,[x+10.,limit+2.,w-16.,35.],p.gold,0.9,false);
        }
        let footer = y+h-34.;
        self.m.rect(x,footer-6.,w,1.,p.line);
        let back = if desk.council.forming.is_some() || !desk.council.trail.is_empty() || desk.council.tab != Tab::Summary {
            choice(Input::Back)
        } else if desk.register_return.is_some() {
            act(Control::Open(Drawer::RegisterBack(register_rows(d.hud.register_bounds(d.size)[3]))))
        } else { act(Control::Open(Drawer::Register)) };
        back_button(self.m,self.hits,[x,footer,37.,28.],back);
        self.button([x+44.,footer,60.,28.],"刷新",Some(choice(Input::Refresh)),false);
        let pw = (w*0.17).min(85.);
        if end > start && w > 354. {
            self.label(&format!("{}–{} / {}",start+1,end,n),
                [x+116.,footer,w-130.-pw*2.,28.],p.muted,0.85,false);
        }
        let mut previous = start;
        let mut room = limit-y-41.;
        while previous > 0 && room >= line_height(&sheet.rows[previous-1]) {
            previous -= 1;
            room -= line_height(&sheet.rows[previous]);
        }
        self.button([x+w-2.*pw-5.,footer,pw,28.],"上页",
            (start > 0).then(|| act(Control::Scroll(previous.min(start-1)))), false);
        self.button([x+w-pw,footer,pw,28.],"下页",
            (end < n).then(|| act(Control::Scroll(end))),false);
    }
}

pub(in crate::formal_ui::gameplay) fn draw(d: &Display<'_>, world: Option<&InitialWorld>,
    m: &mut Mesh, ink: &mut Mesh, hits: &mut Vec<Hit>) {
    let area @ [x,y,w,h] = d.hud.drawer_bounds(d.size);
    let state = &d.hud.desk.council;
    let p = palette();
    let pad = if w < 760. { 12. } else { 20. };
    let left = x+pad;
    let width = w-2.*pad;
    let aside = (width*0.274).clamp(137.,245.);
    let gutter = if w < 760. { 10. } else { 21. };
    let page = left + aside + gutter;
    let span = width - aside - gutter;
    let body = y+102.;
    let height = h-119.;
    let per_page = ((height-76.)/54.).floor().max(1.) as usize;
    if let Some(w) = world { state.refresh(w,per_page); }
    let current = state.sheet.borrow();
    hits.push(Hit { area, action: Action::Floating(d.hud.drawer_kind()) });
    skin1900::panel(m,area);
    skin1900::heading(m,area,55.);
    skin1900::rule(m,left,y+54.,width);
    close_button(m,hits,[x+w-23.,y+21.],act(Control::Open(Drawer::Closed)));
    let mut book = Book { screen:d, m, ink, hits };
    let founding = (aside * 0.41).min(89.);
    book.label("组织议事",[left+4.,y+4.,aside-founding-10.,44.],p.gold,1.14,false);
    book.button([left+aside-founding,y+12.,founding,29.],"发起登记",Some(choice(Input::Found)),state.forming.is_some());
    let Some(sheet) = current.as_ref() else {
        book.label("正在更新记录",[page,y+3.,span-40.,44.],p.muted,0.9,false);
        return;
    };
    let info = (span*0.45).min(265.);
    book.label(&sheet.title,[page,y+4.,span-info-52.,44.],p.ivory,1.15,false);
    book.label(&sheet.identity,[page+span-info-38.,y+4.,info,44.],p.muted,0.87,true);
    let tab = (width+4.)/Directory::ALL.len() as f32;
    for (i,filter) in Directory::ALL.into_iter().enumerate() {
        book.button([left+tab*i as f32,y+62.,tab-4.,30.],filter.label(),
            Some(choice(Input::Directory(filter))),filter == state.filter);
    }
    book.directory(sheet,[left,body,aside,height]);
    book.content(sheet,[page,body,span,height]);
}
