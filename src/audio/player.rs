use std::{
    collections::VecDeque,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel},
    },
    thread,
    time::Duration,
};

use anyhow::{Context as _, Result, anyhow};
use cpal::{
    ErrorKind,
    traits::{DeviceTrait, StreamTrait},
};
use rtrb::{Consumer, Producer, RingBuffer};
use rubato::{
    Fft, FixedSync, Indexing, Resampler as _, audioadapter_buffers::direct::InterleavedSlice,
};
use symphonia::core::{
    codecs::{
        audio::{
            AudioCodecParameters, AudioDecoder, AudioDecoderOptions,
            well_known::{CODEC_ID_MP3, CODEC_ID_OPUS},
        },
        registry::CodecRegistry,
    },
    common::Tier,
    errors::Error as DecodeError,
    formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType, probe::Hint},
    io::{MediaSource as _, MediaSourceStream},
    meta::MetadataOptions,
    units::{Time, TimeBase},
};

use super::{
    crossfade::Fade,
    device::{OutputDevice, default_device},
    equalizer::{BANDS, Equalizer, Filters},
    file::{AudioFile, Handle},
    level::{Levelling, Loudness},
    mp3, mp4,
};

const CHANNELS: usize = 2;
const RESAMPLE_CHUNK: usize = 1024;
const PREROLL: f64 = 0.1;
const EXACT_SEEK_LIMIT: u64 = 256 * 1024;

static CODECS: LazyLock<CodecRegistry> = LazyLock::new(|| {
    let mut registry = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut registry);
    registry.register_audio_decoder_at_tier::<symphonia_opus::OpusDecoder>(Tier::Fallback);
    registry
});

pub struct Source {
    pub track: u64,
    pub start: Duration,
    pub blend: Duration,
    pub loudness: Loudness,
    pub file: AudioFile,
}

enum Command {
    Load(Source),
    Enqueue(Source),
    ClearQueue,
    Seek(u64, Duration),
}

#[derive(Clone, Copy)]
struct Marker {
    frame: u64,
    track: u64,
    offset: f64,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Loss {
    Disconnected,
    Changed,
}

#[derive(Default)]
struct Shared {
    paused: AtomicBool,
    gain: AtomicU32,
    headroom: AtomicU32,
    bands: [AtomicU32; BANDS],
    levelling: Mutex<Levelling>,
    consumed: AtomicU64,
    produced: AtomicU64,
    flush_to: AtomicU64,
    idle: AtomicBool,
    markers: Mutex<VecDeque<Marker>>,
    error: Mutex<Option<String>>,
    loss: Mutex<Option<Loss>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    pub track: Option<u64>,
    pub position: Duration,
    pub finished: bool,
}

pub struct Player {
    commands: Sender<Command>,
    shared: Arc<Shared>,
    rate: u32,
    device: Option<OutputDevice>,
    active: Vec<Handle>,
    _stream: Option<cpal::Stream>,
}

impl Player {
    pub fn open(wanted: Option<&OutputDevice>) -> Result<Self> {
        if let Some(wanted) = wanted
            && let Some(device) = wanted.find()
            && let Ok(mut player) = Self::start(device)
        {
            player.device = Some(wanted.clone());
            return Ok(player);
        }
        Self::start(default_device()?)
    }

    fn start(device: cpal::Device) -> Result<Self> {
        let config = device.default_output_config()?.config();
        let channels = config.channels as usize;
        let (mut player, mut output) = Self::with_output(config.sample_rate);
        let shared = player.shared.clone();
        let stream = device.build_output_stream(
            config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| output.fill(data, channels),
            move |error| match error.kind() {
                ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied => {}
                ErrorKind::DeviceNotAvailable => {
                    *shared.loss.lock().unwrap() = Some(Loss::Disconnected);
                }
                ErrorKind::StreamInvalidated => {
                    shared.loss.lock().unwrap().get_or_insert(Loss::Changed);
                }
                _ => *shared.error.lock().unwrap() = Some(error.to_string()),
            },
            None,
        )?;
        stream.play()?;
        player._stream = Some(stream);
        Ok(player)
    }

