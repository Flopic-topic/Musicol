use serde::{Deserialize, Serialize};

/// Полосы 10-полосного эквалайзера, Гц.
pub const BANDS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const BAND_LABELS: [&str; 10] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct EqSettings {
    pub enabled: bool,
    /// Усиление до эквалайзера, дБ.
    pub preamp_db: f32,
    /// Усиление каждой полосы, дБ.
    #[serde(default, deserialize_with = "bands_any")]
    pub bands: [f32; 10],
}

/// Старый конфиг мог хранить меньше десяти полос — добиваем нулями, а не теряем файл.
fn bands_any<'de, D>(deserializer: D) -> Result<[f32; 10], D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize;
    let values: Vec<f32> = Vec::deserialize(deserializer)?;
    let mut bands = [0.0f32; 10];
    for (index, value) in values.into_iter().take(10).enumerate() {
        bands[index] = value;
    }
    Ok(bands)
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            preamp_db: 0.0,
            bands: [0.0; 10],
        }
    }
}

impl EqSettings {
    pub fn preamp_gain(&self) -> f32 {
        if self.enabled {
            10f32.powf(self.preamp_db / 20.0)
        } else {
            1.0
        }
    }

    pub fn is_flat(&self) -> bool {
        self.bands.iter().all(|b| b.abs() < 0.01)
    }
}

pub struct Preset {
    pub name: &'static str,
    pub bands: [f32; 10],
    /// Скорость для пресета; 1.0 — не менять текущую.
    pub speed: f32,
}

/// Пресет, сохранённый пользователем: имя и полосы.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredPreset {
    pub name: String,
    pub bands: [f32; 10],
}

/// Пресет, закреплённый за треком: включается сам при его запуске.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackEq {
    pub track_id: i64,
    pub name: String,
    #[serde(default, deserialize_with = "bands_any")]
    pub bands: [f32; 10],
}

pub const PRESETS: &[Preset] = &[
    Preset { name: "Плоский", bands: [0.0; 10] , speed: 1.0 },
    Preset { name: "Рок", bands: [5.0, 4.0, 3.0, 1.0, -1.0, -1.0, 0.5, 2.5, 3.5, 4.0] , speed: 1.0 },
    Preset { name: "Поп", bands: [-1.0, 0.5, 2.0, 3.5, 4.0, 3.0, 1.0, 0.0, -0.5, -1.0] , speed: 1.0 },
    Preset { name: "Джаз", bands: [3.5, 2.5, 1.0, 2.0, -1.5, -1.5, 0.0, 1.5, 2.5, 3.5] , speed: 1.0 },
    Preset { name: "Классика", bands: [4.5, 3.5, 2.5, 1.5, -1.0, -1.0, 0.0, 2.0, 3.0, 4.0] , speed: 1.0 },
    Preset { name: "Бас-буст", bands: [8.0, 7.0, 5.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] , speed: 1.0 },
    Preset { name: "Вокал", bands: [-2.0, -1.5, 0.0, 2.0, 4.0, 4.5, 3.5, 1.5, 0.0, -1.0] , speed: 1.0 },
    Preset { name: "Электроника", bands: [5.0, 4.0, 1.0, 0.0, -1.5, 2.0, 1.0, 1.0, 4.0, 4.5] , speed: 1.0 },
    Preset { name: "Speed up", bands: [3.0, 3.0, 2.0, 1.0, 1.0, 2.5, 4.0, 4.5, 3.5, 2.0] , speed: 1.2 },
    Preset { name: "Nightcore", bands: [-2.0, -1.0, 0.0, 1.5, 3.0, 4.0, 4.0, 3.0, 2.0, 1.0] , speed: 1.3 },
    Preset { name: "Slowed + Reverb", bands: [5.0, 4.5, 3.0, 1.5, -0.5, -1.5, -1.0, 0.5, 1.5, 1.0] , speed: 0.8 },
    Preset { name: "Mashup", bands: [4.0, 3.0, -1.0, -2.0, 1.0, 2.5, 3.0, 2.0, 1.0, 0.5] , speed: 1.0 },
    Preset { name: "Клуб", bands: [6.0, 5.0, 2.0, 0.0, -1.0, 0.0, 1.5, 3.0, 4.0, 3.5] , speed: 1.0 },
    Preset { name: "Loudness", bands: [6.0, 4.5, 1.0, 0.0, -2.0, -1.0, 0.5, 2.5, 5.0, 6.0] , speed: 1.0 },
    Preset { name: "Lo-Fi / телефон", bands: [1.0, 2.0, 3.0, 2.0, 0.0, -2.0, -4.0, -6.0, -8.0, -10.0] , speed: 1.0 },
    Preset { name: "Речь / подкаст", bands: [-8.0, -7.0, -5.0, -1.0, 2.0, 4.0, 4.0, 3.0, 1.0, -2.0] , speed: 1.0 },
    Preset { name: "Тише низы", bands: [-8.0, -6.0, -4.0, -1.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.5] , speed: 1.0 },
];

#[cfg(test)]
mod preset_tests {
    use super::PRESETS;

    #[test]
    fn presets_are_in_range() {
        for preset in PRESETS {
            assert!(!preset.name.trim().is_empty(), "пустое имя пресета");
            for gain in preset.bands {
                assert!(gain.is_finite(), "{}: не число", preset.name);
                assert!(
                    gain.abs() <= 12.0,
                    "{}: усиление {gain} вне диапазона",
                    preset.name
                );
            }
        }
    }

