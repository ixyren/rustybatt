use rb_core::SoundPack;
use std::f32::consts::PI;
use std::sync::{Arc, Mutex, OnceLock};

pub const SAMPLE_RATE: u32 = 48_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundCue {
    LowBattery,
    CriticalBattery,
    ChargeComplete,
    DeviceWake,
}

#[derive(Clone, Copy)]
enum Wave {
    Sine,
    Triangle,
    SoftSaw,
    SoftSquare,
}

#[derive(Clone, Copy)]
struct ToneSpec {
    start_s: f32,
    dur_s: f32,
    freq_start: f32,
    freq_end: f32,
    wave: Wave,
    gain: f32,
    harmonic2: f32,
    pan: f32, // -1.0 left .. +1.0 right
}

impl ToneSpec {
    const fn note(start_s: f32, dur_s: f32, freq: f32, wave: Wave, gain: f32, harmonic2: f32, pan: f32) -> Self {
        Self {
            start_s,
            dur_s,
            freq_start: freq,
            freq_end: freq,
            wave,
            gain,
            harmonic2,
            pan,
        }
    }

    const fn sweep(
        start_s: f32,
        dur_s: f32,
        freq_start: f32,
        freq_end: f32,
        wave: Wave,
        gain: f32,
        pan: f32,
    ) -> Self {
        Self {
            start_s,
            dur_s,
            freq_start,
            freq_end,
            wave,
            gain,
            harmonic2: 0.0,
            pan,
        }
    }
}

fn eval_wave(wave: Wave, phase: f32) -> f32 {
    let p = phase.rem_euclid(1.0);
    match wave {
        Wave::Sine => (p * 2.0 * PI).sin(),
        Wave::Triangle => 1.0 - 4.0 * (p - 0.5).abs(),
        Wave::SoftSaw => {
            // Band-limited-ish gentle saw (3 harmonics) for warm sci-fi sweeps without harsh aliasing
            let w = p * 2.0 * PI;
            (w.sin() * 0.65) - ((w * 2.0).sin() * 0.25) + ((w * 3.0).sin() * 0.12)
        }
        Wave::SoftSquare => {
            // Warm chiptune square (fundamental + 3rd + 5th odd harmonics)
            let w = p * 2.0 * PI;
            (w.sin() * 0.72) + ((w * 3.0).sin() * 0.24) + ((w * 5.0).sin() * 0.10)
        }
    }
}