    pub fn with_output(rate: u32) -> (Self, Output) {
        let shared = Arc::new(Shared {
            idle: AtomicBool::new(true),
            gain: AtomicU32::new(1f32.to_bits()),
            headroom: AtomicU32::new(1f32.to_bits()),
            ..Default::default()
        });
        let (producer, consumer) = RingBuffer::new(rate as usize * CHANNELS);
        let (commands, receiver) = channel();
        let engine = Engine {
            rate,
            producer,
            commands: receiver,
            shared: shared.clone(),
            current: None,
            queue: VecDeque::new(),
            resampler: None,
            held: VecDeque::new(),
            fade: None,
        };
        thread::Builder::new()
            .name("decoder".into())
            .spawn(move || engine.run())
            .expect("failed to spawn decoder thread");
        let output = Output {
            consumer,
            shared: shared.clone(),
            filters: Filters::new(rate),
            gain: 1.,
        };
        let player = Self {
            commands,
            shared,
            rate,
            device: None,
            active: Vec::new(),
            _stream: None,
        };
        (player, output)
    }

    pub fn device(&self) -> Option<&OutputDevice> {
        self.device.as_ref()
    }

    pub fn reopen(&mut self, device: Option<&OutputDevice>) -> Result<()> {
        let player = Self::open(device)?;
        let (from, to) = (&self.shared, &player.shared);
        let gain = from.gain.load(Ordering::Acquire);
        to.gain.store(gain, Ordering::Release);
        player.set_levelling(*from.levelling.lock().unwrap());
        *self = player;
        Ok(())
    }

    pub fn load(&mut self, source: Source) {
        self.cancel_active();
        self.shared.idle.store(false, Ordering::Release);
        self.set_paused(false);
        let input = self.register(source);
        self.commands.send(Command::Load(input)).ok();
    }

    pub fn enqueue(&mut self, source: Source) {
        self.shared.idle.store(false, Ordering::Release);
        let input = self.register(source);
        self.commands.send(Command::Enqueue(input)).ok();
    }

    pub fn clear_queue(&self) {
        self.commands.send(Command::ClearQueue).ok();
    }

    pub fn seek(&self, track: u64, position: Duration) {
        self.shared.idle.store(false, Ordering::Release);
        self.commands.send(Command::Seek(track, position)).ok();
    }

    pub fn set_volume(&self, volume: f32) {
        let gain = volume.clamp(0., 1.).powi(3);
        self.shared.gain.store(gain.to_bits(), Ordering::Release);
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.shared.gain.load(Ordering::Acquire)).cbrt()
    }

    pub fn set_equalizer(&self, equalizer: &Equalizer) {
        for (band, value) in self.shared.bands.iter().zip(equalizer.bands()) {
            band.store(value.to_bits(), Ordering::Release);
        }
        let headroom = equalizer.headroom(self.rate);
        self.shared
            .headroom
            .store(headroom.to_bits(), Ordering::Release);
    }

    pub fn set_levelling(&self, levelling: Levelling) {
        *self.shared.levelling.lock().unwrap() = levelling;
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Release);
    }

    pub fn is_paused(&self) -> bool {
        self.shared.paused.load(Ordering::Acquire)
    }

    pub fn take_error(&self) -> Option<String> {
        self.shared.error.lock().unwrap().take()
    }

    pub fn take_loss(&self) -> Option<Loss> {
        self.shared.loss.lock().unwrap().take()
    }

    pub fn snapshot(&self) -> Snapshot {
        let mut markers = self.shared.markers.lock().unwrap();
        let consumed = self.shared.consumed.load(Ordering::Acquire);
        while markers.len() > 1 && markers[1].frame <= consumed {
            markers.pop_front();
        }
        let marker = markers.front().filter(|marker| marker.frame <= consumed);
        Snapshot {
            track: marker.map(|marker| marker.track),
            position: marker.map_or(Duration::ZERO, |marker| {
                let elapsed = (consumed - marker.frame) as f64 / self.rate as f64;
                Duration::from_secs_f64((marker.offset + elapsed).max(0.))
            }),
            finished: self.shared.idle.load(Ordering::Acquire)
                && consumed >= self.shared.produced.load(Ordering::Acquire),
        }
    }

    fn register(&mut self, source: Source) -> Source {
        self.active.push(source.file.handle());
        if self.active.len() > 3 {
            drop(self.active.remove(0));
        }
        source
    }

    fn cancel_active(&mut self) {
        for file in self.active.drain(..) {
            file.cancel();
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.cancel_active();
    }
}

