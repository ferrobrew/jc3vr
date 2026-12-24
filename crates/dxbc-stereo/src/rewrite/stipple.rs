//! A screen-door stipple of whatever a pixel shader draws too close to the eye.
//!
//! [`stipple_near_eye`] puts a prologue ahead of a pixel shader's first instruction that discards a
//! share of its pixels by their distance from the eye, so a surface fades from opaque to a screen
//! door over a band of distance, the usual signal that an object is too close. The distance is along
//! the pixel's own view ray: `SV_Position.w`, the view depth along the eye's axis, times the length of
//! the ray that reaches unit depth at the pixel. The depth alone grows shorter than the distance
//! toward the edge of a wide view, so a still surface would fade as the head turned.
//!
//! What the prologue reads per draw comes from a constant buffer the caller binds at
//! [`STIPPLE_CB_REGISTER`] ([`StippleConstants::rows`]): each eye's ray over its pixels, the first
//! pixel of the right eye's half where one target holds both eyes, the band, and two balls in the
//! eye's view within which the surface keeps its pixels ([`SolidBall`]). The shader is then the same
//! for every eye, stereo mode, and band, and is built once.
//!
//! Which pixels survive is an ordered 4×4 Bayer threshold on the integer pixel position, read
//! against the coverage the distance gives:
//!
//! ```text
//! ftou    s.xy, v0.xyxx                    // the pixel
//! and     s.xy, s.xyxx, l(3, 3, 0, 0)      // its place in the 4×4 tile
//! xor     s.z, s.x, s.y                    // a = x ^ y
//! and     s.w, s.z, l(2)                   // bit 1 of a, in place
//! ushr    s.x, s.y, l(1)                   // bit 1 of y, to bit 0
//! iadd    s.w, s.w, s.x
//! bfi     s.w, l(1), l(2), s.y, s.w        // bit 0 of y, to bit 2
//! bfi     s.w, l(1), l(3), s.z, s.w        // bit 0 of a, to bit 3: the Bayer index
//! utof    s.w, s.w
//! mad     s.w, s.w, l(1/16), l(1/32)       // the threshold, in (0, 1)
//! ge      s.x, v0.x, cb10[2].x             // whether the pixel is the right eye's
//! movc    t.xyzw, s.xxxx, cb10[1], cb10[0] // the eye's ray terms
//! movc    u.xyzw, s.xxxx, cb10[6], cb10[4] // the balls in the eye's view, their centres negated
//! movc    v.xyzw, s.xxxx, cb10[7], cb10[5]
//! mad     t.xy, v0.xyxx, t.xzxx, t.ywyy    // the ray to the pixel, at unit depth
//! dp2     s.x, t.xyxx, t.xyxx
//! add     s.x, s.x, l(1)
//! sqrt    s.x, s.x                         // the ray's length
//! mul     s.x, s.x, v0.w                   // the distance from the eye
//! mad_sat s.x, s.x, cb10[2].y, cb10[2].z   // where it lies in the band
//! mad     s.x, s.x, cb10[3].x, cb10[3].y   // the share of the pixels kept
//! mul     t.xy, t.xyxx, v0.wwww            // the surface point in the eye's view
//! mov     t.z, v0.w
//! add     u.xyz, u.xyzx, t.xyzx            // then for each ball: the point from its centre
//! dp3     s.y, u.xyzx, u.xyzx
//! sqrt    s.y, s.y
//! mad_sat s.y, s.y, cb10[3].z, cb10[3].w   // one within the ball, and zero past its fade
//! mul     s.y, s.y, u.w
//! max     s.x, s.x, s.y                    // the ball keeps the pixels the band would drop
//! ge      s.x, s.w, s.x
//! discard_nz s.x
//! ```
//!
//! The pattern repeats every four pixels, so under the collapse it is the same in an eye's half as in
//! an eye-sized render wherever the eye's width is a multiple of four. Every rewrite the payload makes
//! before this one keeps working, since the prologue only adds temps and a buffer no shader of the
//! game's reads, and reads the pixel position.

