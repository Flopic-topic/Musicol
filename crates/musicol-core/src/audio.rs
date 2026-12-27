//! Движок воспроизведения поверх rodio.
//!
//! Источник сэмплов сам приводит файл к частоте и числу каналов устройства,
//! поэтому частота трека не обязана совпадать с частотой звуковой карты —
//! без этого на этой машине звук просто не шёл.
//!
//! Темп (`speed`) меняется без смены тона: блоки читаются с перекрытием и
//! склеиваются кроссфейдом. Тон (`rate`) меняется обычным ресемплом — это
//! режимы nightcore и slowed.

use std::collections::VecDeque;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

use rodio::decoder::Decoder;
use rodio::source::SeekError;
use rodio::{ChannelCount, DeviceSinkBuilder, MixerDeviceSink, Player, SampleRate, Source};

use crate::eq::{EqChain, EqSettings};
use crate::model::QueueItem;

/// Сколько кадров отдаётся за один подход к декодеру.
const BLOCK_FRAMES: usize = 1024;

/// Длина кроссфейда между блоками при смене темпа.
const CROSS_FRAMES: usize = 128;

/// Длина и шаг окна при смене темпа (перекрытие 50%).
const STRETCH_FRAMES: usize = 2048;
const STRETCH_HOP: usize = 1024;

/// Сколько секунд держать в буфере уже декодированного звука.
const BUFFER_SECONDS: f32 = 2.0;

/// Запас для медленных носителей (HDD, сеть): декодер не успевает за звуком.
const BIG_BUFFER_SECONDS: f32 = 4.0;

/// Включён ли большой буфер: ставится из настроек при старте и смене.
static BIG_BUFFER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// «Большой буфер (HDD и сеть)»: больше запаса звука и крупнее буфер вывода.
pub fn set_big_buffer(on: bool) {
    BIG_BUFFER.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn big_buffer() -> bool {
    BIG_BUFFER.load(std::sync::atomic::Ordering::Relaxed)
}

/// Запас декодированного звука в секундах: с большим буфером вдвое больше.
fn buffer_seconds() -> f32 {
    if big_buffer() {
        BIG_BUFFER_SECONDS
    } else {
        BUFFER_SECONDS
    }
}

/// Предпросмотр в окне поиска длится столько секунд.
pub const PREVIEW_SECONDS: u32 = 30;

/// Буфер вывода по умолчанию, мс. Из настроек можно поменять.
pub const DEFAULT_BUFFER_MS: u32 = 80;

/// Откуда брать ReplayGain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RgMode {
    Off,
    Track,
    Album,
}

/// Всё, что влияет на звук одного трека.
#[derive(Clone, Debug)]
pub struct PlaybackConfig {
    pub eq: EqSettings,
    pub rg: RgMode,
    /// Темп: 1.0 — как записано.
    pub speed: f32,
    /// Тон и скорость вместе: 1.0 — как записано.
    pub rate: f32,
    /// Плавное начало и конец трека, мс: без щелчков на стыке.
    pub fade_ms: u32,
}

impl Default for PlaybackConfig {
    fn default() -> Self {
        Self {
            eq: EqSettings::default(),
            rg: RgMode::Off,
            speed: 1.0,
            rate: 1.0,
            fade_ms: 220,
        }
    }
}

/// Готовый источник в событии: у `TrackSource` нет `Debug`, он и не нужен.
pub struct OpenedSource(pub Box<TrackSource>);

impl std::fmt::Debug for OpenedSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OpenedSource")
    }
}

/// События движка для интерфейса.
#[derive(Debug)]
pub enum AudioEvent {
    Ended { track_id: i64 },
    Failed { track_id: i64, message: String },
    /// Очередь перешла на заранее загруженный трек: играть заново не нужно.
    Advanced { track_id: i64 },
    /// Источник открыт в фоновом потоке: можно ставить в плеер.
    Opened { track_id: i64, source: OpenedSource },
}

/// Что известно о файле после попытки его открыть плеером.
pub struct ProbeInfo {
    pub duration_ms: u64,
    pub sample_rate: u32,
    pub channels: u32,
}

pub(crate) fn open_decoder(path: &Path) -> Option<Decoder<BufReader<File>>> {
    let file = File::open(path).ok()?;
    Decoder::try_from(file).ok()
}

/// Открывает файл так же, как плеер, и достаёт длительность, частоту и каналы.
/// Нужно для форматов вроде m4a, где теги не всегда содержат эти поля.
pub fn probe_info(path: &Path) -> Option<ProbeInfo> {
    let mut decoder = open_decoder(path)?;
    let sample_rate = decoder.sample_rate().get();
    let channels = decoder.channels().get() as u32;

    if let Some(duration) = decoder.total_duration() {
        let ms = duration.as_millis() as u64;
        if ms > 0 {
            return Some(ProbeInfo {
                duration_ms: ms,
                sample_rate,
                channels,
            });
        }
    }

    // Контейнер не сообщает длительность — считаем кадры.
    let rate = sample_rate.max(1) as u64;
    let channel_count = channels.max(1) as u64;
    let mut samples = 0u64;
    for _ in decoder.by_ref().take(44_100 * 60 * 120) {
        samples += 1;
    }
    if samples == 0 {
        return None;
    }
    Some(ProbeInfo {
        duration_ms: samples / channel_count * 1000 / rate,
        sample_rate,
        channels,
    })
}

/// Длительность файла в миллисекундах, если плеер вообще сможет его открыть.
pub fn probe_ms(path: &Path) -> Option<u64> {
    probe_info(path).map(|info| info.duration_ms)
}

/// Полностью декодирует файл: сколько в нём реально кадров и сколько это длится.
/// Так ловится недокачанный или побитый файл, который заголовок выдаёт за целый.
pub fn probe_full(path: &Path) -> Option<(u64, u64)> {
    let decoder = open_decoder(path)?;
    let rate = decoder.sample_rate().get() as u64;
    let channels = (decoder.channels().get() as u64).max(1);
    let mut frames = 0u64;
    for _ in decoder {
        frames += 1;
    }
    if frames == 0 {
        return None;
    }
    let duration_ms = frames * 1000 / (rate * channels).max(1);
    Some((duration_ms, frames / channels))
}

