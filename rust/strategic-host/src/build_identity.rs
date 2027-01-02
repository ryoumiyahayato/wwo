use std::sync::OnceLock;

const RAW: &str = include_str!(concat!(env!("OUT_DIR"), "/wwo-build-id.txt"));

pub struct Identity {
    pub commit: &'static str,
    pub state: &'static str,
    pub channel: &'static str,
    pub number: u64,
}

impl Identity {
    pub fn short_commit(&self) -> &'static str {
        self.commit.get(..9).unwrap_or(self.commit)
    }
}

pub fn get() -> &'static Identity {
    static IDENTITY: OnceLock<Identity> = OnceLock::new();
    IDENTITY.get_or_init(|| {
        let mut fields = RAW.trim().split('|');
        let number = fields.next().and_then(|field| field.parse().ok()).unwrap_or(0);
        let commit = fields.next().unwrap_or("unknown");
        let state = fields.next().unwrap_or("unknown");
        let channel = fields.next().unwrap_or("unknown");
        Identity { commit, state, channel, number }
    })
}

pub fn display() -> &'static str { env!("WWO_DISPLAY_VERSION") }

pub fn window_title() -> String { display().to_owned() }

#[cfg(windows)]
pub fn check() -> std::io::Result<()> {
    let id = get();
    let valid = match id.channel {
        "release" => id.number > 0 && id.state == "clean",
        "local" => id.number > 0 && option_env!("WWO_ISOLATED_LOCAL_ROOT").is_some(),
        "development" | "validation" => id.number == 0,
        _ => false,
    };
    if !valid || id.commit.len() != 40 || !matches!(id.state, "dirty" | "clean") {
        return Err(std::io::Error::other("This WWO executable lacks a valid build identity. Use the Windows build or build with wwo-cargo.ps1."));
    }
    Ok(())
}
