//! WASAPI exclusive: звук напрямую в устройство, мимо микшера Windows.
//!
//! В этом режиме доступно только воспроизведение: кроссфейд, наложение и мэшап
//! остаются в обычном режиме. Любая ошибка открытия — повод вернуться к общему
//! микшеру, а не молчать: приложение обязано играть.
//!
//! Всё общение с COM идёт в одном рабочем потоке: `AudioClient` нельзя передавать
//! между потоками, поэтому он создаётся и живёт только там.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use wasapi::{
    AudioRenderClient, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat,
};

/// Что получилось открыть: для журнала.
#[derive(Clone, Debug)]
pub struct Format {
    pub rate: u32,
    pub channels: u16,
    pub bits: u16,
    pub period_hns: i64,
}

impl Format {
    pub fn title(&self) -> String {
        format!(
            "exclusive {}/{}/{} бит, период {}",
            self.rate, self.channels, self.bits, self.period_hns
        )
    }
}

/// Источник сэмплов: обычный итератор в формате f32 (как у `TrackSource`).
pub type Source = Box<dyn Iterator<Item = f32> + Send>;

enum Command {
    Source(Source),
    Clear,
}

/// Открытое устройство в эксклюзивном режиме.
pub struct Exclusive {
    format: Format,
    volume: Arc<AtomicU32>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    frames: Arc<AtomicU64>,
    finished: Arc<AtomicBool>,
    commands: Sender<Command>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Exclusive {
    /// Открывает устройство в эксклюзивном режиме. Форматы пробуются от лучшего
    /// к простому: 48 кГц/32, 24, 16 бит, потом 44,1 кГц.
    pub fn open(device: Option<&str>) -> Result<Exclusive, String> {
        let volume = Arc::new(AtomicU32::new(1.0f32.to_bits()));
        let paused = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let frames = Arc::new(AtomicU64::new(0));
        let finished = Arc::new(AtomicBool::new(false));
        let (commands, command_rx) = channel();
        let (ready_tx, ready_rx) = channel();

        let thread = {
            let volume = volume.clone();
            let paused = paused.clone();
            let stop = stop.clone();
            let frames = frames.clone();
            let finished = finished.clone();
            let device = device.map(str::to_string);
            std::thread::Builder::new()
                .name("musicol-exclusive".into())
                .spawn(move || {
                    crate::paths::mark_background_thread();
                    worker(
                        device,
                        volume,
                        paused,
                        stop,
                        frames,
                        finished,
                        command_rx,
                        ready_tx,
                    );
                })
                .map_err(|error| error.to_string())?
        };

        match ready_rx.recv_timeout(std::time::Duration::from_secs(8)) {
            Ok(Ok(format)) => Ok(Exclusive {
                format,
                volume,
                paused,
                stop,
                frames,
                finished,
                commands,
                thread: Some(thread),
            }),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                let _ = thread.join();
                Err("exclusive: устройство не ответило за 8 секунд".to_string())
            }
        }
    }

    pub fn format(&self) -> &Format {
        &self.format
    }

    pub fn set_source(&mut self, source: Source) {
        self.paused.store(false, Ordering::Relaxed);
        self.finished.store(false, Ordering::Relaxed);
        let _ = self.commands.send(Command::Source(source));
    }

    pub fn clear_source(&mut self) {
        let _ = self.commands.send(Command::Clear);
    }

    pub fn set_volume(&self, volume: f32) {
        self.volume
            .store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Relaxed)
    }

    /// Сколько кадров отдано в устройство с начала куска.
    pub fn frames(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }
}