use crate::{
    container::{Dxbc, DxbcError},
    isa::{
        INTERPOLATION_LINEAR_NOPERSPECTIVE, OPCODE_ADD, OPCODE_AND, OPCODE_DCL_CONSTANT_BUFFER,
        OPCODE_DCL_INPUT_PS_SIV, OPCODE_DCL_TEMPS, OPCODE_DP2, OPCODE_GE, OPCODE_IADD, OPCODE_MAD,
        OPCODE_MAX, OPCODE_MOV, OPCODE_MOVC, OPCODE_MUL, OPCODE_USHR, OPERAND_CB_2D_SELECT_X,
        OPERAND_IMM32_VECTOR, OPERAND_INPUT_SWIZZLE_XYXX, OPERAND_TEMP_SWIZZLE_XYXX,
        OPERAND_TYPE_INPUT, OPERAND_TYPE_TEMP, SB_NAME_POSITION, SELECTION_SWIZZLE,
        SIGNATURE_SYSVALUE_POSITION, W, X, Y, Z, dst, dst_mask, imm, input, instruction, src,
    },
    rewrite::common::{
        OPERAND_CB_2D_IMM, SIGNATURE_ELEMENT_LEN, declared_register, reassemble, signature_register,
    },
    tokens::{ShaderStage, TokenStream},
};

/// The pixel-stage constant buffer the stippled shaders read, free across the game's pixel shaders and
/// every other rewrite of them.
pub const STIPPLE_CB_REGISTER: u32 = 10;
/// The buffer's size in float4 rows.
pub const STIPPLE_CB_ROWS: usize = 8;

/// The band of distance from the eye a near-eye stipple fades over, and how far it fades.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StippleBand {
    /// The distance at and beyond which every pixel is drawn, metres.
    pub opaque_from_m: f32,
    /// The distance at and within which only [`min_coverage`](Self::min_coverage) of the pixels
    /// are drawn, metres. Below [`opaque_from_m`](Self::opaque_from_m).
    pub stippled_within_m: f32,
    /// The share of the pixels drawn at and within
    /// [`stippled_within_m`](Self::stippled_within_m), in `[0, 1]`.
    pub min_coverage: f32,
}

impl StippleBand {
    /// The share of the pixels drawn at `distance_m` from the eye:
    /// [`min_coverage`](Self::min_coverage) within the band's near edge, all of them beyond its far
    /// edge, and linear between. What the prologue computes, for the callers that reason about it.
    pub fn coverage(&self, distance_m: f32) -> f32 {
        let [scale, bias] = self.distance_terms();
        let through = (distance_m * scale + bias).clamp(0.0, 1.0);
        through * (1.0 - self.min_coverage) + self.min_coverage
    }

    /// This band with its fade taken back by `solid`, in `[0, 1]`: the band itself at zero, and every
    /// pixel drawn at any distance at one.
    pub fn eased_solid(self, solid: f32) -> Self {
        Self {
            min_coverage: 1.0 - (1.0 - self.min_coverage) * (1.0 - solid.clamp(0.0, 1.0)),
            ..self
        }
    }

    /// The scale and bias that take a distance to its place in the band, zero at the near edge and
    /// one at the far edge.
    fn distance_terms(&self) -> [f32; 2] {
        let width = (self.opaque_from_m - self.stippled_within_m).max(f32::EPSILON);
        [width.recip(), -self.stippled_within_m / width]
    }
}

/// An eye's view ray over its pixels: the ray through pixel position `p` reaches unit view depth at
/// `(p.x * scale[0] + bias[0], p.y * scale[1] + bias[1])` across the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyeRays {
    pub scale: [f32; 2],
    pub bias: [f32; 2],
}

