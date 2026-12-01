use super::{gameplay::{self, Control, Drawer}, Command, Display, Menu, Page, IVORY, MUTED};
use crate::{overlay::Mesh, ui::{Action, Hit}, ui_layout::{inset, Layout, ChromeLayout}};

#[derive(Default)]
pub(crate) struct Cache {
    key: Option<(i64, u64, usize, u32)>,
    date: String,
    identity: String,
    money: String,
    news: String,
    crises: String,
}

impl Display<'_> {
    pub(super) fn chrome(&self, m: &mut Mesh, art: &mut Mesh, t: &mut Mesh, flags: &mut Mesh, hits: &mut Vec<Hit>) {
        let layout = Layout::new(self.size);
        let [x,y,w,h] = layout.top;
        let chrome=ChromeLayout::new(self.size);
        super::panel(m,layout.top,crate::ui::PANEL);
        super::panel(m,layout.navigation,crate::ui::PANEL);
        let minute = self.session.map_or(-1, |s| s.total_minutes as i64);
        let key = (minute, self.hud.desk.revision, self.hud.page as usize, self.date.day);
        let mut cached = self.hud.chrome.borrow_mut();
        if cached.key != Some(key) {
            cached.key=Some(key);
            let clock = self.session.map(|s| (s.hour,s.minute)).unwrap_or((0,0));
            cached.date = format!("{}年{}月{}日  {:02}:{:02}",self.date.year,self.date.month,self.date.day,clock.0,clock.1);
            cached.identity = self.written_world.map(|world| {
                let country = world.sources().polities().get(world.opening_source())
                    .map_or("国家资料待补",|p|p.name_zh.as_str());
                let person=wwo_map_lab::display_names::entity_or("people",&world.character().id,&world.character().name,false);
                format!("{person} · {country}")
            }).unwrap_or_else(|| "世界地图".into());
            cached.money = self.session.map_or_else(|| "尚未进入正式世界".into(),|s| s.finance.summary.clone());
            cached.news = self.written_world.map_or_else(|| "世界电讯报".into(),|w| {
                let unread = gameplay::news::unread(&self.hud.desk.news,w);
                if unread==0 { "世界电讯报".into() } else { format!("电讯报 · {unread}") }
            });
            cached.crises = self.written_world.map_or_else(|| "危机".into(),|w|format!("危机 · {}",gameplay::news::active_crises(w)));
        }
        if let Some(flag)=self.flags { flags.flag(chrome.flag,flag); }
        self.skin.text_fit(t,&cached.identity,0,chrome.identity,IVORY);
        self.skin.text_fit(t,&cached.money,0,chrome.money,MUTED);
        Self::hit(hits,[x+6.,y+4.,w*0.32-12.,h-8.],Command::Gameplay(Control::Open(Drawer::Government)));
        self.center(t,&cached.date,0,[chrome.date[0]+chrome.date[2]*0.5,chrome.date[1]],chrome.date[2],IVORY);
        let paused=self.session.is_none_or(|s|s.paused);
        for (i,(label,speed)) in [(if paused {"继续"} else {"暂停"},if paused {self.session.map_or(1,|s|s.speed)} else {0}),
            ("一倍",1),("二倍",2),("三倍",3),("四倍",4)].into_iter().enumerate() {
            let a=chrome.clock[i];
            self.row(m,t,hits,a,label,self.session.map(|_|Action::Hud(Command::Clock(speed))),
                i>0 && self.session.is_some_and(|s|!s.paused && s.speed==speed));
        }
        for (i,(label,command)) in [
            (cached.news.as_str(),Command::Gameplay(Control::Open(Drawer::Telegraph))),
            (cached.crises.as_str(),Command::Gameplay(Control::Open(Drawer::Events))),
            ("存档",Command::Menu(Menu::Save)),("菜单",Command::Menu(Menu::System)),
        ].into_iter().enumerate() {
            self.row(m,t,hits,chrome.shortcuts[i],label,Some(Action::Hud(command)),false);
        }
        let commands=[
            Command::Gameplay(Control::Open(Drawer::Actions)),
            Command::Gameplay(Control::Open(Drawer::Government)),
            Command::Gameplay(Control::Open(Drawer::Forces)),
            Command::Gameplay(Control::Open(Drawer::Finance)),
            Command::Gameplay(Control::Open(Drawer::Telegraph)),
            Command::Gameplay(Control::Open(Drawer::Events)),
            Command::Market("open",0), Command::Gameplay(Control::Open(Drawer::Register)),
        ];
        for (i,(label,command)) in crate::ui_layout::NAV_LABELS.into_iter().zip(commands).enumerate() {
            let active=matches!(command,Command::Gameplay(Control::Open(drawer)) if self.hud.desk.drawer==drawer)
                || i==6 && self.hud.page==Page::Market;
            self.row(m,t,hits,chrome.navigation[i],label,
                self.session.map(|_|Action::Hud(command)),active);
        }
        // Retain the atlas-backed glass material on a restrained metal accent.
        if self.skin.art.contains_key("country_crest") {
            self.skin.tinted_sprite(art,"country_crest",[layout.top[0]+w*0.32-9.,y+8.,14.,h-16.],[210,190,148,96]);
        }
        if let Some(world)=self.written_world {
            gameplay::news::ticker(self,world,m,t,hits);
        }
        if let Some(a)=self.feedback_area.filter(|_|!self.feedback.is_empty()) {
            super::panel(m,a,crate::ui::PANEL);
            self.skin.paragraph(t,self.feedback,0,inset(a,10.),IVORY,1.);
        }
    }
}
