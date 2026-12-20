//! ReplayGain: измерение громкости файла, когда в тегах её нет.
//!
//! У скачанной музыки тегов ReplayGain обычно нет, а альбомы с разной громкостью
//! приходится подкручивать руками. Здесь считается то же, что пишут в теги:
//! усиление в децибелах до опорного уровня и пик.

use std::path::Path;

use crate::audio::open_decoder;

/// Опорный уровень ReplayGain: средняя громкость трека приводится к нему.
const REFERENCE_DBFS: f32 = -18.0;

/// Что получилось при измерении.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measured {
    /// Усиление в децибелах: прибавить к треку, чтобы выйти на опорный уровень.
    pub gain_db: f32,
    /// Пик сигнала по модулю: по нему ограничивается усиление, чтобы не было клиппинга.
    pub peak: f32,
}

impl Measured {
    /// Усиление с поправкой на пик: громкий трек не должен упираться в потолок.
    pub fn safe_gain_db(&self) -> f32 {
        if self.peak <= 0.0 {
            return self.gain_db;
        }
        let limit = -20.0 * self.peak.log10();
        self.gain_db.min(limit).max(-40.0)
    }
}

/// Считает усиление и пик по всему файлу. Ошибка — файл не открылся.
pub fn measure(path: &Path) -> Result<Measured, String> {
    let decoder = open_decoder(path).ok_or_else(|| format!("не открылся: {}", path.display()))?;
    let mut sum_squares = 0.0f64;
    let mut count = 0u64;
    let mut peak = 0.0f32;
    for sample in decoder {
        let value = sample as f32;
        sum_squares += (value as f64) * (value as f64);
        count += 1;
        let magnitude = value.abs();
        if magnitude > peak {
            peak = magnitude;
        }
    }
    if count == 0 {
        return Err("файл пустой".to_string());
    }
    let rms = (sum_squares / count as f64).sqrt() as f32;
    if rms <= 0.0 {
        return Ok(Measured {
            gain_db: 0.0,
            peak,
        });
    }
    let measured = Measured {
        gain_db: REFERENCE_DBFS - 20.0 * rms.log10(),
        peak,
    };
    Ok(measured)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Синус заданной амплитуды: RMS синуса = амплитуда / √2.
    fn write_wave(path: &Path, amplitude: f32, seconds: f32) {
        let rate = 44_100u32;
        let samples = (rate as f32 * seconds) as usize;
        let data_len = (samples * 2) as u32;
        let mut buffer = Vec::with_capacity(44 + data_len as usize);
        buffer.extend_from_slice(b"RIFF");
        buffer.extend_from_slice(&(36 + data_len).to_le_bytes());
        buffer.extend_from_slice(b"WAVEfmt ");
        buffer.extend_from_slice(&16u32.to_le_bytes());
        buffer.extend_from_slice(&1u16.to_le_bytes());
        buffer.extend_from_slice(&1u16.to_le_bytes());
        buffer.extend_from_slice(&rate.to_le_bytes());
        buffer.extend_from_slice(&(rate * 2).to_le_bytes());
        buffer.extend_from_slice(&2u16.to_le_bytes());
        buffer.extend_from_slice(&16u16.to_le_bytes());
        buffer.extend_from_slice(b"data");
        buffer.extend_from_slice(&data_len.to_le_bytes());
        for index in 0..samples {
            let time = index as f32 / rate as f32;
            let value = (time * 440.0 * std::f32::consts::TAU).sin() * amplitude;
            buffer.extend_from_slice(&((value * i16::MAX as f32) as i16).to_le_bytes());
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(path, buffer).expect("wav");
    }

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir()
            .join("musicol-gain-tests")
            .join(format!("{}-{name}.wav", std::process::id()))
    }

    #[test]
    fn quiet_track_gets_positive_gain() {
        let path = temp_path("quiet");
        write_wave(&path, 0.1, 1.0);
        let measured = measure(&path).expect("измерение");
        // RMS ≈ 0.0707 → −23 дБ, значит нужно примерно +5 дБ.
        assert!(
            (measured.gain_db - 5.0).abs() < 0.6,
            "gain {}",
            measured.gain_db
        );
        assert!((measured.peak - 0.1).abs() < 0.01, "peak {}", measured.peak);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn loud_track_gets_negative_gain() {
        let path = temp_path("loud");
        write_wave(&path, 0.9, 1.0);
        let measured = measure(&path).expect("измерение");
        assert!(measured.gain_db < -3.0, "gain {}", measured.gain_db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn peak_limits_the_gain() {
        let measured = Measured {
            gain_db: 12.0,
            peak: 1.0,
        };
        assert!(measured.safe_gain_db() <= 0.0, "клиппинг не допускается");
        let quiet = Measured {
            gain_db: 3.0,
            peak: 0.2,
        };
        assert!((quiet.safe_gain_db() - 3.0).abs() < 0.01);
    }

    #[test]
    fn broken_file_is_an_error() {
        let path = temp_path("broken");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&path, b"not audio").expect("файл");
        assert!(measure(&path).is_err());
        let _ = std::fs::remove_file(&path);
    }
}
