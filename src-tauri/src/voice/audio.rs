//! Microphone capture via `cpal` with stateful mono 16 kHz resampling for TinyASR.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::SampleFormat;
use std::sync::mpsc::SyncSender;

pub const TARGET_SAMPLE_RATE: u32 = 16_000;
pub const CHUNK_SAMPLES: usize = 1_600; // 100 ms @ 16 kHz

pub struct CaptureHandle {
    _stream: cpal::Stream,
    pub device_name: String,
    pub sample_rate: u32,
}

// `cpal::Stream` is kept alive inside the PTT session thread that created it.
unsafe impl Send for CaptureHandle {}

pub fn list_input_devices() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devices) = host.input_devices() else {
        return Vec::new();
    };
    devices.filter_map(|d| d.name().ok()).collect()
}

/// Stateful linear resampler converting interleaved multi-channel PCM at `in_rate`
/// to mono `f32` samples at `out_rate`.
pub struct MonoResampler {
    in_rate: u32,
    out_rate: u32,
    channels: usize,
    phase: f64,
    prev_sample: Option<f32>,
    chunk_buf: Vec<f32>,
}

impl MonoResampler {
    pub fn new(in_rate: u32, out_rate: u32, channels: usize) -> Self {
        Self {
            in_rate: in_rate.max(1),
            out_rate: out_rate.max(1),
            channels: channels.max(1),
            phase: 0.0,
            prev_sample: None,
            chunk_buf: Vec::with_capacity(CHUNK_SAMPLES * 2),
        }
    }

    pub fn push_mono(&mut self, mono: &[f32], out_chunks: &mut Vec<Vec<f32>>) {
        if mono.is_empty() {
            return;
        }
        if self.in_rate == self.out_rate {
            self.chunk_buf.extend_from_slice(mono);
        } else {
            let step = self.in_rate as f64 / self.out_rate as f64;
            let mut pos = self.phase;
            let len = mono.len();
            while pos < len as f64 {
                let idx = pos.floor() as usize;
                let frac = (pos - idx as f64) as f32;
                let s0 = if idx == 0 {
                    self.prev_sample.unwrap_or(mono[0])
                } else {
                    mono[idx - 1]
                };
                let s1 = mono[idx];
                self.chunk_buf.push((s0 + (s1 - s0) * frac).clamp(-1.0, 1.0));
                pos += step;
            }
            self.phase = pos - len as f64;
            self.prev_sample = mono.last().copied();
        }

        while self.chunk_buf.len() >= CHUNK_SAMPLES {
            let chunk: Vec<f32> = self.chunk_buf.drain(..CHUNK_SAMPLES).collect();
            out_chunks.push(chunk);
        }
    }

    pub fn push_interleaved(&mut self, interleaved: &[f32], out_chunks: &mut Vec<Vec<f32>>) {
        if interleaved.is_empty() {
            return;
        }
        if self.channels == 1 {
            self.push_mono(interleaved, out_chunks);
            return;
        }
        let inv = 1.0 / self.channels as f32;
        let mut mono = Vec::with_capacity(interleaved.len() / self.channels);
        for frame in interleaved.chunks_exact(self.channels) {
            let sum: f32 = frame.iter().copied().sum();
            mono.push((sum * inv).clamp(-1.0, 1.0));
        }
        self.push_mono(&mono, out_chunks);
    }

    pub fn flush(&mut self) -> Option<Vec<f32>> {
        if self.chunk_buf.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.chunk_buf))
        }
    }
}

pub fn start_capture(
    device_name: Option<&str>,
    tx: SyncSender<Vec<f32>>,
) -> Result<CaptureHandle, String> {
    let host = cpal::default_host();
    let device = if let Some(wanted) = device_name.map(str::trim).filter(|s| !s.is_empty()) {
        host.input_devices()
            .map_err(|e| format!("Failed to enumerate microphones: {e}"))?
            .find(|d| d.name().ok().as_deref() == Some(wanted))
            .ok_or_else(|| format!("Microphone '{wanted}' not found"))?
    } else {
        host.default_input_device()
            .ok_or_else(|| "No default microphone device found".to_string())?
    };

    let dev_name = device.name().unwrap_or_else(|_| "Default Microphone".to_string());
    let supported = device
        .default_input_config()
        .map_err(|e| format!("Failed to read microphone config: {e}"))?;

    let sample_rate = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let sample_format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();

    let err_fn = |err| {
        tracing::warn!("Voice audio input stream error: {}", err);
    };

    let stream = match sample_format {
        SampleFormat::F32 => {
            let mut resampler = MonoResampler::new(sample_rate, TARGET_SAMPLE_RATE, channels);
            device.build_input_stream(
                &config,
                move |data: &[f32], _| {
                    let mut chunks = Vec::new();
                    resampler.push_interleaved(data, &mut chunks);
                    for c in chunks {
                        let _ = tx.try_send(c);
                    }
                },
                err_fn,
                None,
            )
        }
        SampleFormat::I16 => {
            let mut resampler = MonoResampler::new(sample_rate, TARGET_SAMPLE_RATE, channels);
            device.build_input_stream(
                &config,
                move |data: &[i16], _| {
                    let f32_buf: Vec<f32> = data.iter().map(|&s| s as f32 / 32768.0).collect();
                    let mut chunks = Vec::new();
                    resampler.push_interleaved(&f32_buf, &mut chunks);
                    for c in chunks {
                        let _ = tx.try_send(c);
                    }
                },
                err_fn,
                None,
            )
        }
        SampleFormat::U16 => {
            let mut resampler = MonoResampler::new(sample_rate, TARGET_SAMPLE_RATE, channels);
            device.build_input_stream(
                &config,
                move |data: &[u16], _| {
                    let f32_buf: Vec<f32> = data
                        .iter()
                        .map(|&s| (s as f32 - 32768.0) / 32768.0)
                        .collect();
                    let mut chunks = Vec::new();
                    resampler.push_interleaved(&f32_buf, &mut chunks);
                    for c in chunks {
                        let _ = tx.try_send(c);
                    }
                },
                err_fn,
                None,
            )
        }
        other => {
            return Err(format!("Unsupported microphone sample format: {other:?}"));
        }
    }
    .map_err(|e| format!("Failed to open microphone stream: {e}"))?;

    stream
        .play()
        .map_err(|e| format!("Failed to start microphone stream: {e}"))?;

    Ok(CaptureHandle {
        _stream: stream,
        device_name: dev_name,
        sample_rate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_48khz_stereo_to_16khz_mono() {
        let mut resampler = MonoResampler::new(48_000, 16_000, 2);
        // 0.2s of 48 kHz stereo = 9600 frames = 19200 interleaved samples
        let input = vec![0.5f32; 9_600 * 2];
        let mut chunks = Vec::new();
        resampler.push_interleaved(&input, &mut chunks);
        let total_samples: usize = chunks.iter().map(|c| c.len()).sum();
        assert_eq!(total_samples, 3_200);
        assert!((chunks[0][100] - 0.5).abs() < 1e-4);
    }
}
