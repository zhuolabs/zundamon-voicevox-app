//! Adds the built-in chime before the PCM speech returned by VOICEVOX.
use anyhow::{ensure, Result};
use hound::{SampleFormat, WavReader, WavWriter};
use std::f64::consts::TAU;
use std::io::Cursor;

const BELL_TAIL_MS: usize = 1_450;
const PAUSE_MS: usize = 100;

struct Strike {
    onset_ms: usize,
    pitch_hz: f64,
    strength: f64,
    damping: f64,
}

// G♯4, F♯4, E4, B3. The first strike is short and the third is accented.
const STRIKES: [Strike; 4] = [
    Strike {
        onset_ms: 0,
        pitch_hz: 415.30,
        strength: 0.85,
        damping: 2.35,
    },
    Strike {
        onset_ms: 360,
        pitch_hz: 369.99,
        strength: 0.92,
        damping: 1.25,
    },
    Strike {
        onset_ms: 850,
        pitch_hz: 329.63,
        strength: 1.12,
        damping: 1.00,
    },
    Strike {
        onset_ms: 1_500,
        pitch_hz: 246.94,
        strength: 0.97,
        damping: 0.86,
    },
];

// Frequency ratio to the strike pitch, amplitude, and decay per second.
// The hum outlasts the brighter modes excited by the clapper.
const BELL_MODES: [(f64, f64, f64); 9] = [
    (0.50, 0.39, 1.85),  // Hum, an octave below the strike pitch
    (1.00, 0.60, 3.00),  // Prime
    (1.189, 0.28, 3.80), // Tierce, a minor third above the prime
    (1.498, 0.17, 4.40), // Quint
    (2.00, 0.50, 6.20),  // Nominal
    (2.67, 0.22, 8.50),
    (3.49, 0.36, 15.00),
    (4.18, 0.31, 23.00),
    (5.43, 0.21, 35.00),
];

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
    let last_strike = frames(STRIKES[STRIKES.len() - 1].onset_ms);
    let mut samples = vec![0.0; last_strike + tail_frames + frames(PAUSE_MS)];
    let sample_rate = f64::from(sample_rate);
    for strike in STRIKES {
        let start = frames(strike.onset_ms);
        for (offset, sample) in samples[start..start + tail_frames].iter_mut().enumerate() {
            let time = offset as f64 / sample_rate;
            let remaining = (tail_frames - 1 - offset) as f64 / sample_rate;
            let fade = (time / 0.002).min(1.0) * (remaining / 0.16).min(1.0);
            let phase = TAU * strike.pitch_hz * time;
            let decay_time = time * strike.damping;
            let ring: f64 = BELL_MODES
                .iter()
                .map(|&(ratio, amplitude, decay)| {
                    amplitude * (ratio * phase).sin() * (-decay * decay_time).exp()
                })
                .sum();
            *sample += 7_000.0 * strike.strength * fade * ring;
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
        let (prefix, speech) = samples.split_at(3_050 * 24 * 2);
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
        let onsets_ms = [0, 360, 850, 1_500];
        let mut strike_powers = Vec::new();
        for (onset, expected) in onsets_ms.into_iter().zip(pitches) {
            let start = (onset + 25) * 24;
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
            strike_powers.push(power);
            assert!(power > 1.0e12);
            assert!(power_at(expected * 0.5) > power * 0.2);
            assert!(pitches
                .into_iter()
                .filter(|&pitch| pitch != expected)
                .all(|pitch| power > power_at(pitch) * 3.0));
        }
        assert!(strike_powers[2] > strike_powers[0] * 1.5);
    }
}