pub struct Output {
    consumer: Consumer<f32>,
    shared: Arc<Shared>,
    filters: Filters,
    gain: f32,
}

impl Output {
    pub fn fill(&mut self, data: &mut [f32], channels: usize) {
        data.fill(0.);
        let mut consumed = self.shared.consumed.load(Ordering::Relaxed);
        let stale = self
            .shared
            .flush_to
            .load(Ordering::Acquire)
            .saturating_sub(consumed) as usize;
        if stale > 0 {
            consumed += take(&mut self.consumer, stale, |_, _| {}) as u64;
            self.shared.consumed.store(consumed, Ordering::Release);
        }
        if self.shared.paused.load(Ordering::Acquire) {
            return;
        }

        let frames = data.len() / channels;
        let load = |value: &AtomicU32| f32::from_bits(value.load(Ordering::Acquire));
        let target = load(&self.shared.gain) * load(&self.shared.headroom);
        self.filters.follow(&self.shared.bands);
        let filters = &mut self.filters;
        let start = self.gain;
        let step = (target - start) / frames.max(1) as f32;
        self.gain = target;
        let taken = take(&mut self.consumer, frames, |index, frame| {
            let [left, right] = filters.apply(frame);
            let gain = start + step * (index + 1) as f32;
            let [left, right] = [left * gain, right * gain];
            let frame = &mut data[index * channels..][..channels];
            if channels == 1 {
                frame[0] = (left + right) * 0.5;
            } else {
                frame[0] = left;
                frame[1] = right;
            }
        });
        self.shared
            .consumed
            .store(consumed + taken as u64, Ordering::Release);
    }
}

fn take(
    consumer: &mut Consumer<f32>,
    frames: usize,
    mut each: impl FnMut(usize, [f32; CHANNELS]),
) -> usize {
    let frames = frames.min(consumer.slots() / CHANNELS);
    if let Ok(chunk) = consumer.read_chunk(frames * CHANNELS) {
        let mut samples = chunk.into_iter();
        for index in 0..frames {
            if let (Some(left), Some(right)) = (samples.next(), samples.next()) {
                each(index, [left, right]);
            }
        }
    }
    frames
}

enum Interrupt {
    Command(Command),
    Closed,
}

struct Engine {
    rate: u32,
    producer: Producer<f32>,
    commands: Receiver<Command>,
    shared: Arc<Shared>,
    current: Option<Decoding>,
    queue: VecDeque<Source>,
    resampler: Option<Resampler>,
    held: VecDeque<f32>,
    fade: Option<Fade>,
}

