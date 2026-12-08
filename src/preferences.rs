//! Remember only the last successfully opened or saved project, never draft contents.
use std::{fs, path::{Path, PathBuf}};
use anyhow::{Context, Result};
use crate::project::Project;
fn path() -> Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is unavailable")?;
    Ok(PathBuf::from(base).join("VoiceClockStudio").join("last-project.json"))
}
pub fn remember(project: &Path) -> Result<()> {
    let target = path()?;
    let dir = target.parent().context("missing preferences directory")?;
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut temp, &fs::canonicalize(project)?)?;
    temp.as_file().sync_all()?;
    temp.persist(target).map_err(|e| e.error)?;
    Ok(())
}
pub fn restore() -> Result<Option<(Project, PathBuf, Vec<u8>)>> {
    let target = path()?;
    let file = match fs::File::open(target) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let project: PathBuf = serde_json::from_reader(file)?;
    let bytes = fs::read(&project)?;
    Ok(Some((Project::decode(&bytes)?, project, bytes)))
}
