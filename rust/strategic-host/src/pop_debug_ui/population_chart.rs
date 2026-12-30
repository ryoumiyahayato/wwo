//! The dashboard frame owns both charts; rendering reads only the
//! published report. Hover selects a recorded day, never an interpolated value.
use super::*;
use std::f64::consts::TAU;

const PALETTE: [Color; 5] = [TEAL, GOLD, BLUE, [217, 139, 158, 255], [174, 150, 221, 255]];
const UNASSIGNED: Color = [112, 128, 137, 255];

pub(super) struct Slice {
    group: Option<usize>,
    count: u64,
    color: Color,
    end: f64,
}

// Keep all four household classes or five sectors. Only pool a long tail,
// and never renormalize known groups to hide unassigned residents.
pub(super) fn pie_slices(groups: &[Group], total: u64) -> Vec<Slice> {
    let count: u128 = groups.iter().map(|g| u128::from(g.count)).sum();
    if total == 0 || count != u128::from(total) {
        return Vec::new();
    }
    let mut slices = Vec::with_capacity(6);
    let known = groups
        .iter()
        .enumerate()
        .filter(|(_, g)| !g.unknown && g.count > 0);
    let limit = if known.clone().count() > 5 { 4 } else { 5 };
    let mut cumulative = 0_u64;
    let mut push = |group, count, color| {
        cumulative += count;
        let end = TAU * (cumulative as f64 / total as f64);
        slices.push(Slice {
            group,
            count,
            color,
            end,
        });
    };
    let mut other = 0;
    for (rank, (i, group)) in known.enumerate() {
        if rank < limit {
            push(Some(i), group.count, PALETTE[rank]);
        } else {
            other += group.count;
        }
    }
    if other > 0 {
        push(None, other, PALETTE[4]);
    }
    if let Some((i, group)) = groups.iter().enumerate().find(|(_, g)| g.unknown && g.count > 0) {
        push(Some(i), group.count, UNASSIGNED);
    }
    slices
}

// The atlas, not the UTF-8 length, determines the horizontal fit. Labels and
// numbers have disjoint cells, even when a long census label needs an ellipsis.
fn fitted(ui: &mut Surface<'_>, value: &str, [x, y, w, h]: [f32; 4], color: Color, right: bool) {
    if w <= 1. || h <= 0. {
        return;
    }
    let factor = ((w - 1.) / ui.skin.width(value, 0).max(1.))
        .clamp(0.72, 1.)
        .min(h / 23.);
    let anchor = if right { x + w } else { x };
    ui.skin.text_scaled(
        ui.text,
        value,
        0,
        [anchor, y + (h - 23. * factor) * 0.5, w],
        color,
        factor,
        right,
    );
}

fn pie_radius(w: f32, h: f32) -> f32 {
    (h * 0.5 - 6.).min(w * if w < 500. { 0.16 } else { 0.265 })
}

pub(super) fn draw_pie(ui: &mut Surface<'_>, area @ [x, y, w, h]: [f32; 4], data: &Distribution, total: u64) {
    if h < 20. {
        return;
    }
    ui.fill.rect(x, y, w, h, palette().shade);
    if data.slices.is_empty() {
        let empty = ui.word(("暂无分组数据", "No distribution"));
        fitted(ui, empty, area, palette().muted, false);
        return;
    }
    let r = pie_radius(w,h);
    let center = [x + r + 9., y + h * 0.5];
    let left = x + 2. * r + 20.;
    let spacing = ((h - 4.) / data.slices.len() as f32).min(38.);
    let first = center[1] - spacing * data.slices.len() as f32 * 0.5;
    let percent_w = (ui.skin.width("100.0%", 0) + 4.).min(w * 0.28);
    let percent_x = x + w - percent_w - 8.;
    let mut start = 0.;
    let mut points = Vec::with_capacity(98);
    for (i, slice) in data.slices.iter().enumerate() {
        let span = slice.end - start;
        let steps = (span * 15.).ceil().max(1.) as usize;
        points.clear();
        points.push(center);
        for k in 0..=steps {
            let a = start + span * k as f64 / steps as f64;
            points.push([center[0] + r * a.sin() as f32, center[1] - r * a.cos() as f32]);
        }
        ui.fill.shape(&points, slice.color);
        start = slice.end;
        let name = slice
            .group
            .map(|index| data.groups[index].label(ui.skin))
            .unwrap_or_else(|| ui.word(("其他", "Other")));
        let top = first + i as f32 * spacing;
        let side = (spacing * 0.52).min(10.);
        ui.fill
            .rect(left, top + (spacing - side) * 0.5, side, side, slice.color);
        fitted(
            ui,
            name,
            [left + 15., top, percent_x - left - 20., spacing],
            palette().ivory,
            false,
        );
        let mut percent = share(slice.count, total);
        if percent == "0.0%" {
            percent = "<0.1%".into();
        }
        if percent == "100.0%" && slice.count < total {
            percent = ">99.9%".into();
        }
        fitted(ui, &percent, [percent_x, top, percent_w, spacing], palette().ivory, true);
    }
}

