use super::{decode_rgba, Host};
use crate::formal_ui::gameplay::{operations, Drawer};
use std::{fs, io, path::Path, time::Instant};
use wwo_map_lab::formal_bootstrap::organization_diplomacy::{DiplomaticOrder, ProposalAssessment};

const FRAMES: [(&str, Drawer); 9] = [
    ("01-main", Drawer::Closed),
    ("02-register", Drawer::Register),
    ("03-actions", Drawer::Actions),
    ("04-government", Drawer::Government),
    ("05-forces", Drawer::Forces),
    ("06-finance", Drawer::Finance),
    ("07-telegraph", Drawer::Telegraph),
    ("08-crises", Drawer::Crises),
    ("09-bargaining-balance", Drawer::Diplomacy),
];

fn planned_frames() -> [String; FRAMES.len()] {
    FRAMES.map(|(name, _)| format!("{name}.png  NOT RUN  -  -"))
}

pub(super) fn initialize_summary(output: &Path) -> io::Result<()> {
    fs::create_dir_all(output)?;
    write_summary(&output.join("audit-summary.txt"), &planned_frames())
}

impl Host {
    pub(super) fn run_visual_audit(&mut self, output: &Path) -> io::Result<()> {
        let summary = output.join("audit-summary.txt");
        let mut lines = planned_frames();

        let native = self.config.native.as_mut().ok_or_else(|| io::Error::other("native session missing"))?;
        let content = native.install_visual_audit()?;
        native.update_view(&mut self.state)?;
        self.world_view_changed(false, true, Instant::now());
        self.loading_fade = None;
        self.hud.desk.deferred = content.deferred_events;
        self.locate([2.3522, 48.8566], 6000.);
        self.camera.north_up();

        if !self.gameplay_visible() || self.gameplay_modal() {
            return Err(io::Error::other("audit world did not reach the unobstructed gameplay map"));
        }
        let mut draft = Some(content.draft);
        let mut failed = false;
        for (index, (name, drawer)) in FRAMES.into_iter().enumerate() {
            self.hud.desk.open(drawer);
            let mut warnings = Vec::new();
            let file = output.join(format!("{name}.png"));
            let result = if drawer == Drawer::Diplomacy {
                draft.take().ok_or_else(|| io::Error::other("audit trade draft missing")).and_then(|draft| draft)
                    .and_then(|draft| self.stage_audit_meeting(draft))
                    .and_then(|()| self.draw_meeting_with_capture(Some(&file)))
            } else {
                if let Err(error) = self.prepare_audit_drawer(drawer) {
                    warnings.push(error.to_string());
                }
                if matches!(drawer, Drawer::Telegraph | Drawer::Crises) {
                    if let Err(error) = &content.briefing {
                        warnings.push(error.to_string());
                    }
                }
                self.draw_with_capture(Some(&file))
            };
            if drawer != Drawer::Closed && drawer != Drawer::Diplomacy
                && self.hud.desk.row_count.get() < 2
            {
                warnings.push("drawer produced fewer than two rows".into());
            }
            let (line, problem) = frame_result(&file, self.size, result, warnings);
            eprintln!("{line}");
            lines[index] = line;
            failed |= problem;
            if let Err(error) = write_summary(&summary, &lines) {
                eprintln!("Could not update audit-summary.txt: {error}");
            }
        }
        write_summary(&summary, &lines)?;
        if failed {
            return Err(io::Error::other("one or more visual audit frames failed validation; see audit-summary.txt"));
        }
        Ok(())
    }

    fn prepare_audit_drawer(&mut self, drawer: Drawer) -> io::Result<()> {
        let panel = match drawer {
            Drawer::Forces => operations::Panel::Forces,
            Drawer::Finance => operations::Panel::Finance,
            _ => return Ok(()),
        };
        let world = self.config.native.as_ref().and_then(crate::native_start::NativeSession::active_world)
            .ok_or_else(|| io::Error::other("audit world missing"))?;
        operations::select_audit_detail(&mut self.hud.desk.operations, world, panel)
    }

    fn stage_audit_meeting(&mut self, (order, assessment): (DiplomaticOrder, ProposalAssessment)) -> io::Result<()> {
        let world = self.config.native.as_ref().and_then(crate::native_start::NativeSession::active_world)
            .ok_or_else(|| io::Error::other("audit world missing"))?;
        self.hud.desk.begin_meeting(world, &self.world, &self.skin, order, assessment, false)?;
        let meeting = self.meeting_mut().ok_or_else(|| io::Error::other("audit meeting missing"))?;
        meeting.stage_audit_terms().map_err(io::Error::other)?;
        self.last_present = Instant::now();
        Ok(())
    }
}

fn write_summary(path: &Path, lines: &[String]) -> io::Result<()> {
    fs::write(path, format!("PNG  STATUS  DIMENSIONS  NON-BLACK VISIBLE PIXELS\n{}\n", lines.join("\n")))
}

fn frame_result(path: &Path, viewport: [u32; 2], result: io::Result<bool>, mut warnings: Vec<String>) -> (String, bool) {
    let name = path.file_name().expect("named PNG").to_string_lossy();
    let decoded = result.and_then(|captured| {
        if !captured {
            return Err(io::Error::other("renderer returned without a PNG"));
        }
        decode_rgba(fs::File::open(path)?)
    });
    let frame = match decoded {
        Ok(frame) => frame,
        Err(error) => return (format!("{name}  ERROR  -  -  {}", error.to_string().replace(['\r', '\n'], " ")), true),
    };
    let [width, height] = frame.size;
    if frame.size != viewport {
        warnings.push(format!("expected {}x{}", viewport[0], viewport[1]));
    }
    let first = &frame.pixels[..3];
    let mut varied = false;
    let mut lit = 0;
    for pixel in frame.pixels.chunks_exact(4) {
        varied |= &pixel[..3] != first;
        if pixel[3] != 0 && pixel[..3].iter().any(|&channel| channel > 8) {
            lit += 1;
        }
    }
    let fraction = lit as f64 / (f64::from(width) * f64::from(height));
    if !varied { warnings.push("monochrome capture".into()); }
    if fraction < 0.01 { warnings.push("less than 1% non-black visible pixels".into()); }
    let metrics = format!("{width}x{height}  {:.2}%", fraction * 100.);
    if warnings.is_empty() {
        (format!("{name}  OK  {metrics}"), false)
    } else {
        let detail = warnings.join(" | ").replace(['\r', '\n'], " ");
        (format!("{name}  WARN  {metrics}  {detail}"), true)
    }
}
