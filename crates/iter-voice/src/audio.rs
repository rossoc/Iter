//! What the device gives (44.1 or 48 kHz, often stereo) made into what whisper wants: mono
//! 16 kHz `f32`.

/// whisper's sample rate.
pub const SAMPLE_RATE: u32 = 16_000;

/// `duration` in samples at [`SAMPLE_RATE`].
pub fn samples_in(duration: std::time::Duration) -> usize {
    duration.as_millis() as usize * SAMPLE_RATE as usize / 1000
}

/// `interleaved` frames of `channels` at `rate`, averaged to one channel and resampled linearly
/// to [`SAMPLE_RATE`]. Speech needs nothing finer than a linear interpolation.
pub fn to_mono_16k(interleaved: &[f32], channels: u16, rate: u32) -> Vec<f32> {
    let channels = usize::from(channels.max(1));
    let mono: Vec<f32> = if channels == 1 {
        interleaved.to_vec()
    } else {
        interleaved
            .chunks_exact(channels)
            .map(|frame| frame.iter().sum::<f32>() / channels as f32)
            .collect()
    };
    if rate == SAMPLE_RATE || mono.is_empty() {
        return mono;
    }
    let step = f64::from(rate) / f64::from(SAMPLE_RATE);
    let len = (mono.len() as f64 / step).round() as usize;
    let last = mono.len() - 1;
    (0..len)
        .map(|i| {
            let at = i as f64 * step;
            let i0 = (at.floor() as usize).min(last);
            let i1 = (i0 + 1).min(last);
            let frac = (at - i0 as f64) as f32;
            mono[i0] + (mono[i1] - mono[i0]) * frac
        })
        .collect()
}

/// A WAV file's samples as mono 16 kHz: PCM 16-bit or 32-bit float, any rate and channel count
/// (`say -o x.wav --data-format=LEI16@16000` makes one). The hidden `--wav` input of `iter
/// listen`, so the whole path is tried without a microphone.
pub fn read_wav(bytes: &[u8]) -> Result<Vec<f32>, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a WAV file (no RIFF/WAVE header)".into());
    }
    let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let u32_at =
        |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let mut format = None;
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32_at(at + 4) as usize;
        let body = at + 8;
        let end = (body + size).min(bytes.len());
        if id == b"fmt " && size >= 16 {
            let tag = u16_at(body);
            // WAVE_FORMAT_EXTENSIBLE carries the real tag in its sub-format
            let tag = if tag == 0xFFFE && size >= 26 {
                u16_at(body + 24)
            } else {
                tag
            };
            format = Some((tag, u16_at(body + 2), u32_at(body + 4), u16_at(body + 14)));
        } else if id == b"data" {
            let (tag, channels, rate, bits) = format.ok_or("a data chunk before the format")?;
            let data = &bytes[body..end];
            let samples: Vec<f32> = match (tag, bits) {
                (1, 16) => data
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
                    .collect(),
                (3, 32) => data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes(*b))
                    .collect(),
                _ => {
                    return Err(format!(
                        "WAV format {tag} with {bits} bits: only 16-bit PCM and 32-bit float"
                    ));
                }
            };
            return Ok(to_mono_16k(&samples, channels, rate));
        }
        // chunks are padded to an even size
        at = body + size + (size & 1);
    }
    Err("a WAV file with no data".into())
}