/// Where an eye's image lies in its target, pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyeWindow {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl EyeRays {
    /// Every ray along the eye's axis, which makes the distance the view depth: for a draw whose
    /// projection is not known.
    pub const AXIAL: Self = Self {
        scale: [0.0; 2],
        bias: [0.0; 2],
    };

    /// The rays of a projection with the clip-space `scale` of the view's `x` and `y`, and their
    /// `shear` by its depth (the off-axis terms: `clip.x = scale[0] * x + shear[0] * z`, with `z`
    /// negative ahead of the eye and `clip.w = -z`), over `window`.
    pub fn new(scale: [f32; 2], shear: [f32; 2], window: EyeWindow) -> Self {
        Self {
            scale: [
                2.0 / (window.width * scale[0]),
                -2.0 / (window.height * scale[1]),
            ],
            bias: [
                (shear[0] - 1.0 - 2.0 * window.left / window.width) / scale[0],
                (shear[1] + 1.0 + 2.0 * window.top / window.height) / scale[1],
            ],
        }
    }

    /// The distance from the eye of a surface at view depth `depth_m` seen at pixel position
    /// `(x, y)`. What the prologue computes.
    pub fn distance(&self, x: f32, y: f32, depth_m: f32) -> f32 {
        let across = [
            x * self.scale[0] + self.bias[0],
            y * self.scale[1] + self.bias[1],
        ];
        depth_m * (1.0 + across[0] * across[0] + across[1] * across[1]).sqrt()
    }

    fn row(&self) -> [f32; 4] {
        [self.scale[0], self.bias[0], self.scale[1], self.bias[1]]
    }
}

/// A ball in an eye's view within which a surface keeps its pixels, whatever its distance from the
/// eye.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolidBall {
    /// The centre from the eye: right, up, and ahead, metres.
    pub centre: [f32; 3],
    /// How far the ball holds the stipple back, in `[0, 1]`.
    pub solid: f32,
}

impl SolidBall {
    /// No ball.
    pub const NONE: Self = Self {
        centre: [0.0; 3],
        solid: 0.0,
    };

    /// The buffer's row: the centre negated, for the prologue to add.
    fn row(&self) -> [f32; 4] {
        let [x, y, z] = self.centre;
        [-x, -y, -z, self.solid.clamp(0.0, 1.0)]
    }
}

/// How far a [`SolidBall`] reaches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolidReach {
    /// The surface is held back in full up to here from the centre, metres.
    pub whole_m: f32,
    /// And not at all from here on. Above [`whole_m`](Self::whole_m).
    pub none_m: f32,
}

impl SolidReach {
    /// The share of its hold-back a ball has `distance_m` from its centre. What the prologue
    /// computes.
    pub fn share(&self, distance_m: f32) -> f32 {
        let [scale, bias] = self.terms();
        (distance_m * scale + bias).clamp(0.0, 1.0)
    }

    fn terms(&self) -> [f32; 2] {
        let width = (self.none_m - self.whole_m).max(f32::EPSILON);
        [-width.recip(), self.none_m / width]
    }
}

/// What the stippled shaders read for a draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StippleConstants {
    /// Each eye's rays; the first eye's alone are read while [`boundary`](Self::boundary) is `None`.
    pub eyes: [EyeRays; 2],
    /// The first pixel column of the right eye's half, where one target holds both eyes.
    pub boundary: Option<f32>,
    pub band: StippleBand,
    /// Each eye's balls, as [`eyes`](Self::eyes) has the eyes.
    pub balls: [[SolidBall; 2]; 2],
    pub reach: SolidReach,
}

impl StippleConstants {
    /// The buffer's rows, as the prologue reads them.
    pub fn rows(&self) -> [[f32; 4]; STIPPLE_CB_ROWS] {
        let [scale, bias] = self.band.distance_terms();
        let [reach_scale, reach_bias] = self.reach.terms();
        let least = self.band.min_coverage;
        [
            self.eyes[0].row(),
            self.eyes[1].row(),
            [self.boundary.unwrap_or(f32::MAX), scale, bias, 0.0],
            [1.0 - least, least, reach_scale, reach_bias],
            self.balls[0][0].row(),
            self.balls[0][1].row(),
            self.balls[1][0].row(),
            self.balls[1][1].row(),
        ]
    }
}

