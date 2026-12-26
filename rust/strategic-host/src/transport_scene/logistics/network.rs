//! Operating network views share the existing freight projection and hit index.
//! A public destination alone never reveals a remote connection or free capacity.
use super::{BTreeMap, InitialWorld, Logistics, LogisticsMapSnapshot, LogisticsEdge, LogisticsQuery,
    ViewerScope, TransportMode, Mesh, Vec2, DARK, PAPER, dot};
use wwo_map_lab::formal_bootstrap::freight::logistics::{LogisticsPressure, LogisticsRestriction};

type Ink = [u8;4];
type Key = (Ink, &'static str, &'static str);

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lens {
    #[default]
    Freight,
    Routes,
    Load,
    Pressure,
    Hubs,
}

impl Lens {
    pub(crate) const ALL: [(Self,&'static str,&'static str);4] = [
        (Self::Routes,"线路类型","Routes"),(Self::Load,"在途占用","Load"),
        (Self::Pressure,"运营瓶颈","Pressure"),(Self::Hubs,"城市枢纽","Hubs"),
    ];
    pub(crate) fn rows(self) -> &'static [Key] {
        match self {
            Self::Routes=>&ROUTES,
            Self::Load=>&LOAD,
            Self::Pressure=>&PRESSURE,
            Self::Hubs=>&HUBS,
            Self::Freight=>&[],
        }
    }
    pub(crate) fn note(self, english: bool) -> &'static str {
        let (zh,en)=match self {
            Self::Routes=>("虚线为示意走向 · 颜色标明线路或限制","Dashed geometry · color = mode or restriction"),
            Self::Load=>("在途舱位 / 通道运力 · 不含预约","Visible moving slots / capacity · excludes bookings"),
            Self::Pressure=>("可用货舱与候运记录 · 悬停查原因","Cargo room and waits · hover for cause"),
            Self::Hubs=>("颜色按可见通道条数 · 大小按在途吞吐","Color by visible links · size by moving slots"),
            Self::Freight=>("商路与货运","Freight"),
        };
        if english {en} else {zh}
    }
}

const ROUTES: [Key;6] = [
    ([235,171,101,255],"铁路","Rail"),([239,223,173,255],"公路","Road"),
    ([86,190,232,255],"海运","Sea"),([97,221,176,255],"内河","River"),
    ([213,147,205,255],"港口转运","Port transfer"),([186,202,126,255],"境内接驳","Domestic"),
];
const LOAD: [Key;6] = [
    ([99,143,186,255],"未见在途","No traffic seen"),([97,210,182,255],"0 – <50%","0 – <50%"),
    ([224,204,118,255],"50 – <75%","50 – <75%"),([247,159,76,255],"75 – <100%","75 – <100%"),
    ([240,91,65,255],"满载","Full"),([185,181,188,255],"占用未公开","Undisclosed"),
];
const PRESSURE: [Key;4] = [
    ([90,206,169,255],"尚有余量","Available"),([242,176,82,255],"候运","Queue"),
    ([221,91,47,255],"无余舱","Saturated"),([148,160,170,255],"余舱未公开","Undisclosed"),
];
const HUBS: [Key;4] = [
    ([155,173,180,238],"未见通道","No links seen"),([109,196,183,255],"1 – 2 条","1 – 2 links"),
    ([234,196,113,255],"3 – 5 条","3 – 5 links"),([247,139,85,255],"6 条以上","6+ links"),
];
pub(crate) const INTERRUPTIONS: [Key;5] = [
    ([203,124,211,255],"封锁","Blockade"),([236,111,150,255],"禁运","Embargo"),
    ([207,64,64,255],"停运","Closed"),([255,222,143,255],"选中或报价","Pick / quote"),
    ([173,158,216,255],"受限未详","Restricted"),
];

#[derive(Default)]
pub(super) struct Network {
    pub(super) lens: Lens,
    links: BTreeMap<String,usize>,
    interruptions: BTreeMap<String,usize>,
}

