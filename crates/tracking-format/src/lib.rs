//! The tracking file: a recording of what the OpenXR runtime gave the mod each frame, in the form
//! the mod published it.
//!
//! This crate is the file's data model and codec and nothing else, so that it builds on any host:
//! the mod's recorder writes through it, converting between the mod's types and this model, and
//! host tools read and write recordings with it.
//!
//! # Layout
//!
//! All integers and floats are little-endian. A file is:
//!
//! 1. The magic, the eight bytes `JC3VRTRK`.
//! 2. The format version, a `u16` ([`VERSION`]).
//! 3. The header's length, a `u32`, then the [`Header`].
//! 4. Records until the end of the file, each a tag byte, a `u32` payload length, and the payload.
//!    [`TAG_FRAME`] carries a [`Frame`]; [`TAG_INPUT`] carries independently versioned input
//!    history. Version 2 keeps the version 1 frame and header layouts. Version 1 reads return no
//!    input history and cannot reproduce within-sync order, source interpretation, or logical input
//!    timing.
//!    Version 3 stores complete serialized frame/input batches inside [`TAG_CHUNK`] records.
//!    Each chunk independently selects raw or LZ4 block storage and verifies metadata and stored
//!    bytes with CRC-32. The expanded records retain their original bytes and order.
//!    Version 4 accepts direct frame/input records and the same chunks. It preserves independent
//!    position/orientation validity and tracking for each hand joint without requiring compression.
//!    Version 5 keeps the version 4 layouts and adds [`TAG_EVENT`] records, direct or inside
//!    chunks, each carrying an [`event::Event`] stamped on the frames' timeline.
//!    Version 6 keeps the version 5 layouts and appends the root's tick to the controller state
//!    event ([`event::RootTick`]).
//!    Version 7 keeps the version 6 layouts, appends the player character's measured motion to the
//!    controller state event ([`event::CharacterMotion`]), adds the event kinds noted as moments
//!    (the body's animation state, throws, grip releases, and the wingsuit gesture and snatch
//!    phases), and adds the follow bank as a recenter cause. An earlier container reads those kinds
//!    as unknown.
//!    Version 8 keeps the version 7 layouts, appends the view, the grapple, the vehicle, and the
//!    frame state to the controller state event, a target point to the grip acquisition, and a
//!    release pose to the throw, each behind a presence byte, and adds the event kinds for Rico's
//!    poses and rig, the bodies near him and the forces on them, and the diagnostic notes
//!    ([`event`]). Dense samples are quantised (`quant`). An earlier container reads those kinds as
//!    unknown.
//!    Version 9 keeps the version 8 layouts, appends the solve step to the pre-IK pose sample, the
//!    firm ragdoll and proxy support to the controller state, the rendered camera and follow state
//!    to the view record, and the condition and velocity to the vehicle record, each behind a
//!    presence byte or at the group's end, and adds the IK body's per-gate sample with the
//!    estimator's output it read and the mod's keyframed bodies ([`event`]). An earlier container
//!    reads the earlier fields without the appended ones and reads the new kinds as unknown.
//!    Version 10 keeps the version 9 layouts and adds the event kind for the drawn arms' joints
//!    ([`event::DrawnArms`]), which were free-text diagnostics before it. An earlier container
//!    reads the kind as unknown.
//!
//! Versions 1 and 2 skip unknown tags. Versions 3 through 10 reject unknown required tags; only
//! unknown tags with [`OPTIONAL_TAG_BIT`] set are skippable. Chunks cannot contain chunks or
//! required unknown records. A cut final outer record leaves all earlier records readable and marks
//! [`Recording::truncated`]. A complete malformed chunk, unread inner bytes, a bad checksum, or a
//! resource-budget violation is an error. [`decode_with_limits`] bounds aggregate resource use.
//!
//! Each joint retains its pose, radius, and one flag byte. Versions 1 through 3 read bits 0 and 1
//! as aggregate validity and tracking, ignore all upper joint bits, and mirror each aggregate into
//! both component fields. Their encoders store the conjunctions, losing independent flags. From
//! version 4, bits 0 and 1 hold the same conjunctions and bits 2 through 5 hold position validity,
//! orientation validity, position tracking, and orientation tracking. Bits 6 and 7 must be zero;
//! aggregates must match their components. No component flag implies any other flag. Input and
//! decision schemas remain independently versioned. Legacy preamble and frame entry points are
//! pinned; version 4 and later writers use the `encode_latest_*` APIs or an explicit
//! [`FrameSchema`].
//!
//! The poses are in the cockpit frame, as the mod publishes them (the eye views and the controller
//! spaces re-based against the recenter baseline): metres, +X right, +Y up, -Z forward. A reader
//! therefore needs no baseline of its own. A recenter during the recording is recorded in the
//! [`Frame::recenters`] of the frame it took effect in.