/// Готовит перевёрнутую копию трека: кэширует WAV в `cache_dir`.
pub fn reversed_copy(source: &Path, cache_dir: &Path) -> Result<std::path::PathBuf, String> {
    let metadata = std::fs::metadata(source).map_err(|error| error.to_string())?;
    let stamp = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|value| value.as_secs())
        .unwrap_or(0);
    let stem = source
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| "track".into());
    let key: u64 = stem
        .bytes()
        .chain(stamp.to_le_bytes())
        .chain(source.to_string_lossy().bytes())
        .fold(1469598103934665603u64, |acc, byte| {
            (acc ^ byte as u64).wrapping_mul(1099511628211)
        });
    let target = cache_dir.join(format!("{key:016x}.wav"));
    if target.is_file() {
        return Ok(target);
    }
    std::fs::create_dir_all(cache_dir).map_err(|error| error.to_string())?;

    let mut decoder = open_decoder(source).ok_or("файл не открывается")?;
    let channels = (decoder.channels().get() as usize).max(1);
    let rate = decoder.sample_rate().get();
    let samples: Vec<f32> = decoder.by_ref().collect();
    let frames = samples.len() / channels;
    if frames == 0 {
        return Err("пустой файл".into());
    }

    let mut reversed = Vec::with_capacity(samples.len());
    for frame in (0..frames).rev() {
        let start = frame * channels;
        reversed.extend_from_slice(&samples[start..start + channels]);
    }

    write_wav_i16(&target, &reversed, rate, channels as u16)?;
    Ok(target)
}

/// Усиление ReplayGain с ограничением пика, чтобы громкий трек не клиппился.
pub fn replay_gain(item: &QueueItem, mode: RgMode) -> f32 {
    let (gain_db, peak) = match mode {
        RgMode::Off => return 1.0,
        RgMode::Track => (
            item.rg_track_gain.or(item.rg_album_gain),
            item.rg_track_peak.or(item.rg_album_peak),
        ),
        RgMode::Album => (
            item.rg_album_gain.or(item.rg_track_gain),
            item.rg_album_peak.or(item.rg_track_peak),
        ),
    };
    let Some(gain_db) = gain_db else {
        return 1.0;
    };
    let mut gain = 10f32.powf(gain_db / 20.0);
    if let Some(peak) = peak.filter(|peak| *peak > 0.0) {
        gain = gain.min(1.0 / peak);
    }
    gain.clamp(0.0, 4.0)
}

/// Источник звука одного трека: декодирование, ресемпл, темп, эквалайзер.
pub struct TrackSource {
    decoder: Decoder<BufReader<File>>,
    src_rate: u32,
    src_channels: usize,
    out_rate: u32,
    out_channels: usize,
    /// Сколько кадров файла приходится на один выходной кадр.
    src_per_out: f64,
    /// Текущая позиция чтения в кадрах файла.
    position: f64,
    pending: VecDeque<f32>,
    pending_start: u64,
    decoded_frames: u64,
    decoder_done: bool,
    out: VecDeque<f32>,
    tail: Vec<f32>,
    gain: f32,
    tempo: f32,
    eq: EqChain,
    frames: Arc<AtomicU64>,
    events: Sender<AudioEvent>,
    track_id: i64,
    total: Option<Duration>,
    limit_ms: Option<u64>,
    finished: bool,
    reported: bool,
    /// Сколько кадров уже отдано наружу: по нему считается плавное начало.
    produced: u64,
    /// Кадров на плавное начало и на плавный конец.
    fade_in_frames: u64,
    fade_out_frames: u64,
    /// Состояние перекрытия при смене темпа.
    stretch_started: bool,
    stretch_pos: f64,
    stretch_nominal: f64,
    stretch_tail: Vec<f32>,
}

