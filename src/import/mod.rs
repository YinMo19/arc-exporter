mod animation;
mod fsb;
mod sound;
mod unity;

use crate::assets;
use anyhow::{Context, Result, ensure};
#[cfg(target_os = "macos")]
use std::{ffi::CString, os::unix::ffi::OsStrExt};
use std::{
    fs,
    path::{Path, PathBuf},
};

const MARKER: &str = ".arc-exporter-pack-v1";

#[derive(clap::Args)]
pub(crate) struct Import {
    /// Path to the installed Arcade-One application
    #[cfg_attr(
        target_os = "macos",
        arg(long, default_value = "/Applications/Arcade-One.app")
    )]
    #[cfg_attr(windows, arg(long))]
    app: PathBuf,

    /// Asset directory (defaults to ARC_EXPORTER_ASSETS or the user's app data folder)
    #[arg(short, long, value_hint = clap::ValueHint::DirPath)]
    output: Option<PathBuf>,
}

pub(crate) fn data_directory(app: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    return app.join("Contents/Resources/Data");

    #[cfg(windows)]
    {
        let root = if app.is_file() {
            app.parent().unwrap_or(app)
        } else {
            app
        };
        [
            root.join("Arcade-One_Data"),
            root.join("Arcade_Data"),
            root.to_owned(),
        ]
        .into_iter()
        .find(|dir| dir.join("StreamingAssets").is_dir())
        .unwrap_or_else(|| root.join("Arcade-One_Data"))
    }
}

impl Import {
    pub fn run(self) -> Result<()> {
        let data = data_directory(&self.app);
        ensure!(
            data.join("data.unity3d").is_file(),
            "Arcade-One data missing at {}. Set --app to your Arcade-One installation.",
            data.display()
        );
        #[cfg(target_os = "macos")]
        let player = self.app.join("Contents/Frameworks/UnityPlayer.dylib");
        #[cfg(windows)]
        let player = data
            .parent()
            .context("missing Arcade-One directory")?
            .join("UnityPlayer.dll");
        let output = std::path::absolute(match self.output {
            Some(path) => path,
            None => assets::directory()?,
        })?;
        let parent = output
            .parent()
            .context("choose an asset directory below the filesystem root")?;
        fs::create_dir_all(parent)?;
        let scratch = tempfile::Builder::new()
            .prefix(".arc-import-")
            .tempdir_in(parent)?;
        let pack = scratch.path().join("pack");
        for group in ["skin", "fonts", "audio"] {
            fs::create_dir_all(pack.join(group))?;
        }

        let cues = unity::extract(&data, &pack)?;
        sound::import(&data, &player, cues, &pack.join("audio"))?;
        crate::cancel::check()?;
        fs::File::create(pack.join(MARKER))?;
        publish(&pack, &output, parent)?;
        println!(
            "Imported {} textures, {} fonts, 7 sounds and the Pure Memory animation to {}",
            unity::TEXTURES.len(),
            unity::FONTS.len(),
            output.display()
        );
        Ok(())
    }
}

fn check_contents(installed: &Path, replacement: &Path, root: &Path) -> Result<()> {
    for entry in fs::read_dir(installed)? {
        let entry = entry?;
        let next = replacement.join(entry.file_name());
        let kind = entry.file_type()?;
        // These are the only retired files that a 0.5.0 pack may also contain.
        let path = entry.path();
        let relative = path.strip_prefix(root)?;
        if kind.is_file()
            && [
                "skin/grade_ex+.png",
                "audio/grade_appear.f32le",
                "audio/res_full.f32le",
                "audio/res_loop.f32le",
            ]
            .iter()
            .any(|legacy| relative == Path::new(legacy))
        {
            continue;
        }
        ensure!(
            (kind.is_file() && next.is_file()) || (kind.is_dir() && next.is_dir()),
            "extra file in asset directory: {}",
            entry.path().display()
        );
        if kind.is_dir() {
            check_contents(&entry.path(), &next, root)?;
        }
    }
    Ok(())
}

fn publish(pack: &Path, output: &Path, parent: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    let lock = fs::File::open(parent)?;
    #[cfg(windows)]
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(parent.join(".arc-import.lock"))?;
    lock.lock()?;

    let metadata = match output.symlink_metadata() {
        Ok(metadata) => metadata,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(fs::rename(pack, output)?),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        metadata.is_dir(),
        "{} must be a directory",
        output.display()
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "choose a directory instead of a reparse point"
        );
    }
    if fs::read_dir(output)?.next().transpose()?.is_some() {
        ensure!(
            output.join(MARKER).is_file(),
            "{} contains other files. Choose an empty --output directory.",
            output.display()
        );
        check_contents(output, pack, output)?;
    }
    replace_pack(pack, output)
}

#[cfg(target_os = "macos")]
fn replace_pack(pack: &Path, output: &Path) -> Result<()> {
    let src = CString::new(pack.as_os_str().as_bytes())?;
    let dst = CString::new(output.as_os_str().as_bytes())?;
    if unsafe { libc::renamex_np(src.as_ptr(), dst.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(windows)]
fn replace_pack(pack: &Path, output: &Path) -> Result<()> {
    // Windows cannot replace a directory with rename. Reserve a unique backup beside it.
    let backup = tempfile::Builder::new()
        .prefix(".arc-assets-old-")
        .tempdir_in(output.parent().context("missing asset parent directory")?)?;
    let previous = backup.path().join("assets");
    fs::rename(output, &previous)?;
    if let Err(install) = fs::rename(pack, output) {
        if let Err(restore) = fs::rename(&previous, output) {
            let saved = backup.keep().join("assets");
            anyhow::bail!(
                "install failed ({install}), restore failed ({restore}). Previous assets: {}",
                saved.display()
            );
        }
        return Err(install.into());
    }
    Ok(())
}