/// The threshold of the 4×4 Bayer tile at pixel `(x, y)`: the share of a surface's pixels that must
/// be drawn for this one to be. The prologue's arithmetic, in the order it runs.
pub fn stipple_threshold(x: u32, y: u32) -> f32 {
    let (x, y) = (x & 3, y & 3);
    let a = x ^ y;
    let index = (a & 1) << 3 | (y & 1) << 2 | (a & 2) | y >> 1;
    index as f32 / 16.0 + 1.0 / 32.0
}

/// Add the near-eye stipple of the module docs to a pixel shader. Returns
/// [`DxbcError::NotPixelShader`] for another stage, [`DxbcError::NoPixelPosition`] for a pixel
/// shader whose input signature carries no `SV_Position`, and
/// [`DxbcError::StippleSlotTaken`] for one that already reads [`STIPPLE_CB_REGISTER`].
pub fn stipple_near_eye(blob: &[u8]) -> Result<Vec<u8>, DxbcError> {
    let dxbc = Dxbc::parse(blob)?;
    let shex = dxbc
        .chunk(b"SHEX")
        .ok_or(DxbcError::UnsupportedShaderModel)?;
    let stream = TokenStream::new(shex.body(blob))?;
    if stream.stage() != ShaderStage::Pixel {
        return Err(DxbcError::NotPixelShader);
    }
    let isgn = dxbc
        .chunk(b"ISGN")
        .ok_or(DxbcError::MissingInputSignature)?
        .body(blob);
    let (position, _) =
        signature_register(isgn, "SV_Position", 0).ok_or(DxbcError::NoPixelPosition)?;
    let new_isgn = mark_position_read(isgn)?;
    let new_shex = rewrite(&stream, position)?;
    let osgn = dxbc
        .chunk(b"OSGN")
        .ok_or(DxbcError::MissingOutputSignature)?
        .body(blob)
        .to_vec();
    reassemble(&dxbc, blob, new_isgn, osgn, new_shex, false)
}

/// The opcodes only this rewrite emits.
const OPCODE_DISCARD: u32 = 0x0d;
const OPCODE_DP3: u32 = 0x10;
const OPCODE_FTOU: u32 = 0x1c;
const OPCODE_SQRT: u32 = 0x4b;
const OPCODE_UTOF: u32 = 0x56;
const OPCODE_XOR: u32 = 0x57;
const OPCODE_BFI: u32 = 0x8c;
/// The opcode-token bit that clamps a float result to `[0, 1]`.
const SATURATE: u32 = 1 << 13;
/// The opcode-token bit that makes a conditional instruction test for non-zero.
const TEST_NONZERO: u32 = 1 << 18;
/// The components of the pixel position the prologue reads: `.x`, `.y`, and `.w`.
const POSITION_MASK: u32 = 0b1011;
/// `vN.xyw` as the destination of an input declaration, followed by the register index.
const OPERAND_INPUT_MASK_XYW: u32 = 0x0010_10b2;
/// The temps the prologue adds.
const ADDED_TEMPS: u32 = 4;

/// Mark `SV_Position`'s `.xyw` read in the input signature, so the signature agrees with the
/// declaration the rewrite widens or adds.
fn mark_position_read(isgn: &[u8]) -> Result<Vec<u8>, DxbcError> {
    let field = |at: usize| {
        isgn.get(at..at + 4)
            .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")) as usize)
            .ok_or(DxbcError::MalformedSignature)
    };
    let (count, table) = (field(0)?, field(4)?);
    let mut out = isgn.to_vec();
    for i in 0..count {
        let record = table + i * SIGNATURE_ELEMENT_LEN;
        let system_value = field(record + 8)? as u32;
        if system_value == SIGNATURE_SYSVALUE_POSITION {
            *out.get_mut(record + 21)
                .ok_or(DxbcError::MalformedSignature)? |= POSITION_MASK as u8;
            return Ok(out);
        }
    }
    Err(DxbcError::NoPixelPosition)
}

