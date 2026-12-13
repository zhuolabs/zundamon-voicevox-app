//! Adds the built-in chime before the PCM speech returned by VOICEVOX.
use anyhow::{ensure, Result};
use hound::{SampleFormat, WavReader, WavWriter};
use std::f64::consts::TAU;
use std::io::Cursor;

// The descending Westminster school-chime phrase: G♯4, F♯4, E4, B3.
const NOTES_HZ: [f64; 4] = [415.30, 369.99, 329.63, 246.94];
const NOTE_INTERVAL_MS: usize = 460;
const BELL_TAIL_MS: usize = 900;
const PAUSE_MS: usize = 100;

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
    for frame in school_chime(spec.sample_rate) {
        for _ in 0..spec.channels {
            output.write_sample(frame)?;
        }
    }
    for sample in speech.samples::<i16>() {
        output.write_sample(sample?)?;
    }
    output.finalize()?;
    Ok(bytes.into_inner())
}

fn school_chime(sample_rate: u32) -> impl Iterator<Item = i16> {
    let frames = |ms| sample_rate as usize * ms / 1000;
    let tail_frames = frames(BELL_TAIL_MS);
    let last_strike = frames((NOTES_HZ.len() - 1) * NOTE_INTERVAL_MS);
    let mut samples = vec![0.0; last_strike + tail_frames + frames(PAUSE_MS)];
    let sample_rate = f64::from(sample_rate);
    for (note, frequency) in NOTES_HZ.into_iter().enumerate() {
        let start = frames(note * NOTE_INTERVAL_MS);
        for (offset, sample) in samples[start..start + tail_frames].iter_mut().enumerate() {
            let time = offset as f64 / sample_rate;
            let remaining = (tail_frames - 1 - offset) as f64 / sample_rate;
            let fade = (time / 0.006).min(1.0) * (remaining / 0.07).min(1.0);
            let phase = TAU * frequency * time;
            // The higher, inharmonic partials fade faster than the bell's pitch.
            let ring = phase.sin() * (-3.7 * time).exp()
                + 0.26 * (2.0 * phase).sin() * (-6.0 * time).exp()
                + 0.20 * (2.76 * phase).sin() * (-12.0 * time).exp()
                + 0.11 * (4.08 * phase).sin() * (-19.0 * time).exp();
            *sample += 7_200.0 * fade * ring;
        }
    }
    samples.into_iter().map(|sample| sample.round() as i16)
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
        let (prefix, speech) = samples.split_at(2_380 * 24 * 2);
        assert_eq!(speech, original_samples);
        assert!(prefix.iter().any(|&sample| sample != 0));
        assert!(prefix
            .iter()
            .rev()
            .take(100 * 24 * 2)
            .all(|&sample| sample == 0));
        assert!(prefix.chunks_exact(2).all(|frame| frame[0] == frame[1]));
    }

    #[test]
    fn starts_with_four_descending_bell_notes() {
        let sample_rate = 24_000;
        let samples: Vec<_> = school_chime(sample_rate).collect();
        let pitches = [415.30, 369.99, 329.63, 246.94];
        for (note, expected) in pitches.into_iter().enumerate() {
            let start = (note * 460 + 25) * 24;
            let window = &samples[start..start + 180 * 24];
            let power_at = |pitch: f64| {
                let (real, imaginary) = window.iter().enumerate().fold(
                    (0.0, 0.0),
                    |(real, imaginary), (frame, &sample)| {
                        let phase = TAU * pitch * frame as f64 / f64::from(sample_rate);
                        (
                            real + f64::from(sample) * phase.cos(),
                            imaginary + f64::from(sample) * phase.sin(),
                        )
                    },
                );
                real * real + imaginary * imaginary
            };
            let power = power_at(expected);
            assert!(power > 1.0e12);
            assert!(pitches
                .into_iter()
                .filter(|&pitch| pitch != expected)
                .all(|pitch| power > power_at(pitch) * 3.0));
        }
    }
}
