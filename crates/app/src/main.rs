//! MERGEN3D: Molecular & Electronic Rendering Graphics Engine.

mod analysis;
mod animation;
mod app;
mod arithmetic;
mod bench;
mod calculation;
mod cli;
mod command;
mod diffraction;
mod editor;
mod export;
mod icon_art;
mod integrals;
mod isosurfaces;
mod logging;
mod measure;
mod modes;
mod palette;
mod phases;
mod picking;
mod planes;
mod playback;
mod plot;
mod polyhedra;
mod project;
mod record;
mod scene;
mod selection;
mod settings;
mod slices;
mod symmetry;
mod ui;
mod vector_image;
mod vectors;
mod video;
mod volume_render;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args = match cli::parse(std::env::args().skip(1)) {
        Ok(cli::Command::Run(args)) => args,
        Ok(cli::Command::Help) => {
            print!("{}", cli::USAGE);
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("error: {error:#}");
            return ExitCode::from(2);
        }
    };

    let logs = logging::init();
    tracing::info!("MERGEN3D {}", env!("CARGO_PKG_VERSION"));
    let result = match args.offscreen {
        _ if args.video.save_trajectory.is_some() => playback::save_from_args(&args),
        Some(size) => bench::run_offscreen(&args, size),
        None => app::run(args, logs),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error:#}");
            ExitCode::FAILURE
        }
    }
}
