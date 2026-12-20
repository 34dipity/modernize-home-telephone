const CALLER_TONE_PERIOD: usize = 16;
const CALLER_AUDIBLE_SAMPLES: usize = 16000;
const BROWSER_TONE_PERIOD: usize = 20;
const FIXTURE_SAMPLES: usize = 32000;
const HOLD_AUDIBLE_SAMPLES: usize = 1600;
const SAMPLE_RATE: u32 = 8000;
const SAMPLE_BITS: u16 = 16;
const TONE_AMPLITUDE: i16 = 8316;

use std::path::Path;
pub mod admin_http;
pub mod assurance;
pub mod asterisk;
pub mod bundle;
pub mod check;
pub mod console;
pub mod container;
pub mod diagnosis;
pub mod fault_catalog;
pub mod gateway_data;
pub mod manager;
pub mod operations;
pub mod package;
pub mod plugins;
pub mod provisioning;
pub mod rusterisk;
pub mod sip_fixture;
pub mod update_flow;

enum Tone {
    High,
    Low,
    Silent,
}
fn tone(index: usize, period: usize, audible: usize) -> Tone {
    if index >= audible {
        Tone::Silent
    } else if index % period < period / 2 {
        Tone::High
    } else {
        Tone::Low
    }
}

/// The audio of a simulated caller in G.711 μ-law, which encodes the tone without rounding.
pub fn caller_tone() -> impl Iterator<Item = u8> {
    (0..FIXTURE_SAMPLES).map(|index| {
        match tone(index, CALLER_TONE_PERIOD, CALLER_AUDIBLE_SAMPLES) {
            Tone::High => 0x9f,
            Tone::Low => 0x1f,
            Tone::Silent => 0xff,
        }
    })
}

pub fn write_assets(directory: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(directory)?;
    for (name, period, audible) in [
        ("caller", CALLER_TONE_PERIOD, CALLER_AUDIBLE_SAMPLES),
        ("browser", BROWSER_TONE_PERIOD, FIXTURE_SAMPLES),
        ("hold", CALLER_TONE_PERIOD, HOLD_AUDIBLE_SAMPLES),
    ] {
        let specification = hound::WavSpec {
            channels: 1,
            sample_rate: SAMPLE_RATE,
            bits_per_sample: SAMPLE_BITS,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer =
            hound::WavWriter::create(directory.join(format!("{name}.wav")), specification)?;
        for index in 0..FIXTURE_SAMPLES {
            writer.write_sample(match tone(index, period, audible) {
                Tone::High => TONE_AMPLITUDE,
                Tone::Low => -TONE_AMPLITUDE,
                Tone::Silent => 0,
            })?;
        }
        writer.finalize()?;
    }
    Ok(())
}