/// Rebuild the shader chunk: declare the buffer, widen or add the position's declaration, add the
/// prologue's temps, and put the prologue ahead of the first instruction.
fn rewrite(stream: &TokenStream, position: u32) -> Result<Vec<u8>, DxbcError> {
    let tokens = stream.tokens();
    let mut temps = None;
    let mut position_declared = false;
    for insn in stream.instructions() {
        let insn = insn?;
        match insn.opcode {
            OPCODE_DCL_TEMPS => temps = tokens.get(insn.start + 1).copied(),
            OPCODE_DCL_CONSTANT_BUFFER
                if declared_register(tokens, &insn)? == STIPPLE_CB_REGISTER =>
            {
                return Err(DxbcError::StippleSlotTaken);
            }
            OPCODE_DCL_INPUT_PS_SIV if tokens.get(insn.end - 1) == Some(&SB_NAME_POSITION) => {
                position_declared = true;
            }
            _ => {}
        }
    }
    let scratch = temps.unwrap_or(0);
    let mut out = Vec::with_capacity(tokens.len() + 128);
    out.extend_from_slice(&tokens[..2]);
    let mut prologue_done = false;
    for insn in stream.instructions() {
        let insn = insn?;
        if !insn.is_declaration() && !prologue_done {
            out.extend([
                instruction(OPCODE_DCL_CONSTANT_BUFFER, 4)?,
                OPERAND_CB_2D_IMM,
                STIPPLE_CB_REGISTER,
                STIPPLE_CB_ROWS as u32,
            ]);
            if !position_declared {
                out.extend([
                    instruction(
                        INTERPOLATION_LINEAR_NOPERSPECTIVE << 11 | OPCODE_DCL_INPUT_PS_SIV,
                        4,
                    )?,
                    OPERAND_INPUT_MASK_XYW,
                    position,
                    SB_NAME_POSITION,
                ]);
            }
            if temps.is_none() {
                out.extend([instruction(OPCODE_DCL_TEMPS, 2)?, ADDED_TEMPS]);
            }
            emit_prologue(&mut out, scratch, position)?;
            prologue_done = true;
        }
        match insn.opcode {
            OPCODE_DCL_TEMPS => out.extend([tokens[insn.start], scratch + ADDED_TEMPS]),
            OPCODE_DCL_INPUT_PS_SIV if tokens.get(insn.end - 1) == Some(&SB_NAME_POSITION) => {
                out.push(tokens[insn.start]);
                out.push(tokens[insn.start + 1] | POSITION_MASK << 4);
                out.extend_from_slice(&tokens[insn.start + 2..insn.end]);
            }
            _ => out.extend_from_slice(&tokens[insn.start..insn.end]),
        }
    }
    if !prologue_done {
        return Err(DxbcError::UnexpectedEndOfTokens);
    }
    out[1] = u32::try_from(out.len()).map_err(|_| DxbcError::InstructionTooLong)?;
    Ok(out.iter().flat_map(|t| t.to_le_bytes()).collect())
}

