//! The in-process encoder: packed I420 eye frames and loopback audio into one Matroska take.
//!
//! The encoder prefers a hardware H.264 encoder and falls back to OpenH264's software one, which
//! runs on as many threads as the tuning, the machine, and OpenH264 allow, one slice per thread. It
//! writes stereo AAC from the capture format. Video timestamps advance one per submitted frame;
//! audio timestamps are the capture timeline's sample offsets. [`Encoder::finish`] flushes both
//! encoders and writes the trailer.

use std::{num::NonZeroUsize, path::Path, thread};

use anyhow::{Context as _, Result, bail, ensure};
use ffmpeg::{
    ChannelLayout, Packet, Rational, codec, encoder, format, frame,
    util::{error::EAGAIN, format::sample::Type as SampleType},
};
use ffmpeg_next as ffmpeg;

use crate::{
    recorder::{
        audio::{AudioChunk, Format, SampleFormat, Samples},
        layout::VideoFormat,
    },
    tuning::TOOLING,
};

pub(crate) struct EncoderConfig {
    pub(crate) video: VideoFormat,
    pub(crate) video_bit_rate: usize,
    pub(crate) audio: Option<AudioConfig>,
}

#[derive(Clone, Copy)]
pub(crate) struct AudioConfig {
    pub(crate) sample_rate: u32,
    pub(crate) bit_rate: usize,
}

pub(crate) struct Encoder {
    output: format::context::Output,
    video: encoder::video::Encoder,
    video_stream: usize,
    video_time_base: Rational,
    video_pts: i64,
    width: usize,
    height: usize,
    frame: frame::Video,
    audio: Option<AudioEncoder>,
}

struct AudioEncoder {
    encoder: encoder::audio::Encoder,
    stream: usize,
    time_base: Rational,
    rate: u32,
    pending: Vec<f32>,
    pending_pts: Option<i64>,
    next_pts: Option<i64>,
    frame_samples: usize,
}

impl Encoder {
    pub(crate) fn open(path: &Path, config: EncoderConfig) -> Result<Self> {
        let threads = software_threads(TOOLING.get().recording.encoder_threads);
        Self::open_threaded(path, config, threads)
    }

    /// [`Encoder::open`] with the software encoder on `software_threads` threads.
    fn open_threaded(path: &Path, config: EncoderConfig, software_threads: usize) -> Result<Self> {
        let width = config.video.layout.width;
        let height = config.video.layout.height;
        let rate = config.video.frame_rate;
        ensure!(
            width > 0 && height > 0 && width.is_multiple_of(2) && height.is_multiple_of(2),
            "recorder encoder: I420 dimensions must be nonzero and even"
        );
        ensure!(
            i32::try_from(width).is_ok() && i32::try_from(height).is_ok(),
            "recorder encoder: video dimensions are too large"
        );
        ensure!(
            rate > 0 && i32::try_from(rate).is_ok(),
            "recorder encoder: invalid frame rate"
        );
        ensure!(
            config.video_bit_rate > 0,
            "recorder encoder: invalid video bitrate"
        );
        let pixels = (width as usize)
            .checked_mul(height as usize)
            .context("recorder encoder: frame dimensions overflow")?;
        pixels
            .checked_add(pixels / 2)
            .context("recorder encoder: frame size overflow")?;
        let path_text = path
            .to_str()
            .context("recorder encoder: output path is not valid UTF-8")?;
        ensure!(
            !path_text.contains('\0'),
            "recorder encoder: output path contains a null byte"
        );
        ffmpeg::init().context("recorder encoder: initialize FFmpeg")?;
        let mut output = format::output_as(path, "matroska")
            .with_context(|| format!("recorder encoder: open {}", path.display()))?;
        let global_header = output
            .format()
            .flags()
            .contains(format::Flags::GLOBAL_HEADER);
        let video_time_base = Rational(1, rate as i32);
        let (video_codec, video) = Self::open_video(VideoRequest {
            width,
            height,
            rate,
            bit_rate: config.video_bit_rate,
            global_header,
            software_threads,
        })?;
        let mut stream = output
            .add_stream(video_codec)
            .context("recorder encoder: add video stream")?;
        stream.set_time_base(video_time_base);
        stream.set_parameters(&video);
        let video_stream = stream.index();
        let audio = config
            .audio
            .map(|config| AudioEncoder::open(&mut output, config, global_header))
            .transpose()?;
        output
            .write_header()
            .context("recorder encoder: write Matroska header")?;
        Ok(Self {
            output,
            video,
            video_stream,
            video_time_base,
            video_pts: 0,
            width: width as usize,
            height: height as usize,
            frame: frame::Video::new(format::Pixel::YUV420P, width, height),
            audio,
        })
    }

