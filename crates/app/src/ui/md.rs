//! The ANALYSIS tab's MD view: the shown trajectory's curves against time
//! one above the other, its mean squared displacement and its mean radial
//! distribution, with the range of frames they are taken over.

use egui::{CursorIcon, PointerButton, Rect, ScrollArea, Sense, Stroke, Ui, vec2};
use mergen3d_analysis::dynamics::{Directions, Start};
use mergen3d_io::VelocityUnit;

use super::analysis::{
    caption, message, note, pan_and_zoom, rdf_controls, rdf_curves, readout, screen_palette,
    screen_style, swatch_check, text,
};
use super::theme::{ACCENT, ERROR, LINE_STRONG, MEASURE, TEXT, TEXT_MUTED, TEXT_STRONG, WARN};
use super::timeline::PlaybackAction;
use super::widgets::{self, Segment};
use super::{Action, UiState};
use crate::analysis::md::{Axis, MdView, Page, Panel, fit_text};
use crate::plot::screen::ScreenCanvas;
use crate::plot::{self, Mark};

/// Least height of one plot of the stack; more scroll.
const LEAST_HEIGHT: f32 = 96.0;
/// How near the pointer must come to a limit of the range to drag it.
const GRAB: f32 = 6.0;

/// What the header says beside the view switch.
pub fn summary(md: &MdView) -> String {
    match (&md.run, md.progress()) {
        (Some(Err(error)), _) => error.clone(),
        (Some(Ok(run)), _) => {
            let busy = if md.computing() { " · computing…" } else { "" };
            format!("{} frames of {} atoms{busy}", run.frame_count(), run.track.atom_count())
        }
        (None, Some((_, 0))) => "finding the frames…".into(),
        (None, Some((done, total))) => format!("reading frame {done} of {total}…"),
        (None, None) => String::new(),
    }
}

pub fn settings(ui: &mut Ui, state: &mut UiState) {
    let md = &mut state.analysis.md;
    let pages = [Page::Time, Page::Msd, Page::Rdf];
    let segments = ["TIME", "MSD", "RDF"].map(Segment::new);
    let selected = pages.iter().position(|p| *p == md.page);
    let hints = [
        "Energy, temperature, bond lengths and measurements against time",
        "Mean squared displacement and diffusion",
        "The radial distribution averaged over the range",
    ];
    for (i, response) in
        widgets::segmented(ui, "md_page", &segments, selected, 64.0).into_iter().enumerate()
    {
        if response.on_hover_text(hints[i]).clicked() {
            md.page = pages[i];
        }
    }
    let Some(axis) = md.axis() else { return };
    range_fields(ui, md, &axis);
    match md.page {
        Page::Time => time_settings(ui, md),
        Page::Msd => msd_settings(ui, md, &axis),
        Page::Rdf => {
            let rdf = match &md.rdf {
                Some(Ok((rdf, _))) => Some(rdf.clone()),
                _ => None,
            };
            rdf_controls(ui, &mut md.rdf_settings, &mut md.rdf_look, rdf.as_deref());
            if let Some(Ok((_, frames))) = &md.rdf {
                ui.add_space(6.0);
                note(ui, format!("Mean of {frames} frames."), TEXT_MUTED);
            }
        }
    }
    let Some(run) = md.ready() else { return };
    if run.stride > 1 && (md.page != Page::Time || md.has(Panel::Distances)) {
        ui.add_space(6.0);
        let what = format!("Long run: paths are kept every {} frames.", run.stride);
        note(ui, what, TEXT_MUTED);
    }
}