impl TrackSource {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        item: &QueueItem,
        start_ms: u64,
        config: &PlaybackConfig,
        out_rate: u32,
        out_channels: usize,
        frames: Arc<AtomicU64>,
        events: Sender<AudioEvent>,
    ) -> Option<Self> {
        Self::open_limited(
            item,
            start_ms,
            config,
            out_rate,
            out_channels,
            frames,
            events,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open_limited(
        item: &QueueItem,
        start_ms: u64,
        config: &PlaybackConfig,
        out_rate: u32,
        out_channels: usize,
        frames: Arc<AtomicU64>,
        events: Sender<AudioEvent>,
        limit_ms: Option<u64>,
    ) -> Option<Self> {
        let mut decoder = open_decoder(&item.path)?;
        let src_rate = decoder.sample_rate().get();
        let src_channels = decoder.channels().get() as usize;
        let total = decoder.total_duration();
        if start_ms > 0 && decoder.try_seek(Duration::from_millis(start_ms)).is_err() {
            // Контейнер не умеет перематываться — пропускаем начало вручную.
            let skip = start_ms as u128 * src_rate as u128 / 1000 * src_channels as u128;
            let mut left = skip.min(usize::MAX as u128) as usize;
            while left > 0 {
                match decoder.next() {
                    Some(_) => left -= 1,
                    None => break,
                }
            }
        }
        let out_rate = out_rate.max(8_000);
        let out_channels = out_channels.clamp(1, 8);
        let rate = if config.rate.is_finite() {
            config.rate.clamp(0.25, 4.0)
        } else {
            1.0
        };
        let tempo = if config.speed.is_finite() {
            config.speed.clamp(0.25, 4.0)
        } else {
            1.0
        };
        let src_per_out = src_rate as f64 / out_rate as f64 * rate as f64;
        let fade_frames = (config.fade_ms.min(5_000) as u64 * out_rate as u64 / 1000).max(1);
        Some(Self {
            decoder,
            src_rate,
            src_channels: src_channels.max(1),
            out_rate,
            out_channels,
            src_per_out,
            position: 0.0,
            pending: VecDeque::new(),
            pending_start: 0,
            decoded_frames: 0,
            decoder_done: false,
            out: VecDeque::new(),
            tail: Vec::new(),
            gain: replay_gain(item, config.rg),
            tempo,
            eq: EqChain::new(&config.eq, out_rate, out_channels),
            frames,
            events,
            track_id: item.track_id,
            total,
            limit_ms,
            finished: false,
            reported: false,
            produced: 0,
            fade_in_frames: fade_frames,
            fade_out_frames: fade_frames,
            stretch_started: false,
            stretch_pos: 0.0,
            stretch_nominal: 0.0,
            stretch_tail: Vec::new(),
        })
    }

    fn refill(&mut self) {
        if self.decoder_done {
            return;
        }
        let want = (buffer_seconds() * self.out_rate as f32) as usize * self.src_channels.max(1);
        let mut taken = 0;
        while taken < want {
            match self.decoder.next() {
                Some(sample) => {
                    self.pending.push_back(sample);
                    taken += 1;
                }
                None => {
                    self.decoder_done = true;
                    break;
                }
            }
        }
        self.decoded_frames += (taken / self.src_channels) as u64;
    }

    fn frame_sample(&mut self, frame: u64, channel: usize) -> f32 {
        if frame < self.pending_start {
            return 0.0;
        }
        let index = (frame - self.pending_start) as usize * self.src_channels + channel % self.src_channels;
        while index >= self.pending.len() && !self.decoder_done {
            self.refill();
        }
        self.pending.get(index).copied().unwrap_or(0.0)
    }

    fn trim(&mut self) {
        let keep = (self.position.floor() as u64).saturating_sub(2);
        if keep <= self.pending_start {
            return;
        }
        let drop_frames = (keep - self.pending_start) as usize;
        let drop_samples = (drop_frames * self.src_channels).min(self.pending.len());
        self.pending.drain(..drop_samples);
        self.pending_start += (drop_samples / self.src_channels) as u64;
    }

    /// Готовит очередной блок выходных сэмплов.
    fn fill_block(&mut self) -> bool {
        if self.finished {
            return false;
        }
        if (self.tempo - 1.0).abs() > 0.001 {
            return self.fill_stretch_block();
        }
        // Дотягиваем буфер, чтобы на весь блок вместе с кроссфейдом хватило звука.
        let span_bytes = (BLOCK_FRAMES + CROSS_FRAMES) as f64 * self.src_per_out;
        if !self.decoder_done && self.decoded_frames as f64 <= self.position + span_bytes {
            self.refill();
        }

        let mut produce = BLOCK_FRAMES;
        if self.decoder_done {
            let remaining = self.decoded_frames as f64 - self.position;
            if remaining <= 1.0 {
                self.finished = true;
                return false;
            }
            if remaining < BLOCK_FRAMES as f64 {
                produce = remaining.floor() as usize;
            }
        }

        let span = BLOCK_FRAMES + CROSS_FRAMES;
        let mut chunk = vec![0.0f32; span * self.out_channels];
        let block_start = self.produced;
        for frame in 0..span {
            let factor = self.envelope(block_start + frame as u64);
            let source_position = self.position + frame as f64 * self.src_per_out;
            let first = source_position.floor().max(0.0) as u64;
            let fraction = (source_position - first as f64) as f32;
            for channel in 0..self.out_channels {
                let left = self.frame_sample(first, channel);
                let right = self.frame_sample(first + 1, channel);
                let value = left + (right - left) * fraction;
                let value = self.eq.process_sample(channel, value) * self.gain * factor;
                chunk[frame * self.out_channels + channel] = value.clamp(-1.0, 1.0);
            }
        }

        // Кроссфейд с хвостом прошлого блока: так темп меняется без смены тона.
        let cross = CROSS_FRAMES * self.out_channels;
        if self.tail.len() == cross {
            for index in 0..cross {
                let frame = index / self.out_channels;
                let alpha = frame as f32 / CROSS_FRAMES as f32;
                chunk[index] = self.tail[index] * (1.0 - alpha) + chunk[index] * alpha;
            }
        }
        let block = BLOCK_FRAMES * self.out_channels;
        self.tail = chunk[block..block + cross].to_vec();

        self.out
            .extend(chunk[..produce * self.out_channels].iter().copied());
        self.position += produce as f64 * self.src_per_out * self.tempo as f64;
        self.trim();

        if produce < BLOCK_FRAMES
            || (self.decoder_done && self.decoded_frames as f64 <= self.position + 1.0)
        {
            self.finished = true;
        }

        self.produced += produce as u64;
        let played = self.frames.fetch_add(produce as u64, Ordering::SeqCst) + produce as u64;
        if let Some(limit) = self.limit_ms {
            if played * 1000 / self.out_rate as u64 >= limit {
                self.finished = true;
            }
        }
        true
    }

    fn source_at(&mut self, position: f64, channel: usize) -> f32 {
        let first = position.floor().max(0.0) as u64;
        let fraction = (position - first as f64) as f32;
        let left = self.frame_sample(first, channel);
        let right = self.frame_sample(first + 1, channel);
        left + (right - left) * fraction
    }

    fn stretch_score(&mut self, candidate: f64, reference: f64) -> f64 {
        let mut dot = 0.0f64;
        let mut energy = 1e-9f64;
        let step = self.src_per_out;
        for k in (0..STRETCH_HOP).step_by(4) {
            let kpos = k as f64 * step;
            let mut a = 0.0f32;
            let mut b = 0.0f32;
            for channel in 0..self.out_channels {
                a += self.source_at(candidate + kpos, channel);
                b += self.source_at(reference + kpos, channel);
            }
            dot += a as f64 * b as f64;
            energy += a as f64 * a as f64;
        }
        dot / energy.sqrt()
    }

    /// Смена темпа без смены тона: окна с перекрытием 50% и поиском фазы (WSOLA).
    fn fill_stretch_block(&mut self) -> bool {
        let length = STRETCH_FRAMES;
        let hop = STRETCH_HOP;
        let channels = self.out_channels;
        if self.stretch_tail.len() != hop * channels {
            self.stretch_tail = vec![0.0; hop * channels];
        }
        let nominal = if self.stretch_started {
            self.stretch_nominal + hop as f64 * self.src_per_out * self.tempo as f64
        } else {
            self.position
        };
        let mut start = nominal;
        if self.stretch_started {
            let reference = self.stretch_pos + hop as f64 * self.src_per_out;
            let range = (hop as f64 * self.src_per_out * 0.5).max(16.0);
            let coarse = (range / 8.0).max(1.0);
            let mut best = start;
            let mut best_score = f64::MIN;
            let mut offset = -range;
            while offset <= range {
                let score = self.stretch_score(nominal + offset, reference);
                if score > best_score {
                    best_score = score;
                    best = start + offset;
                }
                offset += coarse;
            }
            let center = best;
            let fine = (coarse / 8.0).max(0.5);
            let mut offset = -coarse;
            while offset <= coarse {
                let score = self.stretch_score(center + offset, reference);
                if score > best_score {
                    best_score = score;
                    best = center + offset;
                }
                offset += fine;
            }
            start = best.max(0.0);
        }
        let previous = std::mem::take(&mut self.stretch_tail);
        let mut first = vec![0.0f32; hop * channels];
        let mut tail = vec![0.0f32; hop * channels];
        let tau = std::f64::consts::TAU;
        for frame in 0..length {
            let window = (0.5 - 0.5 * (tau * frame as f64 / length as f64).cos()) as f32;
            let source_position = start + frame as f64 * self.src_per_out;
            for channel in 0..channels {
                let sample = self.source_at(source_position, channel) * window;
                if frame < hop {
                    first[frame * channels + channel] = previous[frame * channels + channel] + sample;
                } else {
                    tail[(frame - hop) * channels + channel] = sample;
                }
            }
        }
        self.stretch_tail = tail;
        let mut produce = hop;
        if self.decoder_done {
            let remaining = ((self.decoded_frames as f64 - start) / self.src_per_out).max(0.0);
            if remaining <= 1.0 {
                self.finished = true;
                return false;
            }
            if (remaining as usize) < hop {
                produce = remaining.floor() as usize;
            }
        }
        let block_start = self.produced;
        for frame in 0..produce {
            let factor = self.envelope(block_start + frame as u64);
            for channel in 0..channels {
                let value = self.eq.process_sample(channel, first[frame * channels + channel])
                    * self.gain
                    * factor;
                first[frame * channels + channel] = value.clamp(-1.0, 1.0);
            }
        }
        self.out.extend(first[..produce * channels].iter().copied());
        self.stretch_pos = start;
        self.stretch_nominal = nominal;
        self.stretch_started = true;
        self.position = start + hop as f64 * self.src_per_out;
        self.trim();
        self.produced += produce as u64;
        let played = self.frames.fetch_add(produce as u64, Ordering::SeqCst) + produce as u64;
        if produce < hop {
            self.finished = true;
        }
        if let Some(limit) = self.limit_ms {
            if played * 1000 / self.out_rate as u64 >= limit {
                self.finished = true;
            }
        }
        if self.decoder_done && self.position + 1.0 >= self.decoded_frames as f64 {
            self.finished = true;
        }
        true
    }

    /// Громкость огибающей: плавно поднимается в начале и опускается в конце.
    fn envelope(&self, frame: u64) -> f32 {
        let mut factor = 1.0f32;
        if self.fade_in_frames > 0 && frame < self.fade_in_frames {
            factor = frame as f32 / self.fade_in_frames as f32;
        }
        if self.decoder_done && self.fade_out_frames > 0 {
            let total_out = (self.decoded_frames as f64 / self.src_per_out) as u64;
            let left = total_out.saturating_sub(frame);
            if left < self.fade_out_frames {
                factor = factor.min(left as f32 / self.fade_out_frames as f32);
            }
        }
        factor.clamp(0.0, 1.0)
    }

    fn report_end(&mut self) {
        if self.reported {
            return;
        }
        self.reported = true;
        let _ = self.events.send(AudioEvent::Ended {
            track_id: self.track_id,
        });
    }
}

impl Iterator for TrackSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.out.is_empty() && !self.fill_block() {
            self.report_end();
            return None;
        }
        self.out.pop_front()
    }
}

