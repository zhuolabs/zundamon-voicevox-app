use crate::{safe_name, validate_alarms, Alarm, Project, SynthesisSettings};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::Path,
};
use uuid::Uuid;
use zip::ZipArchive;

pub const MAX_MANIFEST: u64 = 2 * 1024 * 1024;
const MAX_AUDIO: u64 = 64 * 1024 * 1024;
pub const MAX_ARCHIVE: u64 = 256 * 1024 * 1024;
const MAX_VOICES: usize = 512;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Manifest {
    pub version: u32,
    pub project_id: Uuid,
    pub name: String,
    pub voices: Vec<PackVoice>,
    pub alarms: Vec<Alarm>,
    pub credits: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PackVoice {
    pub id: Uuid,
    pub name: String,
    pub text: String,
    pub file: String,
    pub style_id: u32,
    pub speed: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synthesis: Option<SynthesisSettings>,
}

impl Manifest {
    pub(crate) fn from_project(project: &Project, credits: &[String]) -> Self {
        let voices = project.voices.iter().map(|voice| {
            let settings = voice.settings(project.synthesis_defaults);
            PackVoice {
                id: voice.id,
                name: voice.name.clone(),
                text: voice.text.clone(),
                file: format!("voices/{}", voice.file_name),
                style_id: settings.style_id,
                speed: settings.speed,
                synthesis: Some(settings),
            }
        }).collect();
        Self {
            version: 2,
            project_id: project.id,
            name: project.name.clone(),
            voices,
            alarms: project.alarms.clone(),
            credits: credits.to_vec(),
        }
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() as u64 <= MAX_MANIFEST, "manifest.json が大きすぎます");
        let manifest: Self = serde_json::from_slice(bytes).context("manifest.json の形式が不正です")?;
        ensure!(manifest.version == 2, "未対応のパック形式です");
        ensure!(!manifest.project_id.is_nil() && !manifest.name.trim().is_empty(), "プロジェクト情報が不正です");
        ensure!(!manifest.voices.is_empty() && manifest.voices.len() <= MAX_VOICES, "音声数が範囲外です");
        let mut ids = HashSet::new();
        let mut files = HashSet::new();
        for voice in &manifest.voices {
            ensure!(!voice.id.is_nil() && ids.insert(voice.id), "音声IDが重複または不正です");
            ensure!(!voice.name.trim().is_empty() && !voice.text.trim().is_empty(), "音声の表示名または文言が空です");
            ensure!(voice.file.strip_prefix("voices/").is_some_and(safe_name), "音声ファイル名が不正です");
            ensure!(files.insert(voice.file.to_ascii_lowercase()), "音声ファイル名が重複しています");
            ensure!((0.5..=2.0).contains(&voice.speed), "話速が範囲外です");
            if let Some(settings) = voice.synthesis {
                settings.validate()?;
                ensure!(settings.style_id == voice.style_id && settings.speed == voice.speed, "合成設定が一致しません");
            }
        }
        validate_alarms(&manifest.alarms, &ids)?;
        Ok(manifest)
    }
}

/// Extract into a private, disposable staging directory. Activate it only on success.
pub fn stage_pack(source: &Path, stage: &Path) -> Result<Manifest> {
    let file = File::open(source)?;
    ensure!(file.metadata()?.len() <= MAX_ARCHIVE, "パックが大きすぎます");
    let mut archive = ZipArchive::new(file).context("ZIPを開けません")?;
    ensure!(archive.len() <= MAX_VOICES + 2, "ZIPのファイル数が多すぎます");

    let mut names = HashSet::new();
    let mut total = 0u64;
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        let name = entry.name();
        ensure!(!entry.is_symlink(), "ZIPにシンボリックリンクが含まれています");
        ensure!(names.insert(name.to_owned()), "ZIPに重複した名前があります");
        let limit = match name {
            "manifest.json" if entry.is_file() => MAX_MANIFEST,
            "voices/" if entry.is_dir() => 0,
            name if entry.is_file() && name.strip_prefix("voices/").is_some_and(safe_name) => MAX_AUDIO,
            _ => anyhow::bail!("ZIPに不明なファイルが含まれています"),
        };
        ensure!(entry.size() <= limit, "ZIPのファイルが大きすぎます");
        total += entry.size();
        ensure!(total <= MAX_ARCHIVE, "展開後のパックが大きすぎます");
    }
    let mut manifest_bytes = Vec::new();
    archive.by_name("manifest.json")?.take(MAX_MANIFEST + 1).read_to_end(&mut manifest_bytes)?;
    let manifest = Manifest::decode(&manifest_bytes)?;
    ensure!(
        names.iter().filter(|name| *name != "manifest.json" && *name != "voices/").count() == manifest.voices.len(),
        "ZIPとmanifest.jsonの音声ファイルが一致しません"
    );

    fs::create_dir(stage.join("voices"))?;
    for voice in &manifest.voices {
        let mut entry = archive.by_name(&voice.file).context("音声ファイルが見つかりません")?;
        let size = entry.size();
        let mut header = [0; 12];
        entry.read_exact(&mut header)?;
        ensure!(size >= 44 && &header[..4] == b"RIFF" && &header[8..] == b"WAVE", "WAV形式が不正です");
        let mut output = OpenOptions::new().write(true).create_new(true).open(stage.join(&voice.file))?;
        use std::io::Write;
        output.write_all(&header)?;
        let written = io::copy(&mut entry.take(size - 12 + 1), &mut output)?;
        ensure!(written == size - 12, "WAVの長さが不正です");
        output.sync_all()?;
    }
    use std::io::Write;
    let mut output = OpenOptions::new().write(true).create_new(true).open(stage.join("manifest.json"))?;
    output.write_all(&manifest_bytes)?;
    output.sync_all()?;
    Ok(manifest)
}