/// The range of frames everything is taken over.
fn range_fields(ui: &mut Ui, md: &mut MdView, axis: &Axis) {
    caption(ui, "Averages over");
    let frames = md.frames();
    let digits = axis.decimals();
    let span = axis.span();
    let speed = (span[1] - span[0]) / 400.0;
    let unit = if axis.unit.is_empty() { axis.label.to_lowercase() } else { axis.unit.into() };
    for (i, name) in ["From", "To"].into_iter().enumerate() {
        ui.horizontal(|ui| {
            ui.add_sized([44.0, 22.0], egui::Label::new(text(name).color(TEXT)));
            let mut x = axis.values[frames[i]];
            let changed =
                widgets::number_field(ui, &mut x, span[0]..=span[1], speed, digits, 86.0).changed();
            ui.label(text(&unit).color(TEXT_MUTED));
            if changed {
                let mut next = frames;
                next[i] = axis.nearest(x);
                md.set_frames(next);
            }
            if i == 1 && md.range.is_some() && ui.small_button("All").clicked() {
                md.range = None;
            }
        });
    }
}

fn time_settings(ui: &mut Ui, md: &mut MdView) {
    caption(ui, "Show");
    for panel in Panel::ALL {
        let has = md.has(panel);
        let mut on = has && !md.off.contains(&panel);
        let response = widgets::check(ui, &mut on, panel.name(), has);
        if response.changed() {
            if on {
                md.off.remove(&panel);
            } else {
                md.off.insert(panel);
            }
        }
        if !has {
            response.on_hover_text(panel.missing());
        }
    }
    let Some(run) = md.ready().cloned() else { return };
    if run.has_velocities() && run.unit.is_none() {
        caption(ui, "Velocities in");
        let selected = VelocityUnit::ALL.iter().position(|u| *u == run.unit_or(md.unit()));
        let segments = VelocityUnit::ALL.map(|u| Segment::new(u.name()));
        let picked = widgets::segmented(ui, "md_unit", &segments, selected, 60.0);
        if let Some(i) = picked.iter().position(egui::Response::clicked) {
            md.set_unit(VelocityUnit::ALL[i]);
        }
        note(ui, "The file does not say: check the temperature.", WARN);
    }
    let averages = md.averages(&screen_palette());
    if averages.is_empty() {
        return;
    }
    caption(ui, "Mean ± deviation");
    for average in &averages {
        ui.label(text(&average.name).color(TEXT_MUTED));
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(text(&average.text).color(TEXT_STRONG));
        });
    }
    if md.has(Panel::Temperature) {
        ui.add_space(4.0);
        note(ui, format!("{} degrees of freedom", run.freedoms), TEXT_MUTED);
    }
}

fn msd_settings(ui: &mut Ui, md: &mut MdView, axis: &Axis) {
    caption(ui, "Counted from");
    let uneven = md.uneven();
    let starts = [Start::Every, Start::First];
    let segments = ["EVERY FRAME", "FIRST"].map(Segment::new);
    let shown = if uneven { Start::First } else { md.msd_settings.start };
    let selected = starts.iter().position(|s| *s == shown);
    let picked = widgets::segmented(ui, "msd_start", &segments, selected, 92.0);
    for (i, response) in picked.into_iter().enumerate() {
        let hint = [
            "Averaged over every frame of the range as the start; times up to half the range",
            "From the first frame of the range: how far the structure has moved from it",
        ][i];
        if response.on_hover_text(hint).clicked() {
            md.msd_settings.start = starts[i];
        }
    }
    if uneven {
        note(ui, "Frames are not evenly spaced: counted from the first.", WARN);
    }
    caption(ui, "Directions");
    let directions = [Directions::Space, Directions::Plane, Directions::Normal];
    let segments = ["SPACE", "A–B", "NORMAL"].map(Segment::new);
    let selected = directions.iter().position(|d| *d == md.msd_settings.directions);
    let picked = widgets::segmented(ui, "msd_directions", &segments, selected, 64.0);
    for (i, response) in picked.into_iter().enumerate() {
        let hint =
            ["All three", "In the plane of a and b: layers and slabs", "Along its normal"][i];
        if response.on_hover_text(hint).clicked() {
            md.msd_settings.directions = directions[i];
        }
    }
    widgets::check(ui, &mut md.msd_settings.still, "Hold the center of mass", true)
        .on_hover_text("Takes out the drift of the whole structure");
    let Some(msd) = md.msd.clone() else { return };
    caption(ui, "Curves");
    let palette = screen_palette();
    let fits = md.fits(axis);
    let n = msd.elements.len();
    for i in 0..=n {
        if i == n && n == 1 {
            break;
        }
        let (name, color) = match msd.elements.get(i) {
            Some((e, count, _)) => (format!("{} ({count})", e.symbol()), palette.color(i)),
            None => ("All atoms".into(), palette.total),
        };
        let mut on = !md.msd_off.contains(&i);
        if swatch_check(ui, &mut on, &name, color) {
            if on {
                md.msd_off.remove(&i);
            } else {
                md.msd_off.insert(i);
            }
        }
        if let Some(fit) = fits.get(i).copied().flatten() {
            let color = if fit.is_bound() { TEXT_MUTED } else { TEXT_STRONG };
            note(ui, fit_text(&fit), color);
        }
    }
    caption(ui, "Line fitted over");
    if axis.ps.is_none() {
        note(ui, "Set the fs per step in the playback strip for diffusion coefficients.", WARN);
        return;
    }
    let last = md.lags(axis).and_then(|l| l.last().copied()).unwrap_or(0.0);
    let digits = axis.decimals();
    let mut ends = md.fit.map(|f| f * last);
    ui.horizontal(|ui| {
        let speed = last / 400.0;
        let [from, to] = ends;
        widgets::number_field(ui, &mut ends[0], 0.0..=to, speed, digits, 70.0);
        ui.label(text("–").color(TEXT_MUTED));
        widgets::number_field(ui, &mut ends[1], from..=last, speed, digits, 70.0);
        ui.label(text(axis.unit).color(TEXT_MUTED));
    });
    if last > 0.0 && ends != md.fit.map(|f| f * last) {
        md.fit = ends.map(|x| x / last);
    }
}