pub(super) fn hover_pie(ui: &mut Surface<'_>, area @ [x,y,w,h]: [f32;4], data: &Distribution,
    total: u64, cursor: Option<[f64;2]>) {
    let Some(point) = cursor.filter(|&p| inside(area, p)) else { return; };
    if h < 20. || data.slices.is_empty() { return; }
    let r = pie_radius(w,h);
    let dx = point[0] - f64::from(x + r + 9.);
    let dy = point[1] - f64::from(y + h * 0.5);
    let active = if dx.hypot(dy) <= f64::from(r) {
        let angle = dx.atan2(-dy).rem_euclid(TAU);
        data.slices.iter().find(|s| angle < s.end)
    } else {
        let spacing = ((h - 4.) / data.slices.len() as f32).min(38.);
        let start = y + (h - data.slices.len() as f32 * spacing) / 2.;
        if point[0] < f64::from(x + 2. * r + 20.) || point[1] < f64::from(start) { return; }
        data.slices.get(((point[1] as f32 - start) / spacing) as usize)
    };
    if let Some(slice) = active {
        let title = slice.group.map_or_else(|| ui.word(("其他", "Other")),
            |i| data.groups[i].label(ui.skin));
        let lines = [
            title.into(),
            format!("{}  {}", ui.word(("人数", "People")), number(slice.count)),
            format!("{}  {:.4}%", ui.word(("占比", "Share")), 100. * slice.count as f64 / total as f64),
        ];
        tooltip(ui, area, point, &lines);
    }
}

// The same geometry drives painting and hit testing at every window height.
pub(super) fn mobility_button([x, y, w, h]: [f32; 4]) -> [f32; 4] {
    [x, y + (h - 81.).max(0.), w, 28.]
}

const STEPS: usize = 12;

// A cubic Bézier per adjacent pair, with shared, slope-limited tangents.
// At a local extremum the tangent is zero; both controls remain within
// the endpoint range. Missing observations break the path entirely.
fn bezier([prev, a, b, next]: [Option<f32>; 4]) -> Option<[f32; STEPS + 1]> {
    let (a, b) = (a?, b?);
    let d = b - a;
    let limit = |slope: f32| {
        if slope * d > 0. {
            slope.signum() * slope.abs().min(d.abs())
        } else {
            0.
        }
    };
    let c = a + prev.map_or(d, |p| limit(a - p)) / 3.;
    let e = b - next.map_or(d, |n| limit(n - b)) / 3.;
    Some(std::array::from_fn(|i| {
        let t = i as f32 / STEPS as f32;
        let u = 1. - t;
        (u * u * u * a + 3. * u * u * t * c + 3. * u * t * t * e + t * t * t * b).clamp(a.min(b), a.max(b))
    }))
}

#[derive(Clone, Copy, PartialEq)]
enum Series {
    Population,
    Births,
    Deaths,
}