mod chunk;
mod codec;
pub mod event;
mod event_codec;
#[cfg(test)]
mod event_tests;
pub mod input;
mod input_codec;
#[cfg(test)]
mod joint_tests;
pub mod model;
mod quant;
mod read;
mod wire;

use glam::{Quat, Vec3};
pub use openxr_sys::SessionState;

pub use crate::{
    chunk::{MAX_CHUNK_BYTES, MAX_CHUNK_RECORDS, OPTIONAL_TAG_BIT, TAG_CHUNK, encode_chunk},
    read::{DecodeLimits, decode_with_limits},
    wire::{DecodeError, DecodeErrorKind},
};
use crate::{
    model::{ActionSetKind, Hand, HandFrame, Pose, RecenterCause, RecenterKind, SetState, Stage},
    wire::Encoder,
};

/// The file extension of a tracking recording.
pub const EXTENSION: &str = "jc3trk";

/// The newest supported format version. Legacy entry points retain versions 1 through 3.
pub const VERSION: u16 = 10;

/// The joint-flag schema of a frame, independent of the input and decision schemas.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum FrameSchema {
    /// Versions 1 through 3 store only the conjunctions of the component flags.
    Legacy,
    /// Versions 4 through 10 preserve each component flag and validate the aggregate bits.
    V4,
}

impl FrameSchema {
    /// Select the frame schema announced by a supported container version.
    pub fn for_version(version: u16) -> Result<Self, DecodeError> {
        match version {
            1..=3 => Ok(Self::Legacy),
            4..=10 => Ok(Self::V4),
            _ => Err(DecodeError {
                offset: 0,
                kind: DecodeErrorKind::UnsupportedVersion(version),
            }),
        }
    }
}

/// A whole recording, as read back.
#[derive(Debug, Clone, PartialEq)]
pub struct Recording {
    pub header: Header,
    pub frames: Vec<Frame>,
    /// Ordered input records, absent in legacy snapshots. No order is inferred from frame order.
    pub input: Vec<input::CapturedInput>,
    /// The events, in file order, absent before version 5.
    pub events: Vec<event::Event>,
    /// The decoded container version; version 1 cannot reproduce ordered input decisions.
    pub version: u16,
    /// Whether the last record was cut short and left out.
    pub truncated: bool,
    /// How many records of a kind this build does not know were skipped.
    pub skipped_records: u32,
}

/// What a recording knows about itself and where it started.
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    /// The build that recorded it.
    pub build: String,
    /// The local wall-clock stamp of the recording's start.
    pub recorded_at: String,
    /// The version of the semantic action schema the recorded semantic states are indexed by.
    pub action_schema: u32,
    pub start: StartMarker,
    /// The dominant hand configured when the recording started.
    pub dominant_hand: Hand,
    /// The VR world scale configured when the recording started.
    pub world_scale: f32,
    /// The director's game-clock rate when the recording started.
    pub time_scale: f32,
}

/// Where the player was when the recording started.
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq)]
pub struct StartMarker {
    /// The player character's world matrix, row-major, translation in elements 12 to 14.
    pub transform: [f32; 16],
    /// The director bookmark the player stood at, if any.
    pub bookmark: Option<String>,
}

impl StartMarker {
    /// The marker's world position.
    pub fn position(&self) -> Vec3 {
        Vec3::new(self.transform[12], self.transform[13], self.transform[14])
    }
}