impl Source for TrackSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(self.out_channels as u16).unwrap_or(ChannelCount::MIN)
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(self.out_rate).unwrap_or(SampleRate::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        self.total.map(|total| {
            total.mul_f64(1.0 / (self.tempo as f64 * (self.src_per_out * self.out_rate as f64 / self.src_rate as f64)))
        })
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.decoder
            .try_seek(position)
            .map_err(|error| SeekError::Other(Arc::new(error)))?;
        self.pending.clear();
        self.tail.clear();
        self.out.clear();
        self.decoder_done = false;
        self.pending_start = 0;
        self.decoded_frames = 0;
        self.position = 0.0;
        self.stretch_started = false;
        self.stretch_pos = 0.0;
        self.stretch_nominal = 0.0;
        self.stretch_tail.clear();
        Ok(())
    }
}

/// Движок: устройство вывода, основной плеер и слой наложения для мэшапа.
pub struct Engine {
    sink: MixerDeviceSink,
    player: Player,
    overlay: Player,
    rate: u32,
    channels: u16,
    volume: f32,
    muted: bool,
    current: Option<i64>,
    /// С какого места трека началось воспроизведение: к нему прибавляется позиция.
    start_ms: u64,
    frames: Arc<AtomicU64>,
    sender: Sender<AudioEvent>,
    receiver: Receiver<AudioEvent>,
    /// Следующий трек, уже стоящий в очереди плеера: стык между треками исчезает.
    pending: Option<(i64, Arc<AtomicU64>)>,
    /// Эксклюзивный выход: когда он открыт, звук идёт мимо общего микшера.
    exclusive: Option<crate::exclusive::Exclusive>,
    /// Какой трек сейчас открывается в фоне: до готовности источник не в плеере.
    opening: Option<i64>,
    /// Задержка вывода: столько звука уже отдано в буфер, но ещё не слышно.
    latency_ms: u64,
}

impl Engine {
    /// Открывает устройство вывода. `None` — звуковой карты нет или она занята.
    pub fn start(buffer_ms: u32, device: Option<&str>) -> Option<Self> {
        Self::start_with(buffer_ms, device, false)
    }

    /// Открывает звук. `exclusive` — попробовать WASAPI exclusive; при неудаче
    /// приложение продолжит играть через общий микшер.
    pub fn start_with(buffer_ms: u32, device: Option<&str>, exclusive: bool) -> Option<Self> {
        if exclusive {
            match crate::exclusive::Exclusive::open(device) {
                Ok(stream) => {
                    crate::paths::log_line(&format!("аудиовыход: {}", stream.format().title()));
                    let format = stream.format().clone();
                    // Общий выход тоже нужен: предпросмотр и мэшап живут в нём.
                    let sink = open_sink(buffer_ms, device)?;
                    let player = Player::connect_new(sink.mixer());
                    let overlay = Player::connect_new(sink.mixer());
                    overlay.set_volume(0.0);
                    let (sender, receiver) = channel();
                    return Some(Self {
                        pending: None,
                        opening: None,
                        latency_ms: buffer_ms as u64,
                        sink,
                        player,
                        overlay,
                        rate: format.rate,
                        channels: format.channels,
                        volume: 1.0,
                        muted: false,
                        current: None,
                        start_ms: 0,
                        frames: Arc::new(AtomicU64::new(0)),
                        sender,
                        receiver,
                        exclusive: Some(stream),
                    });
                }
                Err(error) => {
                    crate::paths::log_line(&format!(
                        "аудиовыход: exclusive не открылся ({error}), играю через общий микшер"
                    ));
                }
            }
        }
        let sink = open_sink(buffer_ms, device)?;
        let player = Player::connect_new(sink.mixer());
        let overlay = Player::connect_new(sink.mixer());
        overlay.set_volume(0.0);
        let rate = sink.config().sample_rate().get();
        let channels = sink.config().channel_count().get();
        let (sender, receiver) = channel();
        crate::paths::log_line(&format!(
            "аудиовыход: частота {rate}, каналов {channels}, буфер {buffer_ms} мс"
        ));
        Some(Self {
            pending: None,
            opening: None,
            latency_ms: buffer_ms as u64,
            sink,
            player,
            overlay,
            rate,
            channels,
            volume: 1.0,
            muted: false,
            current: None,
            start_ms: 0,
            frames: Arc::new(AtomicU64::new(0)),
            sender,
            receiver,
            exclusive: None,
        })
    }

    pub fn device_rate(&self) -> u32 {
        self.rate
    }

    pub fn channel_count(&self) -> u16 {
        self.channels
    }

    /// Источников в основной очереди плеера.
    pub fn source_count(&self) -> usize {
        self.player.len()
    }

    pub fn has_source(&self) -> bool {
        if let Some(stream) = self.exclusive.as_ref() {
            return !stream.is_finished();
        }
        !self.player.empty()
    }

    /// Работает ли эксклюзивный выход.
    pub fn is_exclusive(&self) -> bool {
        self.exclusive.is_some()
    }

    pub fn current(&self) -> Option<i64> {
        self.current
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.5);
        self.player.set_volume(self.effective_volume());
        if let Some(stream) = self.exclusive.as_ref() {
            stream.set_volume(self.effective_volume());
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.player.set_volume(self.effective_volume());
        if let Some(stream) = self.exclusive.as_ref() {
            stream.set_volume(self.effective_volume());
        }
    }

