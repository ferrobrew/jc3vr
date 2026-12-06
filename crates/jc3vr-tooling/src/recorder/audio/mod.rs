//! Default-output loopback audio for a local take: WASAPI frames on the take's sample timeline.
//!
//! The capture thread opens the default output for shared-mode loopback, normalises its packets to
//! [`AudioChunk`]s, and places them by capture time so gaps become silence. A bounded queue feeds
//! the encoder from the video writer thread. Stopping joins the worker; no capture thread outlives
//! the value.

mod timeline;

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Media::Audio::{
            AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR,
            AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient,
            IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, WAVE_FORMAT_PCM,
            WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eConsole, eRender,
        },
        System::{
            Com::{
                CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
                CoUninitialize, STGM_READ,
                StructuredStorage::{PropVariantClear, PropVariantToStringAlloc},
            },
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
        },
    },
    core::GUID,
};

use crate::recorder::audio::timeline::Timeline;

const OPEN_TIMEOUT: Duration = Duration::from_secs(5);
const BUFFER_100NS: i64 = 2_000_000;
const CAPTURE_POLL: Duration = Duration::from_millis(10);
const QUEUE_CAPACITY: usize = 256;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
const SUBTYPE_IEEE_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
const SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SampleFormat {
    F32,
    S16,
    S24,
    S32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Format {
    pub(crate) rate: u32,
    pub(crate) channels: u16,
    pub(crate) sample: SampleFormat,
    pub(crate) block_align: usize,
    pub(crate) channel_mask: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Samples {
    Pcm(Vec<u8>),
    Silence(u64),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AudioChunk {
    pub(crate) start_frame: u64,
    pub(crate) samples: Samples,
}

pub(crate) struct AudioInput {
    description: String,
    format: Format,
    chunks: Receiver<AudioChunk>,
    error: Arc<Mutex<Option<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl AudioInput {
    pub(crate) fn start(origin_100ns: i64) -> Result<Self, String> {
        let (opened_tx, opened_rx) = mpsc::sync_channel(1);
        let (chunks_tx, chunks) = mpsc::sync_channel(QUEUE_CAPACITY);
        let stop = Arc::new(AtomicBool::new(false));
        let error = Arc::new(Mutex::new(None));
        let thread_stop = Arc::clone(&stop);
        let thread_error = Arc::clone(&error);
        let thread = thread::Builder::new()
            .name("jc3vr-audio".into())
            .spawn(move || {
                worker(
                    origin_100ns,
                    opened_tx,
                    chunks_tx,
                    thread_stop,
                    thread_error,
                )
            })
            .map_err(|e| format!("audio: could not spawn capture thread: {e}"))?;
        match opened_rx.recv_timeout(OPEN_TIMEOUT) {
            Ok(Ok((name, format))) => Ok(Self {
                description: format!(
                    "loopback of {name}, {} Hz, {} channels",
                    format.rate, format.channels
                ),
                format,
                chunks,
                error,
                stop,
                thread: Some(thread),
            }),
            result => {
                stop.store(true, Ordering::Release);
                // The worker can still be inside a COM call after the timeout.
                let _ = thread.join();
                Err(match result {
                    Ok(Err(error)) => error,
                    Err(error) => format!("audio: capture did not open: {error}"),
                    Ok(Ok(_)) => unreachable!(),
                })
            }
        }
    }

    pub(crate) fn description(&self) -> &str {
        &self.description
    }
    pub(crate) fn format(&self) -> Format {
        self.format
    }
    pub(crate) fn try_recv(&self) -> Result<AudioChunk, TryRecvError> {
        self.chunks.try_recv()
    }
    pub(crate) fn error(&self) -> Option<String> {
        self.error.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(crate) fn stop(&mut self) -> bool {
        self.stop.store(true, Ordering::Release);
        if self.thread.is_none() {
            return true;
        }
        if self.thread.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
            true
        } else {
            false
        }
    }
}

impl Drop for AudioInput {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn worker(
    origin: i64,
    opened: SyncSender<Result<(String, Format), String>>,
    chunks: SyncSender<AudioChunk>,
    stop: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
) {
    // SAFETY: COM is initialized and uninitialized on this worker thread.
    if let Err(e) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok() {
        let _ = opened.send(Err(format!("audio: could not initialize COM: {e}")));
        return;
    }
    {
        // SAFETY: COM is initialized on this thread.
        match unsafe { Loopback::open() } {
            Ok(loopback) => {
                // SAFETY: the initialized audio client belongs to this thread.
                match unsafe { loopback.client.Start() } {
                    Ok(()) => {
                        if opened
                            .send(Ok((loopback.name.clone(), loopback.format)))
                            .is_ok()
                            && let Err(e) = loopback.run(origin, &chunks, &stop)
                        {
                            *error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
                        }
                        // SAFETY: the client was started on this thread.
                        let _ = unsafe { loopback.client.Stop() };
                    }
                    Err(e) => {
                        let _ = opened.send(Err(format!("audio: could not start loopback: {e}")));
                    }
                }
            }
            Err(e) => {
                let _ = opened.send(Err(e));
            }
        }
    }
    // SAFETY: all COM objects are released before uninitialization.
    unsafe { CoUninitialize() };
}

fn emit(chunks: &SyncSender<AudioChunk>, start_frame: u64, samples: Samples) -> Result<(), String> {
    chunks
        .try_send(AudioChunk {
            start_frame,
            samples,
        })
        .map_err(|error| match error {
            TrySendError::Full(_) => "audio: capture queue overflowed".to_owned(),
            TrySendError::Disconnected(_) => "audio: capture consumer disconnected".to_owned(),
        })
}

impl Loopback {
    fn run(
        &self,
        origin: i64,
        chunks: &SyncSender<AudioChunk>,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let mut timeline = Timeline::new(self.format.rate);
        loop {
            self.drain(chunks, &mut timeline, origin)?;
            let now = frames_since(origin, clock_100ns(), self.format.rate);
            let start = timeline.written();
            let silence = if stop.load(Ordering::Acquire) {
                timeline.finish_to(now)
            } else {
                timeline.fill_to(now)
            };
            if silence > 0 {
                emit(chunks, start, Samples::Silence(silence))?;
            }
            if stop.load(Ordering::Acquire) {
                return Ok(());
            }
            thread::sleep(CAPTURE_POLL);
        }
    }

    fn drain(
        &self,
        chunks: &SyncSender<AudioChunk>,
        timeline: &mut Timeline,
        origin: i64,
    ) -> Result<(), String> {
        let block = self.format.block_align;
        // SAFETY: every acquired buffer is copied before it is released on this thread.
        unsafe {
            while self
                .capture
                .GetNextPacketSize()
                .map_err(|e| format!("audio: packet query: {e}"))?
                > 0
            {
                let mut data = std::ptr::null_mut();
                let mut frames = 0u32;
                let mut flags = 0u32;
                let mut position = 0u64;
                self.capture
                    .GetBuffer(
                        &mut data,
                        &mut frames,
                        &mut flags,
                        None,
                        Some(&mut position),
                    )
                    .map_err(|e| format!("audio: get buffer: {e}"))?;
                let timestamped =
                    flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 == 0 && position != 0;
                let packet_start = timestamped.then(|| {
                    frames_since(
                        origin,
                        position.min(i64::MAX as u64) as i64,
                        self.format.rate,
                    )
                });
                let before_origin = if timestamped && position < origin.max(0) as u64 {
                    let elapsed = origin as u64 - position;
                    (u128::from(elapsed) * u128::from(self.format.rate))
                        .div_ceil(10_000_000)
                        .min(u128::from(frames)) as u64
                } else {
                    0
                };
                let start = timeline.written();
                let placement = timeline.place(packet_start, u64::from(frames) - before_origin);
                let skip = (placement.skip + before_origin) as usize * block;
                let len = frames as usize * block;
                let mut result = Ok(());
                if placement.silence > 0 {
                    result = emit(chunks, start, Samples::Silence(placement.silence));
                }
                if result.is_ok() && skip < len {
                    let samples = if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                        Samples::Silence(u64::from(frames) - placement.skip - before_origin)
                    } else if data.is_null() {
                        self.capture
                            .ReleaseBuffer(frames)
                            .map_err(|e| format!("audio: release buffer: {e}"))?;
                        return Err("audio: non-silent packet has no data".into());
                    } else {
                        Samples::Pcm(std::slice::from_raw_parts(data, len)[skip..].to_vec())
                    };
                    result = emit(chunks, start + placement.silence, samples);
                }
                self.capture
                    .ReleaseBuffer(frames)
                    .map_err(|e| format!("audio: release buffer: {e}"))?;
                result?;
            }
        }
        Ok(())
    }
}
fn sample_format(tag: u16, bits: u16, sub_format: Option<GUID>) -> Result<SampleFormat, String> {
    let float = match (tag, sub_format) {
        (WAVE_FORMAT_IEEE_FLOAT, _) => true,
        (WAVE_FORMAT_EXTENSIBLE, Some(sub)) if sub == SUBTYPE_IEEE_FLOAT => true,
        (WAVE_FORMAT_EXTENSIBLE, Some(sub)) if sub == SUBTYPE_PCM => false,
        (tag, _) if u32::from(tag) == WAVE_FORMAT_PCM => false,
        (tag, sub) => {
            return Err(format!(
                "audio: the mix format (tag {tag:#x}, sub-format {sub:?}) is not PCM or float"
            ));
        }
    };
    match (float, bits) {
        (true, 32) => Ok(SampleFormat::F32),
        (false, 16) => Ok(SampleFormat::S16),
        (false, 24) => Ok(SampleFormat::S24),
        (false, 32) => Ok(SampleFormat::S32),
        _ => Err(format!(
            "audio: {bits}-bit {} samples are not supported",
            if float { "float" } else { "integer" }
        )),
    }
}
struct Loopback {
    name: String,
    format: Format,
    client: IAudioClient,
    capture: IAudioCaptureClient,
}

impl Loopback {
    unsafe fn open() -> Result<Self, String> {
        let fail = |step: &str, error: windows::core::Error| {
            format!("audio: could not {step} for loopback: {error}")
        };
        // SAFETY: COM calls on an initialized thread, with the mix format freed after use.
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| fail("enumerate the audio devices", e))?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|e| fail("find the default output", e))?;
            let name = friendly_name(&device).unwrap_or_else(|| "the default output".to_owned());
            let client: IAudioClient = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| fail("activate the default output", e))?;
            let mix = client
                .GetMixFormat()
                .map_err(|e| fail("read the default output's mix format", e))?;
            let format = read_format(mix);
            let initialized = format.as_ref().ok().map(|_| {
                client.Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_LOOPBACK,
                    BUFFER_100NS,
                    0,
                    mix,
                    None,
                )
            });
            CoTaskMemFree(Some(mix.cast()));
            let format = format?;
            if let Some(Err(error)) = initialized {
                return Err(format!(
                    "audio: {name} does not offer loopback (Wine has it for PulseAudio from \
                     9.12): {error}"
                ));
            }
            let capture: IAudioCaptureClient = client
                .GetService()
                .map_err(|e| fail("get the capture client", e))?;
            Ok(Self {
                name,
                format,
                client,
                capture,
            })
        }
    }
}
unsafe fn read_format(format: *const WAVEFORMATEX) -> Result<Format, String> {
    // SAFETY: per the contract; the structures are packed, so they are read unaligned.
    let wave = unsafe { std::ptr::read_unaligned(format) };
    if wave.wFormatTag == WAVE_FORMAT_EXTENSIBLE
        && usize::from(wave.cbSize)
            < std::mem::size_of::<WAVEFORMATEXTENSIBLE>() - std::mem::size_of::<WAVEFORMATEX>()
    {
        return Err("audio: truncated extensible mix format".into());
    }
    let extensible = (wave.wFormatTag == WAVE_FORMAT_EXTENSIBLE).then(|| {
        // SAFETY: an extensible format's tag guarantees the longer structure.
        unsafe { std::ptr::read_unaligned(format.cast::<WAVEFORMATEXTENSIBLE>()) }
    });
    let sample = sample_format(
        wave.wFormatTag,
        wave.wBitsPerSample,
        extensible.as_ref().map(|format| format.SubFormat),
    )?;
    if let Some(extensible) = extensible.as_ref() {
        // SAFETY: PCM and IEEE float formats use this union member.
        let valid_bits = unsafe { extensible.Samples.wValidBitsPerSample };
        if valid_bits != 0 && valid_bits > wave.wBitsPerSample {
            return Err("audio: invalid number of valid sample bits".into());
        }
        if sample == SampleFormat::F32 && valid_bits != 0 && valid_bits != 32 {
            return Err("audio: invalid float sample width".into());
        }
    }
    let channel_mask = extensible.as_ref().map_or(0, |format| format.dwChannelMask);
    let bytes = usize::from(wave.wBitsPerSample) / 8;
    if wave.nSamplesPerSec == 0
        || wave.nChannels == 0
        || usize::from(wave.nBlockAlign) != bytes * usize::from(wave.nChannels)
    {
        return Err("audio: invalid or padded mix format".into());
    }
    Ok(Format {
        rate: wave.nSamplesPerSec,
        channels: wave.nChannels,
        sample,
        block_align: usize::from(wave.nBlockAlign),
        channel_mask,
    })
}

