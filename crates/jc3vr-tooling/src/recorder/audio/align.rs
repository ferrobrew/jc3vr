//! Lining the audio up with the video at the take's start.
//!
//! The audio's timeline starts when the audio capture opens, which is before the video's first
//! image is drawn: the capture opens with the encoder, and the video waits for the readback ring
//! to fill. Both streams then call their start time zero, so the audio would play late by the
//! difference. The audio before the video's first image is dropped instead.

use crate::recorder::audio::{AudioChunk, Samples};

/// How many audio frames precede the video's first image: the time from the audio's origin to the
/// image's draw time, at the audio's `rate`. Zero when the image was drawn first.
pub(crate) fn frames_before(video_start_unix_ms: f64, audio_origin_unix_ms: f64, rate: u32) -> u64 {
    let lead_ms = video_start_unix_ms - audio_origin_unix_ms;
    if !lead_ms.is_finite() || lead_ms <= 0.0 {
        return 0;
    }
    (lead_ms * f64::from(rate) / 1000.0).round() as u64
}

/// `chunk` with its first `skip` frames of the timeline dropped and the rest moved earlier by as
/// many: `None` for a chunk wholly before the cut. `block_align` is a PCM frame's size in bytes.
pub(crate) fn trim_start(chunk: AudioChunk, skip: u64, block_align: usize) -> Option<AudioChunk> {
    let frames = chunk.frames(block_align);
    let AudioChunk {
        start_frame,
        samples,
    } = chunk;
    let end = start_frame + frames;
    if end <= skip {
        return None;
    }
    let cut = skip.saturating_sub(start_frame).min(frames);
    let samples = match samples {
        Samples::Pcm(mut bytes) if cut > 0 => {
            Samples::Pcm(bytes.split_off(cut as usize * block_align))
        }
        Samples::Silence(frames) => Samples::Silence(frames - cut),
        samples => samples,
    };
    Some(AudioChunk {
        start_frame: start_frame.saturating_sub(skip),
        samples,
    })
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn pcm(start_frame: u64, frames: usize) -> AudioChunk {
        AudioChunk {
            start_frame,
            samples: Samples::Pcm((0..frames * 4).map(|byte| byte as u8).collect()),
        }
    }

    #[test]
    fn the_audio_before_the_first_image_is_counted_in_frames() {
        assert_eq!(frames_before(1_086.0, 956.0, 48_000), 6_240);
        assert_eq!(frames_before(956.0, 956.0, 48_000), 0);
        // An image drawn before the origin drops nothing.
        assert_eq!(frames_before(900.0, 956.0, 48_000), 0);
        assert_eq!(frames_before(f64::NAN, 956.0, 48_000), 0);
    }

    #[test]
    fn a_chunk_before_the_cut_goes_and_one_after_it_moves_earlier() {
        assert_eq!(trim_start(pcm(0, 100), 100, 4), None);
        assert_eq!(trim_start(pcm(0, 100), 150, 4), None);
        assert_eq!(trim_start(pcm(150, 10), 100, 4), Some(pcm(50, 10)));
        assert_eq!(trim_start(pcm(0, 10), 0, 4), Some(pcm(0, 10)));
    }

    #[test]
    fn a_chunk_across_the_cut_loses_its_first_frames() {
        let trimmed = trim_start(pcm(90, 20), 100, 4).unwrap();
        assert_eq!(trimmed.start_frame, 0);
        // Ten of the twenty frames remain: the bytes from the tenth frame on.
        assert_eq!(
            trimmed.samples,
            Samples::Pcm((40..80).map(|byte| byte as u8).collect())
        );
        let silence = AudioChunk {
            start_frame: 90,
            samples: Samples::Silence(20),
        };
        assert_eq!(
            trim_start(silence, 100, 4),
            Some(AudioChunk {
                start_frame: 0,
                samples: Samples::Silence(10)
            })
        );
    }

    #[test]
    fn trimmed_chunks_stay_contiguous() {
        let first = trim_start(pcm(0, 70), 100, 4);
        let second = trim_start(pcm(70, 70), 100, 4).unwrap();
        let third = trim_start(pcm(140, 70), 100, 4).unwrap();
        assert_eq!(first, None);
        assert_eq!(second.start_frame, 0);
        assert_eq!(second.start_frame + 40, third.start_frame);
    }
}