impl Drop for Exclusive {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn worker(
    device_name: Option<String>,
    volume: Arc<AtomicU32>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    frames: Arc<AtomicU64>,
    finished: Arc<AtomicBool>,
    commands: Receiver<Command>,
    ready: Sender<Result<Format, String>>,
) {
    let _ = wasapi::initialize_mta();
    let opened = open_device(device_name.as_deref());
    let (render, event, format, buffer_frames) = match opened {
        Ok(parts) => parts,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let _ = ready.send(Ok(format.clone()));

    let bytes_per_sample = (format.bits as usize).div_ceil(8);
    let block = bytes_per_sample * format.channels as usize;
    // WASAPI требует писать не больше буфера устройства: берём его размер в кадрах.
    let buffer_frames = buffer_frames.max(64);

    let mut source: Option<Source> = None;
    while !stop.load(Ordering::Relaxed) {
        while let Ok(command) = commands.try_recv() {
            match command {
                Command::Source(next) => {
                    source = Some(next);
                    finished.store(false, Ordering::Relaxed);
                }
                Command::Clear => source = None,
            }
        }
        if event.wait_for_event(500).is_err() {
            continue;
        }
        let mut data = vec![0u8; buffer_frames * block];
        let level = f32::from_bits(volume.load(Ordering::Relaxed));
        let silent = paused.load(Ordering::Relaxed);
        let mut produced = 0usize;
        if !silent {
            if let Some(iterator) = source.as_mut() {
                for chunk in data.chunks_exact_mut(block) {
                    let mut ended = false;
                    for sample in chunk.chunks_exact_mut(bytes_per_sample) {
                        match iterator.next() {
                            Some(value) => {
                                write_sample(sample, value * level, bytes_per_sample);
                                produced += 1;
                            }
                            None => {
                                ended = true;
                                break;
                            }
                        }
                    }
                    if ended {
                        break;
                    }
                }
                if produced == 0 {
                    source = None;
                    finished.store(true, Ordering::Relaxed);
                }
            }
        }
        if produced > 0 {
            frames.fetch_add(
                (produced / format.channels.max(1) as usize) as u64,
                Ordering::Relaxed,
            );
        }
        if render.write_to_device(&data, None).is_err() {
            break;
        }
    }
}

type Opened = (AudioRenderClient, wasapi::Handle, Format, usize);

fn open_device(name: Option<&str>) -> Result<Opened, String> {
    let enumerator = DeviceEnumerator::new().map_err(|error| format!("{error:?}"))?;
    let device = match name.filter(|value| !value.trim().is_empty()) {
        Some(value) => {
            let collection = enumerator
                .get_device_collection(Direction::Render)
                .map_err(|error| format!("список устройств: {error:?}"))?;
            collection
                .get_device_with_name(value)
                .map_err(|_| format!("устройство «{value}» не найдено"))?
        }
        None => enumerator
            .get_default_device(Direction::Render)
            .map_err(|error| format!("устройство по умолчанию: {error:?}"))?,
    };

    let mut last = String::from("ни один формат не подошёл");
    for (bits, rate, channels) in [
        (32u16, 48_000u32, 2u16),
        (24, 48_000, 2),
        (16, 48_000, 2),
        (16, 44_100, 2),
        (32, 48_000, 1),
        (16, 44_100, 1),
    ] {
        match open_format(&device, bits, rate, channels) {
            Ok(parts) => return Ok(parts),
            Err(error) => last = error,
        }
    }
    Err(last)
}

fn open_format(
    device: &wasapi::Device,
    bits: u16,
    rate: u32,
    channels: u16,
) -> Result<Opened, String> {
    let mut client = device
        .get_iaudioclient()
        .map_err(|error| format!("клиент устройства: {error:?}"))?;
    let desired = WaveFormat::new(
        bits as usize,
        bits as usize,
        SampleType::Int,
        rate as usize,
        channels as usize,
        None,
    );
    let format = client
        .is_supported_exclusive_with_quirks(&desired)
        .map_err(|error| format!("{rate}/{bits}/{channels}: {error:?}"))?;
    let (_, min_period) = client
        .get_device_period()
        .map_err(|error| format!("период: {error:?}"))?;
    let period = client
        .calculate_aligned_period_near(3 * min_period / 2, Some(128), &format)
        .unwrap_or(min_period.max(1));
    client
        .initialize_client(
            &format,
            Direction::Render,
            StreamMode::EventsExclusive { period_hns: period },
            None,
        )
        .map_err(|error| format!("exclusive {rate}/{bits}/{channels}: {error:?}"))?;
    let event = client
        .set_get_eventhandle()
        .map_err(|error| format!("событие буфера: {error:?}"))?;
    let render = client
        .get_audiorenderclient()
        .map_err(|error| format!("клиент вывода: {error:?}"))?;
    let buffer_frames = client.get_buffer_size().unwrap_or(0) as usize;
    client
        .start_stream()
        .map_err(|error| format!("старт потока: {error:?}"))?;
    Ok((
        render,
        event,
        Format {
            rate,
            channels,
            bits,
            period_hns: period,
        },
        buffer_frames,
    ))
}

/// Пишет сэмпл нужной разрядности: 16, 24 или 32 бита, знаковый, little-endian.
fn write_sample(buffer: &mut [u8], value: f32, bytes: usize) {
    let value = value.clamp(-1.0, 1.0);
    match bytes {
        2 => {
            let sample = (value * i16::MAX as f32) as i16;
            buffer[..2].copy_from_slice(&sample.to_le_bytes());
        }
        3 => {
            let sample = (value * 8_388_607.0) as i32;
            let raw = sample.to_le_bytes();
            buffer[..3].copy_from_slice(&raw[..3]);
        }
        _ => {
            let sample = (value * i32::MAX as f32) as i32;
            buffer[..4].copy_from_slice(&sample.to_le_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Живая проверка: открыть устройство в эксклюзивном режиме и сразу отпустить.
    #[ignore]
    #[test]
    fn live_exclusive_opens() {
        match Exclusive::open(None) {
            Ok(stream) => {
                println!("открылось: {}", stream.format().title());
                assert!(stream.format().rate >= 44_100);
            }
            Err(error) => {
                println!("не открылось: {error}");
            }
        }
    }

    #[test]
    fn samples_are_written_in_declared_width() {
        let mut buffer = [0u8; 4];
        write_sample(&mut buffer, 0.5, 2);
        let value = i16::from_le_bytes([buffer[0], buffer[1]]);
        assert!(value > 15_000 && value < 17_000, "16 бит: {value}");

        let mut buffer = [0u8; 4];
        write_sample(&mut buffer, -0.5, 3);
        let raw = i32::from_le_bytes([buffer[0], buffer[1], buffer[2], 0]);
        // 24-битное знаковое значение: старший бит третьего байта — знак.
        let value = if raw & 0x0080_0000 != 0 {
            raw - 0x0100_0000
        } else {
            raw
        };
        assert!(value < -4_000_000, "24 бита: {value}");

        let mut buffer = [0u8; 4];
        write_sample(&mut buffer, 1.0, 4);
        assert_eq!(i32::from_le_bytes(buffer), i32::MAX);
        write_sample(&mut buffer, 5.0, 4);
        assert_eq!(i32::from_le_bytes(buffer), i32::MAX, "клиппинг по пределу");
    }
}