unsafe fn friendly_name(device: &IMMDevice) -> Option<String> {
    // SAFETY: COM calls on an initialized thread; the property value and its string are freed.
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let mut value = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
        let text = PropVariantToStringAlloc(&value).ok();
        let _ = PropVariantClear(&mut value);
        let text = text?;
        let name = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        name
    }
}

pub(crate) fn clock_100ns() -> i64 {
    let mut count = 0i64;
    let mut frequency = 0i64;
    // SAFETY: plain out-parameter reads; both succeed on every supported Windows.
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
        let _ = QueryPerformanceFrequency(&mut frequency);
    }
    if frequency <= 0 {
        return 0;
    }
    (i128::from(count) * 10_000_000 / i128::from(frequency)) as i64
}

fn frames_since(origin: i64, time: i64, rate: u32) -> u64 {
    let elapsed = time.saturating_sub(origin).max(0);
    (i128::from(elapsed) * i128::from(rate) / 10_000_000) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_queue_reports_overflow_without_blocking() {
        let (sender, receiver) = mpsc::sync_channel(1);
        emit(&sender, 0, Samples::Pcm(vec![1, 2])).unwrap();
        assert_eq!(
            emit(&sender, 1, Samples::Silence(3)).unwrap_err(),
            "audio: capture queue overflowed"
        );
        assert_eq!(
            receiver.try_recv().unwrap(),
            AudioChunk {
                start_frame: 0,
                samples: Samples::Pcm(vec![1, 2])
            }
        );
        drop(receiver);
        assert_eq!(
            emit(&sender, 4, Samples::Silence(1)).unwrap_err(),
            "audio: capture consumer disconnected"
        );
    }

    #[test]
    fn timestamps_use_shared_clock_and_saturate_before_origin() {
        assert_eq!(frames_since(10_000_000, 15_000_000, 48_000), 24_000);
        assert_eq!(frames_since(10_000_000, 9_000_000, 48_000), 0);
    }

    #[test]
    fn mix_formats_reject_unsupported_types() {
        assert_eq!(
            sample_format(WAVE_FORMAT_IEEE_FLOAT, 32, None).unwrap(),
            SampleFormat::F32
        );
        assert_eq!(
            sample_format(WAVE_FORMAT_EXTENSIBLE, 24, Some(SUBTYPE_PCM)).unwrap(),
            SampleFormat::S24
        );
        assert!(sample_format(WAVE_FORMAT_IEEE_FLOAT, 64, None).is_err());
        assert!(sample_format(WAVE_FORMAT_EXTENSIBLE, 32, None).is_err());
    }

    #[test]
    fn dropping_input_waits_for_worker() {
        let (_sender, chunks) = mpsc::sync_channel(1);
        let (release, wait) = mpsc::channel();
        let (dropped, observed) = mpsc::channel();
        let worker = thread::spawn(move || {
            let _ = wait.recv();
        });
        let input = AudioInput {
            description: String::new(),
            format: Format {
                rate: 48_000,
                channels: 2,
                sample: SampleFormat::F32,
                block_align: 8,
                channel_mask: 0,
            },
            chunks,
            error: Arc::new(Mutex::new(None)),
            stop: Arc::new(AtomicBool::new(false)),
            thread: Some(worker),
        };
        let dropper = thread::spawn(move || {
            drop(input);
            let _ = dropped.send(());
        });
        assert!(observed.recv_timeout(Duration::from_millis(50)).is_err());
        release.send(()).unwrap();
        observed.recv_timeout(Duration::from_secs(2)).unwrap();
        dropper.join().unwrap();
    }

    #[test]
    fn stop_retains_a_stuck_worker() {
        let (sender, chunks) = mpsc::sync_channel(1);
        let (release, wait) = mpsc::channel();
        let thread = thread::spawn(move || {
            let _ = wait.recv();
            drop(sender);
        });
        let mut input = AudioInput {
            description: String::new(),
            format: Format {
                rate: 48_000,
                channels: 2,
                sample: SampleFormat::F32,
                block_align: 8,
                channel_mask: 0,
            },
            chunks,
            error: Arc::new(Mutex::new(None)),
            stop: Arc::new(AtomicBool::new(false)),
            thread: Some(thread),
        };
        assert!(!input.stop());
        release.send(()).unwrap();
        while !input.stop() {
            thread::yield_now();
        }
        assert!(input.stop());
    }
}