impl Engine {
    fn run(mut self) {
        let mut pending = None;
        loop {
            let interrupt = match pending.take() {
                Some(interrupt) => Some(interrupt),
                None if self.current.is_some() || !self.queue.is_empty() => {
                    match self.commands.try_recv() {
                        Ok(command) => Some(Interrupt::Command(command)),
                        Err(TryRecvError::Disconnected) => Some(Interrupt::Closed),
                        Err(TryRecvError::Empty) => None,
                    }
                }
                None => {
                    pending = self.drain().and_then(|()| self.emit(Vec::new())).err();
                    if pending.is_some() || !self.queue.is_empty() {
                        continue;
                    }
                    self.shared.idle.store(true, Ordering::Release);
                    match self.commands.recv() {
                        Ok(command) => {
                            self.shared.idle.store(false, Ordering::Release);
                            Some(Interrupt::Command(command))
                        }
                        Err(_) => Some(Interrupt::Closed),
                    }
                }
            };
            match interrupt {
                Some(Interrupt::Closed) => return,
                Some(Interrupt::Command(command)) => self.handle(command),
                None => pending = self.advance().err(),
            }
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Load(input) => {
                self.flush();
                self.current = None;
                self.queue.clear();
                self.queue.push_back(input);
                self.shared.error.lock().unwrap().take();
            }
            Command::Enqueue(input) => self.queue.push_back(input),
            Command::ClearQueue => self.queue.clear(),
            Command::Seek(track, position) => {
                let Some(current) = self.current.as_mut().filter(|it| it.track == track) else {
                    return;
                };
                match current.seek(position) {
                    Ok(()) => {
                        self.flush();
                        self.mark(track, position.as_secs_f64());
                    }
                    Err(error) => self.fail(error),
                }
            }
        }
    }

    fn advance(&mut self) -> Result<(), Interrupt> {
        if self.current.is_none() {
            if self.queue.front().is_some_and(|next| !next.blend.is_zero()) {
                self.drain()?;
            }
            let Some(input) = self.queue.pop_front() else {
                return Ok(());
            };
            if !input.blend.is_zero() {
                self.fade = Fade::new(self.held.drain(..).collect());
            }
            let (track, start) = (input.track, input.start);
            let opened = Decoding::open(input).and_then(|mut decoding| {
                if !start.is_zero() {
                    decoding.seek(start)?;
                }
                Ok(decoding)
            });
            match opened {
                Ok(decoding) => {
                    self.current = Some(decoding);
                    if !start.is_zero() {
                        self.mark(track, start.as_secs_f64());
                    }
                }
                Err(error) => self.fail(error),
            }
            return Ok(());
        }

        let current = self.current.as_mut().unwrap();
        let track = current.track;
        let starting = !std::mem::replace(&mut current.started, true);
        match current.next() {
            Ok(Some((mut samples, rate))) => {
                current.level(&mut samples, *self.shared.levelling.lock().unwrap());
                if self
                    .resampler
                    .as_ref()
                    .is_some_and(|resampler| resampler.from != rate)
                {
                    self.drain()?;
                }
                if rate != self.rate && self.resampler.is_none() {
                    match Resampler::new(rate, self.rate) {
                        Ok(resampler) => self.resampler = Some(resampler),
                        Err(error) => {
                            self.fail(error);
                            return Ok(());
                        }
                    }
                }
                if starting {
                    self.mark(track, 0.);
                }
                match &mut self.resampler {
                    Some(resampler) => match resampler.process(&samples) {
                        Ok(output) => self.emit(output),
                        Err(error) => {
                            self.fail(error);
                            Ok(())
                        }
                    },
                    None => self.emit(samples),
                }
            }
            Ok(None) => {
                self.current = None;
                if self.fade.is_none() {
                    return Ok(());
                }
                self.drain()?;
                let rest = self.fade.take().map(Fade::rest);
                self.emit(rest.unwrap_or_default())
            }
            Err(error) => {
                self.fail(error);
                Ok(())
            }
        }
    }

    fn drain(&mut self) -> Result<(), Interrupt> {
        let Some(mut resampler) = self.resampler.take() else {
            return Ok(());
        };
        match resampler.finish() {
            Ok(output) => self.emit(output),
            Err(error) => {
                self.fail(error);
                Ok(())
            }
        }
    }

    fn emit(&mut self, mut samples: Vec<f32>) -> Result<(), Interrupt> {
        if let Some(fade) = &mut self.fade {
            fade.mix(&mut samples);
            if fade.is_over() {
                self.fade = None;
            }
        }
        let blend = self.queue.front().map_or(Duration::ZERO, |next| next.blend);
        let wanted = (blend.as_secs_f64() * self.rate as f64) as usize * CHANNELS;
        if wanted == 0 && self.held.is_empty() {
            return self.push(&samples);
        }
        let steady = samples.len() / CHANNELS / 2 * CHANNELS;
        self.held.extend(samples);
        let ready = match wanted {
            0 => self.held.len(),
            _ => self.held.len().saturating_sub(wanted).max(steady),
        };
        let ready: Vec<_> = self.held.drain(..ready).collect();
        self.push(&ready)
    }

