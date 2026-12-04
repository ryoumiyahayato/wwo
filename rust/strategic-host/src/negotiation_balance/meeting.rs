//! A transient editing session. Only the four pan choices cross the submission boundary.
use super::{dynamics::smooth, tuning::*, Balance, BalanceError, Chip, ChipId, ChipKind, Pan};

pub type Choices = [Option<Pan>; 4];
pub type Point = [f32; 2];
pub type Rect = [f32; 4];

pub fn viewport([w, h]: [u32; 2]) -> Rect {
    let [w, h] = [w as f32, h as f32];
    let scale = (w / DESIGN_SIZE[0]).min(h / DESIGN_SIZE[1]);
    let [sw, sh] = DESIGN_SIZE.map(|n| n * scale);
    [(w - sw) * 0.5, (h - sh) * 0.5, sw, sh]
}

pub fn logical(size: [u32; 2], pos: [f64; 2]) -> Point {
    let [x, y, w, _] = viewport(size);
    [
        (pos[0] as f32 - x) * DESIGN_SIZE[0] / w,
        (pos[1] as f32 - y) * DESIGN_SIZE[0] / w,
    ]
}

/// Condition bars use screen edges even when the instrument is letterboxed.
pub(super) fn condition_bar(size: [u32; 2], pan: Pan) -> Rect {
    let [x, y, w, _] = viewport(size);
    let scale = w / DESIGN_SIZE[0];
    let width = size[0] as f32 / (6. * scale);
    [-x / scale + 5. * width * pan.index() as f32, -y / scale, width, size[1] as f32 / scale]
}

pub fn contains([x, y, w, h]: Rect, [px, py]: Point) -> bool {
    px >= x && px <= x + w && py >= y && py <= y + h
}

pub(super) fn instrument_pan_floor(pan: Pan, angle: f32) -> Point {
    [
        PIVOT[0] + pan.sign() * ARM * angle.cos(),
        PIVOT[1] + pan.sign() * ARM * angle.sin() + CHAIN_LENGTH,
    ]
}

pub(super) const INSTRUMENT_SCALE: f32 = 1.12;
pub(super) const INSTRUMENT_OFFSET: Point = [PIVOT[0] * (1. - INSTRUMENT_SCALE), 41.];

pub fn pan_floor(pan: Pan, angle: f32) -> Point {
    let [x, y] = instrument_pan_floor(pan, angle);
    [x * INSTRUMENT_SCALE + INSTRUMENT_OFFSET[0], y * INSTRUMENT_SCALE + INSTRUMENT_OFFSET[1]]
}

pub fn pan_at(point: Point, angle: f32) -> Option<Pan> {
    [Pan::Left, Pan::Right].into_iter().find(|&pan| {
        let [x, y] = pan_floor(pan, angle);
        contains([x - 86., y - 78., 172., 109.], point)
    })
}

pub const BACK: Rect = [402., 639., 96., 34.];
pub const RESET: Rect = [512., 639., 96., 34.];
pub const SUBMIT: Rect = [622., 639., 96., 34.];

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Card(ChipKind, Pan),
    Pan(Pan),
    Back,
    Reset,
    Submit,
}
struct Press {
    target: Target,
    origin: Point,
    moved: bool,
}

pub enum Action {
    Submit,
    Back,
}

#[derive(Default)]
pub struct Participant {
    pub name: String,
    pub office: String,
    pub polity: String,
}

pub struct Meeting {
    pub balance: Balance,
    pub people: [Participant; 2],
    pub subject: String,
    pub chips: [Chip; 4],
    pub threshold: f64,
    choices: Choices,
    pub click_pan: Pan,
    ids: [Option<ChipId>; 4],
    pub age: f64,
    press: Option<Press>,
    pub cursor: Point,
}

impl Meeting {
    pub fn new(
        chips: [Chip; 4],
        threshold: f64,
        people: [Participant; 2],
        subject: String,
        reduced: bool,
    ) -> Self {
        let mut balance = Balance::new();
        balance.set_reduced_motion(reduced);
        Self {
            balance,
            people,
            subject,
            chips,
            threshold,
            choices: [None; 4],
            click_pan: Pan::Left,
            ids: [None; 4],
            age: if reduced { Self::reveal_time() } else { 0. },
            press: None,
            cursor: [-1.; 2],
        }
    }

    fn reveal_time() -> f64 {
        TRAY_SECONDS + 3. * CARD_STAGGER
    }
    pub fn animated(&self) -> bool {
        self.age < Self::reveal_time() || self.balance.is_animating()
    }
    pub fn advance(&mut self, dt: f64) {
        self.age = (self.age + dt).min(Self::reveal_time());
        self.balance.advance(dt);
    }
    pub fn choices(&self) -> Choices {
        self.choices
    }

