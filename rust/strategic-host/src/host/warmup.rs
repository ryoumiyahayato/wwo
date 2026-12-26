//! Present the painting before doing work. Each successful presentation
//! advances at most one render step, including the final fully filled bar.
use super::{Host, Skin, View};
use crate::{loading1900::Progress, render::opening::{Pass, Setup}};
use std::{io, time::Instant};
#[cfg(windows)]
use crate::{native_start::OpeningMap, render::opening::CityJob};

pub(super) struct Stage {
    step: Step,
    bar: Progress,
}

enum Step {
    Countries,
    Pipelines(Setup),
    #[cfg(windows)]
    Network(std::thread::JoinHandle<io::Result<Box<OpeningMap>>>),
    #[cfg(windows)]
    Cities(CityJob),
    Flags,
    Gpu(Pass),
}

impl Step {
    fn completed(&self) -> u32 {
        match self {
            Self::Countries => 0,
            Self::Pipelines(Setup::Landscape) => 3,
            Self::Pipelines(Setup::Battle) => 6,
            Self::Pipelines(Setup::Surface) => 8,
            Self::Pipelines(Setup::Cloud) => 10,
            #[cfg(windows)]
            Self::Network(_) => 12,
            #[cfg(windows)]
            Self::Cities(job) => job.percent(),
            Self::Flags => 85,
            Self::Gpu(pass) => match pass {
                Pass::Compute => 87,
                Pass::Ground => 89,
                Pass::Globe => 91,
                Pass::Survey => 93,
                Pass::Models => 95,
                Pass::Instances => 97,
                Pass::Sync | Pass::Ready => 99,
            },
        }
    }
}

impl Stage {
    pub(super) fn new() -> Self {
        Self { step: Step::Countries, bar: Progress::default() }
    }

    pub(super) fn progress(&self, skin: &Skin) -> (&'static str, f32) {
        let label = match &self.step {
            Step::Countries => skin.choose("读取国家名录", "Reading the country directory"),
            Step::Pipelines(_) => skin.choose("准备渲染管线", "Preparing graphics pipelines"),
            #[cfg(windows)]
            Step::Network(_) => skin.choose("构建交通网络", "Building the transport network"),
            #[cfg(windows)]
            Step::Cities(job) => match job.percent() {
                0..=28 => skin.choose("布置城市与村落", "Placing cities and villages"),
                29..=53 => skin.choose("铺设道路与街区", "Building roads and districts"),
                54..=64 => skin.choose("布置城镇与聚落", "Placing towns and settlements"),
                65..=78 => skin.choose("准备交通与森林", "Preparing traffic and forests"),
                _ => skin.choose("上传城市场景", "Uploading cities"),
            },
            Step::Flags => skin.choose("准备地形、水域与国旗", "Preparing terrain, water and flags"),
            Step::Gpu(Pass::Ready) => return (skin.choose("准备就绪", "Ready"), 1.),
            Step::Gpu(Pass::Sync) if self.bar.at_fence() =>
                skin.choose("等待显卡同步", "Waiting for GPU synchronization"),
            Step::Gpu(_) => skin.choose("离屏绘制地球", "Rendering the globe offscreen"),
        };
        (label, self.bar.fraction())
    }
}

impl Host {
    pub(super) fn advance_selection_warmup(&mut self, view: &View) -> io::Result<()> {
        use Step::*;
        let Some(Stage { step, mut bar }) = self.selection_warmup.take() else { return Ok(()); };
        if !self.selection_globe() { return Ok(()); }
        let step = match step {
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
                Pipelines(Setup::Landscape)
            }
            Pipelines(setup) => {
                let renderer = self.renderer.as_mut().unwrap();
                if let Some(next) = renderer.prepare_opening_pipelines(setup)? {
                    Pipelines(next)
                } else {
                    #[cfg(windows)]
                    let next = if let Some(native) = self.config.native.as_ref()
                        .filter(|_| self.transport_scene.is_none() || !renderer.has_cold_scene()) {
                        Network(native.prepare_opening_map()?)
                    } else { Flags };
                    #[cfg(not(windows))]
                    let next = Flags;
                    next
                }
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
                    Cities(CityJob::start(renderer, map, &self.world.places, self.base.as_ref().unwrap(),
                        &self.world.tiles[0], self.landmarks.as_ref(), self.city_elevation.as_ref())?)
                }
            }
            #[cfg(windows)]
            Network(worker) => Network(worker),
            #[cfg(windows)]
            Cities(job) if job.finished() => {
                self.transport_scene = Some(job.install(self.renderer.as_mut().unwrap())?);
                Flags
            }
            #[cfg(windows)]
            Cities(job) => Cities(job),
            Flags | Gpu(_) => {
                // A resize or survey publication can replace visible pages
                // during submission. Recheck them before leaving the painting.
                let renderer = self.renderer.as_mut().unwrap();
                if renderer.awaiting_flag_ink() || !renderer.jump_ready(&self.camera, self.size, Instant::now()) {
                    Flags
                } else if let Gpu(pass) = step {
                    // Present 99% even if the queue already completed on a cached visit.
                    if pass == Pass::Sync && !bar.at_fence() {
                        Gpu(pass)
                    } else {
                        let next = renderer.warm_opening_frame(pass, view, self.base.as_ref().unwrap());
                        if pass == Pass::Ready && next == Pass::Ready {
                            let now = Instant::now();
                            self.opening_nav.last_input = now;
                            self.opening_nav.last_animation = now;
                            return Ok(());
                        }
                        Gpu(next)
                    }
                } else {
                    Gpu(Pass::Compute)
                }
            }
        };
        bar.advance(step.completed());
        self.selection_warmup = Some(Stage { step, bar });
        Ok(())
    }
}
