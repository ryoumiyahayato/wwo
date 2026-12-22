use super::traits::{add_tag_with_physical_exclusivity, catalog};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn default_max_tenure() -> u16 {
    240
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OrgTagProfile {
    pub ethnicity: Vec<String>,
    pub culture: Vec<String>,
    pub class: Vec<String>,
    pub faction: Vec<String>,
}

impl OrgTagProfile {
    pub fn for_org(polity_id: &str, org_kind_key: &str, ideology_idx: usize) -> Self {
        let key = polity_id.strip_prefix("state:").unwrap_or(polity_id);
        let defaults = catalog()
            .polity_defaults
            .get(key)
            .or_else(|| catalog().polity_defaults.get("default"))
            .cloned()
            .unwrap_or_default();
        let class = match org_kind_key {
            "enterprise" | "chamber" => vec!["class_capitalist".to_owned(), "merchant_clerk".to_owned()],
            "union" => vec!["poor_laborer".to_owned(), "cult_dockyard_solidarity".to_owned()],
            "government" | "office" => vec!["class_bureaucrat".to_owned(), "gentry_heir".to_owned()],
            "military" => vec!["army_veteran".to_owned(), "cult_martial_ethos".to_owned()],
            "party" => vec!["class_student_intelligentsia".to_owned(), "local_networks".to_owned()],
            _ => vec!["local_networks".to_owned()],
        };
        let faction = match ideology_idx % 5 {
            0 => vec!["fac_conservative".to_owned()],
            1 => vec!["fac_liberal_reform".to_owned()],
            2 => vec!["fac_nationalist".to_owned()],
            3 => vec!["fac_labor_solidarity".to_owned()],
            _ => vec!["fac_militarist".to_owned()],
        };
        Self {
            ethnicity: defaults.ethnicity,
            culture: defaults.culture,
            class,
            faction,
        }
    }

    pub fn merged(&self) -> Vec<String> {
        let mut out = Vec::new();
        for tag in self
            .ethnicity
            .iter()
            .chain(self.culture.iter())
            .chain(self.class.iter())
            .chain(self.faction.iter())
        {
            add_tag_with_physical_exclusivity(&mut out, tag);
        }
        out
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ActiveLeader {
    pub id: String,
    pub name: String,
    pub title: String,
    pub org_id: String,
    pub generation: u32,
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound_person_id: Option<String>,
    pub alive: bool,
    pub friction_bp: u16,
    pub mobilization_bp: u16,
    #[serde(default)]
    pub tenure_days: u16,
    #[serde(default = "default_max_tenure")]
    pub max_tenure_days: u16,
}

impl ActiveLeader {
    pub fn all_tags(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.tags.len() + self.hidden_tags.len());
        for tag in self.tags.iter().chain(self.hidden_tags.iter()) {
            add_tag_with_physical_exclusivity(&mut out, tag);
        }
        out
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LeaderPool {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub active: BTreeMap<String, ActiveLeader>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub generations: BTreeMap<String, u32>,
}

impl LeaderPool {
    pub fn is_empty(&self) -> bool {
        self.active.is_empty() && self.generations.is_empty()
    }

    /// Returns the existing alive leader for `org_id`, or deterministically draws
    /// a new one weighted by the organization's `ethnicity + culture + class + faction` tags.
    pub fn contact_organization(
        &mut self,
        org_id: &str,
        polity_id: &str,
        org_kind_key: &str,
        ideology_idx: usize,
        seed: u64,
        bound_person_id: Option<String>,
    ) -> (&ActiveLeader, bool) {
        let needs_draw = self
            .active
            .get(org_id)
            .is_none_or(|leader| !leader.alive);
        if needs_draw {
            let next_gen = self.generations.entry(org_id.to_owned()).or_insert(0);
            *next_gen = next_gen.saturating_add(1);
            let generation = *next_gen;
            let leader = draw_leader(
                org_id,
                polity_id,
                org_kind_key,
                ideology_idx,
                generation,
                seed,
                bound_person_id,
            );
            self.active.insert(org_id.to_owned(), leader);
            return (self.active.get(org_id).expect("leader drawn"), true);
        }
        if let Some(existing) = self.active.get_mut(org_id) {
            if existing.bound_person_id.is_none() && bound_person_id.is_some() {
                existing.bound_person_id = bound_person_id;
            }
        }
        (self.active.get(org_id).expect("leader present"), false)
    }

    /// Replaces the leader for `org_id` with the next generation drawn from live org tags.
    /// Returns `(new_leader, old_leader_name)`.
    pub fn replace_leader(
        &mut self,
        org_id: &str,
        polity_id: &str,
        org_kind_key: &str,
        ideology_idx: usize,
        seed: u64,
        bound_person_id: Option<String>,
    ) -> (ActiveLeader, Option<String>) {
        let old_name = self.active.get_mut(org_id).map(|existing| {
            existing.alive = false;
            existing.name.clone()
        });
        let next_gen = self.generations.entry(org_id.to_owned()).or_insert(0);
        *next_gen = next_gen.saturating_add(1);
        let generation = *next_gen;
        let leader = draw_leader(
            org_id,
            polity_id,
            org_kind_key,
            ideology_idx,
            generation,
            seed,
            bound_person_id,
        );
        self.active.insert(org_id.to_owned(), leader.clone());
        (leader, old_name)
    }
}

fn mix(seed: u64, text: &str, salt: u64) -> u64 {
    let mut h = seed ^ salt.wrapping_mul(0x9e3779b97f4a7c15);
    for b in text.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
    }
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58476d1ce4e5b9);
    h ^= h >> 27;
    h.wrapping_mul(0x94d049bb133111eb)
}

fn draw_leader(
    org_id: &str,
    polity_id: &str,
    org_kind_key: &str,
    ideology_idx: usize,
    generation: u32,
    seed: u64,
    bound_person_id: Option<String>,
) -> ActiveLeader {
    let profile = OrgTagProfile::for_org(polity_id, org_kind_key, ideology_idx);
    let mut tags = profile.merged();
    let h1 = mix(seed, org_id, u64::from(generation));
    let h2 = mix(h1, polity_id, 0x51a7);
    let h3 = mix(h2, org_kind_key, 0x9b3d);

    let public_pool = [
        "literate",
        "local_networks",
        "cult_print_salon",
        "cult_salon_diplomacy",
        "per_charismatic",
        "per_cautious",
        "per_frugal",
        "per_patronizing",
        "class_artisan_master",
        "class_banker_financier",
    ];
    let hidden_pool = [
        "per_pragmatic",
        "per_mercenary",
        "per_zealous",
        "per_suspicious",
        "per_incorruptible",
        "per_ruthless",
        "cult_secret_brotherhood",
    ];
    add_tag_with_physical_exclusivity(&mut tags, public_pool[(h1 as usize) % public_pool.len()]);
    if (h2 & 1) == 0 {
        let extra = public_pool[((h2 >> 8) as usize) % public_pool.len()];
        add_tag_with_physical_exclusivity(&mut tags, extra);
    }

    let mut hidden_tags = Vec::new();
    let h_first = hidden_pool[(h3 as usize) % hidden_pool.len()];
    if !tags.iter().any(|t| t == h_first) {
        add_tag_with_physical_exclusivity(&mut hidden_tags, h_first);
    }
    if (h3 & 2) == 0 {
        let h_second = hidden_pool[((h3 >> 12) as usize) % hidden_pool.len()];
        if !tags.iter().any(|t| t == h_second) {
            add_tag_with_physical_exclusivity(&mut hidden_tags, h_second);
        }
    }

    let name = pick_name(polity_id, h1, h2);
    let title = match org_kind_key {
        "enterprise" => "董事经理",
        "chamber" => "商会会长",
        "union" => "工会委员长",
        "government" | "office" => "政务干事",
        "military" => "驻军长官",
        "party" => "派系主委",
        _ => "组织首领",
    }
    .to_owned();
    let friction_bp = 1200 + ((h2 >> 16) % 2400) as u16;
    let mobilization_bp = 1500 + ((h1 >> 16) % 2500) as u16;
    let max_tenure_days = 180 + ((h3 >> 20) % 361) as u16;
    ActiveLeader {
        id: format!("pool:{org_id}:g{generation}"),
        name,
        title,
        org_id: org_id.to_owned(),
        generation,
        tags,
        hidden_tags,
        bound_person_id,
        alive: true,
        friction_bp,
        mobilization_bp,
        tenure_days: 0,
        max_tenure_days,
    }
}

fn pick_name(polity_id: &str, h1: u64, h2: u64) -> String {
    let key = polity_id.strip_prefix("state:").unwrap_or(polity_id);
    let (given, family): (&[&str], &[&str]) = match key {
        "country_fra" => (
            &["亨利", "保罗", "皮埃尔", "儒勒", "阿尔芒", "夏尔"],
            &["迪邦", "马丁", "莫罗", "贝尔纳", "洛朗", "吉拉尔"],
        ),
        "british_isles_1900" | "united_states_1900" => (
            &["亚瑟", "爱德华", "托马斯", "乔治", "威廉", "亨利"],
            &["卡特", "克拉克", "贝内特", "休斯", "沃克", "泰勒"],
        ),
        "german_empire" | "austria_hungary" => (
            &["卡尔", "奥托", "弗里德里希", "汉斯", "海因里希", "埃米尔"],
            &["韦伯", "施密特", "贝克尔", "克劳斯", "霍夫曼", "里希特"],
        ),
        "russian_empire" => (
            &["伊万", "谢尔盖", "彼得", "尼古拉", "阿列克谢", "德米特里"],
            &["索科洛夫", "莫罗佐夫", "奥尔洛夫", "波波夫", "诺维科夫", "沃尔科夫"],
        ),
        "qing_empire" => (
            &["承钧", "文涛", "景明", "守信", "振邦", "德海"],
            &["沈", "周", "陈", "顾", "徐", "韩"],
        ),
        "empire_of_japan" => (
            &["健一", "诚治", "政雄", "秀夫", "一郎", "武彦"],
            &["高桥", "佐藤", "渡边", "小林", "加藤", "中村"],
        ),
        "ottoman_empire" => (
            &["穆斯塔法", "伊斯梅尔", "哈桑", "凯末尔", "优素福", "阿里"],
            &["贝伊", "埃芬迪", "帕夏", "阿加", "德米尔", "卡亚"],
        ),
        _ => (
            &["马可", "安东尼奥", "卡洛斯", "路易斯", "曼努埃尔", "胡安"],
            &["费雷拉", "莫拉莱斯", "席尔瓦", "加西亚", "罗西", "里维拉"],
        ),
    };
    let g = given[(h1 as usize) % given.len()];
    let f = family[(h2 as usize) % family.len()];
    if matches!(key, "qing_empire" | "empire_of_japan") {
        format!("{f}{g}")
    } else {
        format!("{g}·{f}")
    }
}