    #[cfg(feature = "visual-audit")]
    pub fn stage_audit_terms(&mut self) -> Result<(), BalanceError> {
        let mut kinds = ChipKind::ALL;
        kinds.sort_by(|a, b| self.chips[b.index()].weight.total_cmp(&self.chips[a.index()].weight));
        self.place(kinds[0], Some(Pan::Left))?;
        self.place(kinds[1], Some(Pan::Right))?;
        self.advance(4.);
        Ok(())
    }
    pub fn frame(&self) -> super::Frame {
        self.balance.frame_with_threshold(self.threshold)
    }

    pub fn card_rect(&self, size: [u32; 2], side: Pan, kind: ChipKind) -> Rect {
        let [x, y, width, _] = condition_bar(size, side);
        let i = kind.index();
        let progress = smooth((self.age - i as f64 * CARD_STAGGER) / TRAY_SECONDS) as f32;
        [
            x + 10.,
            y + 10.
                + 46. * (if side == Pan::Right {
                    self.choices[..i].iter().filter(|&&pan| pan != Some(Pan::Left)).count()
                } else {
                    i
                }) as f32
                + TRAY_RISE * (1. - progress),
            width - 20.,
            39.,
        ]
    }

    fn target(&self, size: [u32; 2], at: Point) -> Option<Target> {
        if contains(BACK, at) {
            return Some(Target::Back);
        }
        if contains(SUBMIT, at) {
            return Some(Target::Submit);
        }
        if contains(RESET, at) {
            return Some(Target::Reset);
        }
        [Pan::Left, Pan::Right].into_iter().find_map(|side| {
            ChipKind::ALL.into_iter().find(|&kind| {
                (side == Pan::Left || self.choices[kind.index()] != Some(Pan::Left))
                    && contains(self.card_rect(size, side, kind), at)
            }).map(|kind| Target::Card(kind, side))
        })
            .or_else(|| pan_at(at, self.frame().angle).map(Target::Pan))
    }

    pub fn press(&mut self, size: [u32; 2], at: Point) {
        self.cursor = at;
        self.press = self.target(size, at).map(|target| Press {
            target,
            origin: at,
            moved: false,
        });
    }

    pub fn motion(&mut self, at: Point) {
        self.cursor = at;
        if let Some(p) = &mut self.press {
            p.moved |= (at[0] - p.origin[0]).hypot(at[1] - p.origin[1]) >= DRAG_DISTANCE;
        }
    }

    pub fn cancel(&mut self) {
        self.press = None;
        self.cursor = [-1.; 2];
    }
    pub fn dragging(&self) -> Option<ChipKind> {
        match &self.press {
            Some(Press {
                target: Target::Card(kind, _),
                moved: true,
                ..
            }) => Some(*kind),
            _ => None,
        }
    }

    pub fn release(&mut self, size: [u32; 2], at: Point) -> Result<Option<Action>, BalanceError> {
        self.motion(at);
        let Some(p) = self.press.take() else {
            return Ok(None);
        };
        if p.moved {
            if let (Target::Card(kind, _), Some(pan)) = (p.target, pan_at(at, self.frame().angle)) {
                self.place(kind, Some(pan))?;
            }
        } else if self.target(size, at) == Some(p.target) {
            match p.target {
                Target::Back => return Ok(Some(Action::Back)),
                Target::Submit => return Ok(Some(Action::Submit)),
                Target::Reset => {
                    self.balance.clear();
                    self.choices = [None; 4];
                    self.ids = [None; 4];
                    self.click_pan = Pan::Left;
                }
                Target::Pan(pan) => self.click_pan = pan,
                Target::Card(kind, side) => {
                    let target = if side == Pan::Right { side } else { self.click_pan };
                    let pan = self.choices[kind.index()].is_none().then_some(target);
                    self.place(kind, pan)?;
                }
            }
        }
        Ok(None)
    }

    fn place(&mut self, kind: ChipKind, pan: Option<Pan>) -> Result<(), BalanceError> {
        let i = kind.index();
        if self.choices[i] == pan {
            return Ok(());
        }
        let existing = self.ids[i].filter(|id| self.balance.entries.iter().any(|e| e.id == *id));
        if let Some(id) = existing {
            self.balance.edit_placement(id, pan)?;
        } else if let Some(pan) = pan {
            self.ids[i] = Some(self.balance.add(pan, self.chips[i].clone())?);
        }
        self.choices[i] = pan;
        Ok(())
    }
}
