use std::{fs,io,path::Path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MapStyleTheme {
    #[default]
    OilAtlas,
    RealisticNatural,
}

impl MapStyleTheme {
    pub fn id(self) -> &'static str {
        match self {
            Self::OilAtlas => "oil_atlas",
            Self::RealisticNatural => "realistic_natural",
        }
    }
    pub fn from_id(raw: &str) -> Self {
        match raw.trim().trim_matches('"') {
            "realistic_natural" | "true" => Self::RealisticNatural,
            _ => Self::OilAtlas,
        }
    }
    pub fn shader_index(self) -> f32 {
        match self {
            Self::OilAtlas => 0.0,
            Self::RealisticNatural => 1.0,
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::OilAtlas => Self::RealisticNatural,
            Self::RealisticNatural => Self::OilAtlas,
        }
    }
}

pub struct Preferences {
    pub fullscreen:bool,
    pub volume:u8,
    pub english:bool,
    pub reduce_opening_motion:bool,
    pub interface_theme:crate::skin1900::Style,
    pub map_style_theme:MapStyleTheme,
    pub fixed_painting:Option<String>,
    pub last_painting:Option<String>,
}

impl Default for Preferences {
    fn default()->Self {Self{fullscreen:false,volume:80,english:false,reduce_opening_motion:false,interface_theme:Default::default(),map_style_theme:MapStyleTheme::default(),fixed_painting:None,last_painting:None}}
}

impl Preferences {
    pub fn load(path:&Path)->Self {
        let mut value=Self::default();
        let Ok(contents)=fs::read_to_string(path) else{return value;};
        let mut section="";
        for line in contents.lines().map(str::trim) {
            if line.starts_with('[') {section=line;continue;}
            let Some((key,raw))=line.split_once('=') else{continue;};
            let raw=raw.trim();
            match (section,key.trim()) {
                ("[display]","fullscreen")=>value.fullscreen=raw=="true",
                ("[display]","locale")=>value.english=raw.trim_matches('"').starts_with("en"),
                ("[display]","reduce_opening_motion")=>value.reduce_opening_motion=raw=="true",
                ("[display]","interface_theme")=>value.interface_theme=crate::skin1900::Style::from_id(raw),
                ("[display]","map_style_theme")=>value.map_style_theme=MapStyleTheme::from_id(raw),
                ("[menu]","fixed")=>value.fixed_painting=painting_id(raw),
                ("[menu]","last")=>value.last_painting=painting_id(raw),
                ("[audio]","volume")=>{
                    if let Some(n)=raw.parse::<f64>().ok().filter(|n|n.is_finite()) {
                        value.volume=(n.clamp(0.,1.)*100.).round() as u8;
                    }
                }
                _=>{}
            }
        }
        value
    }

    pub fn locale(&self)->&'static str {
        if self.english {"en"} else {"zh_CN"}
    }
    pub fn map_style_theme(&self)->&'static str {
        self.map_style_theme.id()
    }

    pub fn save(&self,path:&Path)->io::Result<()> {
        let mut text=read_settings(path)?;
        set(&mut text,"[display]","fullscreen",&self.fullscreen.to_string());
        set(&mut text,"[display]","reduce_opening_motion",&self.reduce_opening_motion.to_string());
        set(&mut text,"[display]","interface_theme",&format!("\"{}\"",self.interface_theme.id()));
        set(&mut text,"[display]","map_style_theme",&format!("\"{}\"",self.map_style_theme()));
        set(&mut text,"[display]","locale",&format!("\"{}\"",self.locale()));
        set(&mut text,"[audio]","volume",&format!("{:.2}",f64::from(self.volume)/100.));
        set(&mut text,"[menu]","fixed",&format!("\"{}\"",self.fixed_painting.as_deref().unwrap_or("")));
        set(&mut text,"[menu]","last",&format!("\"{}\"",self.last_painting.as_deref().unwrap_or("")));
        write_settings(path,text)
    }
}

fn read_settings(path:&Path)->io::Result<String> {
    match fs::read_to_string(path) {
        Err(error) if error.kind()==io::ErrorKind::NotFound=>Ok(String::new()),
        other=>other,
    }
}