/// One rendered frame's tracking.
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// Nanoseconds since the recording started, on the host's monotonic clock.
    pub time_ns: u64,
    /// The runtime's predicted display time the poses were located at.
    pub display_time_ns: i64,
    pub session: SessionSample,
    /// The eye views, when the runtime located them this frame.
    pub head: Option<HeadSample>,
    pub stage: Stage,
    /// The published controller frame, when the controllers were sampled.
    pub controllers: Option<ControllerSample>,
    /// The published semantic frame, when the controllers were sampled.
    pub semantic: Option<SemanticSample>,
    /// The recenters that re-based the cockpit before this frame was located.
    pub recenters: Vec<RecenterEvent>,
}

/// The session's state for one frame.
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct SessionSample {
    /// The session state the runtime last reported.
    #[cfg_attr(feature = "serde", serde(serialize_with = "serialize_session_state"))]
    pub state: Option<SessionState>,
    /// Whether the runtime asked for the frame to be rendered.
    pub should_render: bool,
    /// Whether the view pose was valid.
    pub head_tracked: bool,
}

/// Both eyes' located views in the cockpit frame.
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct HeadSample {
    /// Indexed left, right.
    pub eyes: [EyeSample; 2],
}

/// One eye's located view.
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct EyeSample {
    /// The eye pose in the cockpit frame.
    pub pose: Pose,
    /// The field of view as `left, right, up, down` angles in radians.
    pub fov: [f32; 4],
}

/// The published controller frame, less the fields a publish stamps.
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq)]
pub struct ControllerSample {
    pub focused: bool,
    pub action_set: ActionSetKind,
    /// Indexed by [`Hand::index`].
    pub hands: [HandFrame; 2],
}

/// The published semantic frame, less its publish stamp.
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq)]
pub struct SemanticSample {
    pub action_set: ActionSetKind,
    pub global: SetState,
    pub mode: SetState,
}

/// A recenter of the cockpit baseline.
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct RecenterEvent {
    pub kind: RecenterKind,
    pub cause: RecenterCause,
    /// The turn of the cockpit frame, new frame from old.
    pub turn: Quat,
}

/// The tag of a [`Frame`] record.
pub const TAG_FRAME: u8 = 1;

/// A version 1 preamble, for a snapshot-only writer that records no input history.
pub fn encode_preamble(header: &Header) -> Vec<u8> {
    preamble(header, 1)
}

/// A version 2 preamble for writers that include the independent input-record sequence.
pub fn encode_input_preamble(header: &Header) -> Vec<u8> {
    preamble(header, 2)
}

/// A version 3 preamble. Every required outer record is an independently recoverable chunk.
pub fn encode_chunked_preamble(header: &Header) -> Vec<u8> {
    preamble(header, 3)
}

/// A preamble of the newest version, for uncompressed records or independently recoverable
/// chunks. Compression is a writer choice, not a requirement of this version.
pub fn encode_latest_preamble(header: &Header) -> Vec<u8> {
    preamble(header, VERSION)
}

/// A preamble of the newest version for a writer that stores capture batches in chunks.
/// The container is identical to [`encode_latest_preamble`]; each chunk selects its storage.
pub fn encode_latest_chunked_preamble(header: &Header) -> Vec<u8> {
    encode_latest_preamble(header)
}

fn preamble(header: &Header, version: u16) -> Vec<u8> {
    let mut payload = Encoder::default();
    codec::header(&mut payload, header);
    let mut out = Encoder::default();
    out.bytes.extend_from_slice(&MAGIC);
    out.u16(version);
    out.u32(payload.bytes.len() as u32);
    out.bytes.extend_from_slice(&payload.bytes);
    out.bytes
}

/// One legacy frame record, pinned to the version 1 through 3 joint layout.
/// Component flags are lossily reduced to their conjunctions, as in [`encode_legacy_frame`].
pub fn encode_frame(frame: &Frame) -> Vec<u8> {
    encode_legacy_frame(frame)
}

/// Explicitly down-convert a frame to the version 1 through 3 layout.
/// Only `valid()` and `tracked()` are stored; independent component flags are lost.
pub fn encode_legacy_frame(frame: &Frame) -> Vec<u8> {
    encode_frame_with_schema(frame, FrameSchema::Legacy)
}

