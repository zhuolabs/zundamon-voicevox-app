//! Project persistence and export, independent of Windows UI.
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, io::Write, path::{Path, PathBuf}};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Voice {
    pub id: Uuid,
    pub name: String,
    pub text: String,
    pub style_id: u32,
    pub speed: f64,
    pub file_name: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub id: Uuid,
    pub name: String,
    pub voices: Vec<Voice>,
}
impl Project {
    pub fn new() -> Self {
        Self { version: 1, id: Uuid::new_v4(), name: "新規プロジェクト".into(), voices: vec![] }
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "未対応のプロジェクト形式");
        ensure!(!self.id.is_nil() && !self.name.trim().is_empty(), "プロジェクト名またはIDが不正です");
        let (mut ids, mut names) = (HashSet::new(), HashSet::new());
        for v in &self.voices {
            ensure!(!v.id.is_nil() && ids.insert(v.id), "音声IDが重複または不正です");
            ensure!(!v.name.trim().is_empty() && !v.text.trim().is_empty(), "表示名と文言を入力してください");
            ensure!((0.5..=2.0).contains(&v.speed), "速度が範囲外です");
            ensure!(safe_name(&v.file_name), "不正なWAVファイル名: {}", v.file_name);
            ensure!(names.insert(v.file_name.to_ascii_lowercase()), "ファイル名が重複しています: {}", v.file_name);
        }
        Ok(())
    }
    pub fn load(path: &Path) -> Result<Self> {
        let project: Self = serde_json::from_reader(fs::File::open(path)?)?;
        project.validate()?;
        Ok(project)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let mut temp = tempfile::NamedTempFile::new_in(parent(path))?;
        serde_json::to_writer_pretty(&mut temp, self)?;
        temp.as_file().sync_all()?;
        temp.persist_noclobber(path).map_err(|e| e.error)?;
        Ok(())
    }
}
fn parent(path: &Path) -> &Path {
    path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))
}
fn safe_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".wav") else { return false };
    let upper = stem.to_ascii_uppercase();
    !stem.is_empty() && stem.len() <= 120
        && stem.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        && !matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(upper.len() == 4 && (upper.starts_with("COM") || upper.starts_with("LPT")) && upper.as_bytes()[3].is_ascii_digit())
}

pub fn export(project: &Project, directory: &Path, mut synthesize: impl FnMut(&Voice) -> Result<Vec<u8>>, credits: &[String]) -> Result<PathBuf> {
    project.validate()?;
    ensure!(!project.voices.is_empty(), "音声がありません");
    fs::create_dir_all(directory)?;
    let stage = tempfile::tempdir_in(directory)?;
    let root = stage.path().join("export");
    fs::create_dir(&root)?;
    fs::create_dir(root.join("voices"))?;
    let mut zip = zip::ZipWriter::new(fs::File::create(root.join("voices.voicepack.zip"))?);
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let entries: Vec<_> = project.voices.iter().map(|v| serde_json::json!({
        "id": v.id, "name": v.name, "text": v.text, "file": format!("voices/{}", v.file_name),
        "style_id": v.style_id, "speed": v.speed
    })).collect();
    let manifest = serde_json::json!({"version":1,"project_id":project.id,"name":project.name,"voices":entries,"credits":credits});
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    zip.start_file("manifest.json", options)?;
    zip.write_all(&manifest_bytes)?;
    fs::write(root.join("manifest.json"), &manifest_bytes)?;
    for v in &project.voices {
        let wav = synthesize(v).with_context(|| format!("合成失敗: {}", v.name))?;
        ensure!(wav.len() >= 44 && &wav[..4] == b"RIFF" && &wav[8..12] == b"WAVE", "WAV形式が不正です");
        let file = format!("voices/{}", v.file_name);
        fs::write(root.join(&file), &wav)?;
        zip.start_file(file, options)?;
        zip.write_all(&wav)?;
    }
    zip.finish()?.sync_all()?;
    // Reserve a unique output directory; no previous export is overwritten.
    let dest = directory.join(format!("voice-pack-{}", Uuid::new_v4()));
    if dest.exists() { bail!("出力先が既に存在します"); }
    fs::rename(&root, &dest)?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Project {
        let mut p = Project::new();
        p.voices.push(Voice { id: Uuid::new_v4(), name: "起床".into(), text: "起きるのだ".into(), style_id: 3, speed: 1.0, file_name: "wake.wav".into() });
        p
    }
    #[test]
    fn round_trip_and_no_overwrite() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("test.voiceproject.json");
        let p = sample();
        p.save(&path)?;
        let loaded = Project::load(&path)?;
        assert_eq!(loaded.id, p.id);
        assert_eq!(loaded.voices[0].id, p.voices[0].id);
        assert!(p.save(&path).is_err());
        Ok(())
    }
    #[test]
    fn rejects_unsafe_and_duplicate_names() {
        let mut p = sample();
        let mut second = p.voices[0].clone();
        second.id = Uuid::new_v4();
        second.file_name = "WAKE.wav".into();
        p.voices.push(second);
        assert!(p.validate().is_err());
        for n in ["../a.wav", "CON.wav", "a/b.wav", "a.txt", "a.wav:stream"] { assert!(!safe_name(n)); }
    }
    #[test]
    fn export_failure_does_not_publish() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(export(&sample(), dir.path(), |_| bail!("test"), &[]).is_err());
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }
    #[test]
    fn zip_and_wav_outputs() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let p = sample();
        let mut wav = vec![0; 44];
        wav[..4].copy_from_slice(b"RIFF");
        wav[8..12].copy_from_slice(b"WAVE");
        let dest = export(&p, dir.path(), |_| Ok(wav.clone()), &["VOICEVOX:ずんだもん".into()])?;
        let mut zip = zip::ZipArchive::new(fs::File::open(dest.join("voices.voicepack.zip"))?)?;
        assert_eq!(zip.len(), 2);
        assert_eq!(zip.by_name("voices/wake.wav")?.size(), 44);
        assert_eq!(fs::read(dest.join("voices/wake.wav"))?, wav);
        Ok(())
    }
}