    fn push(&mut self, mut samples: &[f32]) -> Result<(), Interrupt> {
        while !samples.is_empty() {
            let slots = self.producer.slots() / CHANNELS * CHANNELS;
            let count = slots.min(samples.len());
            if count == 0 {
                match self.commands.recv_timeout(Duration::from_millis(10)) {
                    Ok(Command::Enqueue(input)) => self.queue.push_back(input),
                    Ok(Command::ClearQueue) => self.queue.clear(),
                    Ok(command) => return Err(Interrupt::Command(command)),
                    Err(RecvTimeoutError::Disconnected) => return Err(Interrupt::Closed),
                    Err(RecvTimeoutError::Timeout) => {}
                }
                continue;
            }
            let (now, rest) = samples.split_at(count);
            self.producer.push_entire_slice(now).ok();
            self.shared
                .produced
                .fetch_add((count / CHANNELS) as u64, Ordering::Release);
            samples = rest;
        }
        Ok(())
    }

    fn flush(&mut self) {
        self.resampler = None;
        self.held.clear();
        self.fade = None;
        self.shared.markers.lock().unwrap().clear();
        self.shared.flush_to.store(
            self.shared.produced.load(Ordering::Relaxed),
            Ordering::Release,
        );
    }

    fn mark(&mut self, track: u64, offset: f64) {
        let queued = self.resampler.as_ref().map_or(0, Resampler::outstanding);
        let held = (self.held.len() / CHANNELS) as u64;
        self.shared.markers.lock().unwrap().push_back(Marker {
            frame: self.shared.produced.load(Ordering::Relaxed) + queued + held,
            track,
            offset,
        });
    }

    fn fail(&mut self, error: anyhow::Error) {
        self.current = None;
        *self.shared.error.lock().unwrap() = Some(format!("{error:#}"));
    }
}

struct Decoding {
    track: u64,
    started: bool,
    seekable: bool,
    file: AudioFile,
    loudness: Loudness,
    gain: Option<f32>,
    params: AudioCodecParameters,
    lead: f64,
    total: Option<f64>,
    shift: Option<f64>,
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: TimeBase,
    delay: Option<f64>,
    end: Option<f64>,
    skip_until: Option<f64>,
    raw: Vec<f32>,
}

impl Decoding {
    fn open(mut input: Source) -> Result<Self> {
        let file = input.file.reopen();
        let seekable = input.file.is_seekable();
        let trim = mp4::read_trim(&mut input.file)?;
        let stream = MediaSourceStream::new(Box::new(input.file), Default::default());
        let format = symphonia::default::get_probe()
            .probe(
                &Hint::new(),
                stream,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .context("unrecognised audio format")?;
        let track = format
            .default_track(TrackType::Audio)
            .context("no audio track")?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|params| params.audio())
            .context("unknown codec")?;
        let params = params.clone();
        let decoder = make_decoder(&params, true)?;
        let time_base = track
            .time_base
            .or_else(|| params.sample_rate.and_then(TimeBase::try_from_recip))
            .context("track has no time base")?;
        let delay = if params.codec == CODEC_ID_OPUS {
            Some(track.delay.unwrap_or_default() as f64 / 48_000.)
        } else {
            trim.map(|trim| trim.delay)
        };
        let length = track
            .duration
            .map(|duration| time_base.calc_duration_saturating(duration).as_secs_f64());
        let end = trim.and_then(|trim| {
            trim.end
                .filter(|end| length.is_none_or(|length| length - end > trim.precision))
                .or(length)
        });
        let start_padding = track.delay.unwrap_or_default();
        let frames = track
            .num_frames
            .map(|frames| frames + start_padding as u64 + track.padding.unwrap_or_default() as u64);
        let rate = params.sample_rate.map(|rate| rate as f64);
        Ok(Self {
            track: input.track,
            started: false,
            track_id: track.id,
            seekable,
            file,
            loudness: input.loudness,
            gain: None,
            lead: rate.map_or(0., |rate| start_padding as f64 / rate),
            total: frames.zip(rate).map(|(frames, rate)| frames as f64 / rate),
            shift: None,
            params,
            time_base,
            decoder,
            format,
            skip_until: delay.map(|_| 0.),
            delay,
            end,
            raw: Vec::new(),
        })
    }

