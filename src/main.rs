mod assets;
mod audio;
mod cancel;
mod chart;
mod cli;
mod export;
mod import;
mod mux;
mod progress;
mod project;
mod render;
mod sheet;
mod skin;
mod storyboard;
mod video;

use anyhow::Result;
use clap::Parser;

fn main() -> Result<()> {
    cli::complete_if_requested();
    let mut args = cli::Args::parse();

    match args.command.take() {
        Some(cli::Command::Completion { shell }) => cli::write_completion(shell),
        Some(cli::Command::Import(import)) => run_media(|| import.run()),
        Some(cli::Command::Chart(sheet)) => run_media(|| sheet.run()),
        None => run_media(|| export::run(args)),
    }
}

fn run_media(action: impl FnOnce() -> Result<()>) -> Result<()> {
    cancel::listen()?;
    ffmpeg_next::init()?;
    ffmpeg_next::log::set_level(ffmpeg_next::log::Level::Error);

    let result = action();
    if result.is_err() && cancel::interrupted() {
        eprintln!("Interrupted");
        std::process::exit(130);
    }
    result
}