    /// The first H.264 encoder that opens at this size and rate: NVENC, AMF, Quick Sync, or Media
    /// Foundation's transform when the system provides one, then OpenH264's software encoder.
    fn open_video(request: VideoRequest) -> Result<(codec::codec::Codec, encoder::video::Encoder)> {
        let VideoRequest {
            width,
            height,
            rate,
            bit_rate,
            global_header,
            software_threads,
        } = request;
        let threads = i32::try_from(software_threads)
            .ok()
            .filter(|&threads| threads > 0)
            .context("recorder encoder: invalid software encoder thread count")?;
        let mut failures = Vec::new();
        for name in [
            "h264_nvenc",
            "h264_amf",
            "h264_qsv",
            "h264_mf",
            SOFTWARE_ENCODER,
            "libx264",
        ] {
            let Some(video_codec) = encoder::find_by_name(name) else {
                continue;
            };
            let opened = (|| -> Result<encoder::video::Encoder> {
                let mut video = codec::context::Context::new_with_codec(video_codec)
                    .encoder()
                    .video()
                    .with_context(|| format!("create {name}"))?;
                video.set_width(width);
                video.set_height(height);
                video.set_format(format::Pixel::YUV420P);
                video.set_time_base(Rational(1, rate as i32));
                video.set_frame_rate(Some(Rational(rate as i32, 1)));
                video.set_bit_rate(bit_rate);
                if global_header {
                    video.set_flags(codec::Flags::GLOBAL_HEADER);
                }
                if name == SOFTWARE_ENCODER {
                    // FFmpeg passes its thread count, one unless set, to OpenH264, which threads by
                    // slice and runs no more threads than a frame has slices. The slice count
                    // therefore matches the thread count; at one, FFmpeg keeps a single slice.
                    // SAFETY: the context is allocated and not yet open, and FFmpeg reads both
                    // fields when it opens the encoder.
                    unsafe {
                        let context = video.as_mut_ptr();
                        (*context).thread_count = threads;
                        (*context).slices = threads;
                    }
                }
                video
                    .open_as(video_codec)
                    .with_context(|| format!("open {name}"))
            })();
            match opened {
                Ok(video) => {
                    if name == SOFTWARE_ENCODER {
                        tracing::info!(
                            "recorder encoder: opened {name} at {width}x{height}, {rate} fps, on \
                             {threads} threads with {threads} slices"
                        );
                    } else {
                        tracing::info!(
                            "recorder encoder: opened {name} at {width}x{height}, {rate} fps"
                        );
                    }
                    return Ok((video_codec, video));
                }
                Err(error) => {
                    tracing::debug!("recorder encoder: {name} is unavailable: {error:#}");
                    failures.push(format!("{name}: {error:#}"));
                }
            }
        }
        bail!(
            "recorder encoder: no H.264 encoder opened ({})",
            failures.join("; ")
        )
    }

    pub(crate) fn video_encoder_name(&self) -> String {
        self.video
            .codec()
            .map(|codec| codec.name().to_owned())
            .unwrap_or_else(|| "h264".to_owned())
    }

    pub(crate) fn write_video(&mut self, data: &[u8]) -> Result<()> {
        let pixels = self.width * self.height;
        ensure!(
            data.len() == pixels + pixels / 2,
            "recorder encoder: invalid I420 frame length"
        );
        let next_pts = self
            .video_pts
            .checked_add(1)
            .context("recorder encoder: video timestamp overflow")?;
        let frame = &mut self.frame;
        let mut offset = 0;
        for plane in 0..3 {
            let (width, height) = if plane == 0 {
                (self.width, self.height)
            } else {
                (self.width / 2, self.height / 2)
            };
            let stride = frame.stride(plane);
            let target = frame.data_mut(plane);
            for row in 0..height {
                target[row * stride..row * stride + width]
                    .copy_from_slice(&data[offset + row * width..offset + (row + 1) * width]);
            }
            offset += width * height;
        }
        frame.set_pts(Some(self.video_pts));
        self.video
            .send_frame(frame)
            .context("recorder encoder: send video frame")?;
        self.video_pts = next_pts;
        drain_video(
            &mut self.video,
            &mut self.output,
            self.video_stream,
            self.video_time_base,
        )
    }