    fn next(&mut self) -> Result<Option<(Vec<f32>, u32)>> {
        loop {
            let Some(packet) = self.format.next_packet()? else {
                return Ok(None);
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let buffer = match self.decoder.decode(&packet) {
                Ok(buffer) => buffer,
                Err(DecodeError::DecodeError(_)) => continue,
                Err(error) => return Err(error.into()),
            };
            let rate = buffer.spec().rate();
            let channels = buffer.spec().channels().count();
            buffer.copy_to_vec_interleaved(&mut self.raw);

            let start = self
                .time_base
                .calc_time_saturating(packet.pts)
                .as_secs_f64()
                + self.shift.unwrap_or_default();
            if self.delay.is_some() {
                let padding = packet.trim_end.get() as usize * channels;
                self.raw.truncate(self.raw.len().saturating_sub(padding));
            }
            if let Some(end) = self.end {
                let valid = ((end - start).max(0.) * rate as f64).round() as usize;
                self.raw.truncate(valid.saturating_mul(channels));
            }
            let mut frames = self.raw.len() / channels;
            let mut skip = 0;
            if let Some(target) = self.skip_until {
                let start = start - self.delay.unwrap_or_default();
                skip = ((target - start).max(0.) * rate as f64).round() as usize;
                if skip < frames {
                    self.skip_until = None;
                }
                skip = skip.min(frames);
            }
            frames -= skip;
            if frames == 0 {
                continue;
            }
            let samples = self.raw[skip * channels..]
                .chunks_exact(channels)
                .flat_map(downmix)
                .collect();
            return Ok(Some((samples, rate)));
        }
    }

    fn level(&mut self, samples: &mut [f32], levelling: Levelling) {
        let target = self.loudness.gain(levelling);
        let start = self.gain.replace(target).unwrap_or(target);
        let step = (target - start) / (samples.len() / CHANNELS) as f32;
        for (index, sample) in samples.iter_mut().enumerate() {
            *sample *= start + step * (index / CHANNELS + 1) as f32;
        }
    }

    fn seek(&mut self, position: Duration) -> Result<()> {
        let seconds = position.as_secs_f64();
        if !self.seekable {
            *self = Self::open(Source {
                track: self.track,
                start: Duration::ZERO,
                blend: Duration::ZERO,
                loudness: self.loudness,
                file: self.file.reopen(),
            })?;
        }
        if !self.seekable {
            self.skip_until = Some(seconds);
            self.started = true;
            return Ok(());
        }
        let start = (seconds + self.delay.unwrap_or_default() - PREROLL).max(0.);
        if !self.jump(start)? {
            if self.shift.take().is_some() {
                self.decoder = make_decoder(&self.params, true)?;
                self.seek_to(SeekMode::Accurate, -self.lead)?;
            }
            self.seek_to(SeekMode::Accurate, start)?;
        }
        self.decoder.reset();
        self.skip_until = Some(seconds);
        self.started = true;
        Ok(())
    }

    fn jump(&mut self, start: f64) -> Result<bool> {
        let Some(total) = self.total.filter(|_| self.params.codec == CODEC_ID_MP3) else {
            return Ok(false);
        };
        let Some(index) = mp3::Index::read(&self.file.handle()) else {
            return Ok(false);
        };
        let byte = index.byte_at((start + self.lead) / total);
        if self.file.handle().missing_before(byte) <= EXACT_SEEK_LIMIT {
            return Ok(false);
        }
        let linear = index.linear_fraction(byte) * total - self.lead;
        if self.seek_to(SeekMode::Coarse, linear).is_err() {
            return Ok(false);
        }
        self.decoder = make_decoder(&self.params, false)?;
        self.shift = Some(start - linear);
        Ok(true)
    }

    fn seek_to(&mut self, mode: SeekMode, seconds: f64) -> Result<()> {
        let time = Time::try_from_secs_f64(seconds).ok_or_else(|| anyhow!("invalid position"))?;
        let track_id = Some(self.track_id);
        self.format
            .seek(mode, SeekTo::Time { time, track_id })
            .context("seek failed")?;
        Ok(())
    }
}

fn make_decoder(params: &AudioCodecParameters, gapless: bool) -> Result<Box<dyn AudioDecoder>> {
    CODECS
        .make_audio_decoder(params, &AudioDecoderOptions::default().gapless(gapless))
        .context("unsupported codec")
}

fn downmix(frame: &[f32]) -> [f32; CHANNELS] {
    match *frame {
        [mono] => [mono, mono],
        [left, right] => [left, right],
        [left, right, center, _, ref rest @ ..] => {
            let side = |index: usize| rest.get(index).copied().unwrap_or(0.);
            [
                (left + 0.707 * center + 0.707 * side(0)) * 0.414,
                (right + 0.707 * center + 0.707 * side(1)) * 0.414,
            ]
        }
        [left, right, ..] => [left, right],
        [] => [0., 0.],
    }
}

struct Resampler {
    from: u32,
    ratio: f64,
    inner: Fft<f32>,
    input: Vec<f32>,
    received: u64,
    emitted: u64,
    delay: usize,
}

impl Resampler {
    fn new(from: u32, to: u32) -> Result<Self> {
        let inner = Fft::new(
            from as usize,
            to as usize,
            RESAMPLE_CHUNK,
            CHANNELS,
            FixedSync::Input,
        )?;
        Ok(Self {
            from,
            ratio: to as f64 / from as f64,
            delay: inner.output_delay(),
            inner,
            input: Vec::new(),
            received: 0,
            emitted: 0,
        })
    }