/// Emit the prologue of the module docs into the added temps from `s` on, reading the pixel position from
/// input register `position`.
fn emit_prologue(out: &mut Vec<u32>, s: u32, position: u32) -> Result<(), DxbcError> {
    let (t, balls) = (s + 1, [s + 2, s + 3]);
    let mut emit = |opcode: u32, operands: &[&[u32]]| -> Result<(), DxbcError> {
        let length = 1 + operands.iter().map(|operand| operand.len()).sum::<usize>();
        out.push(instruction(opcode, length)?);
        for operand in operands {
            out.extend_from_slice(operand);
        }
        Ok(())
    };
    let pixel = [OPERAND_INPUT_SWIZZLE_XYXX, position];
    let tile = [OPERAND_IMM32_VECTOR, 3, 3, 0, 0];
    let f = |value: f32| imm(value.to_bits());
    let row = |row: u32| [OPERAND_CB_2D_IMM, STIPPLE_CB_REGISTER, row];
    let term = |row: u32, component: u32| {
        [
            OPERAND_CB_2D_SELECT_X | component << 4,
            STIPPLE_CB_REGISTER,
            row,
        ]
    };
    emit(OPCODE_FTOU, &[&dst_mask(s, 0b0011), &pixel])?;
    emit(
        OPCODE_AND,
        &[&dst_mask(s, 0b0011), &[OPERAND_TEMP_SWIZZLE_XYXX, s], &tile],
    )?;
    emit(OPCODE_XOR, &[&dst(s, Z), &src(s, X), &src(s, Y)])?;
    emit(OPCODE_AND, &[&dst(s, W), &src(s, Z), &imm(2)])?;
    emit(OPCODE_USHR, &[&dst(s, X), &src(s, Y), &imm(1)])?;
    emit(OPCODE_IADD, &[&dst(s, W), &src(s, W), &src(s, X)])?;
    emit(
        OPCODE_BFI,
        &[&dst(s, W), &imm(1), &imm(2), &src(s, Y), &src(s, W)],
    )?;
    emit(
        OPCODE_BFI,
        &[&dst(s, W), &imm(1), &imm(3), &src(s, Z), &src(s, W)],
    )?;
    emit(OPCODE_UTOF, &[&dst(s, W), &src(s, W)])?;
    emit(
        OPCODE_MAD,
        &[&dst(s, W), &src(s, W), &f(1.0 / 16.0), &f(1.0 / 32.0)],
    )?;
    emit(
        OPCODE_GE,
        &[&dst(s, X), &input(position, X), &term(BOUNDARY_ROW, X)],
    )?;
    emit(
        OPCODE_MOVC,
        &[
            &dst_mask(t, 0b1111),
            &swizzled(s, [X, X, X, X]),
            &row(1),
            &row(0),
        ],
    )?;
    for (ball, row_of) in balls.into_iter().zip(BALL_ROW..) {
        emit(
            OPCODE_MOVC,
            &[
                &dst_mask(ball, 0b1111),
                &swizzled(s, [X, X, X, X]),
                &row(row_of + balls.len() as u32),
                &row(row_of),
            ],
        )?;
    }
    emit(
        OPCODE_MAD,
        &[
            &dst_mask(t, 0b0011),
            &pixel,
            &swizzled(t, [X, Z, X, X]),
            &swizzled(t, [Y, W, Y, Y]),
        ],
    )?;
    emit(
        OPCODE_DP2,
        &[
            &dst(s, X),
            &swizzled(t, [X, Y, X, X]),
            &swizzled(t, [X, Y, X, X]),
        ],
    )?;
    emit(OPCODE_ADD, &[&dst(s, X), &src(s, X), &f(1.0)])?;
    emit(OPCODE_SQRT, &[&dst(s, X), &src(s, X)])?;
    emit(OPCODE_MUL, &[&dst(s, X), &src(s, X), &input(position, W)])?;
    emit(
        OPCODE_MAD | SATURATE,
        &[
            &dst(s, X),
            &src(s, X),
            &term(BOUNDARY_ROW, Y),
            &term(BOUNDARY_ROW, Z),
        ],
    )?;
    emit(
        OPCODE_MAD,
        &[
            &dst(s, X),
            &src(s, X),
            &term(COVERAGE_ROW, X),
            &term(COVERAGE_ROW, Y),
        ],
    )?;
    let point = swizzled(t, [X, Y, Z, X]);
    emit(
        OPCODE_MUL,
        &[
            &dst_mask(t, 0b0011),
            &swizzled(t, [X, Y, X, X]),
            &swizzled_of(OPERAND_TYPE_INPUT, position, [W, W, W, W]),
        ],
    )?;
    emit(OPCODE_MOV, &[&dst(t, Z), &input(position, W)])?;
    for ball in balls {
        let from_centre = swizzled(ball, [X, Y, Z, X]);
        emit(OPCODE_ADD, &[&dst_mask(ball, 0b0111), &from_centre, &point])?;
        emit(OPCODE_DP3, &[&dst(s, Y), &from_centre, &from_centre])?;
        emit(OPCODE_SQRT, &[&dst(s, Y), &src(s, Y)])?;
        emit(
            OPCODE_MAD | SATURATE,
            &[
                &dst(s, Y),
                &src(s, Y),
                &term(COVERAGE_ROW, Z),
                &term(COVERAGE_ROW, W),
            ],
        )?;
        emit(OPCODE_MUL, &[&dst(s, Y), &src(s, Y), &src(ball, W)])?;
        emit(OPCODE_MAX, &[&dst(s, X), &src(s, X), &src(s, Y)])?;
    }
    emit(OPCODE_GE, &[&dst(s, X), &src(s, W), &src(s, X)])?;
    emit(OPCODE_DISCARD | TEST_NONZERO, &[&src(s, X)])?;
    Ok(())
}