pub fn view(ui: &mut Ui, state: &mut UiState) {
    let md = &mut state.analysis.md;
    if let Some(Err(error)) = &md.run {
        message(ui, error, ERROR);
        return;
    }
    let Some(axis) = md.axis() else {
        // The strip says why frames are missing.
        let stuck = state.timeline.as_ref().filter(|t| !t.indexing).and_then(|t| t.note.clone());
        let what = match (md.progress(), stuck) {
            (Some((_, 0)), Some(note)) => note,
            _ => summary(md),
        };
        message(ui, what, TEXT_MUTED);
        return;
    };
    match md.page {
        Page::Time => time_view(ui, state, &axis),
        Page::Msd => msd_view(ui, md, &axis),
        Page::Rdf => match &md.rdf {
            Some(Ok((rdf, _))) => {
                let rdf = rdf.clone();
                rdf_curves(ui, "md_rdf", &rdf, &md.rdf_look, &mut md.rdf_zoom);
            }
            Some(Err(error)) => message(ui, error, ERROR),
            None => message(ui, "Computing…", TEXT_MUTED),
        },
    }
}

fn time_view(ui: &mut Ui, state: &mut UiState, axis: &Axis) {
    let room = ui.available_rect_before_wrap();
    let count = state.analysis.md.panels().len();
    if count == 0 {
        message(ui, "Pick a curve to show on the left.", TEXT_MUTED);
        return;
    }
    let needed = count as f32 * LEAST_HEIGHT + 30.0;
    if needed <= room.height() {
        stack(ui, state, axis, room, true);
        return;
    }
    ScrollArea::vertical().id_salt("md_stack").auto_shrink(false).show(ui, |ui| {
        let size = vec2(ui.available_width(), needed);
        let rect = Rect::from_min_size(ui.cursor().min, size);
        stack(ui, state, axis, rect, false);
    });
}