impl Network {
    pub(super) fn refresh(&mut self, world:&InitialWorld, data:Option<&LogisticsMapSnapshot>,
                          scope:ViewerScope<'_>, query:LogisticsQuery<'_>) {
        self.links.clear();
        self.interruptions.clear();
        let Some(data)=data else {return;};
        for edge in &data.edges {
            *self.links.entry(edge.from.clone()).or_default()+=1;
            *self.links.entry(edge.to.clone()).or_default()+=1;
            let code=if data.blocked.contains(&edge.id) || data.naval_blocks.contains_key(&edge.id) {
                0
            } else if !edge.open || edge.restricted {
                // Withholding the reason cannot be taken as proof of an embargo.
                // The inspector can show several causes and their exact direction.
                use LogisticsRestriction::*;
                let detail=world.query_edge_detail(scope,query,&edge.id).ok().flatten();
                let causes=detail.as_ref().map_or(&[][..],|d| d.interruptions.as_slice());
                if causes.iter().any(|c| matches!(c,Blockade|NavalRestriction)) {0}
                else if causes.iter().any(|c| matches!(c,Embargo|ForwardEmbargo|ReverseEmbargo)) {1}
                else if !edge.open {2}
                else {4}
            } else {continue;};
            self.interruptions.insert(edge.id.clone(),code);
        }
    }

    pub(super) fn color(&self, edge:&LogisticsEdge, moving:u64)->Ink {
        if self.lens==Lens::Freight {return super::edge_color(edge,moving);}
        if let Some(&i)=self.interruptions.get(&edge.id) {return INTERRUPTIONS[i].0;}
        if !edge.open {return INTERRUPTIONS[2].0;}
        match self.lens {
            Lens::Routes=>ROUTES[match edge.mode {
                TransportMode::Rail=>0, TransportMode::Road=>1, TransportMode::Shipping=>2,
                TransportMode::InlandWaterway=>3, TransportMode::PortTransfer=>4, TransportMode::Domestic=>5,
                _=>return PRESSURE[3].0,
            }].0,
            Lens::Load=>match edge.load_bp {
                None=>LOAD[5].0,
                Some(0) if moving==0=>LOAD[0].0,
                Some(0..=4999)=>LOAD[1].0,
                Some(5000..=7499)=>LOAD[2].0,
                Some(7500..=9999)=>LOAD[3].0,
                Some(_)=>LOAD[4].0,
            },
            Lens::Pressure=>match edge.capacity.map(|c|c.pressure) {
                Some(LogisticsPressure::Open)=>PRESSURE[0].0,
                Some(LogisticsPressure::Congested)=>PRESSURE[1].0,
                Some(LogisticsPressure::Saturated)=>PRESSURE[2].0,
                Some(LogisticsPressure::Blocked)=>INTERRUPTIONS[2].0,
                None=>PRESSURE[3].0,
            },
            Lens::Hubs=>[143,174,168,211],
            Lens::Freight=>super::edge_color(edge,moving),
        }
    }

    pub(super) fn station(&self, mesh:&mut Mesh, id:&str, point:Vec2, volume:u64, local:bool) -> f32 {
        let degree=self.links.get(id).copied().unwrap_or_default();
        let group=match degree {0=>0,1..=2=>1,3..=5=>2,_=>3};
        let r=if group==0 {3.} else {5.+((volume as f32).ln_1p()*0.85).min(6.)};
        dot(mesh,point,r+2.,DARK);
        dot(mesh,point,r+1.,PAPER);
        dot(mesh,point,r,HUBS[group].0);
        if group==0 || group>=2 || local {dot(mesh,point,r*0.54,DARK);}
        if group==3 || local {dot(mesh,point,r*0.32,if local {PAPER} else {HUBS[3].0});}
        r
    }
}

impl Logistics {
    pub(crate) fn lens(&self)->Lens {self.network.lens}
    pub(crate) fn set_lens(&mut self,lens:Lens) {
        if lens!=self.network.lens {
            self.network.lens=lens;
            self.projection=None;
        }
    }
    pub(crate) fn visible_links(&self,id:&str)->usize {
        self.network.links.get(id).copied().unwrap_or_default()
    }
}