/// One frame record of the newest version, preserving every independent joint flag.
pub fn encode_latest_frame(frame: &Frame) -> Vec<u8> {
    encode_frame_with_schema(frame, FrameSchema::V4)
}

/// Encode one framed record with the joint schema selected for its container.
pub fn encode_frame_with_schema(frame: &Frame, schema: FrameSchema) -> Vec<u8> {
    let mut payload = Encoder::default();
    codec::frame(&mut payload, frame, schema);
    let mut out = Encoder::default();
    out.u8(TAG_FRAME);
    out.u32(payload.bytes.len() as u32);
    out.bytes.extend_from_slice(&payload.bytes);
    out.bytes
}

/// Decode exactly one framed record with an explicit joint schema.
/// Unlike whole-file recovery, an incomplete standalone record is an error.
pub fn decode_frame_with_schema(bytes: &[u8], schema: FrameSchema) -> Result<Frame, DecodeError> {
    let mut input = wire::Decoder::new(bytes);
    let tag = input.u8()?;
    if tag != TAG_FRAME {
        return Err(chunk::invalid("frame record tag", u64::from(tag), 0));
    }
    let len = input.u32()? as usize;
    read::record_bound(tag, len, input.offset())?;
    let mut payload = input.sub(len)?;
    let frame = codec::read_frame(&mut payload, schema)?;
    payload.finish("frame")?;
    input.finish("frame record")?;
    Ok(frame)
}

/// The independent input-history record tag. Its payload schema is independent of frame schemas.
pub const TAG_INPUT: u8 = 2;

/// Encode one bounded input record. Invalid producers do not silently truncate paths or routes.
pub fn encode_input(captured: &input::CapturedInput) -> Result<Vec<u8>, DecodeError> {
    if let input::InputRecord::Group(group) = &captured.record
        && !group.is_bounded()
    {
        return Err(DecodeError {
            offset: 0,
            kind: DecodeErrorKind::InvalidValue {
                field: "input group bounds",
                value: group.samples.len() as u64,
            },
        });
    }
    if let input::InputRecord::Policy(policy) = &captured.record
        && !policy.is_valid()
    {
        return Err(DecodeError {
            offset: 0,
            kind: DecodeErrorKind::InvalidValue {
                field: "input policy decision",
                value: u64::from(policy.version),
            },
        });
    }
    let mut payload = Encoder::default();
    input_codec::encode(&mut payload, captured);
    let mut out = Encoder::default();
    out.u8(TAG_INPUT);
    out.u32(payload.bytes.len() as u32);
    out.bytes.extend_from_slice(&payload.bytes);
    Ok(out.bytes)
}

/// The event record tag, version 5 onwards.
pub const TAG_EVENT: u8 = 4;

/// Encode one event record. An event whose lists exceed the format's bound is refused rather
/// than silently truncated.
pub fn encode_event(event: &event::Event) -> Result<Vec<u8>, DecodeError> {
    if !event_codec::is_bounded(event) {
        return Err(DecodeError {
            offset: 0,
            kind: DecodeErrorKind::InvalidValue {
                field: "event list bounds",
                value: event_codec::MAX_LIST as u64,
            },
        });
    }
    let mut payload = Encoder::default();
    event_codec::encode(&mut payload, event);
    let mut out = Encoder::default();
    out.u8(TAG_EVENT);
    out.u32(payload.bytes.len() as u32);
    out.bytes.extend_from_slice(&payload.bytes);
    Ok(out.bytes)
}

/// Read a whole file within [`DecodeLimits::default`].
pub fn decode(bytes: &[u8]) -> Result<Recording, DecodeError> {
    decode_with_limits(bytes, DecodeLimits::default())
}

/// A session state as its raw `XrSessionState` value, since the OpenXR type has no serialization.
#[cfg(feature = "serde")]
fn serialize_session_state<S: serde::Serializer>(
    state: &Option<SessionState>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serde::Serialize::serialize(&state.map(SessionState::into_raw), serializer)
}

/// The bytes a file starts with.
const MAGIC: [u8; 8] = *b"JC3VRTRK";

/// The bytes of a record's tag and length.
const RECORD_FRAMING: usize = 5;