    fn expected(&self) -> u64 {
        (self.received as f64 * self.ratio).round() as u64
    }

    fn outstanding(&self) -> u64 {
        self.expected().saturating_sub(self.emitted)
    }

    fn process(&mut self, samples: &[f32]) -> Result<Vec<f32>> {
        self.input.extend_from_slice(samples);
        self.received += (samples.len() / CHANNELS) as u64;
        let mut output = Vec::new();
        let mut used = 0;
        loop {
            let needed = self.inner.input_frames_next();
            if self.input.len() / CHANNELS - used < needed {
                break;
            }
            self.step(used, needed, &mut output)?;
            used += needed;
        }
        self.input.drain(..used * CHANNELS);
        self.emitted += (output.len() / CHANNELS) as u64;
        Ok(output)
    }

    fn finish(&mut self) -> Result<Vec<f32>> {
        let mut output = Vec::new();
        let target = self.outstanding() as usize;
        let mut remaining = self.input.len() / CHANNELS;
        while output.len() / CHANNELS < target {
            self.step(0, remaining, &mut output)?;
            self.input.clear();
            remaining = 0;
        }
        output.truncate(target * CHANNELS);
        self.emitted += target as u64;
        Ok(output)
    }

    fn step(&mut self, offset: usize, frames: usize, output: &mut Vec<f32>) -> Result<()> {
        let input = InterleavedSlice::new(&self.input[offset * CHANNELS..], CHANNELS, frames)?;
        let indexing = Indexing {
            input_offset: 0,
            output_offset: 0,
            partial_len: (frames < self.inner.input_frames_next()).then_some(frames),
            active_channels_mask: None,
        };
        let chunk = self.inner.process(&input, Some(&indexing))?.take_data();
        let skip = self.delay.min(chunk.len() / CHANNELS);
        self.delay -= skip;
        output.extend_from_slice(&chunk[skip * CHANNELS..]);
        Ok(())
    }
}