impl Series {
    fn value(self, day: &RecordedPopulationDay) -> Option<u64> {
        match self {
            Self::Population => day.population,
            // A partial journal may have events but not a comparable daily total.
            Self::Births => day.journal_covers_day.then_some(day.births),
            Self::Deaths => day.journal_covers_day.then_some(day.deaths),
        }
    }
    fn color(self) -> Color {
        match self {
            Self::Population => GOLD,
            Self::Births => TEAL,
            Self::Deaths => ALERT,
        }
    }
}

fn range(days: &[RecordedPopulationDay], series: &[Series]) -> Option<(u64, u64)> {
    let mut values = days
        .iter()
        .flat_map(|day| series.iter().filter_map(move |kind| kind.value(day)));
    let first = values.next()?;
    Some(values.fold((first, first), |(lo, hi), v| (lo.min(v), hi.max(v))))
}

fn ordinate([_, y, _, h]: [f32; 4], (lo, hi): (u64, u64), value: u64) -> f32 {
    // Subtract integers first: a change of one person must survive even on a world total.
    if hi == lo {
        y + h / 2.
    } else {
        y + h * (hi - value) as f32 / (hi - lo) as f32
    }
}

fn day_x([x, _, w, _]: [f32; 4], index: usize, len: usize) -> f32 {
    x + if len == 1 {
        w / 2.
    } else {
        w * index as f32 / (len - 1) as f32
    }
}

fn hovered(area @ [x, _, w, _]: [f32; 4], cursor: Option<[f64; 2]>, len: usize) -> Option<usize> {
    let point = cursor?;
    if len == 0 || w <= 0. || !inside([x - 4., area[1], w + 8., area[3]], point) {
        return None;
    }
    Some((((point[0] as f32 - x) / w * (len - 1) as f32).round() as usize).min(len - 1))
}

fn plot_series(
    mesh: &mut Mesh,
    area: [f32; 4],
    days: &[RecordedPopulationDay],
    limits: (u64, u64),
    kind: Series,
    selected: usize,
) {
    let color = kind.color();
    let height = |i: usize| kind.value(days.get(i)?).map(|v| ordinate(area, limits, v));
    let x = |i| day_x(area, i, days.len());
    for i in 0..days.len() {
        let Some(y) = height(i) else {
            continue;
        };
        if let Some(samples) = bezier([
            i.checked_sub(1).and_then(height),
            Some(y),
            height(i + 1),
            height(i + 2),
        ]) {
            let step = (x(i + 1) - x(i)) / STEPS as f32;
            let overlap = kind == Series::Deaths && [i, i + 1].into_iter().all(|index|
                Series::Births.value(&days[index]) == Series::Deaths.value(&days[index]));
            for (j, pair) in samples.windows(2).enumerate() {
                let left = x(i) + j as f32 * step;
                if overlap {
                    // Alternate short strokes only along coincident observations.
                    let dy = pair[1] - pair[0];
                    let length = step.hypot(dy);
                    let point = |d: f32| [left + step * d / length, pair[0] + dy * d / length];
                    let mut d = 0.;
                    while d < length {
                        mesh.line(point(d), point((d + 5.).min(length)), 1.8, color);
                        d += 9.;
                    }
                } else {
                    mesh.line([left, pair[0]], [left + step, pair[1]], 1.8, color);
                }
            }
        }
        let r = if i == selected { 3.5 } else { 1.8 };
        if kind == Series::Deaths {
            mesh.shape(
                &[[x(i), y - r], [x(i) + r, y], [x(i), y + r], [x(i) - r, y]],
                color,
            );
        } else {
            mesh.rect(x(i) - r, y - r, 2. * r, 2. * r, color);
        }
    }
}