/// The plots against time in `rect`. The wheel zooms when it does not
/// scroll; Ctrl and the wheel always do.
fn stack(ui: &mut Ui, state: &mut UiState, axis: &Axis, rect: Rect, wheel_zooms: bool) {
    let shown_frame = state.timeline.as_ref().map(|t| t.shown.frame);
    let md = &mut state.analysis.md;
    let full = axis.span();
    let range = md.zoom.unwrap_or(full);
    let plots = md.time_plots(axis, range, &screen_palette());
    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let mut canvas = ScreenCanvas::new(&painter, rect.min);
    let (style, size) = (screen_style(), rect.size().into());
    let margin = if md.zoom.is_some() { md.margin } else { 0.0 };
    let frames = plot::draw_stack(&plots, &style, &mut canvas, size, margin);
    let (Some(first), Some(last)) = (frames.first(), frames.last()) else { return };
    md.margin = first.min[0];
    let across = rect.top() + first.min[1]..=rect.top() + last.max[1];
    let at = |x: f64| rect.left() + first.to_canvas([x, 0.0])[0];
    let visible = |x: f64| x >= range[0] && x <= range[1];

    // The frame shown, and the limits of the range.
    if let Some(x) = shown_frame.and_then(|f| axis.values.get(f)).filter(|x| visible(**x)) {
        painter.vline(at(*x), across.clone(), Stroke::new(1.0, ACCENT));
    }
    let limits = md.frames().map(|f| axis.values[f]);
    let near = |x: f32| {
        let distance = limits.map(|l| if visible(l) { (at(l) - x).abs() } else { f32::INFINITY });
        let i = usize::from(distance[1] < distance[0]);
        (distance[i] <= GRAB).then_some(i)
    };
    let hovered = response.hover_pos().and_then(|p| near(p.x));
    if response.drag_started_by(PointerButton::Primary) {
        // Where the press was, not where the drag was noticed.
        let pressed = ui.input(|i| i.pointer.press_origin());
        md.dragged = pressed.and_then(|p| near(p.x));
    }
    for (i, limit) in limits.into_iter().enumerate().filter(|(_, l)| visible(*l)) {
        let held = md.dragged == Some(i) || (md.dragged.is_none() && hovered == Some(i));
        if md.range.is_some() || held {
            let color = if held { MEASURE } else { LINE_STRONG };
            painter.vline(
                at(limit),
                across.clone(),
                Stroke::new(if held { 2.0 } else { 1.0 }, color),
            );
        }
    }
    if md.dragged.is_some() || hovered.is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }

    let pointed = response.hover_pos().or(response.interact_pointer_pos()).map(|p| {
        let x = first.to_data([p.x - rect.left(), p.y - rect.top()])[0];
        axis.nearest(x.clamp(range[0], range[1]))
    });
    if let (Some(i), Some(frame)) = (md.dragged, pointed) {
        let mut next = md.frames();
        // A limit stops before the other.
        next[i] =
            if i == 0 { frame.min(next[1].saturating_sub(1)) } else { frame.max(next[0] + 1) };
        md.set_frames(next);
        if !response.dragged() {
            md.dragged = None;
        }
    } else {
        let wheel = ui.input(|i| {
            let zoom = f64::from(i.zoom_delta().ln()) * 200.0;
            if wheel_zooms { zoom + f64::from(i.smooth_scroll_delta.y) } else { zoom }
        });
        // At least three frames wide.
        let least = 3.0 * (full[1] - full[0]) / axis.values.len().max(1) as f64;
        pan_and_zoom(&response, rect, first, wheel, full, least, &mut md.zoom);
    }

    let inside = response
        .hover_pos()
        .is_some_and(|p| (first.min[0]..=first.max[0]).contains(&(p.x - rect.left())));
    if let Some(frame) = pointed.filter(|_| inside && md.dragged.is_none()) {
        let x = axis.values[frame];
        painter.vline(at(x), across, Stroke::new(1.0, MEASURE.gamma_multiply(0.5)));
        if hovered.is_none() {
            readout(&response, values_at(md, axis, frame));
        }
        if response.clicked() {
            state.actions.push(Action::Playback(PlaybackAction::Seek(frame)));
        }
    }
    if state.analysis.md.zoom.is_some() {
        painter.text(
            rect.right_top() + vec2(-14.0, 6.0),
            egui::Align2::RIGHT_TOP,
            "double-click: whole run",
            super::theme::mono(9.5),
            TEXT_MUTED,
        );
    }
}

