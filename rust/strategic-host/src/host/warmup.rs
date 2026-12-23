//! Present the painting before doing work. Each successful presentation
//! advances at most one stage, including the final fully filled bar.
use super::{Host, Skin, View};
use std::{io, time::Instant};
#[cfg(windows)]
use crate::native_start::OpeningMap;

pub(super) enum Stage {
    Countries,
    Pipelines,
    #[cfg(windows)]
    Network(std::thread::JoinHandle<io::Result<Box<OpeningMap>>>),
    #[cfg(windows)]
    Cities(Box<OpeningMap>),
    Flags,
    Globe,
    Ready,
}

impl Stage {
    pub(super) fn progress(&self, skin: &Skin) -> (&'static str, f32) {
        let (completed, label) = match self {
            Self::Countries => (0, skin.choose("读取国家名录", "Reading the country directory")),
            Self::Pipelines => (1, skin.choose("准备渲染管线", "Preparing graphics pipelines")),
            #[cfg(windows)]
            Self::Network(_) => (2, skin.choose("构建交通网络", "Building the transport network")),
            #[cfg(windows)]
            Self::Cities(_) => (3, skin.choose("构建并上传城市场景", "Building and uploading cities")),
            Self::Flags => (4, skin.choose("准备地形、水域与国旗", "Preparing terrain, water and flags")),
            Self::Globe => (5, skin.choose("离屏绘制地球", "Rendering the globe offscreen")),
            Self::Ready => (6, skin.choose("准备就绪", "Ready")),
        };
        (label, completed as f32 / 6.)
    }
}

impl Host {
    pub(super) fn advance_selection_warmup(&mut self, view: &View) -> io::Result<()> {
        use Stage::*;
        let Some(stage) = self.selection_warmup.take() else { return Ok(()); };
        if !self.selection_globe() { return Ok(()); }
        self.selection_warmup = Some(match stage {
            Countries => {
                self.emit(super::Request::Lobby { verb: "select", polity: "", slot: 0 });
                if self.state.lobby.as_ref().is_none_or(|s| !s.selection_ready || s.loading || s.busy) {
                    return Err(io::Error::other(if self.feedback.is_empty() {
                        "开局国家名录不可用".to_owned()
                    } else {
                        self.feedback.clone()
                    }));
                }
                self.filter_countries();
                Pipelines
            }
            Pipelines => {
                let renderer = self.renderer.as_mut().unwrap();
                renderer.prepare_opening_pipelines()?;
                #[cfg(windows)]
                if let Some(native) = self.config.native.as_ref()
                    .filter(|_| self.transport_scene.is_none() || !renderer.has_cold_scene()) {
                    self.selection_warmup = Some(Network(native.prepare_opening_map()?));
                    return Ok(());
                }
                Flags
            }
            #[cfg(windows)]
            Network(worker) if worker.is_finished() => {
                let mut map = worker.join().map_err(|_| io::Error::other("开局交通网络构建中断"))??;
                let renderer = self.renderer.as_ref().unwrap();
                if renderer.has_cold_scene() {
                    renderer.reuse_cold_rails(&mut map.scene);
                    self.transport_scene = Some(map.scene);
                    Flags
                } else {
                    Cities(map)
                }
            }
            #[cfg(windows)]
            Network(worker) => Network(worker),
            #[cfg(windows)]
            Cities(mut map) => {
                let renderer = self.renderer.as_mut().unwrap();
                renderer.startup_cold_upload(&map.network, &map.districts, &self.world.places,
                    self.base.as_ref().unwrap(), &self.world.tiles[0], self.landmarks.as_ref(),
                    self.city_elevation.as_ref(), &mut map.scene)?;
                if !renderer.has_cold_scene() {
                    return Err(io::Error::other("无法准备开局城市场景，缺少 QWG 水陆边界"));
                }
                self.transport_scene = Some(map.scene);
                Flags
            }
            Flags | Globe | Ready => {
                // A resize or a newly published survey can replace the visible
                // pages while the offscreen submission is still in flight.
                let renderer = self.renderer.as_mut().unwrap();
                if renderer.awaiting_flag_ink() || !renderer.jump_ready(&self.camera, self.size, Instant::now()) {
                    Flags
                } else if matches!(stage, Flags) || !renderer.warm_opening_frame(view, self.base.as_ref().unwrap())? {
                    Globe
                } else if matches!(stage, Globe) {
                    Ready
                } else {
                    let now = Instant::now();
                    self.opening_nav.last_input = now;
                    self.opening_nav.last_animation = now;
                    return Ok(());
                }
            }
        });
        Ok(())
    }
}