pub(super) fn draw_trends(
    ui: &mut Surface<'_>,
    [x, y, w, h]: [f32; 4],
    days: &[RecordedPopulationDay],
    cursor: Option<[f64; 2]>,
) {
    use Series::*;
    if h < 22. {
        return;
    }
    ui.fill.rect(x, y, w, h, palette().shade);
    if days.is_empty() {
        let empty = ui.word(("暂无人口记录", "No population records"));
        fitted(ui, empty, [x + 8., y, w - 16., h], palette().muted, false);
        return;
    }
    let panels: [&[Series]; 2] = [&[Population], &[Births, Deaths]];
    let ranges = panels.map(|series| range(days, series));
    let axis = ranges
        .iter()
        .flatten()
        .flat_map(|&(lo, hi)| [lo, hi])
        .map(|n| ui.skin.width(&number(n), 0))
        .fold(46_f32, f32::max)
        .min(w * 0.40);
    let left = x + axis + 17.;
    let span = x + w - 11. - left;
    let graph = h >= 140.;
    let band = if graph { (h - 22.) * 0.5 } else { h * 0.5 };
    let hover = hovered([left, y + 22., span, h - 22.], cursor, days.len());
    let selected = hover.unwrap_or(days.len() - 1);
    let day = &days[selected];
    let when = if hover.is_some() {
        ("查看", "Date")
    } else {
        ("最新", "Latest")
    };
    let date = format!("{}  {}", ui.word(when), short_date(day));
    let title = |name, kind: Series| format!("{}  {}", ui.word(name), option_number(kind.value(day)));
    let population = title(("总人口", "Population"), Population);
    let births = title(("每日出生", "Daily births"), Births);
    let deaths = title(("每日死亡", "Daily deaths"), Deaths);
    let header = band.min(20.);
    fitted(ui, &date, [x + 8., y, w * 0.38 - 12., header], palette().ivory, false);
    fitted(
        ui,
        &population,
        [x + w * 0.38, y, w * 0.62 - 8., header],
        palette().ivory,
        true,
    );
    ui.fill.rect(x + 8., y + band + 8., 9., 3., TEAL);
    ui.fill.rect(x + w - 17., y + band + 8., 9., 3., ALERT);
    fitted(
        ui,
        &births,
        [x + 22., y + band, w * 0.5 - 26., header],
        palette().ivory,
        false,
    );
    fitted(
        ui,
        &deaths,
        [x + w * 0.5 + 4., y + band, w * 0.5 - 26., header],
        palette().ivory,
        true,
    );
    if !graph {
        return;
    }
    for (row, series) in panels.into_iter().enumerate() {
        let top = y + row as f32 * band + 30.;
        let plot = [left, top, span, band - 39.];
        let Some(limits @ (lo, hi)) = ranges[row] else {
            let empty = ui.word(("无完整记录", "No complete records"));
            fitted(ui, empty, plot, palette().muted, false);
            continue;
        };
        ui.fill.rect(left, top, 1., plot[3], palette().line);
        ui.fill
            .rect(day_x(plot, selected, days.len()) - 0.5, top, 1., plot[3], palette().muted);
        for v in [hi, lo] {
            let tick = ordinate(plot, limits, v);
            ui.fill.rect(left, tick, span, 1., palette().line);
            fitted(ui, &number(v), [x + 6., tick - 10., axis + 2., 20.], palette().ivory, true);
            if lo == hi {
                break;
            }
        }
        for &kind in series {
            plot_series(ui.fill, plot, days, limits, kind, selected);
        }
    }
    let dates = [left, y + h - 22., span, 21.];
    if days.len() > 1 {
        fitted(ui, &short_date(&days[0]), dates, palette().muted, false);
        fitted(ui, &short_date(days.last().unwrap()), dates, palette().muted, true);
    }
    if days.len() == 1 || (days.len() >= 5 && span > 210.) {
        let mid = days.len() / 2;
        let value = short_date(&days[mid]);
        let width = ui.skin.width(&value, 0) + 2.;
        fitted(
            ui,
            &value,
            [
                day_x(dates, mid, days.len()) - width / 2.,
                dates[1],
                width,
                dates[3],
            ],
            palette().muted,
            false,
        );
    }
    if let (Some(_), Some(point)) = (hover, cursor) {
        let mut lines = vec![format!("{}  {}", short_date(day), population)];
        if day.journal_covers_day {
            lines.push(format!("{births}  ·  {deaths}"));
            lines.push(format!("{} {}  ·  {} {}", ui.word(("迁入","In")), number(day.immigration),
                ui.word(("迁出","Out")), number(day.emigration)));
            lines.push(format!("{}  {:+}", ui.word(("记录净变","Net change")), day.net()));
        }
        if let Some((now, before)) = selected.checked_sub(1)
            .and_then(|i| day.population.zip(days[i].population)) {
            lines.push(format!("{}  {:+}", ui.word(("人口增减","Population change")), i128::from(now)-i128::from(before)));
        }
        // Keep the date, total, axis values and series headings intact. Use
        // the hovered plot if the callout fits, otherwise share both plots.
        let row = if point[1] >= f64::from(y + band) { 1. } else { 0. };
        let area = if band - 39. >= lines.len() as f32 * 23. + 10. {
            [left, y + row * band + 30., span, band - 39.]
        } else {
            [left, y + 26., span, h - 50.]
        };
        tooltip(ui, area, point, &lines);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wwo_map_lab::{formal_bootstrap::WorldBootstrap, formal_clock::GameClock};

    fn group(name: &str, count: u64) -> Group {
        Group {
            name: name.into(),
            count,
            unknown: name.is_empty(),
        }
    }

    fn classes() -> Distribution {
        Distribution::new(
            vec![
                group("Manual and service households", 42),
                group("Smallholder and self-employed households", 27),
                group("Salaried and professional households", 21),
                group("Proprietor and rentier households", 7),
                group("", 3),
            ],
            100,
        )
    }

    #[test]
    fn angles_close_at_one_turn_including_the_fourth_class_and_unassigned() {
        let chart = classes();
        assert_eq!(chart.slices.len(), 5);
        assert_eq!(chart.slices[3].group, Some(3));
        assert_eq!(chart.slices[4].color, UNASSIGNED);
        let mut start = 0.;
        for slice in &chart.slices {
            assert!(slice.end > start);
            assert!((slice.end - start - TAU * slice.count as f64 / 100.).abs() < 1e-12);
            start = slice.end;
        }
        assert_eq!(start, TAU);
        assert!(pie_slices(&[], 0).is_empty());
        assert!(pie_slices(&chart.groups, 99).is_empty());
        assert_eq!(pie_slices(&[group("", 1)], 1)[0].end, TAU);
    }

    #[test]
    fn five_sectors_fit_and_only_additional_categories_require_a_tail() {
        let mut groups: Vec<_> = (1..=5).rev().map(|i| group("sector", i)).collect();
        groups.push(group("", 5));
        let visible = pie_slices(&groups, 20);
        assert_eq!(visible.len(), 6);
        assert!(visible.iter().all(|s| s.group.is_some()));
        groups.insert(5, group("sixth", 1));
        let pooled = pie_slices(&groups, 21);
        assert_eq!(pooled.len(), 6);
        assert_eq!((pooled[4].group, pooled[4].count), (None, 2));
        assert_eq!((pooled[5].count, pooled[5].end), (5, TAU));
    }

    #[test]
    fn cubic_hits_observations_without_inventing_extrema_or_bridging_gaps() {
        for [p, a, b, n] in [
            [1., 2., 10., 1.],
            [99., 2., 1., 0.],
            [5., 8., 8., 10.],
            [0., 0., 3., 100.],
        ] {
            let samples = bezier([p, a, b, n].map(Some)).unwrap();
            assert_eq!((samples[0], samples[STEPS]), (a, b));
            assert!(samples.iter().all(|v| (a.min(b)..=a.max(b)).contains(v)));
            assert!(samples.windows(2).all(|w| (w[1] - w[0]) * (b - a) >= 0.));
        }
        let peak = bezier([None, Some(0.), Some(10.), Some(0.)]).unwrap();
        assert!(peak[STEPS / 2] > 5.);
        assert!(bezier([Some(1.), None, Some(3.), Some(4.)]).is_none());
        assert!(bezier([Some(1.), Some(2.), None, Some(4.)]).is_none());
        let base = 1_700_000_000;
        assert_eq!(ordinate([0., 0., 100., 50.], (base, base + 2), base + 1), 25.);
    }

    fn day(i: i64) -> RecordedPopulationDay {
        let mut clock = GameClock::default();
        clock.advance_minutes(i * MINUTES_PER_DAY).unwrap();
        RecordedPopulationDay {
            date: clock.current_date(),
            population: Some(1_700_000_000 + i as u64),
            births: i as u64 * 20,
            deaths: (i % 3) as u64 * 7,
            immigration: 0,
            emigration: 0,
            journal_covers_day: true,
        }
    }

    #[test]
    fn hover_reads_real_days_and_partial_journal_is_not_a_zero() {
        let mut days = [day(0), day(1), day(2)];
        days[1].journal_covers_day = false;
        assert_eq!(Series::Births.value(&days[0]), Some(0));
        assert_eq!(Series::Births.value(&days[1]), None);
        assert_eq!(Series::Population.value(&days[1]), Some(1_700_000_001));
        let plot = [100., 40., 200., 50.];
        let mut mesh = Mesh::default();
        plot_series(&mut mesh, plot, &days, (0, 40), Series::Births, 2);
        assert_eq!(mesh.vertices.len(), 8); // Two isolated markers and no interpolated line.
        assert_eq!(hovered(plot, Some([162., 45.]), 3), Some(1));
        assert_eq!(hovered(plot, Some([300., 45.]), 3), Some(2));
        assert_eq!(hovered(plot, Some([96., 45.]), 1), Some(0));
        assert_eq!(hovered(plot, Some([160., 15.]), 3), None);
        assert_eq!(hovered(plot, None, 3), None);
        assert_eq!(hovered(plot, Some([200., 45.]), 0), None);
        assert_eq!(day_x(plot, 0, 1), 200.);
    }

    #[test]
    fn responsive_chart_keeps_mobility_click_in_sync() {
        let mut panel = Panel::default();
        panel.switch_page(Page::Changes);
        let size = [800, 540];
        let [x, y, w, _] = mobility_button(panel.body(size));
        panel.click_control(size, [(x + w / 2.) as f64, (y + 1.) as f64]);
        assert!(!panel.mobility_open, "controls wait for the Changes report");
        let world = crate::load_binary_test_bootstrap().unwrap().create("united_states_1900").unwrap();
        let report = world.inspect_population_brief("world").unwrap();
        panel.set_report(&report, None, None, None, world.macro_economy(), vec![]);
        for size in [[800, 540], [1024, 640], [1280, 720], [1920, 1080]] {
            let body = panel.body(size);
            let [x, y, w, h] = mobility_button(body);
            assert!(y + h + 52. <= body[1] + body[3]);
            panel.click_control(size, [(x + w / 2.) as f64, (y + 1.) as f64]);
            assert!(panel.mobility_open);
            panel.click_control(size, [(x + w / 2.) as f64, (y - 4.) as f64]);
            assert!(panel.mobility_open);
            panel.click_control(size, [(x + w / 2.) as f64, (y + 1.) as f64]);
            assert!(!panel.mobility_open);
        }
    }

    fn skin() -> Skin {
        Skin::open(&std::path::PathBuf::from(
            std::env::var_os("WWO_DATA_DIR").unwrap(),
        ))
        .unwrap()
    }

    #[test]
    #[ignore = "requires an installed HUD atlas in WWO_DATA_DIR"]
    fn chinese_legend_keeps_every_percentage_and_both_plots_within_bounds() {
        let skin = skin();
        assert!(skin.width("体力与服务业家庭", 0) > skin.width("iiiiiiii", 0));
        let data = classes();
        let glyphs: usize = data
            .groups
            .iter()
            .map(|g| g.label(&skin).chars().count() + share(g.count, 100).len())
            .sum();
        let days: Vec<_> = (0..14).map(day).collect();
        for (w, h) in [(344., 142.), (496., 185.), (606., 226.)] {
            let area = [20., 40., w, h];
            let mut ui = Surface {
                skin: &skin,
                fill: &mut Mesh::default(),
                text: &mut Mesh::default(),
                market: false,
            };
            draw_pie(&mut ui, area, &data, 100);
            assert_eq!(ui.text.vertices.len(), glyphs * 4);
            let in_bounds = |mesh: &Mesh| {
                assert!(!mesh.vertices.is_empty());
                for v in &mesh.vertices {
                    let [px, py] = v.position;
                    assert!(
                        (19.99..=20.01 + w).contains(&px) && (39.99..=40.01 + h).contains(&py),
                        "{:?}",
                        v.position
                    );
                }
            };
            in_bounds(ui.fill);
            in_bounds(ui.text);
            draw_trends(&mut ui, area, &days, Some([200., 90.]));
            in_bounds(ui.fill);
            in_bounds(ui.text);
            for color in [GOLD, TEAL, ALERT] {
                assert!(ui.text.vertices.iter().any(|v| v.color == color));
            }
        }
    }

    #[test]
    #[ignore = "requires an installed HUD atlas in WWO_DATA_DIR"]
    fn both_chart_frames_survive_rollover_and_multiple_deferred_queries() {
        let skin = skin();
        let mut world = WorldBootstrap::load()
            .unwrap()
            .create("united_states_1900")
            .unwrap();
        let mut panel = Panel::for_session(true);
        let draw = |panel: &Panel, world: Option<&InitialWorld>| {
            let mut meshes = [Mesh::default(), Mesh::default()];
            let [fill, text] = &mut meshes;
            panel.draw([1280, 720], &skin, fill, text, world);
            meshes
        };
        let publish = |panel: &mut Panel, world: &InitialWorld| {
            let query = panel.query.clone();
            let report = world.inspect_population_brief(&query).unwrap();
            let pop = world.population();
            let social = pop.social_distribution(report.account_id);
            let days = pop.recorded_population_days(report.account_id, world.clock(), 14);
            panel.set_report(&report, social.as_ref(), None, None, world.macro_economy(), days);
            panel.revision = Some((world.clock().current_day(), pop.journal_revision()));
        };
        let replay = |panel: &Panel, live: &[Mesh; 2]| {
            for (a, b) in live.iter().zip(draw(panel, None)) {
                assert!(!a.indices.is_empty());
                assert_eq!(a.indices, b.indices);
                assert!(bytemuck::cast_slice::<_, u8>(&a.vertices) == bytemuck::cast_slice::<_, u8>(&b.vertices));
            }
        };
        panel.switch_page(Page::Structure);
        publish(&mut panel, &world);
        let selected = DIMENSIONS[panel.dimension].0;
        assert_eq!(selected, "class");
        assert!(!panel.structure.by_dimension[selected].slices.is_empty());
        let structure = draw(&panel, Some(&world));
        panel.defer_query("united_states_1900".into(), true);
        replay(&panel, &structure);
        panel.switch_page(Page::Changes);
        publish(&mut panel, &world);
        let live = draw(&panel, Some(&world));
        let previous_day = panel.revision.unwrap().0;
        let previous_count = panel.overview.current;
        panel.defer_query("world".into(), true);
        panel.defer_query("russian_empire".into(), true);
        panel.chart_cursor = Some([955., 235.]);
        replay(&panel, &live);
        world
            .advance_migrated_domains(MINUTES_PER_DAY, &Default::default())
            .unwrap();
        replay(&panel, &live);
        assert_eq!(panel.query, "russian_empire");
        assert_eq!(panel.overview.current, previous_count);
        assert!(panel.revision.is_none() && !panel.failed);
        publish(&mut panel, &world);
        assert_eq!(panel.revision.unwrap().0, previous_day + 1);
        assert_ne!(panel.overview.current, previous_count);
        assert_eq!(panel.days.last().unwrap().population, panel.overview.current);
        replay(&panel, &draw(&panel, Some(&world)));
    }
}
