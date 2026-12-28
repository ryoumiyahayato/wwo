//! Navigation is independent of the source renderer. District sheets retain
//! their original Topic identity, thresholds, legend and inspector provider.
use super::{topics::{tr, Label}, Topic};
use crate::{transport_scene::logistics::network::Lens, ui::Mode};

pub(crate) const fn root_label(mode: Mode) -> Label {
    match mode {
        Mode::Geographic => ("地理","Geographic"), Mode::Political => ("政治","Political"),
        Mode::Economic => ("经济","Economic"), Mode::Military => ("军事","Military"),
    }
}

macro_rules! groups {
    ($($id:ident : $mode:ident, $zh:literal, $en:literal;)+) => {
        #[derive(Clone, Copy, PartialEq, Eq)]
        pub(crate) enum Group { $($id),+ }
        impl Group {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$id),+];
            pub(crate) fn root(self) -> Mode { match self {$(Self::$id => Mode::$mode),+} }
            pub(crate) fn label(self,en:bool) -> &'static str { match self {$(Self::$id => tr(($zh,$en),en)),+} }
        }
    }
}
groups! {
    Nature:Geographic,"自然环境","Physical environment";
    Land:Geographic,"土地与植被","Land and vegetation";
    Administration:Political,"行政与政权","Government";
    Society:Political,"人口与社会","Population and society";
    Diplomacy:Political,"外交关系","Foreign relations";
    Business:Economic,"工商业","Industry and commerce";
    Market:Economic,"市场","Markets";
    Transport:Economic,"交通物流","Transport and logistics";
    Resources:Economic,"自然资源","Natural resources";
    Welfare:Economic,"民生","Living conditions";
    Agriculture:Economic,"农业","Agriculture";
    Deployment:Military,"军事部署","Deployment";
    War:Military,"战争影响","Effects of war";
    Supply:Military,"军事后勤","Military logistics";
}

#[derive(Clone,Copy,PartialEq,Eq)]
pub(crate) enum Entry { District(Topic), Network(Lens), Resources, Unrest, Deployment, Supply }
impl Entry {
    pub(crate) fn all() -> impl Iterator<Item=Self> {
        Topic::ALL.iter().copied().map(Self::District)
            .chain([Self::Network(Lens::Freight)])
            .chain(Lens::ALL.into_iter().map(|(lens,_,_)| Self::Network(lens)))
            .chain([Self::Resources,Self::Unrest,Self::Deployment,Self::Supply])
    }
    pub(crate) fn group(self) -> Group {
        use Topic::*; use Group as G;
        match self {
            Self::District(t) => match t {
                Climate|Rain|Elevation|Slope|Moisture|Desert|Frozen|Coast => G::Nature,
                Soil|Forest|Grass|Fields|Pasture => G::Land,
                Jurisdiction|Control|Borders => G::Administration,
                Residents|Urban|UrbanShare|Literacy|Culture|Language|Religion => G::Society,
                Relations|Treaties|Embargo => G::Diplomacy,
                Plants|Operating|Firms => G::Business,
                Markets|Capacity|Shortage|Turnover|Credit => G::Market,
                Reach => G::Transport,
                Nutrition|Needs|Health => G::Welfare,
                Phase|Shock => G::Agriculture,
                Occupied|WarStatus|Fatigue|Draft|Antiwar => G::War,
            },
            Self::Network(_) => G::Transport, Self::Resources => G::Resources,
            Self::Unrest => G::Society, Self::Deployment => G::Deployment, Self::Supply => G::Supply,
        }
    }
    pub(crate) fn title(self,en:bool) -> &'static str {
        match self {
            Self::District(t) => t.title(en),
            Self::Network(lens) => {
                Lens::ALL.iter().find(|(id,_,_)| *id==lens)
                    .map_or_else(||tr((Lens::Freight.note(false),"Freight and trade routes"),en),
                        |&(_,zh,eng)|tr((zh,eng),en))
            }
            Self::Resources=>tr(("资源分布","Resource distribution"),en),
            Self::Unrest=>tr(("社会动荡","Civil unrest"),en),
            Self::Deployment=>tr(("部队与军事格网","Units and military grid"),en),
            Self::Supply=>tr(("陆水补给走廊","Land and water supply corridors"),en),
        }
    }
    /// The same label vocabulary feeds bilingual search and the hierarchy.
    pub(crate) fn match_rank(self, query:&str) -> Option<u8> {
        let group=self.group(); let root=root_label(group.root());
        let mut best=None;
        let old_title=matches!(self,Self::Network(Lens::Freight)).then_some("货运与商路");
        let titles=[self.title(false),self.title(true)].into_iter().chain(old_title);
        let parents=[group.label(false),group.label(true),root.0,root.1];
        for (word,base) in titles.map(|w|(w,0)).chain(parents.into_iter().map(|w|(w,3))) {
            let word=word.to_lowercase();
            let tier=if word==query {0} else if word.starts_with(query) {1} else if word.contains(query) {2} else {continue};
            let rank=tier+base; best=Some(best.map_or(rank,|old:u8|old.min(rank)));
        }
        best
    }
}
