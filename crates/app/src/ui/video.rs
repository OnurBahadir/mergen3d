//! The Export Video window, the progress of a video being made, and the
//! Save Trajectory window.

use egui::{Grid, RichText, vec2};

use super::close::ShowWindow;
use super::theme::{TEXT, TEXT_MUTED, caps};
use super::windows::{heading, note, place};
use super::{Action, UiState, widgets};
use crate::playback::TrajectoryOut;
use crate::video::{MAX_SIDE, VideoFormat};

/// Sizes offered with one click.
const SIZES: [(&str, u32, u32); 4] =
    [("720p", 1280, 720), ("1080p", 1920, 1080), ("1440p", 2560, 1440), ("4K", 3840, 2160)];

pub(super) fn show(ctx: &egui::Context, state: &mut UiState) {
    video_window(ctx, state);
    video_progress(ctx, state);
    save_trajectory_window(ctx, state);
}

/// Frames of the timeline: a trajectory's, or a camera animation's.
fn timeline_frames(state: &UiState) -> Option<(usize, bool, u32)> {
    let timeline = state.timeline.as_ref()?;
    Some((timeline.frames, timeline.camera_only, timeline.settings.between))
}

fn video_window(ctx: &egui::Context, state: &mut UiState) {
    if !state.windows.video {
        return;
    }
    let mut open = state.windows.video;
    let busy = state.video_progress.is_some();
    let frames = timeline_frames(state);
    let keys = state.camera_track.keys.len();
    let turntable = state.camera_track.turntable;
    let viewport = state.viewport_px;
    place(egui::Window::new("Export Video"), 190.0).open(&mut open).resizable(false).show_closable(
        ctx,
        |ui| {
            let settings = &mut state.video;
            heading(ui, "Size");
            Grid::new("video_size").num_columns(4).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                ui.label("Width");
                widgets::number_field(ui, &mut settings.width, 2..=MAX_SIDE, 4.0, 0, 64.0);
                ui.label("Height");
                widgets::number_field(ui, &mut settings.height, 2..=MAX_SIDE, 4.0, 0, 64.0);
                ui.end_row();
            });
            ui.horizontal_wrapped(|ui| {
                for (name, w, h) in SIZES {
                    if ui.button(name).clicked() {
                        (settings.width, settings.height) = (w, h);
                    }
                }
                if ui.button("View").on_hover_text("The 3D view's size").clicked() {
                    let [w, h] = viewport.map(|v| v.clamp(2, MAX_SIDE));
                    (settings.width, settings.height) = (w, h);
                }
            });
            if settings.format.even_sides() && (settings.width % 2 == 1 || settings.height % 2 == 1)
            {
                note(ui, "MP4 sides are made even.");
            }

            heading(ui, "Frames");
            let count = match frames {
                Some((total, false, between)) => {
                    let total = total.max(1);
                    frame_range(
                        ui,
                        "video_frames",
                        total,
                        &mut settings.first,
                        &mut settings.last,
                        &mut settings.every,
                    );
                    if between > 0 && settings.every == 1 {
                        note(ui, format!("With the {between} steps drawn between frames."));
                    }
                    settings.places(total, between).len()
                }
                Some((length, true, _)) => {
                    note(ui, format!("The camera animation's {length} frames."));
                    length
                }
                None => 0,
            };
            let camera = match (keys, turntable != 0.0) {
                (0, false) => {
                    "The camera stays where it is: ◆ Key on the strip keeps views.".to_owned()
                }
                (0, true) => format!("The camera turns {turntable:.0}°."),
                (n, false) => {
                    format!("The camera follows {n} key{}.", if n == 1 { "" } else { "s" })
                }
                (n, true) => format!(
                    "The camera follows {n} key{} and turns {turntable:.0}°.",
                    if n == 1 { "" } else { "s" }
                ),
            };
            note(ui, camera);

            heading(ui, "File");
            for format in VideoFormat::ALL {
                let available = format.available();
                let response = ui.add_enabled(
                    available,
                    egui::RadioButton::new(settings.format == format, format.name()),
                );
                let response = response.on_disabled_hover_text(
                    "Needs ffmpeg on the system's path (https://ffmpeg.org)",
                );
                if response.clicked() {
                    settings.format = format;
                }
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new("Frames per second").color(TEXT));
                let max = settings.format.max_fps();
                widgets::number_field(ui, &mut settings.fps, 1..=max, 1.0, 0, 44.0);
            });
            if settings.format != VideoFormat::Png {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Quality").color(TEXT));
                    ui.add(egui::Slider::new(&mut settings.quality, 0..=100))
                        .on_hover_text("Higher is a better picture in a larger file");
                });
            }
            let trajectory = matches!(frames, Some((_, false, _)));
            widgets::check(ui, &mut settings.time_label, "Frame and time in a corner", trajectory)
                .on_hover_text("The frame number, the time (with Δt set) and the file's step");
            widgets::check(ui, &mut settings.marks, "Selection marks", true)
                .on_hover_text("Draw the selection rings into the video too");
            let fitted = settings.fitted();
            let seconds = count as f64 / f64::from(fitted.fps.max(1));
            note(
                ui,
                format!(
                    "{count} frames, {seconds:.1} s at {} × {}; each rendered at full quality",
                    fitted.width, fitted.height
                ),
            );
            ui.add_space(6.0);
            let ready = count > 0 && !busy;
            if ui.add_enabled(ready, egui::Button::new("Export...")).clicked() {
                state.actions.push(Action::StartVideo);
            }
        },
    );
    state.windows.video = open;
}