fn cue_tones(pack: SoundPack, cue: SoundCue) -> Vec<ToneSpec> {
    match (pack, cue) {
        (SoundPack::Mute, _) => vec![],

        // 1) Sage Organic — warm crystal marimba & soft harmonics matching RustyFiles Sage Dark
        (SoundPack::SageOrganic, SoundCue::LowBattery) => vec![
            ToneSpec::note(0.00, 0.30, 659.25, Wave::Sine, 0.36, 0.28, -0.18), // E5
            ToneSpec::note(0.15, 0.42, 493.88, Wave::Sine, 0.34, 0.22, 0.18),  // B4
        ],
        (SoundPack::SageOrganic, SoundCue::CriticalBattery) => vec![
            ToneSpec::note(0.00, 0.16, 698.46, Wave::Sine, 0.38, 0.32, -0.22), // F5
            ToneSpec::note(0.17, 0.16, 698.46, Wave::Sine, 0.38, 0.32, 0.22),  // F5
            ToneSpec::note(0.34, 0.38, 554.37, Wave::Sine, 0.35, 0.25, 0.00),  // C#5
        ],
        (SoundPack::SageOrganic, SoundCue::ChargeComplete) => vec![
            ToneSpec::note(0.000, 0.44, 523.25, Wave::Sine, 0.28, 0.22, -0.30), // C5
            ToneSpec::note(0.085, 0.44, 659.25, Wave::Sine, 0.28, 0.24, -0.10), // E5
            ToneSpec::note(0.170, 0.46, 783.99, Wave::Sine, 0.27, 0.22, 0.10),  // G5
            ToneSpec::note(0.255, 0.56, 1174.66, Wave::Sine, 0.25, 0.18, 0.30), // D6
        ],
        (SoundPack::SageOrganic, SoundCue::DeviceWake) => vec![
            ToneSpec::sweep(0.0, 0.11, 392.0, 587.33, Wave::Sine, 0.24, 0.0),
        ],

        // 2) Cyber Neon — clean futuristic HUD sweeps & harmonic lock-in chords
        (SoundPack::CyberNeon, SoundCue::LowBattery) => vec![
            ToneSpec::sweep(0.00, 0.24, 880.0, 380.0, Wave::SoftSaw, 0.24, -0.2),
            ToneSpec::note(0.18, 0.20, 520.0, Wave::Triangle, 0.30, 0.15, 0.2),
        ],
        (SoundPack::CyberNeon, SoundCue::CriticalBattery) => vec![
            ToneSpec::note(0.00, 0.09, 880.0, Wave::SoftSaw, 0.26, 0.10, -0.25),
            ToneSpec::note(0.12, 0.09, 880.0, Wave::SoftSaw, 0.26, 0.10, 0.25),
            ToneSpec::note(0.24, 0.18, 659.25, Wave::SoftSaw, 0.28, 0.12, 0.0),
        ],
        (SoundPack::CyberNeon, SoundCue::ChargeComplete) => vec![
            ToneSpec::note(0.00, 0.48, 587.33, Wave::Triangle, 0.26, 0.20, -0.25), // D5
            ToneSpec::note(0.07, 0.48, 880.00, Wave::Sine, 0.24, 0.00, 0.0),      // A5
            ToneSpec::note(0.14, 0.54, 1479.98, Wave::Sine, 0.18, 0.00, 0.25),    // F#6
        ],
        (SoundPack::CyberNeon, SoundCue::DeviceWake) => vec![
            ToneSpec::sweep(0.0, 0.11, 620.0, 1040.0, Wave::Triangle, 0.24, 0.0),
        ],

        // 3) Retro 16-Bit — nostalgic gaming chiptune with personality
        (SoundPack::Retro16Bit, SoundCue::LowBattery) => vec![
            ToneSpec::note(0.00, 0.10, 392.00, Wave::SoftSquare, 0.20, 0.0, -0.15), // G4
            ToneSpec::note(0.11, 0.10, 311.13, Wave::SoftSquare, 0.20, 0.0, 0.00),  // Eb4
            ToneSpec::note(0.22, 0.16, 261.63, Wave::SoftSquare, 0.22, 0.0, 0.15),  // C4
        ],
        (SoundPack::Retro16Bit, SoundCue::CriticalBattery) => vec![
            ToneSpec::note(0.000, 0.07, 523.25, Wave::SoftSquare, 0.20, 0.0, -0.2),
            ToneSpec::note(0.085, 0.07, 392.00, Wave::SoftSquare, 0.20, 0.0, 0.2),
            ToneSpec::note(0.170, 0.07, 523.25, Wave::SoftSquare, 0.20, 0.0, -0.2),
            ToneSpec::note(0.255, 0.11, 392.00, Wave::SoftSquare, 0.22, 0.0, 0.2),
        ],
        (SoundPack::Retro16Bit, SoundCue::ChargeComplete) => vec![
            ToneSpec::note(0.000, 0.08, 523.25, Wave::SoftSquare, 0.18, 0.0, -0.25), // C5
            ToneSpec::note(0.075, 0.08, 659.25, Wave::SoftSquare, 0.18, 0.0, -0.08), // E5
            ToneSpec::note(0.150, 0.08, 783.99, Wave::SoftSquare, 0.18, 0.0, 0.08),  // G5
            ToneSpec::note(0.225, 0.30, 1046.50, Wave::SoftSquare, 0.20, 0.0, 0.25), // C6
        ],
        (SoundPack::Retro16Bit, SoundCue::DeviceWake) => vec![
            ToneSpec::sweep(0.0, 0.09, 440.0, 880.0, Wave::SoftSquare, 0.17, 0.0),
        ],
    }
}