    pub(crate) fn write_audio(&mut self, pts: i64, samples: &[f32]) -> Result<()> {
        self.audio
            .as_mut()
            .context("recorder encoder: audio is not configured")?
            .write(&mut self.output, pts, samples)
    }

    pub(crate) fn write_capture(&mut self, input: Format, chunk: &AudioChunk) -> Result<()> {
        let audio = self
            .audio
            .as_ref()
            .context("recorder encoder: audio is not configured")?;
        ensure!(
            input.rate == audio.rate,
            "recorder encoder: capture and AAC sample rates differ; resampling is unavailable"
        );
        let mut pts = i64::try_from(chunk.start_frame)
            .context("recorder encoder: audio timestamp overflow")?;
        match &chunk.samples {
            Samples::Pcm(bytes) => {
                let stereo = downmix(input, bytes)?;
                self.write_audio(pts, &stereo)
            }
            Samples::Silence(frames) => {
                let silence = [0.0; 2048];
                let mut remaining = *frames;
                while remaining > 0 {
                    let count = remaining.min(1024) as usize;
                    self.write_audio(pts, &silence[..count * 2])?;
                    pts = pts
                        .checked_add(count as i64)
                        .context("recorder encoder: audio timestamp overflow")?;
                    remaining -= count as u64;
                }
                Ok(())
            }
        }
    }

    pub(crate) fn finish(mut self) -> Result<()> {
        if let Some(audio) = self.audio.as_mut() {
            audio.finish(&mut self.output)?;
        }
        self.video
            .send_eof()
            .context("recorder encoder: flush video encoder")?;
        drain_video(
            &mut self.video,
            &mut self.output,
            self.video_stream,
            self.video_time_base,
        )?;
        self.output
            .write_trailer()
            .context("recorder encoder: write Matroska trailer")
    }
}

impl AudioEncoder {
    fn open(
        output: &mut format::context::Output,
        config: AudioConfig,
        global_header: bool,
    ) -> Result<Self> {
        ensure!(
            config.sample_rate > 0
                && i32::try_from(config.sample_rate).is_ok()
                && config.bit_rate > 0,
            "recorder encoder: invalid audio configuration"
        );
        let codec =
            encoder::find_by_name("aac").context("recorder encoder: AAC encoder unavailable")?;
        let audio_codec = codec
            .audio()
            .context("recorder encoder: invalid AAC codec")?;
        if let Some(mut rates) = audio_codec.rates() {
            ensure!(
                rates.any(|rate| rate == config.sample_rate as i32),
                "recorder encoder: AAC sample rate is unsupported"
            );
        }
        let sample_format = format::Sample::F32(SampleType::Planar);
        if let Some(mut formats) = audio_codec.formats() {
            ensure!(
                formats.any(|format| format == sample_format),
                "recorder encoder: AAC planar f32 is unsupported"
            );
        }
        let time_base = Rational(1, config.sample_rate as i32);
        let mut encoder = codec::context::Context::new_with_codec(codec)
            .encoder()
            .audio()
            .context("recorder encoder: create AAC encoder")?;
        encoder.set_rate(config.sample_rate as i32);
        encoder.set_channel_layout(ChannelLayout::STEREO);
        encoder.set_format(sample_format);
        encoder.set_bit_rate(config.bit_rate);
        encoder.set_time_base(time_base);
        if global_header {
            encoder.set_flags(codec::Flags::GLOBAL_HEADER);
        }
        let encoder = encoder
            .open_as(codec)
            .context("recorder encoder: open AAC encoder")?;
        let frame_samples = encoder.frame_size() as usize;
        ensure!(
            frame_samples > 0,
            "recorder encoder: AAC encoder has no fixed frame size"
        );
        let mut stream = output
            .add_stream(codec)
            .context("recorder encoder: add audio stream")?;
        stream.set_time_base(time_base);
        stream.set_parameters(&encoder);
        let stream = stream.index();
        Ok(Self {
            encoder,
            stream,
            time_base,
            rate: config.sample_rate,
            pending: Vec::with_capacity(frame_samples * 2),
            pending_pts: None,
            next_pts: None,
            frame_samples,
        })
    }