/// The time and the value of every curve at `frame`.
fn values_at(md: &MdView, axis: &Axis, frame: usize) -> String {
    let digits = axis.decimals();
    let x = axis.values[frame];
    let mut lines = match axis.unit {
        "" => format!("{} {x:.0}", axis.label.to_lowercase()),
        unit => format!("{x:.digits$} {unit} · frame {}", frame + 1),
    };
    for (name, value) in md.values_at(frame) {
        lines.push_str(&format!("\n{name}  {value}"));
    }
    lines + "\nclick: go to this frame"
}

fn msd_view(ui: &mut Ui, md: &MdView, axis: &Axis) {
    let (Some(plot), Some(lags)) = (md.msd_plot(axis, &screen_palette()), md.lags(axis)) else {
        let what = if md.computing() { "Computing…" } else { "The range is too short." };
        message(ui, what, TEXT_MUTED);
        return;
    };
    let rect = ui.available_rect_before_wrap();
    let response = ui.interact(rect, ui.make_persistent_id("md_msd"), Sense::hover());
    let painter = ui.painter_at(rect);
    let mut canvas = ScreenCanvas::new(&painter, rect.min);
    let frame = plot::draw(&plot, &screen_style(), &mut canvas, rect.size().into());
    let Some(p) = response.hover_pos() else { return };
    let local = [p.x - rect.left(), p.y - rect.top()];
    if local[0] < frame.min[0] || local[0] > frame.max[0] {
        return;
    }
    let x = frame.to_data(local)[0];
    let k = lags.partition_point(|l| *l < x).min(lags.len() - 1);
    let digits = axis.decimals();
    let mut lines = format!("Δt {:.digits$} {}", lags[k], axis.unit);
    for layer in plot.layers.iter().filter(|l| !l.name.is_empty()) {
        if let Mark::Line { points, .. } = &layer.mark
            && let Some(point) = points.get(k)
        {
            lines.push_str(&format!("\n{}  {:.4} Å²", layer.name, point[1]));
        }
    }
    let at = rect.left() + frame.to_canvas([lags[k], 0.0])[0];
    painter.vline(
        at,
        rect.top() + frame.min[1]..=rect.top() + frame.max[1],
        Stroke::new(1.0, MEASURE.gamma_multiply(0.5)),
    );
    readout(&response, lines);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use egui::{Context, Event, Modifiers, Pos2, RawInput, pos2};
    use mergen3d_io::{ReadOptions, Trajectory};

    use super::*;
    use crate::logging::LogBuffer;
    use crate::scene::BondSettings;

    const ROOM: Rect = Rect { min: Pos2::ZERO, max: pos2(800.0, 400.0) };

    /// The view of 101 frames 10 fs apart, one argon whose energy falls.
    struct Bench {
        ctx: Context,
        state: UiState,
        axis: Arc<Axis>,
        time: f64,
    }

    impl Bench {
        /// `name` keeps the files of tests that run side by side apart.
        fn new(name: &str) -> Self {
            let file = format!("mergen3d-md-ui-{name}-{}.xyz", std::process::id());
            let path = std::env::temp_dir().join(file);
            let text: String = (0..101)
                .map(|k| {
                    format!(
                        "1\nLattice=\"9 0 0 0 9 0 0 0 9\" Properties=species:S:1:pos:R:3 \
                         energy=-{k}\nAr 1 1 1\n"
                    )
                })
                .collect();
            std::fs::write(&path, text).unwrap();
            let run = Trajectory::open(&path, &ReadOptions::default()).unwrap();
            run.index(&AtomicBool::new(false)).unwrap();
            let mut state =
                UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new());
            let md = &mut state.analysis.md;
            md.set_source(Some((&Arc::new(run), &BondSettings::default(), 10.0)));
            md.finish().unwrap();
            let axis = md.axis().unwrap();
            let _ = std::fs::remove_file(&path);
            let ctx = Context::default();
            super::super::theme::apply(&ctx);
            let mut bench = Self { ctx, state, axis, time: 0.0 };
            bench.frame(Vec::new());
            bench
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let input = RawInput {
                screen_rect: Some(ROOM),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let (state, axis) = (&mut self.state, self.axis.clone());
            let mut output = self.ctx.run_ui(input, |ui| stack(ui, state, &axis, ROOM, true));
            output.textures_delta.clear();
        }

        /// Where time `x` is drawn, from the plot's own layout.
        fn at(&self, x: f64) -> Pos2 {
            let md = &self.state.analysis.md;
            let range = md.zoom.unwrap_or(self.axis.span());
            let plots = md.time_plots(&self.axis, range, &screen_palette());
            let mut place = 0.0;
            // Another context: this one keeps what the pointer does.
            let ruler = Context::default();
            super::super::theme::apply(&ruler);
            let mut output = ruler.run_ui(RawInput::default(), |ui| {
                let mut canvas = ScreenCanvas::new(ui.painter(), ROOM.min);
                let size = ROOM.size().into();
                place = plot::draw_stack(&plots, &screen_style(), &mut canvas, size, md.margin)[0]
                    .to_canvas([x, 0.0])[0];
            });
            output.textures_delta.clear();
            pos2(place, 150.0)
        }

        fn button(&mut self, pos: Pos2, pressed: bool) {
            let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
            self.frame(vec![Event::PointerButton { pos, button, pressed, modifiers }]);
        }

        fn drag(&mut self, from: Pos2, to: Pos2) {
            self.frame(vec![Event::PointerMoved(from)]);
            self.button(from, true);
            for k in 1..=8u8 {
                let t = f32::from(k) / 8.0;
                self.frame(vec![Event::PointerMoved(from + (to - from) * t)]);
            }
            self.button(to, false);
            self.frame(Vec::new());
        }

        fn frames(&self) -> [usize; 2] {
            self.state.analysis.md.frames()
        }
    }

    #[test]
    fn limits_are_dragged_and_clicks_go_to_frames() {
        let mut bench = Bench::new("limits");
        assert_eq!(bench.axis.unit, "ps");
        assert_eq!((bench.frames(), bench.axis.span()), ([0, 100], [0.0, 1.0]));

        // The limits lie at the ends at first.
        bench.drag(bench.at(0.0), bench.at(0.2));
        assert_eq!(bench.frames(), [20, 100]);
        bench.drag(bench.at(1.0), bench.at(0.6));
        assert_eq!(bench.frames(), [20, 60]);
        // One stops before the other.
        bench.drag(bench.at(0.2), bench.at(0.9));
        assert_eq!(bench.frames(), [59, 60]);
        assert!(bench.state.analysis.md.zoom.is_none() && bench.state.actions.is_empty());

        // A click away from them goes to the frame.
        let there = bench.at(0.3);
        bench.frame(vec![Event::PointerMoved(there)]);
        bench.button(there, true);
        bench.button(there, false);
        let seeks: Vec<usize> = bench
            .state
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::Playback(PlaybackAction::Seek(frame)) => Some(*frame),
                _ => None,
            })
            .collect();
        assert_eq!(seeks, [30]);
        assert_eq!(bench.frames(), [59, 60]);
    }

    #[test]
    fn the_wheel_zooms_about_the_pointer_and_drags_pan() {
        let mut bench = Bench::new("wheel");
        let there = bench.at(0.5);
        bench.frame(vec![Event::PointerMoved(there)]);
        for _ in 0..30 {
            bench.frame(vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, 10.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            }]);
        }
        // The wheel is smoothed: let it come to rest.
        for _ in 0..60 {
            bench.frame(Vec::new());
        }
        let [a, b] = bench.state.analysis.md.zoom.expect("zoomed");
        assert!(b - a < 0.5 && (0.5 * (a + b) - 0.5).abs() < 1e-3, "{a} {b}");
        // Dragging to the right shows earlier times; the range is not touched.
        bench.drag(there, there + vec2(100.0, 0.0));
        let [c, d] = bench.state.analysis.md.zoom.unwrap();
        assert!(c < a - 0.01 && ((d - c) - (b - a)).abs() < 1e-6, "{c} {d}");
        assert_eq!(bench.frames(), [0, 100]);
    }
}