/// Synthesizes a 48 kHz 16-bit stereo RIFF WAV buffer in memory.
pub fn synthesize_wav(pack: SoundPack, cue: SoundCue, volume_pct: u8) -> Option<Vec<u8>> {
    if pack == SoundPack::Mute || volume_pct == 0 {
        return None;
    }
    let tones = cue_tones(pack, cue);
    if tones.is_empty() {
        return None;
    }

    let max_end = tones
        .iter()
        .map(|t| t.start_s + t.dur_s + 0.04)
        .fold(0.0f32, f32::max);
    let num_frames = (max_end * SAMPLE_RATE as f32).ceil() as usize;
    let mut left = vec![0.0f32; num_frames];
    let mut right = vec![0.0f32; num_frames];
    let master = (volume_pct.min(100) as f32) / 100.0;

    for t in tones {
        let start_idx = (t.start_s * SAMPLE_RATE as f32) as usize;
        let len = (t.dur_s * SAMPLE_RATE as f32) as usize;
        if len == 0 || start_idx >= num_frames {
            continue;
        }
        let end_idx = (start_idx + len).min(num_frames);
        let attack_s = 0.010f32;
        let pan_l = ((1.0 - t.pan) * 0.5).sqrt();
        let pan_r = ((1.0 + t.pan) * 0.5).sqrt();
        let mut phase = 0.0f32;
        let mut phase2 = 0.0f32;

        for (offset, i) in (start_idx..end_idx).enumerate() {
            let local_t = offset as f32 / SAMPLE_RATE as f32;
            let u = (local_t / t.dur_s).clamp(0.0, 1.0);
            let freq = if (t.freq_end - t.freq_start).abs() < 0.01 {
                t.freq_start
            } else {
                t.freq_start * (t.freq_end / t.freq_start).powf(u)
            };
            phase += freq / SAMPLE_RATE as f32;
            phase2 += (freq * 2.0) / SAMPLE_RATE as f32;

            let env_attack = (local_t / attack_s).min(1.0);
            let env_decay = (-4.2 * u).exp();
            let env_tail = ((1.0 - u) / 0.06).clamp(0.0, 1.0);
            let env = env_attack * env_decay * env_tail;

            let mut s = eval_wave(t.wave, phase);
            if t.harmonic2 > 0.0 {
                s += eval_wave(Wave::Triangle, phase2) * t.harmonic2 * (1.0 - u * 0.55);
            }
            let sample = s * t.gain * env * master;
            left[i] += sample * pan_l;
            right[i] += sample * pan_r;
        }
    }

    // Soft tanh limiter + encode 16-bit stereo RIFF WAV
    let data_bytes = num_frames * 4;
    let mut wav = Vec::with_capacity(44 + data_bytes);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36u32 + data_bytes as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&2u16.to_le_bytes()); // stereo
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 4).to_le_bytes()); // byte rate
    wav.extend_from_slice(&4u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data_bytes as u32).to_le_bytes());

    for i in 0..num_frames {
        let l = (left[i].tanh() * 32000.0).clamp(-32767.0, 32767.0) as i16;
        let r = (right[i].tanh() * 32000.0).clamp(-32767.0, 32767.0) as i16;
        wav.extend_from_slice(&l.to_le_bytes());
        wav.extend_from_slice(&r.to_le_bytes());
    }

    Some(wav)
}

static ACTIVE_BUFFER: OnceLock<Mutex<Option<Arc<Vec<u8>>>>> = OnceLock::new();

/// Asynchronously plays a synthesized alert cue using Win32 `PlaySoundW` from memory.
pub fn play_cue(pack: SoundPack, cue: SoundCue, volume_pct: u8) {
    let Some(bytes) = synthesize_wav(pack, cue, volume_pct) else {
        return;
    };
    let arc = Arc::new(bytes);
    let slot = ACTIVE_BUFFER.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(arc.clone());
    }
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        unsafe {
            let ptr = arc.as_ptr() as *const u16;
            let _ = PlaySoundW(PCWSTR(ptr), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthesizes_valid_wav_for_all_packs() {
        for pack in [SoundPack::SageOrganic, SoundPack::CyberNeon, SoundPack::Retro16Bit] {
            for cue in [
                SoundCue::LowBattery,
                SoundCue::CriticalBattery,
                SoundCue::ChargeComplete,
                SoundCue::DeviceWake,
            ] {
                let wav = synthesize_wav(pack, cue, 80).expect("must synthesize");
                assert!(wav.len() > 4400);
                assert_eq!(&wav[0..4], b"RIFF");
                assert_eq!(&wav[8..12], b"WAVE");
                assert_eq!(&wav[36..40], b"data");
                let has_signal = wav[44..].chunks_exact(2).any(|c| {
                    let s = i16::from_le_bytes([c[0], c[1]]);
                    s.abs() > 100
                });
                assert!(has_signal, "expected non-silent signal for {pack:?}/{cue:?}");
            }
        }
        assert!(synthesize_wav(SoundPack::Mute, SoundCue::LowBattery, 80).is_none());
        assert!(synthesize_wav(SoundPack::SageOrganic, SoundCue::LowBattery, 0).is_none());
    }
}