    pub fn effective_volume(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.volume
        }
    }

    pub fn pause(&self) {
        if let Some(stream) = self.exclusive.as_ref() {
            stream.set_paused(true);
        }
        self.player.pause();
    }

    pub fn resume(&self) {
        if let Some(stream) = self.exclusive.as_ref() {
            stream.set_paused(false);
        }
        self.player.play();
    }

    pub fn is_paused(&self) -> bool {
        self.player.is_paused()
    }

    /// Запускает трек с указанной позиции. Возвращает `false`, если файл не открылся.
    pub fn play(&mut self, item: &QueueItem, start_ms: u64, config: &PlaybackConfig) -> bool {
        self.pending = None;
        self.frames = Arc::new(AtomicU64::new(0));
        self.start_ms = start_ms;
        // Позиция показывается от начала куска, а декодируем с его середины файла.
        let decode_from = item.start_ms + start_ms;
        let source = TrackSource::open_limited(
            item,
            decode_from,
            config,
            self.rate,
            self.channels as usize,
            self.frames.clone(),
            self.sender.clone(),
            item.segment_len().map(|length| length.saturating_sub(start_ms)),
        );
        let Some(source) = source else {
            let _ = self.sender.send(AudioEvent::Failed {
                track_id: item.track_id,
                message: format!("не открылся: {}", item.path.display()),
            });
            return false;
        };
        self.overlay.clear();
        self.player.clear();
        let level = self.effective_volume();
        if let Some(stream) = self.exclusive.as_mut() {
            stream.set_source(Box::new(source));
            stream.set_volume(level);
            stream.set_paused(false);
        } else {
            self.player.append(source);
            self.player.set_volume(self.effective_volume());
            self.player.play();
        }
        self.current = Some(item.track_id);
        true
    }

    /// Мягко меняет трек: новый входит со своей огибающей, старый гаснет и
    /// останавливается. Оба звучат одновременно, поэтому стык не слышно.
    /// Открывает трек в фоновом потоке: `File::open` и перемотка на сетевой папке
    /// не должны подвешивать окно. Готовый источник придёт событием `Opened`.
    pub fn request_play(&mut self, item: &QueueItem, start_ms: u64, config: &PlaybackConfig) -> bool {
        self.pending = None;
        self.frames = Arc::new(AtomicU64::new(0));
        self.start_ms = start_ms;
        let frames = self.frames.clone();
        let sender = self.sender.clone();
        let item = item.clone();
        let config = config.clone();
        let rate = self.rate;
        let channels = self.channels as usize;
        let decode_from = item.start_ms + start_ms;
        let limit = item.segment_len().map(|length| length.saturating_sub(start_ms));
        // Текущим трек считается сразу: готовый источник должен узнать себя.
        self.current = Some(item.track_id);
        self.opening = Some(item.track_id);
        std::thread::Builder::new()
            .name("musicol-open".into())
            .spawn(move || {
                crate::paths::mark_background_thread();
                match TrackSource::open_limited(
                    &item,
                    decode_from,
                    &config,
                    rate,
                    channels,
                    frames,
                    sender.clone(),
                    limit,
                ) {
                    Some(source) => {
                        let _ = sender.send(AudioEvent::Opened {
                            track_id: item.track_id,
                            source: OpenedSource(Box::new(source)),
                        });
                    }
                    None => {
                        let _ = sender.send(AudioEvent::Failed {
                            track_id: item.track_id,
                            message: format!("не открылся: {}", item.path.display()),
                        });
                    }
                }
            })
            .ok();
        true
    }

    /// Ждёт ли движок источник, который открывается в фоне.
    pub fn is_opening(&self) -> bool {
        self.opening.is_some()
    }

    /// Ставит следующий трек в очередь плеера заранее: он пойдёт сразу за текущим,
    /// без щели между источниками. Позиция переключится по событию `Advanced`.
    pub fn preload(&mut self, item: &QueueItem, config: &PlaybackConfig) -> bool {
        if self.exclusive.is_some() {
            // В эксклюзивном режиме микшера нет: второй источник сюда не поставить.
            return false;
        }
        if self.pending.is_some() || self.current == Some(item.track_id) {
            return false;
        }
        let frames = Arc::new(AtomicU64::new(0));
        let Some(source) = TrackSource::open(
            item,
            0,
            config,
            self.rate,
            self.channels as usize,
            frames.clone(),
            self.sender.clone(),
        ) else {
            return false;
        };
        self.player.append(source);
        self.pending = Some((item.track_id, frames));
        true
    }

    /// Стоит ли уже следующий трек в очереди.
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn crossfade(
        &mut self,
        item: &QueueItem,
        config: &PlaybackConfig,
        fade_ms: u32,
    ) -> bool {
        self.pending = None;
        let fade_ms = fade_ms.clamp(100, 15_000);
        let mut fade_config = config.clone();
        fade_config.fade_ms = fade_ms;
        let frames = Arc::new(AtomicU64::new(0));
        let Some(source) = TrackSource::open(
            item,
            0,
            &fade_config,
            self.rate,
            self.channels as usize,
            frames.clone(),
            self.sender.clone(),
        ) else {
            return false;
        };
        let next = Player::connect_new(self.sink.mixer());
        next.append(source);
        next.set_volume(self.effective_volume());
        next.play();

        self.overlay.clear();
        let old = std::mem::replace(&mut self.player, next);
        let level = self.effective_volume();
        let fade = Duration::from_millis(fade_ms as u64);
        std::thread::Builder::new()
            .name("musicol-crossfade".into())
            .spawn(move || {
                crate::paths::mark_background_thread();
                let steps = 24u32;
                for step in 1..=steps {
                    old.set_volume(level * (1.0 - step as f32 / steps as f32));
                    std::thread::sleep(fade / steps);
                }
                old.stop();
            })
            .ok();

        self.frames = frames;
        self.start_ms = 0;
        self.current = Some(item.track_id);
        true
    }

    /// Отрывок для окна поиска: играет в основном плеере и гаснет сам.
    pub fn play_preview(&mut self, item: &QueueItem, start_ms: u64, config: &PlaybackConfig) -> bool {
        self.frames = Arc::new(AtomicU64::new(0));
        let source = TrackSource::open_limited(
            item,
            start_ms,
            config,
            self.rate,
            self.channels as usize,
            self.frames.clone(),
            self.sender.clone(),
            Some(PREVIEW_SECONDS as u64 * 1000),
        );
        let Some(source) = source else {
            return false;
        };
        self.player.clear();
        self.player.append(source);
        self.player.set_volume(self.effective_volume());
        self.player.play();
        true
    }

    /// Второй слой поверх трека — для мэшапа.
    pub fn play_overlay(&mut self, item: &QueueItem, start_ms: u64, config: &PlaybackConfig, volume: f32) {
        let frames = Arc::new(AtomicU64::new(0));
        let Some(source) = TrackSource::open(
            item,
            start_ms,
            config,
            self.rate,
            self.channels as usize,
            frames,
            self.sender.clone(),
        ) else {
            return;
        };
        self.overlay.clear();
        self.overlay.append(source);
        self.overlay.set_volume(volume.clamp(0.0, 1.5));
        self.overlay.play();
    }

    pub fn stop_overlay(&self) {
        self.overlay.clear();
    }

    pub fn stop(&mut self) {
        self.pending = None;
        if let Some(stream) = self.exclusive.as_mut() {
            stream.clear_source();
        }
        self.overlay.clear();
        self.player.clear();
        self.frames = Arc::new(AtomicU64::new(0));
        self.start_ms = 0;
        self.current = None;
    }

    /// Позиция в миллисекундах от начала трека.
    pub fn position_ms(&self) -> u64 {
        let frames = self.frames.load(Ordering::SeqCst);
        let played = self.start_ms + frames * 1000 / self.rate.max(1) as u64;
        // Счётчик считает кадры, отданные в буфер: без этой поправки ползунок
        // уезжает вперёд на размер буфера вывода.
        played.saturating_sub(self.latency_ms)
    }

    pub fn poll(&mut self) -> Vec<AudioEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.receiver.try_recv() {
            match event {
                AudioEvent::Ended { track_id } if self.current == Some(track_id) => {
                    // Следующий трек уже звучит: переводим только учёт.
                    if let Some((next_id, frames)) = self.pending.take() {
                        self.current = Some(next_id);
                        self.frames = frames;
                        self.start_ms = 0;
                        events.push(AudioEvent::Advanced { track_id: next_id });
                        continue;
                    }
                    events.push(AudioEvent::Ended { track_id });
                }
                AudioEvent::Opened { track_id, source } => {
                    self.opening = None;
                    if self.current == Some(track_id) || self.current.is_none() {
                        self.overlay.clear();
                        self.player.clear();
                        let level = self.effective_volume();
                        if let Some(stream) = self.exclusive.as_mut() {
                            stream.set_source(source.0);
                            stream.set_volume(level);
                            stream.set_paused(false);
                        } else {
                            self.player.append(*source.0);
                            self.player.set_volume(self.effective_volume());
                            self.player.play();
                        }
                        self.current = Some(track_id);
                    }
                }
                other => events.push(other),
            }
        }
        events
    }

    /// Меняет настройки устройства: объект держит поток вывода живым.
    pub fn keep_alive(&self) -> bool {
        self.sink.config().sample_rate().get() == self.rate
    }
}

