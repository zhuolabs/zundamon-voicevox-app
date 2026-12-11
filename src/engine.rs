use std::path::{Path, PathBuf};
use std::{sync::Mutex, collections::{HashMap, HashSet}};
use anyhow::{Context as _, anyhow};
use typed_floats::tf32::{PositiveFinite, NonNaNFinite};
use crate::project::SynthesisSettings;
use voicevox_core::blocking::{Onnxruntime, OpenJtalk, Synthesizer, VoiceModelFile};
use voicevox_core::{AccelerationMode, StyleId, StyleType};

#[derive(Clone, Debug)]
pub struct StyleInfo {
    pub name: String,
    pub id: u32,
}

#[derive(Clone, Debug)]
pub struct CharacterInfo {
    pub name: String,
    pub styles: Vec<StyleInfo>,
}

/// 音声合成は背景スレッドで行う。
pub struct SynthEngine {
    runtime: Mutex<Runtime>,
    models: HashMap<u32, PathBuf>,
    pub characters: Vec<CharacterInfo>,
}

struct Runtime {
    synth: Option<Synthesizer<OpenJtalk>>,
    loaded: HashSet<PathBuf>,
}
fn asset_base() -> PathBuf {
    if let Some(path) = std::env::var_os("VOICEVOX_ASSET_DIR") {
        return PathBuf::from(path);
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let beside_exe = exe_dir.join("voicevox_core");
    if beside_exe.is_dir() {
        return beside_exe;
    }
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("voicevox_core");
    if project.is_dir() { project } else { beside_exe }
}

fn find_dict_dir(base: &Path) -> Option<PathBuf> {
    for candidate in [
        base.join("dict"),
        base.join("dict").join("open_jtalk_dic_utf_8-1.11"),
        base.join("open_jtalk_dic_utf_8-1.11"),
    ] {
        if candidate.join("sys.dic").is_file() {
            return Some(candidate);
        }
    }
    None
}

impl SynthEngine {
    pub fn load() -> anyhow::Result<Self> {
        Self::scan(|_| {})
    }

    pub fn scan(mut progress: impl FnMut(String)) -> anyhow::Result<Self> {
        let files = find_vvm_files(&asset_base().join("models"))?;
        if files.is_empty() { return Err(anyhow!("ボイスモデル（.vvm）がありません")); }
        let mut characters: Vec<CharacterInfo> = Vec::new();
        let mut models = HashMap::new();
        let total = files.len();
        for (i, path) in files.iter().enumerate() {
            progress(format!("モデル情報を取得中 {}/{}: {}", i+1, total, path.file_name().unwrap_or_default().to_string_lossy()));
            let model = VoiceModelFile::open(path).with_context(|| format!("モデルを開けません: {}", path.display()))?;
            for c in model.metas() {
                let mut styles = Vec::new();
                for s in &c.styles {
                    if !is_talk_style(s.r#type) { continue; }
                    if models.insert(s.id.0, path.clone()).is_some() {
                        return Err(anyhow!("スタイルIDが重複しています: {}", s.id.0));
                    }
                    styles.push(StyleInfo { name: s.name.clone(), id: s.id.0 });
                }
                if styles.is_empty() { continue; }
                if let Some(existing) = characters.iter_mut().find(|x| x.name == c.name) { existing.styles.extend(styles); }
                else { characters.push(CharacterInfo { name: c.name.clone(), styles }); }
            }
        }
        if characters.is_empty() { return Err(anyhow!("利用できる音声モデルがありません")); }
        Ok(Self { runtime: Mutex::new(Runtime { synth: None, loaded: HashSet::new() }), models, characters })
    }

    fn initialize() -> anyhow::Result<Synthesizer<OpenJtalk>> {
        let base = asset_base();
        let ort_path = base.join("onnxruntime").join("lib").join(Onnxruntime::LIB_RECOMMENDED_VERSIONED_FILENAME);
        let ort = Onnxruntime::load_once().filename(ort_path.as_os_str()).perform()
            .with_context(|| format!("ONNX Runtime を開けません: {}", ort_path.display()))?;
        let dic_dir = find_dict_dir(&base).ok_or_else(|| anyhow!("OpenJtalk 辞書が見つかりません: {}", base.display()))?;
        let open_jtalk = OpenJtalk::new(&*dic_dir.to_string_lossy()).context("OpenJtalk 辞書を開けません")?;
        Synthesizer::builder(ort).text_analyzer(open_jtalk).acceleration_mode(AccelerationMode::Gpu).build()
            .context("GPU 初期化に失敗: DirectML、対応GPU、グラフィックスドライバーを確認してください")
    }

    fn ensure_loaded(&self, runtime: &mut Runtime, style: u32, progress: &mut impl FnMut(String)) -> anyhow::Result<()> {
        let path = self.models.get(&style).ok_or_else(|| anyhow!("利用できないスタイル: {style}"))?;
        if runtime.synth.is_none() {
            progress("音声エンジン・GPUを初期化中…".into());
            runtime.synth = Some(Self::initialize()?);
        }
        if !runtime.loaded.contains(path) {
            let name = self.characters.iter().find(|c| c.styles.iter().any(|s| s.id == style)).map(|c| c.name.as_str()).unwrap_or("音声");
            progress(format!("モデル読み込み中: {name}"));
            let model = VoiceModelFile::open(path)?;
            runtime.synth.as_ref().unwrap().load_voice_model(&model).perform()
                .with_context(|| format!("モデルを読み込めません: {}", path.display()))?;
            runtime.loaded.insert(path.clone());
        }
        Ok(())
    }

    pub fn prewarm(&self, styles: &[u32], mut progress: impl FnMut(String)) -> anyhow::Result<()> {
        let mut seen = HashSet::new();
        let styles: Vec<_> = styles.iter().copied().filter(|s| self.models.get(s).is_some_and(|p| seen.insert(p.clone()))).collect();
        let total = styles.len();
        for (i, style) in styles.into_iter().enumerate() {
            let mut runtime = self.runtime.lock().map_err(|_| anyhow!("Synthesizer のロックが壊れています"))?;
            self.ensure_loaded(&mut runtime, style, &mut |s| progress(format!("{}/{}: {s}", i+1, total)))?;
            // Release between models so foreground synthesis can acquire the runtime.
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn synthesize(&self, text: &str, style_id: u32, speed_scale: f64) -> anyhow::Result<Vec<u8>> {
        self.synthesize_settings(text, SynthesisSettings { style_id, speed: speed_scale, ..Default::default() })
    }
    #[cfg(test)]
    pub fn synthesize_settings(&self, text: &str, settings: SynthesisSettings) -> anyhow::Result<Vec<u8>> {
        self.synthesize_with_progress(text, settings, false, |_| {})
    }
    pub fn synthesize_with_progress(&self, text: &str, settings: SynthesisSettings, play_chime: bool, mut progress: impl FnMut(String)) -> anyhow::Result<Vec<u8>> {
        settings.validate()?;
        progress("音声エンジンの準備を待機中…".into());
        let mut runtime = self.runtime.lock().map_err(|_| anyhow!("Synthesizer のロックが壊れています"))?;
        self.ensure_loaded(&mut runtime, settings.style_id, &mut progress)?;
        progress("音声合成中…".into());
        let synth = runtime.synth.as_ref().unwrap();
        let style = StyleId::new(settings.style_id);
        let mut query = synth.create_audio_query(text, style)
            .context("AudioQuery の生成に失敗")?;
        apply_settings(&mut query, settings)?;
        let wav = synth.synthesis(&query, style)
            .perform()
            .context("音声合成に失敗")?;
        drop(runtime);
        if play_chime {
            crate::chime::prepend(&wav).context("読み上げ前のチャイムを付けられません")
        } else {
            Ok(wav)
        }
    }
}

fn apply_settings(query: &mut voicevox_core::AudioQuery, settings: SynthesisSettings) -> anyhow::Result<()> {
    settings.validate()?;
    query.speed_scale = PositiveFinite::new(settings.speed as f32).map_err(|_| anyhow!("Invalid speed"))?;
    query.pitch_scale = NonNaNFinite::new(settings.pitch as f32).map_err(|_| anyhow!("Invalid pitch"))?;
    query.intonation_scale = NonNaNFinite::new(settings.intonation as f32).map_err(|_| anyhow!("Invalid intonation"))?;
    query.volume_scale = PositiveFinite::new(settings.volume as f32).map_err(|_| anyhow!("Invalid volume"))?;
    query.pre_phoneme_length = PositiveFinite::new(settings.pre_silence as f32).map_err(|_| anyhow!("Invalid pre silence"))?;
    query.post_phoneme_length = PositiveFinite::new(settings.post_silence as f32).map_err(|_| anyhow!("Invalid post silence"))?;
    Ok(())
}

fn is_talk_style(style: StyleType) -> bool {
    matches!(style, StyleType::Talk | StyleType::StreamingTalk)
}

fn find_vvm_files(models_dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let nested = models_dir.join("vvms");
    for dir in [nested.as_path(), models_dir] {
        if !dir.is_dir() { continue; }
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_file() && path.extension().is_some_and(|x| x.eq_ignore_ascii_case("vvm")) {
                files.push(path);
            }
        }
        if !files.is_empty() { break; }
    }
    files.sort();
    Ok(files)
}

pub fn save_wav(wav: &[u8]) -> anyhow::Result<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let out_dir = exe_dir.join("output");
    std::fs::create_dir_all(&out_dir)?;
    save_wav_in(&out_dir, wav)
}

fn save_wav_in(dir: &Path, wav: &[u8]) -> anyhow::Result<PathBuf> {
    use std::io::{ErrorKind, Write};
    for i in 1..=999_999 {
        let path = dir.join(format!("voice_{i:03}.wav"));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                if let Err(err) = file.write_all(wav) {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(err.into());
                }
                return Ok(path);
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err.into()),
        }
    }
    Err(anyhow!("WAV保存用の空きファイル名がありません"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_query_settings_mapping() -> anyhow::Result<()> {
        let mut query: voicevox_core::AudioQuery = serde_json::from_value(serde_json::json!({
            "accent_phrases": [], "speedScale": 1.0, "pitchScale": 0.0,
            "intonationScale": 1.0, "volumeScale": 1.0,
            "prePhonemeLength": 0.1, "postPhonemeLength": 0.1,
            "outputSamplingRate": 24000, "outputStereo": false
        }))?;
        let settings = SynthesisSettings { style_id: 3, speed: 1.5, pitch: -0.125, intonation: 0.0, volume: 0.0, pre_silence: 0.0, post_silence: 0.5 };
        apply_settings(&mut query, settings)?;
        let json = serde_json::to_value(query)?;
        for (key, expected) in [("speedScale",1.5),("pitchScale",-0.125),("intonationScale",0.0),("volumeScale",0.0),("prePhonemeLength",0.0),("postPhonemeLength",0.5)] {
            assert_eq!(json[key].as_f64(), Some(expected));
        }
        Ok(())
    }

    #[test]
    fn official_and_legacy_model_paths() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let models = temp.path().join("models");
        std::fs::create_dir_all(models.join("vvms"))?;
        std::fs::write(models.join("old.vvm"), [])?;
        assert_eq!(find_vvm_files(&models)?, vec![models.join("old.vvm")]);
        std::fs::write(models.join("vvms/1.vvm"), [])?;
        std::fs::write(models.join("vvms/0.vvm"), [])?;
        std::fs::write(models.join("vvms/readme.txt"), [])?;
        assert_eq!(find_vvm_files(&models)?, vec![models.join("vvms/0.vvm"), models.join("vvms/1.vvm")]);
        Ok(())
    }

    #[test]
    fn wav_save_does_not_overwrite() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let first = save_wav_in(temp.path(), b"first")?;
        let second = save_wav_in(temp.path(), b"second")?;
        assert_ne!(first, second);
        assert_eq!(std::fs::read(first)?.as_slice(), b"first");
        assert_eq!(std::fs::read(second)?.as_slice(), b"second");
        Ok(())
    }

    #[test]
    #[ignore = "requires downloaded VOICEVOX runtime, dictionary and VVMs"]
    fn voicevox_smoke() -> anyhow::Result<()> {
        use rodio::Source;
        let engine = SynthEngine::load()?;
        let character = engine.characters.iter().find(|c| c.name == "ずんだもん")
            .context("ずんだもんのモデルがありません")?;
        let style = character.styles.iter().find(|s| s.name == "ノーマル")
            .context("ノーマルスタイルがありません")?;
        let text = "こんにちは、ずんだもんなのだ。";
        let temp = tempfile::tempdir()?;
        let mut lengths = Vec::new();
        for speed in [0.8, 1.2] {
            let wav = engine.synthesize(text, style.id, speed)?;
            assert!(wav.len() > 44 && &wav[..4] == b"RIFF" && &wav[8..12] == b"WAVE");
            let decoder = rodio::Decoder::new(std::io::Cursor::new(wav.clone()))?;
            assert!(decoder.sample_rate() > 0 && decoder.channels() > 0);
            let count = decoder.count();
            assert!(count > 0);
            lengths.push(count);
            let path = save_wav_in(temp.path(), &wav)?;
            assert_eq!(std::fs::read(path)?, wav);
            println!("speed={speed}, samples={count}");
        }
        assert!(lengths[0] > lengths[1], "速度 0.8 の方が長くなるはず");
        let wav = engine.synthesize(text, style.id, 1.0)?;
        // Use a stable path independent of the Windows Reactor test runner's exe path.
        let output = Path::new(env!("CARGO_MANIFEST_DIR")).join("smoke-output");
        std::fs::create_dir_all(&output)?;
        let path = save_wav_in(&output, &wav)?;
        std::fs::write(output.join("CREDITS.txt"), "VOICEVOX:ずんだもん\n")?;
        println!("smoke WAV: {}", path.display());
        Ok(())
    }
}