fn write_settings(path:&Path,text:String)->io::Result<()> {
    if let Some(parent)=path.parent().filter(|path|!path.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let temporary=path.with_extension("cfg.rust-tmp");
    fs::write(&temporary,text)?;
    fs::rename(temporary,path)
}

#[cfg(windows)]
pub(crate) fn load_slot_previews<T:serde::de::DeserializeOwned>(path:&Path)->[Option<T>;5] {
    let mut slots = std::array::from_fn(|_| None);
    let mut active = false;
    for line in read_settings(path).unwrap_or_default().lines().map(str::trim) {
        if line.starts_with('[') {
            active = line == "[slot_previews]";
        } else if active {
            let Some((key, value)) = line.split_once('=') else {continue};
            let Ok(index) = key.trim().parse::<usize>() else {continue};
            if let Some(slot) = slots.get_mut(index) {
                *slot = serde_json::from_str(value).ok();
            }
        }
    }
    slots
}

#[cfg(windows)]
pub(crate) fn save_slot_preview(path:&Path,slot:u8,preview:&impl serde::Serialize)->io::Result<()> {
    let mut text = read_settings(path)?;
    set(&mut text,"[slot_previews]",&slot.to_string(),&serde_json::to_string(preview)?);
    write_settings(path,text)
}

fn painting_id(raw:&str)->Option<String> {
    let value=raw.trim_matches('"');
    (!value.is_empty()&&value.bytes().all(|byte|byte.is_ascii_lowercase()||byte.is_ascii_digit()||byte==b'-'))
        .then(||value.to_owned())
}

fn set(text:&mut String,section:&str,key:&str,value:&str) {
    let mut lines:Vec<_>=text.lines().collect();
    let line=format!("{key}={value}");
    if let Some(start)=lines.iter().position(|n|n.trim()==section) {
        let end=lines[start+1..].iter().position(|n|n.trim_start().starts_with('['))
            .map_or(lines.len(),|offset|start+1+offset);
        let existing=lines[start+1..end].iter().position(|line|line.split_once('=')
            .is_some_and(|(name,_)|name.trim()==key));
        if let Some(offset)=existing {lines[start+1+offset]=&line;}
        else {lines.insert(start+1,&line);}
    } else {
        if !lines.is_empty(){lines.push("");}
        lines.extend([section,&line]);
    }
    *text=lines.join("\n")+"\n";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_style_theme_defaults_to_oil_atlas_and_round_trips() {
        let mut prefs = Preferences::default();
        assert_eq!(prefs.map_style_theme, MapStyleTheme::OilAtlas);
        assert_eq!(prefs.map_style_theme(), "oil_atlas");
        assert_eq!(MapStyleTheme::from_id("classical_1900"), MapStyleTheme::OilAtlas);
        let dir = std::env::temp_dir().join(format!("wwo_prefs_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("prefs.cfg");
        assert_eq!(prefs.interface_theme, crate::skin1900::Style::Staff);
        prefs.interface_theme = crate::skin1900::Style::Walnut;
        prefs.map_style_theme = MapStyleTheme::RealisticNatural;
        prefs.save(&path).expect("save realistic");
        assert_eq!(Preferences::load(&path).map_style_theme, MapStyleTheme::RealisticNatural);
        prefs.map_style_theme = MapStyleTheme::OilAtlas;
        prefs.save(&path).expect("save oil atlas");
        let restored=Preferences::load(&path);
        assert_eq!(restored.map_style_theme, MapStyleTheme::OilAtlas);
        assert_eq!(restored.interface_theme, crate::skin1900::Style::Walnut);
        prefs.interface_theme = crate::skin1900::Style::Enamel;
        prefs.save(&path).expect("save enamel");
        let restored = Preferences::load(&path);
        assert_eq!(restored.interface_theme, crate::skin1900::Style::Enamel);
        assert_eq!(restored.map_style_theme, MapStyleTheme::OilAtlas);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&dir);
    }
}
