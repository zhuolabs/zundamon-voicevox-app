//! Adds the built-in chime before the PCM speech returned by VOICEVOX.
use anyhow::{ensure, Result};
use hound::{SampleFormat, WavReader, WavWriter};
use std::f64::consts::TAU;
use std::io::Cursor;

/// Preserve the speech samples and the original WAV sample rate and channels.
pub fn prepend(speech: &[u8]) -> Result<Vec<u8>> {
    let mut speech = WavReader::new(Cursor::new(speech))?;
    let spec = speech.spec();
    ensure!(
        spec.sample_format == SampleFormat::Int && spec.bits_per_sample == 16,
        "チャイムの追加には16ビットPCM音声が必要です"
    );
    let mut bytes = Cursor::new(Vec::new());
    let mut output = WavWriter::new(&mut bytes, spec)?;
    let sample_rate = f64::from(spec.sample_rate);

    // Two soft ascending notes followed by a short pause before speech.
    for (frequency, duration_ms) in [(523.25, 155), (0.0, 20), (659.25, 190), (0.0, 90)] {
        let frames = spec.sample_rate as usize * duration_ms / 1000;
        for frame in 0..frames {
            let time = frame as f64 / sample_rate;
            let remaining = (frames - 1 - frame) as f64 / sample_rate;
            let envelope = (time / 0.008).min(1.0) * (remaining / 0.055).min(1.0);
            let phase = TAU * frequency * time;
            let sample = ((phase.sin() + 0.18 * (2.0 * phase).sin()) * envelope * 5_500.0) as i16;
            for _ in 0..spec.channels {
                output.write_sample(sample)?;
            }
        }
    }
    for sample in speech.samples::<i16>() {
        output.write_sample(sample?)?;
    }
    output.finalize()?;
    Ok(bytes.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hound::WavSpec;

    #[test]
    fn chime_precedes_unmodified_speech_and_preserves_wav_format() {
        let spec = WavSpec {
            channels: 2,
            sample_rate: 24_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let original_samples = [37_i16, -55, i16::MAX, i16::MIN];
        let mut original = Cursor::new(Vec::new());
        let mut writer = WavWriter::new(&mut original, spec).unwrap();
        for sample in original_samples {
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
        let wav = prepend(original.get_ref()).unwrap();
        let mut reader = WavReader::new(Cursor::new(wav)).unwrap();
        assert_eq!(reader.spec(), spec);
        let samples: Vec<i16> = reader.samples().collect::<Result<_, _>>().unwrap();
        let (prefix, speech) = samples.split_at(455 * 24 * 2);
        assert_eq!(speech, original_samples);
        assert!(prefix.iter().any(|&sample| sample != 0));
        assert!(prefix
            .iter()
            .rev()
            .take(90 * 24 * 2)
            .all(|&sample| sample == 0));
        assert!(prefix.chunks_exact(2).all(|frame| frame[0] == frame[1]));
    }
}