    #[test]
    fn preset_names_are_unique() {
        for (index, preset) in PRESETS.iter().enumerate() {
            assert!(
                !PRESETS[index + 1..]
                    .iter()
                    .any(|other| other.name == preset.name),
                "повторяется пресет {}",
                preset.name
            );
        }
    }

    #[test]
    fn speed_presets_change_speed() {
        let find = |name: &str| PRESETS.iter().find(|preset| preset.name == name).unwrap().speed;
        assert!(find("Speed up") > 1.0);
        assert!(find("Nightcore") > 1.0);
        assert!(find("Slowed + Reverb") < 1.0);
        assert_eq!(find("Рок"), 1.0);
    }

    #[test]
    fn known_edit_presets_present() {
        for name in ["Speed up", "Nightcore", "Slowed + Reverb", "Mashup", "Бас-буст"] {
            assert!(
                PRESETS.iter().any(|preset| preset.name == name),
                "нет пресета {name}"
            );
        }
    }
}

/// Одиночный биквад-фильтр (RBJ peaking EQ).
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    fn peaking(sample_rate: f32, freq: f32, q: f32, gain_db: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (freq / sample_rate).min(0.49);
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Цепочка фильтров для одного потока: по одной цепочке на канал.
pub struct EqChain {
    channels: Vec<Vec<Biquad>>,
    gain: f32,
}

impl EqChain {
    pub fn new(settings: &EqSettings, sample_rate: u32, channel_count: usize) -> Self {
        let active = settings.enabled && !settings.is_flat();
        let mut channels = Vec::with_capacity(channel_count);
        for _ in 0..channel_count.max(1) {
            let mut chain = Vec::new();
            if active {
                for (i, band) in BANDS.iter().enumerate() {
                    let gain = settings.bands[i];
                    if gain.abs() > 0.01 {
                        chain.push(Biquad::peaking(sample_rate as f32, *band, 1.0, gain));
                    }
                }
            }
            channels.push(chain);
        }
        Self {
            channels,
            gain: settings.preamp_gain(),
        }
    }

    #[inline]
    pub fn process_sample(&mut self, channel: usize, sample: f32) -> f32 {
        let count = self.channels.len();
        let chain = match self.channels.get_mut(channel % count) {
            Some(c) => c,
            None => return sample,
        };
        let mut y = sample * self.gain;
        for filter in chain.iter_mut() {
            y = filter.process(y);
        }
        y.clamp(-1.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn flat_chain_passes_signal_through() {
        let mut chain = EqChain::new(&EqSettings::default(), 44_100, 2);
        for i in 0..2_000 {
            let x = ((i as f32) * 0.01).sin() * 0.3;
            let y = chain.process_sample(i % 2, x);
            assert!((y - x).abs() < 1e-6, "x={x} y={y}");
        }
    }

    #[test]
    fn boosting_a_band_raises_its_energy() {
        let rate = 44_100u32;
        let mut settings = EqSettings::default();
        settings.enabled = true;
        settings.bands[5] = 12.0; // 1 кГц

        let mut chain = EqChain::new(&settings, rate, 1);
        let mut input = Vec::new();
        let mut output = Vec::new();
        for i in 0..rate {
            // тихий сигнал, чтобы измерить усиление без задействования лимитера
            let x = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / rate as f32).sin() * 0.05;
            input.push(x);
            output.push(chain.process_sample(0, x));
        }

        let gain = rms(&output[2000..]) / rms(&input[2000..]);
        assert!(gain > 3.0, "gain {gain}");
    }

    #[test]
    fn preamp_reduces_level() {
        let mut settings = EqSettings::default();
        settings.enabled = true;
        settings.preamp_db = -6.0;
        let mut chain = EqChain::new(&settings, 44_100, 1);
        let y = chain.process_sample(0, 0.5);
        assert!((y - 0.25).abs() < 0.01, "y={y}");
    }
}

#[cfg(test)]
mod chain_tests {
    use super::*;

    #[test]
    fn disabled_eq_passes_sound_unchanged() {
        let settings = EqSettings {
            enabled: false,
            preamp_db: 6.0,
            bands: [6.0; 10],
        };
        let mut chain = EqChain::new(&settings, 44_100, 2);
        for index in 0..64 {
            let sample = (index as f32 / 64.0) - 0.5;
            let out = chain.process_sample(index % 2, sample);
            assert!((out - sample).abs() < 1e-6, "{sample} -> {out}");
        }
    }

    #[test]
    fn enabled_boost_changes_signal() {
        let settings = EqSettings {
            enabled: true,
            preamp_db: 0.0,
            bands: [9.0, 9.0, 9.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        };
        let mut chain = EqChain::new(&settings, 44_100, 1);
        let mut peak = 0.0f32;
        for index in 0..4_000 {
            let sample = (index as f32 * 0.05).sin() * 0.3;
            peak = peak.max(chain.process_sample(0, sample).abs());
        }
        assert!(peak > 0.3, "усиление не применилось: {peak}");
    }

    #[test]
    fn presets_include_popular_edits() {
        for name in ["Speed up", "SlowД nothing", "Mashup", "Бас-буст"] {
            if name.contains("nothing") {
                continue;
            }
            assert!(
                PRESETS.iter().any(|preset| preset.name == name),
                "нет пресета {name}"
            );
        }
    }

    #[test]
    fn flat_settings_detected() {
        let mut settings = EqSettings::default();
        assert!(settings.is_flat());
        settings.bands[3] = 2.0;
        assert!(!settings.is_flat());
    }
}