/// While a video is made: how far it got, and a way to stop.
fn video_progress(ctx: &egui::Context, state: &mut UiState) {
    let Some(progress) = &state.video_progress else { return };
    let modal = egui::Modal::new(egui::Id::unique("video_progress")).show(ctx, |ui| {
        ui.set_width(340.0);
        ui.label(caps("Making a video", 10.0, TEXT_MUTED));
        ui.add_space(6.0);
        ui.label(RichText::new(&progress.file).color(TEXT));
        ui.add_space(6.0);
        let share = progress.done as f32 / progress.total.max(1) as f32;
        ui.add(egui::ProgressBar::new(share).show_percentage());
        let left = if progress.finishing {
            String::new()
        } else if progress.done > 0 {
            let each = progress.seconds / progress.done as f64;
            format!(", about {:.0} s left", each * (progress.total - progress.done) as f64)
        } else {
            String::new()
        };
        let text = if progress.finishing {
            format!("Finishing the file; {:.0} s so far", progress.seconds)
        } else {
            format!(
                "Frame {} of {}; {:.0} s so far{left}",
                progress.done, progress.total, progress.seconds
            )
        };
        note(ui, text);
        ui.add_space(6.0);
        let stop = ui.add_enabled(!progress.finishing, egui::Button::new("Stop"));
        if stop.on_hover_text("The frames so far are kept in the file").clicked() {
            state.actions.push(Action::CancelVideo);
        }
    });
    if modal.should_close() {
        state.actions.push(Action::CancelVideo);
    }
}

fn save_trajectory_window(ctx: &egui::Context, state: &mut UiState) {
    let Some((total, false, _)) = timeline_frames(state) else {
        state.windows.save_trajectory = false;
        return;
    };
    if !state.windows.save_trajectory {
        return;
    }
    let mut open = true;
    let unwrapped = state.timeline.as_ref().is_some_and(|t| t.settings.unwrap);
    place(egui::Window::new("Save Trajectory"), 210.0)
        .open(&mut open)
        .resizable(false)
        .show_closable(ctx, |ui| {
            let save = &mut state.trajectory_save;
            heading(ui, "Format");
            for format in TrajectoryOut::ALL {
                ui.radio_value(&mut save.format, format, format.name());
            }
            heading(ui, "Frames");
            frame_range(
                ui,
                "save_frames",
                total.max(1),
                &mut save.first,
                &mut save.last,
                &mut save.every,
            );
            let count = save.frames(total).len();
            widgets::check(ui, &mut save.unwrap, "Unwrapped positions", true)
                .on_hover_text("Atoms on continuous paths out of the cell, as Unwrap draws them");
            if save.unwrap != unwrapped {
                note(
                    ui,
                    if save.unwrap {
                        "The strip shows them wrapped."
                    } else {
                        "The strip shows them unwrapped."
                    },
                );
            }
            note(ui, format!("{count} frames"));
            ui.add_space(6.0);
            let busy = save.progress.is_some();
            if let Some(progress) = save.progress {
                ui.add(egui::ProgressBar::new(progress).show_percentage());
            }
            if ui.add_enabled(!busy, egui::Button::new("Save...")).clicked() {
                state.actions.push(Action::StartSaveTrajectory);
            }
        });
    state.windows.save_trajectory = open;
}

/// First, last and every how many of `total` frames, from 1. The last
/// stays "to the end" (`usize::MAX`) while it is the last, so frames still
/// being found are taken too.
fn frame_range(
    ui: &mut egui::Ui,
    id: &str,
    total: usize,
    first: &mut usize,
    last: &mut usize,
    every: &mut usize,
) {
    let mut shown_last = (*last).min(total);
    *first = (*first).clamp(1, shown_last);
    Grid::new(id).num_columns(6).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        ui.label("First");
        widgets::number_field(ui, first, 1..=total, 1.0, 0, 56.0);
        ui.label("Last");
        if widgets::number_field(ui, &mut shown_last, 1..=total, 1.0, 0, 56.0).changed() {
            *last = if shown_last >= total { usize::MAX } else { shown_last };
        }
        ui.label("Every");
        widgets::number_field(ui, every, 1..=total, 1.0, 0, 40.0)
            .on_hover_text("Take every n-th frame");
    });
}

#[cfg(test)]
mod tests {
    use super::super::TrajectorySave;

    #[test]
    fn saved_frames_follow_the_range() {
        let save = TrajectorySave { first: 2, last: 7, every: 2, ..Default::default() };
        assert_eq!(save.frames(10), [1, 3, 5]);
        assert_eq!(save.frames(4), [1, 3]);
        let all = TrajectorySave::default();
        assert_eq!(all.frames(3), [0, 1, 2]);
        assert!(all.frames(0).is_empty());
    }
}
