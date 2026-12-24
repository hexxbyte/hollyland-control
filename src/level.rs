//! Measures the microphone's input level (the official app shows a level meter).

use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Sample, SampleFormat, SizedSample, StreamConfig};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn listen<T>(
    device: &cpal::Device,
    config: StreamConfig,
    peak: Arc<Mutex<f32>>,
) -> Result<cpal::Stream>
where
    T: SizedSample,
    f32: cpal::FromSample<T>,
{
    Ok(device.build_input_stream(
        config,
        move |data: &[T], _: &_| {
            let mut peak = peak.lock().unwrap();
            for &sample in data {
                *peak = peak.max(f32::from_sample(sample).abs());
            }
        },
        |_| {},
        None,
    )?)
}

/// Records for two seconds and describes the loudest moment.
pub fn measure() -> Result<String> {
    let device = cpal::default_host()
        .input_devices()?
        .find(|d| {
            d.description()
                // The A1 capitalizes it differently from the M2.
                .is_ok_and(|x| x.name().to_lowercase().contains("wireless microphone"))
        })
        .context("Windows has no input device named Wireless microphone")?;
    let supported = device.default_input_config()?;
    let config = supported.config();
    let peak = Arc::new(Mutex::new(0.0f32));
    let stream = match supported.sample_format() {
        SampleFormat::F32 => listen::<f32>(&device, config, peak.clone())?,
        SampleFormat::I16 => listen::<i16>(&device, config, peak.clone())?,
        SampleFormat::I32 => listen::<i32>(&device, config, peak.clone())?,
        other => bail!("unsupported audio format {other:?}"),
    };
    stream.play()?;
    std::thread::sleep(Duration::from_secs(2));
    drop(stream);
    let peak = *peak.lock().unwrap();
    Ok(describe(peak))
}

fn describe(peak: f32) -> String {
    if peak <= 0.0 {
        return "Microphone level: silent. Check mute and Windows microphone permission.".into();
    }
    let db = 20.0 * peak.log10();
    let word = match db {
        d if d >= -1.0 => "clipping",
        d if d >= -12.0 => "loud",
        d if d >= -30.0 => "good",
        _ => "quiet",
    };
    format!("Microphone level: {word}, peak {db:.0} decibels.")
}

#[cfg(test)]
mod tests {
    #[test]
    fn describes_levels() {
        assert!(super::describe(0.0).contains("silent"));
        assert!(super::describe(1.0).contains("clipping"));
        assert!(super::describe(0.1).contains("good, peak -20"));
    }
}