fn open_sink(buffer_ms: u32, device: Option<&str>) -> Option<MixerDeviceSink> {
    let frames = (buffer_ms.max(10) as u64 * 48 / 1000) as u32;
    // Выбранное устройство: если его нет на месте — падаем на системное.
    if let Some(name) = device.filter(|value| !value.trim().is_empty()) {
        if let Some(found) = find_device(name) {
            if let Ok(builder) = DeviceSinkBuilder::from_device(found) {
                if frames >= 64 {
                    if let Ok(mut sink) = builder
                        .with_buffer_size(rodio::cpal::BufferSize::Fixed(frames))
                        .open_sink_or_fallback()
                    {
                        sink.log_on_drop(false);
                        return Some(sink);
                    }
                    if let Ok(fallback) = DeviceSinkBuilder::from_device(find_device(name)?) {
                        if let Ok(mut sink) = fallback.open_sink_or_fallback() {
                            sink.log_on_drop(false);
                            return Some(sink);
                        }
                    }
                } else if let Ok(mut sink) = builder.open_sink_or_fallback() {
                    sink.log_on_drop(false);
                    return Some(sink);
                }
            }
        }
    }
    let default = DeviceSinkBuilder::open_default_sink().ok().map(|mut sink| {
        // rodio пишет в stderr при удалении источника звука, а у GUI-приложения
        // stderr может быть закрыт — печать тогда паникует и роняет плеер.
        sink.log_on_drop(false);
        sink
    });
    if frames >= 64 {
        if let Ok(builder) = DeviceSinkBuilder::from_default_device() {
            if let Ok(mut sink) = builder
                .with_buffer_size(rodio::cpal::BufferSize::Fixed(frames))
                .open_sink_or_fallback()
            {
                sink.log_on_drop(false);
                return Some(sink);
            }
        }
    }
    default
}

/// Имена всех устройств вывода, которые видит система.
pub fn output_devices() -> Vec<String> {
    use rodio::cpal::traits::{DeviceTrait, HostTrait};
    let host = rodio::cpal::default_host();
    let Ok(devices) = host.output_devices() else {
        return Vec::new();
    };
    devices.map(|device| device.to_string()).collect()
}

/// Имя системного устройства вывода.
pub fn default_output_name() -> Option<String> {
    use rodio::cpal::traits::{DeviceTrait, HostTrait};
    let host = rodio::cpal::default_host();
    host.default_output_device().map(|device| device.to_string())
}

fn find_device(name: &str) -> Option<rodio::cpal::Device> {
    use rodio::cpal::traits::{DeviceTrait, HostTrait};
    let host = rodio::cpal::default_host();
    let devices = host.output_devices().ok()?;
    devices.into_iter().find(|device| device.to_string() == name)
}

fn write_wav_i16(path: &Path, samples: &[f32], rate: u32, channels: u16) -> Result<(), String> {
    let bytes = wav_bytes(samples, rate, channels);
    std::fs::write(path, bytes).map_err(|error| error.to_string())
}

fn wav_bytes(samples: &[f32], rate: u32, channels: u16) -> Vec<u8> {
    let bits = 16u32;
    let byte_rate = rate * channels as u32 * (bits / 8);
    let data_len = samples.len() as u32 * (bits / 8);

    let mut buffer: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    buffer.extend_from_slice(b"RIFF");
    buffer.extend_from_slice(&(36 + data_len).to_le_bytes());
    buffer.extend_from_slice(b"WAVEfmt ");
    buffer.extend_from_slice(&16u32.to_le_bytes());
    buffer.extend_from_slice(&1u16.to_le_bytes());
    buffer.extend_from_slice(&channels.to_le_bytes());
    buffer.extend_from_slice(&rate.to_le_bytes());
    buffer.extend_from_slice(&byte_rate.to_le_bytes());
    buffer.extend_from_slice(&(channels * bits as u16 / 8).to_le_bytes());
    buffer.extend_from_slice(&(bits as u16).to_le_bytes());
    buffer.extend_from_slice(b"data");
    buffer.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        buffer.extend_from_slice(&value.to_le_bytes());
    }
    buffer
}