    fn write(
        &mut self,
        output: &mut format::context::Output,
        pts: i64,
        samples: &[f32],
    ) -> Result<()> {
        ensure!(
            pts >= 0 && samples.len().is_multiple_of(2),
            "recorder encoder: invalid audio packet"
        );
        if let Some(next) = self.next_pts {
            ensure!(
                pts == next,
                "recorder encoder: audio timestamps are not contiguous (expected {next}, got {pts})"
            );
        }
        let sample_count = i64::try_from(samples.len() / 2)
            .context("recorder encoder: audio packet is too large")?;
        let next_pts = pts
            .checked_add(sample_count)
            .context("recorder encoder: audio timestamp overflow")?;
        let mut remaining = samples;
        let mut position = pts;
        while !remaining.is_empty() {
            if self.pending.is_empty() {
                self.pending_pts = Some(position);
            }
            let take = remaining
                .len()
                .min(self.frame_samples * 2 - self.pending.len());
            self.pending.extend_from_slice(&remaining[..take]);
            position += (take / 2) as i64;
            remaining = &remaining[take..];
            if self.pending.len() == self.frame_samples * 2 {
                self.encode_pending(output)?;
            }
        }
        self.next_pts = Some(next_pts);
        Ok(())
    }

    fn encode_pending(&mut self, output: &mut format::context::Output) -> Result<()> {
        let mut frame = frame::Audio::new(
            format::Sample::F32(SampleType::Planar),
            self.frame_samples,
            ChannelLayout::STEREO,
        );
        frame.set_rate(self.rate);
        frame.set_pts(self.pending_pts);
        for channel in 0..2 {
            let plane = frame.plane_mut::<f32>(channel);
            for (dst, src) in plane
                .iter_mut()
                .zip(self.pending.iter().skip(channel).step_by(2))
            {
                *dst = *src;
            }
        }
        self.encoder
            .send_frame(&frame)
            .context("recorder encoder: send audio frame")?;
        self.pending.clear();
        self.pending_pts = None;
        drain_audio(&mut self.encoder, output, self.stream, self.time_base)
    }

    fn finish(&mut self, output: &mut format::context::Output) -> Result<()> {
        if !self.pending.is_empty() {
            self.pending.resize(self.frame_samples * 2, 0.0);
            self.encode_pending(output)?;
        }
        self.encoder
            .send_eof()
            .context("recorder encoder: flush audio encoder")?;
        drain_audio(&mut self.encoder, output, self.stream, self.time_base)
    }
}

/// What [`Encoder::open_video`] opens: the frame size and rate, the bitrate, whether the container
/// wants a global header, and the software encoder's thread count.
struct VideoRequest {
    width: u32,
    height: u32,
    rate: u32,
    bit_rate: usize,
    global_header: bool,
    software_threads: usize,
}

/// The software H.264 encoder, the one [`Encoder::open_video`] threads itself.
const SOFTWARE_ENCODER: &str = "libopenh264";

/// The most threads OpenH264's encoder runs (its `MAX_THREADS_NUM`); it clamps a larger count.
const OPENH264_MAX_THREADS: usize = 4;

/// The software encoder's thread count: the tuning's `cap`, no more than the machine's processors,
/// and no more than OpenH264 runs.
fn software_threads(cap: usize) -> usize {
    let processors = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    cap.min(processors).min(OPENH264_MAX_THREADS)
}