/// The buffer's row with the right eye's first column and the band's distance terms, the one with the
/// coverage's and the balls' reach, and the first of the balls', the first eye's ahead of the second's.
const BOUNDARY_ROW: u32 = 2;
const COVERAGE_ROW: u32 = 3;
const BALL_ROW: u32 = 4;

/// `rN` as a source swizzled by `components`.
fn swizzled(register: u32, components: [u32; 4]) -> [u32; 2] {
    swizzled_of(OPERAND_TYPE_TEMP, register, components)
}

/// The register `register` of the operand type `ty` as a source swizzled by `components`.
fn swizzled_of(ty: u32, register: u32, components: [u32; 4]) -> [u32; 2] {
    let swizzle = components
        .iter()
        .enumerate()
        .fold(0, |bits, (i, component)| bits | component << (2 * i));
    [
        2 | SELECTION_SWIZZLE << 2 | swizzle << 4 | ty << 12 | 1 << 20,
        register,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tile's thresholds are the 4×4 Bayer matrix's, each index once.
    #[test]
    fn the_thresholds_are_the_bayer_matrix() {
        const BAYER: [[u32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
        for (y, row) in BAYER.iter().enumerate() {
            for (x, index) in row.iter().enumerate() {
                let expected = *index as f32 / 16.0 + 1.0 / 32.0;
                assert_eq!(stipple_threshold(x as u32, y as u32), expected);
                assert_eq!(stipple_threshold(x as u32 + 8, y as u32 + 4), expected);
            }
        }
    }

    /// The coverage is the minimum within the band, every pixel beyond it, and keeps the share of the
    /// tile it names between.
    #[test]
    fn the_coverage_spans_the_band() {
        let band = StippleBand {
            opaque_from_m: 0.3,
            stippled_within_m: 0.1,
            min_coverage: 0.25,
        };
        assert_eq!(band.coverage(0.05), 0.25);
        assert_eq!(band.coverage(0.5), 1.0);
        assert!((band.coverage(0.2) - 0.625).abs() < 1e-6);
        let kept = |coverage: f32| {
            (0..4)
                .flat_map(|y| (0..4).map(move |x| (x, y)))
                .filter(|&(x, y)| stipple_threshold(x, y) < coverage)
                .count()
        };
        assert_eq!(kept(band.coverage(0.05)), 4);
        assert_eq!(kept(band.coverage(1.0)), 16);
    }

    /// The distance is the length of the ray to the surface: the view depth at the axis, and longer
    /// than it toward the edge, by the same amount in an eye's half of a shared target as in its own.
    #[test]
    fn the_distance_is_along_the_ray() {
        // Tangents of -1.2 and 0.9 across, and -1 and 1.1 up.
        let (scale, shear) = ([2.0 / 2.1, 2.0 / 2.1], [-0.3 / 2.1, 0.1 / 2.1]);
        let window = EyeWindow {
            left: 0.0,
            top: 0.0,
            width: 2000.0,
            height: 2100.0,
        };
        let alone = EyeRays::new(scale, shear, window);
        let expected = |tan_x: f32, tan_y: f32| 0.2 * (1.0 + tan_x * tan_x + tan_y * tan_y).sqrt();
        for (x, y, tan_x, tan_y) in [
            (0.0, 0.0, -1.2, 1.1),
            (2000.0, 0.0, 0.9, 1.1),
            (0.0, 2100.0, -1.2, -1.0),
            (1.2 / 2.1 * 2000.0, 1.1 / 2.1 * 2100.0, 0.0, 0.0),
        ] {
            let distance = alone.distance(x, y, 0.2);
            assert!(
                (distance - expected(tan_x, tan_y)).abs() < 1e-5,
                "{x} {y}: {distance}"
            );
        }
        let half = EyeRays::new(
            scale,
            shear,
            EyeWindow {
                left: 2000.0,
                ..window
            },
        );
        for (x, y) in [(0.5, 0.5), (700.5, 1800.5), (1999.5, 2099.5)] {
            let (alone, half) = (alone.distance(x, y, 0.2), half.distance(x + 2000.0, y, 0.2));
            assert!((alone - half).abs() < 1e-5, "{alone} {half}");
        }
        assert_eq!(EyeRays::AXIAL.distance(123.0, 456.0, 0.2), 0.2);
    }

    /// Easing a band solid raises its least coverage to every pixel, and leaves the band where it was.
    #[test]
    fn a_band_eased_solid_keeps_every_pixel() {
        let band = StippleBand {
            opaque_from_m: 0.25,
            stippled_within_m: 0.1,
            min_coverage: 0.25,
        };
        assert_eq!(band.eased_solid(0.0), band);
        assert_eq!(band.eased_solid(1.0).coverage(0.0), 1.0);
        let half = band.eased_solid(0.5);
        assert!((half.coverage(0.0) - 0.625).abs() < 1e-6);
        assert_eq!(half.coverage(0.25), 1.0);
    }

    /// The rows the prologue reads give the band's coverage at a distance.
    #[test]
    fn the_rows_carry_the_band() {
        let band = StippleBand {
            opaque_from_m: 0.25,
            stippled_within_m: 0.1,
            min_coverage: 0.25,
        };
        let rows = StippleConstants {
            eyes: [EyeRays::AXIAL; 2],
            boundary: None,
            band,
            balls: [[SolidBall::NONE; 2]; 2],
            reach: SolidReach {
                whole_m: 0.1,
                none_m: 0.2,
            },
        }
        .rows();
        let [
            _,
            _,
            [boundary, scale, bias, _],
            [range, least, reach_scale, reach_bias],
            ..,
        ] = rows;
        for (from, share) in [(0.05, 1.0), (0.1, 1.0), (0.15, 0.5), (0.2, 0.0), (0.4, 0.0)] {
            let held = (from * reach_scale + reach_bias).clamp(0.0, 1.0);
            assert!((held - share).abs() < 1e-5, "{from}: {held}");
        }
        assert_eq!(boundary, f32::MAX);
        for distance in [0.02, 0.1, 0.17, 0.25, 3.0] {
            let coverage = (distance * scale + bias).clamp(0.0, 1.0) * range + least;
            assert!(
                (coverage - band.coverage(distance)).abs() < 1e-6,
                "{distance}"
            );
        }
    }

    /// The position declaration's operand is an input's `.xyw`, as the generic builder spells it.
    #[test]
    fn the_position_declaration_reads_xyw() {
        let temp = dst_mask(0, POSITION_MASK)[0];
        assert_eq!(OPERAND_INPUT_MASK_XYW, temp | 1 << 12);
    }
}