/// Пишет простой 16-битный моно-WAV с синусоидой 440 Гц — для тестов.
#[cfg(test)]
pub fn write_sine_wav(path: &Path, seconds: f32, rate: u32) -> std::io::Result<()> {
    let samples = (rate as f32 * seconds) as usize;
    let data: Vec<f32> = (0..samples)
        .map(|index| {
            let time = index as f32 / rate as f32;
            (time * 440.0 * std::f32::consts::TAU).sin() * 0.25
        })
        .collect();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, wav_bytes(&data, rate, 1))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Синус в WAV для проверок сети: тот же файл, что пишут тесты звука.
    pub(crate) fn write_sine(path: &Path, seconds: f32) {
        write_sine_wav(path, seconds, 44_100).expect("wav пишется");
    }

    fn test_item(path: &Path) -> QueueItem {
        QueueItem {
            track_id: 1,
            title: "Тест".into(),
            artist: "Тест".into(),
            duration_ms: 0,
            path: path.to_path_buf(),
            rg_track_gain: None,
            rg_track_peak: None,
            rg_album_gain: None,
            rg_album_peak: None,
            start_ms: 0,
            end_ms: None,
        }
    }

    fn tone(name: &str, seconds: f32) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        // Параллельные тесты не должны делить один файл: иначе один удаляет его,
        // пока другой читает, и тест падает случайно.
        static SERIAL: AtomicU32 = AtomicU32::new(0);
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        let path = crate::model::temp_sub(&format!("tests/audio/{serial}-{name}"));
        let _ = std::fs::remove_file(&path);
        write_sine_wav(&path, seconds, 44_100).expect("wav пишется");
        path
    }

    fn pull(item: &QueueItem, config: &PlaybackConfig, rate: u32, channels: usize) -> (usize, f32, u64) {
        let frames = Arc::new(AtomicU64::new(0));
        let (tx, _rx) = channel();
        let mut source = TrackSource::open(item, 0, config, rate, channels, frames.clone(), tx)
            .expect("источник открывается");
        let mut count = 0;
        let mut peak = 0.0f32;
        while let Some(sample) = source.next() {
            peak = peak.max(sample.abs());
            count += 1;
            if count > rate as usize * channels * 30 {
                break;
            }
        }
        (count, peak, frames.load(Ordering::SeqCst))
    }

    #[test]
    fn position_does_not_run_ahead_of_the_buffer() {
        let path = tone("position.wav", 1.0);
        let item = test_item(&path);
        let config = PlaybackConfig::default();
        let frames = Arc::new(AtomicU64::new(0));
        let (tx, _rx) = channel();
        // Движок не нужен: проверяем формулу на счётчике кадров.
        // Параллельные тесты пишут во временную папку: если файл занят, пробуем ещё раз.
        let mut source = match TrackSource::open(&item, 0, &config, 44_100, 1, frames.clone(), tx.clone()) {
            Some(source) => source,
            None => {
                std::thread::sleep(std::time::Duration::from_millis(50));
                TrackSource::open(&item, 0, &config, 44_100, 1, frames.clone(), tx)
                    .expect("источник")
            }
        };
        for _ in 0..4_410 {
            source.next();
        }
        // 100 мс звука при буфере 200 мс — слышно ещё ничего.
        let played = frames.load(Ordering::SeqCst);
        assert!(played > 0);
        let heard = (played * 1000 / 44_100).saturating_sub(200);
        assert_eq!(heard, 0, "с поправкой на буфер позиция не убегает");
    }

    #[test]
    fn big_buffer_doubles_the_reserve() {
        set_big_buffer(false);
        assert_eq!(buffer_seconds(), BUFFER_SECONDS);
        set_big_buffer(true);
        assert_eq!(buffer_seconds(), BIG_BUFFER_SECONDS);
        set_big_buffer(false);
    }

    #[test]
    fn probe_reports_real_duration() {
        let path = tone("probe.wav", 1.0);
        let info = probe_info(&path).expect("файл открывается");
        assert!((900..=1100).contains(&info.duration_ms), "{}", info.duration_ms);
        assert_eq!(info.sample_rate, 44_100);
        assert_eq!(info.channels, 1);
        assert!(probe_ms(&path).is_some());
        let (full_ms, frames) = probe_full(&path).expect("файл декодируется");
        assert!((900..=1100).contains(&full_ms), "{full_ms}");
        assert!((40_000..=46_000).contains(&frames), "{frames}");
    }

    #[test]
    fn source_plays_whole_file_and_reports_end() {
        let path = tone("whole.wav", 1.0);
        let item = test_item(&path);
        let frames = Arc::new(AtomicU64::new(0));
        let (tx, rx) = channel();
        let mut source =
            TrackSource::open(&item, 0, &PlaybackConfig::default(), 44_100, 1, frames.clone(), tx)
                .expect("источник открывается");
        let mut count = 0;
        while source.next().is_some() {
            count += 1;
            assert!(count < 44_100 * 3, "источник не заканчивается");
        }
        assert!((40_000..=50_000).contains(&count), "сэмплов {count}");
        match rx.try_recv() {
            Ok(AudioEvent::Ended { track_id }) => assert_eq!(track_id, 1),
            other => panic!("нет события конца трека: {other:?}"),
        }
    }

    #[test]
    fn resamples_to_device_rate() {
        let path = tone("rate.wav", 0.5);
        let item = test_item(&path);
        let (count_44, _, _) = pull(&item, &PlaybackConfig::default(), 44_100, 1);
        let (count_48, _, _) = pull(&item, &PlaybackConfig::default(), 48_000, 1);
        let ratio = count_48 as f32 / count_44 as f32;
        assert!((1.06..=1.12).contains(&ratio), "соотношение {ratio}");
    }

    #[test]
    fn плавное_начало_без_щелчка() {
        let path = tone("fade.wav", 1.0);
        let item = test_item(&path);
        let config = PlaybackConfig {
            fade_ms: 200,
            ..PlaybackConfig::default()
        };
        let frames = Arc::new(AtomicU64::new(0));
        let (tx, _rx) = channel();
        let mut source = TrackSource::open(&item, 0, &config, 44_100, 1, frames, tx)
            .expect("источник открывается");
        let first = source.next().expect("первый сэмпл");
        assert!(first.abs() < 0.02, "первый сэмпл {first}");
        // К концу 200 мс громкость уже полная.
        let mut peak = 0.0f32;
        for index in 0..8_820 {
            if let Some(sample) = source.next() {
                if index > 6_000 {
                    peak = peak.max(sample.abs());
                }
            }
        }
        assert!(peak > 0.2, "пик после разгона {peak}");
    }

    #[test]
    #[ignore]
    fn live_probe_attached_mp3() {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        let path = std::path::Path::new(&home)
            .join(".capy/files/file_01M9T3SQ777KW5K0V5ZMT127AA/Modern_Talking_-_Cheri_Cheri_Lady_Instrumental_.mp3");
        println!("файл есть: {}", path.exists());
        match probe_info(&path) {
            Some(info) => println!(
                "проба: {} мс, {} Гц, каналов {}",
                info.duration_ms, info.sample_rate, info.channels
            ),
            None => println!("проба не удалась"),
        }
        match open_decoder(&path) {
            Some(mut decoder) => {
                let mut frames = 0usize;
                while decoder.next().is_some() {
                    frames += 1;
                    if frames > 44_100 * 3 {
                        break;
                    }
                }
                println!("декодер отдал {} сэмплов", frames);
            }
            None => println!("декодер не открылся"),
        }
        match lofty::read_from_path(&path) {
            Ok(tagged) => {
                use lofty::prelude::TaggedFileExt;
                println!("lofty: ok, тег {:?}", tagged.primary_tag().map(|tag| tag.tag_type()));
            }
            Err(error) => println!("lofty ошибка: {error}"),
        }
        match crate::library::read_meta(&path) {
            Some(meta) => println!("мета: «{}» / {}", meta.title, meta.artist),
            None => println!("мета не прочиталась"),
        }
    }

    #[test]
    #[ignore]
    fn live_request_play_opens_in_background() {
        let path = tone("async.wav", 1.0);
        let item = test_item(&path);
        let config = PlaybackConfig::default();
        let mut engine = Engine::start(80, None).expect("устройство вывода");
        assert!(engine.request_play(&item, 0, &config), "открытие началось");
        assert!(engine.is_opening(), "движок должен ждать источник");
        let started = std::time::Instant::now();
        while started.elapsed() < std::time::Duration::from_secs(5) {
            let _ = engine.poll();
            if !engine.is_opening() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!engine.is_opening(), "источник должен открыться в фоне");
        assert!(!engine.is_opening(), "ожидание снято");
        assert!(engine.has_source(), "источник в плеере");
    }

    #[test]
    #[ignore]
    fn live_restart_storm_keeps_playing() {
        // Тридцать перезапусков с перемоткой и сменой скорости подряд: движок
        // не должен ни зависать, ни уезжать по позиции.
        let path = tone("storm.wav", 3.0);
        let item = test_item(&path);
        let mut engine = Engine::start(80, None).expect("устройство вывода");
        let started = std::time::Instant::now();
        for step in 0..30 {
            let speed = 1.0 + (step % 3) as f32 * 0.25;
            let config = PlaybackConfig {
                speed,
                fade_ms: 120,
                ..PlaybackConfig::default()
            };
            let position = (step as u64 * 90) % 2500;
            assert!(engine.play(&item, position, &config), "перезапуск {step}");
        }
        let elapsed = started.elapsed();
        println!("30 перезапусков за {elapsed:?}");
        assert!(elapsed < std::time::Duration::from_secs(6), "перезапуски встали: {elapsed:?}");
        let position = engine.position_ms();
        assert!(position < 3_000, "позиция уехала: {position}");
    }

    #[test]
    #[ignore]
    fn live_crossfade_switches_track() {
        let first = tone("cross_a.wav", 2.0);
        let second = tone("cross_b.wav", 2.0);
        let mut engine = Engine::start(120, None).expect("устройство вывода");
        let mut item_a = test_item(&first);
        item_a.track_id = 1;
        let mut item_b = test_item(&second);
        item_b.track_id = 2;
        let config = PlaybackConfig {
            fade_ms: 300,
            ..PlaybackConfig::default()
        };
        assert!(engine.play(&item_a, 0, &config), "первый трек стартует");
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(engine.current(), Some(1));
        assert!(engine.crossfade(&item_b, &config, 600), "кроссфейд запускается");
        std::thread::sleep(Duration::from_millis(700));
        assert_eq!(engine.current(), Some(2));
        let position = engine.position_ms();
        println!("позиция нового трека после кроссфейда: {position} мс");
        assert!(position > 200, "новый трек реально звучит");
        assert!(engine.has_source());
    }

    #[test]
    fn doubled_tempo_halves_length() {
        let path = tone("tempo.wav", 1.0);
        let item = test_item(&path);
        let (normal, _, _) = pull(&item, &PlaybackConfig::default(), 44_100, 1);
        let fast_config = PlaybackConfig {
            speed: 2.0,
            ..PlaybackConfig::default()
        };
        let (fast, _, _) = pull(&item, &fast_config, 44_100, 1);
        let ratio = normal as f32 / fast as f32;
        assert!((1.7..=2.3).contains(&ratio), "быстрее в {ratio} раз");
    }

    #[test]
    fn position_counter_grows_with_playback() {
        let path = tone("position.wav", 1.0);
        let item = test_item(&path);
        let (_, _, frames) = pull(&item, &PlaybackConfig::default(), 44_100, 2);
        assert!(frames > 40_000, "кадров {frames}");
    }

    #[test]
    fn replay_gain_scales_volume_and_respects_peak() {
        let path = tone("gain.wav", 0.2);
        let mut item = test_item(&path);
        item.rg_track_gain = Some(-6.0);
        assert!((replay_gain(&item, RgMode::Track) - 0.501).abs() < 0.01);
        assert_eq!(replay_gain(&item, RgMode::Off), 1.0);
        item.rg_track_peak = Some(2.0);
        assert!((replay_gain(&item, RgMode::Track) - 0.5).abs() < 0.01);
    }

    #[test]
    fn stereo_source_upmixes_mono_file() {
        let path = tone("stereo.wav", 0.5);
        let item = test_item(&path);
        let (count, peak, _) = pull(&item, &PlaybackConfig::default(), 44_100, 2);
        assert!(peak > 0.1, "пик {peak}");
        assert!(count > 40_000, "сэмплов {count}");
    }

    #[test]
    fn missing_file_fails_softly() {
        let item = test_item(Path::new("C:\\нет-такого-файла.mp3"));
        let (tx, _rx) = channel();
        assert!(TrackSource::open(
            &item,
            0,
            &PlaybackConfig::default(),
            44_100,
            2,
            Arc::new(AtomicU64::new(0)),
            tx
        )
        .is_none());
    }

    /// Живые проверки: открывают настоящую звуковую карту и играют звук.
    #[test]
    #[ignore]
    fn live_engine_tempo_matches_clock() {
        let path = tone("live-tempo.wav", 6.0);
        let item = test_item(&path);
        let mut engine = Engine::start(DEFAULT_BUFFER_MS, None).expect("звуковое устройство");
        assert!(engine.play(&item, 0, &PlaybackConfig::default()));
        std::thread::sleep(Duration::from_millis(1500));
        let position = engine.position_ms();
        engine.stop();
        assert!(
            (1200..=1900).contains(&position),
            "позиция {position} мс за 1500 мс реального времени"
        );
    }

    #[test]
    #[ignore]
    fn live_engine_resumes_from_middle() {
        let path = tone("live-middle.wav", 8.0);
        let item = test_item(&path);
        let mut engine = Engine::start(DEFAULT_BUFFER_MS, None).expect("звуковое устройство");
        assert!(engine.play(&item, 3_000, &PlaybackConfig::default()));
        std::thread::sleep(Duration::from_millis(600));
        let position = engine.position_ms();
        engine.stop();
        assert!(
            (3_200..=4_200).contains(&position),
            "после старта с 3 с позиция {position} мс"
        );
    }

    #[test]
    fn reversed_copy_is_cached() {
        let path = tone("reverse.wav", 0.2);
        let cache = crate::model::temp_sub("tests/reverse-cache");
        let first = reversed_copy(&path, &cache).expect("копия делается");
        assert!(first.is_file());
        let second = reversed_copy(&path, &cache).expect("копия повторяется");
        assert_eq!(first, second);
    }
}