fn downmix(input: Format, bytes: &[u8]) -> Result<Vec<f32>> {
    let width = match input.sample {
        SampleFormat::S16 => 2,
        SampleFormat::S24 => 3,
        SampleFormat::F32 | SampleFormat::S32 => 4,
    };
    let channels = usize::from(input.channels);
    ensure!(
        input.rate > 0
            && channels > 0
            && input.block_align == channels * width
            && bytes.len().is_multiple_of(input.block_align),
        "recorder encoder: invalid capture format or packet length"
    );
    let mask = if input.channel_mask == 0 {
        match channels {
            1 => 4,
            2 => 3,
            _ => bail!("recorder encoder: multichannel capture has no speaker mask"),
        }
    } else {
        input.channel_mask
    };
    ensure!(
        mask.count_ones() as usize == channels && mask & !0x63f == 0,
        "recorder encoder: unsupported capture speaker layout"
    );
    let speakers: Vec<u32> = (0..32)
        .filter_map(|bit| {
            let speaker = 1u32 << bit;
            (mask & speaker != 0).then_some(speaker)
        })
        .collect();
    let mut output = Vec::with_capacity(bytes.len() / input.block_align * 2);
    for frame in bytes.chunks_exact(input.block_align) {
        let mut left = 0.0;
        let mut right = 0.0;
        for (sample, speaker) in frame.chunks_exact(width).zip(&speakers) {
            let value = match input.sample {
                SampleFormat::F32 => f32::from_le_bytes(sample.try_into().unwrap()),
                SampleFormat::S16 => {
                    f32::from(i16::from_le_bytes(sample.try_into().unwrap())) / 32768.0
                }
                SampleFormat::S24 => {
                    (i32::from_le_bytes([0, sample[0], sample[1], sample[2]]) >> 8) as f32
                        / 8388608.0
                }
                SampleFormat::S32 => {
                    i32::from_le_bytes(sample.try_into().unwrap()) as f32 / 2147483648.0
                }
            };
            ensure!(
                value.is_finite(),
                "recorder encoder: non-finite capture sample"
            );
            match speaker {
                0x1 => left += value,
                0x2 => right += value,
                0x4 if channels == 1 => {
                    left += value;
                    right += value;
                }
                0x4 => {
                    left += value * std::f32::consts::FRAC_1_SQRT_2;
                    right += value * std::f32::consts::FRAC_1_SQRT_2;
                }
                0x8 => {}
                0x10 | 0x200 => left += value * std::f32::consts::FRAC_1_SQRT_2,
                0x20 | 0x400 => right += value * std::f32::consts::FRAC_1_SQRT_2,
                _ => unreachable!(),
            }
        }
        output.extend_from_slice(&[left, right]);
    }
    Ok(output)
}

fn drain_video(
    encoder: &mut encoder::video::Encoder,
    output: &mut format::context::Output,
    stream: usize,
    time_base: Rational,
) -> Result<()> {
    drain_packets(output, stream, time_base, |packet| {
        encoder.receive_packet(packet)
    })
}

fn drain_audio(
    encoder: &mut encoder::audio::Encoder,
    output: &mut format::context::Output,
    stream: usize,
    time_base: Rational,
) -> Result<()> {
    drain_packets(output, stream, time_base, |packet| {
        encoder.receive_packet(packet)
    })
}

fn drain_packets(
    output: &mut format::context::Output,
    stream: usize,
    time_base: Rational,
    mut receive: impl FnMut(&mut Packet) -> std::result::Result<(), ffmpeg::Error>,
) -> Result<()> {
    let mut packet = Packet::empty();
    loop {
        match receive(&mut packet) {
            Ok(()) => {
                packet.set_stream(stream);
                let output_time_base = output
                    .stream(stream)
                    .context("recorder encoder: output stream disappeared")?
                    .time_base();
                packet.rescale_ts(time_base, output_time_base);
                packet
                    .write_interleaved(output)
                    .context("recorder encoder: mux packet")?;
            }
            Err(ffmpeg::Error::Other { errno: EAGAIN } | ffmpeg::Error::Eof) => return Ok(()),
            Err(error) => bail!("recorder encoder: receive encoded packet: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
        time::{Duration, Instant},
    };

    use super::*;
    use crate::recorder::layout::{Arrangement, StreamLayout};

    static NEXT_FILE: AtomicU64 = AtomicU64::new(0);

    fn test_path() -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "jc3vr-encoder-{}-{}.mkv",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn config(audio: Option<AudioConfig>) -> EncoderConfig {
        EncoderConfig {
            video: VideoFormat {
                layout: StreamLayout::new(64, 64, 320, Arrangement::SideBySide).unwrap(),
                frame_rate: 30,
            },
            video_bit_rate: 1_000_000,
            audio,
        }
    }

    #[test]
    fn downmixes_pcm_and_rejects_ambiguous_layouts() {
        let mut format = Format {
            rate: 48_000,
            channels: 1,
            sample: SampleFormat::S16,
            block_align: 2,
            channel_mask: 0,
        };
        assert_eq!(
            downmix(format, &i16::MIN.to_le_bytes()).unwrap(),
            [-1.0, -1.0]
        );
        format.sample = SampleFormat::S24;
        format.block_align = 3;
        assert_eq!(
            downmix(format, &[0, 0, 128, 255, 255, 127]).unwrap(),
            [-1.0, -1.0, 8388607.0 / 8388608.0, 8388607.0 / 8388608.0]
        );
        format.channels = 3;
        format.block_align = 9;
        assert!(downmix(format, &[0; 9]).is_err());
        format.channel_mask = 7;
        let mixed = downmix(format, &[0, 0, 0, 0, 0, 0, 0, 0, 64]).unwrap();
        assert_eq!(mixed, [0.5 * std::f32::consts::FRAC_1_SQRT_2; 2]);
        assert!(downmix(format, &[0; 8]).is_err());
    }

    #[test]
    fn writes_video_and_audio_and_flushes_partial_audio() {
        let path = test_path();
        let config = config(Some(AudioConfig {
            sample_rate: 48_000,
            bit_rate: 128_000,
        }));
        let pixels = config.video.layout.width as usize * config.video.layout.height as usize;
        let mut encoder = Encoder::open(&path, config).unwrap();
        assert!(!encoder.video_encoder_name().is_empty());
        assert!(encoder.write_video(&[0; 3]).is_err());
        let mut video = vec![128; pixels + pixels / 2];
        video[..pixels].fill(32);
        encoder.write_video(&video).unwrap();
        encoder.write_audio(0, &vec![0.0; 500 * 2]).unwrap();
        assert!(encoder.write_audio(501, &[0.0; 2]).is_err());
        encoder.write_audio(500, &vec![0.0; 700 * 2]).unwrap();
        video[..pixels].fill(200);
        encoder.write_video(&video).unwrap();
        encoder.finish().unwrap();

        let mut input = format::input(&path).unwrap();
        assert_eq!(input.streams().len(), 2);
        let mut counts = [0; 2];
        for (stream, _) in input.packets() {
            counts[stream.index()] += 1;
        }
        assert_eq!(counts[0], 2);
        assert!(counts[1] >= 2);
        drop(input);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn supports_video_only_and_rejects_audio() {
        let path = test_path();
        let config = config(None);
        let pixels = config.video.layout.width as usize * config.video.layout.height as usize;
        let mut encoder = Encoder::open(&path, config).unwrap();
        assert!(encoder.write_audio(0, &[]).is_err());
        encoder
            .write_video(&vec![128; pixels + pixels / 2])
            .unwrap();
        encoder.finish().unwrap();
        let input = format::input(&path).unwrap();
        assert_eq!(input.streams().len(), 1);
        drop(input);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn software_threads_stay_within_the_cap_and_openh264() {
        assert_eq!(software_threads(1), 1);
        assert!(software_threads(64) <= OPENH264_MAX_THREADS);
        assert!(software_threads(2) <= 2);
    }

    /// Time the encoder on a full-size stereo stream: two eyes of a square-ish headset at the
    /// default eye width, panning across a textured scene, at the bitrate a take uses. It prints
    /// the frames per second with the software encoder on one thread and on the tuning's count.
    /// Run it with `./scripts/xwin_test.sh -p jc3vr-tooling --features static-ffmpeg --lib
    /// encoder_throughput -- --ignored --nocapture`; FFmpeg and OpenH264 are prebuilt optimized, so
    /// a debug build measures them.
    #[test]
    #[ignore = "a benchmark: encodes several hundred full-size frames"]
    fn encoder_throughput() {
        const FRAMES: usize = 300;
        let format = VideoFormat {
            layout: StreamLayout::new(3584, 3561, 1920, Arrangement::SideBySide).unwrap(),
            frame_rate: 30,
        };
        let (width, height) = (format.layout.width as usize, format.layout.height as usize);
        let bits_per_second = (width * height) as f64
            * f64::from(format.frame_rate)
            * f64::from(TOOLING.get().recording.video_bits_per_pixel);
        let scene = Scene::new(width, height);
        let mut frame = vec![0; width * height * 3 / 2];
        let tuned = software_threads(TOOLING.get().recording.encoder_threads);
        for threads in [1, tuned] {
            let path = test_path();
            let config = EncoderConfig {
                video: format,
                video_bit_rate: bits_per_second as usize,
                audio: None,
            };
            let mut encoder = Encoder::open_threaded(&path, config, threads).unwrap();
            let name = encoder.video_encoder_name();
            let mut encoding = Duration::ZERO;
            for index in 0..FRAMES {
                scene.frame(index, &mut frame);
                let started = Instant::now();
                encoder.write_video(&frame).unwrap();
                encoding += started.elapsed();
            }
            let started = Instant::now();
            encoder.finish().unwrap();
            encoding += started.elapsed();
            let seconds = encoding.as_secs_f64();
            let stream_seconds = FRAMES as f64 / f64::from(format.frame_rate);
            let bytes = fs::metadata(&path).unwrap().len();
            println!(
                "encoder throughput: {name} at {width}x{height} on {threads} threads: {:.1} fps \
                 ({FRAMES} frames in {seconds:.2} s), {:.1} Mbit/s for a {:.1} Mbit/s target",
                FRAMES as f64 / seconds,
                bytes as f64 * 8.0 / stream_seconds / 1e6,
                bits_per_second / 1e6,
            );
            fs::remove_file(path).unwrap();
        }
    }

    /// A textured I420 scene larger than the benchmark's frame, which its frames pan across.
    struct Scene {
        width: usize,
        height: usize,
        planes: [Vec<u8>; 3],
    }

    impl Scene {
        /// How far past the frame the scene reaches on each axis, pixels.
        const MARGIN: usize = 512;

        fn new(width: usize, height: usize) -> Self {
            let (scene_width, scene_height) = (width + Self::MARGIN, height + Self::MARGIN);
            let luma = (0..scene_height)
                .flat_map(|y| (0..scene_width).map(move |x| (x as f32, y as f32, x, y)))
                .map(|(fx, fy, x, y)| {
                    let broad = 50.0 * (fx * 0.013 + fy * 0.007).sin();
                    let detail = 30.0 * (fx * 0.11).sin() * (fy * 0.09).cos();
                    let grain = f32::from((hash(x / 2, y / 2) & 31) as u8) - 16.0;
                    (128.0 + broad + detail + grain).clamp(0.0, 255.0) as u8
                })
                .collect();
            let chroma = |phase: f32| {
                (0..scene_height / 2)
                    .flat_map(|y| (0..scene_width / 2).map(move |x| (x as f32, y as f32)))
                    .map(|(x, y)| (128.0 + 40.0 * (x * 0.021 + y * 0.017 + phase).sin()) as u8)
                    .collect()
            };
            Self {
                width,
                height,
                planes: [luma, chroma(0.0), chroma(2.0)],
            }
        }

        /// Frame `index` into `frame`: the scene from an origin that pans right and down.
        fn frame(&self, index: usize, frame: &mut [u8]) {
            let x = (index * 8) % Self::MARGIN;
            let y = (index * 2) % Self::MARGIN;
            let mut offset = 0;
            for (plane, source) in self.planes.iter().enumerate() {
                let shift = usize::from(plane > 0);
                let (width, height) = (self.width >> shift, self.height >> shift);
                let stride = (self.width + Self::MARGIN) >> shift;
                let (x, y) = (x >> shift, y >> shift);
                for row in 0..height {
                    let start = (y + row) * stride + x;
                    frame[offset..offset + width].copy_from_slice(&source[start..start + width]);
                    offset += width;
                }
            }
        }
    }

    fn hash(x: usize, y: usize) -> u32 {
        let mut value = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
        value ^= value >> 15;
        value = value.wrapping_mul(0x2c1b_3c6d);
        value ^ (value >> 12)
    }
}
