//! A screen-door stipple of whatever a pixel shader draws too close to the eye.
//!
//! [`stipple_near_eye`] puts a prologue ahead of a pixel shader's first instruction that discards a
//! share of its pixels by their depth from the eye, so a surface fades from opaque to a screen door
//! over a band of view depth, the usual signal that an object is too close. The depth is
//! `SV_Position.w`, the pixel's clip-space `w`, which a perspective projection makes the view-space
//! depth along the eye's axis; every eye's own projection gives it, so the stipple is per eye in a
//! two-pass render and under the single-pass collapse alike, with nothing to bind.
//!
//! Which pixels survive is an ordered 4×4 Bayer threshold on the integer pixel position, read
//! against the coverage the depth gives:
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
//! mad_sat s.x, v0.w, l(scale), l(bias)     // where the depth lies in the band
//! mad     s.x, s.x, l(1 - min), l(min)     // the share of the pixels kept
//! ge      s.x, s.w, s.x
//! discard_nz s.x
//! ```
//!
//! The pattern repeats every four pixels, so under the collapse it is the same in an eye's half as in
//! an eye-sized render wherever the eye's width is a multiple of four. Every rewrite the payload makes
//! before this one keeps working, since the prologue only adds a temp and reads the pixel position.

use crate::{
    container::{Dxbc, DxbcError},
    isa::{
        INTERPOLATION_LINEAR_NOPERSPECTIVE, OPCODE_AND, OPCODE_DCL_INPUT_PS_SIV, OPCODE_DCL_TEMPS,
        OPCODE_GE, OPCODE_IADD, OPCODE_MAD, OPCODE_USHR, OPERAND_IMM32_VECTOR,
        OPERAND_INPUT_SWIZZLE_XYXX, OPERAND_TEMP_SWIZZLE_XYXX, SB_NAME_POSITION,
        SIGNATURE_SYSVALUE_POSITION, W, X, Y, Z, dst, dst_mask, imm, input, instruction, src,
    },
    rewrite::common::{SIGNATURE_ELEMENT_LEN, reassemble, signature_register},
    tokens::{ShaderStage, TokenStream},
};

/// The view-depth band a near-eye stipple fades over, and how far it fades.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StippleBand {
    /// The view depth at and beyond which every pixel is drawn, metres.
    pub opaque_from_m: f32,
    /// The view depth at and within which only [`min_coverage`](Self::min_coverage) of the pixels
    /// are drawn, metres. Below [`opaque_from_m`](Self::opaque_from_m).
    pub stippled_within_m: f32,
    /// The share of the pixels drawn at and within
    /// [`stippled_within_m`](Self::stippled_within_m), in `[0, 1]`.
    pub min_coverage: f32,
}

impl StippleBand {
    /// The share of the pixels drawn at view depth `depth_m`: [`min_coverage`](Self::min_coverage)
    /// within the band's near edge, all of them beyond its far edge, and linear between. What the
    /// prologue computes, for the callers that reason about it.
    pub fn coverage(&self, depth_m: f32) -> f32 {
        let [scale, bias] = self.depth_terms();
        let through = (depth_m * scale + bias).clamp(0.0, 1.0);
        through * (1.0 - self.min_coverage) + self.min_coverage
    }

    /// The scale and bias that take a view depth to its place in the band, zero at the near edge and
    /// one at the far edge.
    fn depth_terms(&self) -> [f32; 2] {
        let width = (self.opaque_from_m - self.stippled_within_m).max(f32::EPSILON);
        [width.recip(), -self.stippled_within_m / width]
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
/// [`DxbcError::NotPixelShader`] for another stage and [`DxbcError::NoPixelPosition`] for a pixel
/// shader whose input signature carries no `SV_Position`.
pub fn stipple_near_eye(blob: &[u8], band: StippleBand) -> Result<Vec<u8>, DxbcError> {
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
    let new_shex = rewrite(&stream, position, band)?;
    let osgn = dxbc
        .chunk(b"OSGN")
        .ok_or(DxbcError::MissingOutputSignature)?
        .body(blob)
        .to_vec();
    reassemble(&dxbc, blob, new_isgn, osgn, new_shex, false)
}

/// The opcodes only this rewrite emits.
const OPCODE_DISCARD: u32 = 0x0d;
const OPCODE_FTOU: u32 = 0x1c;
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
const ADDED_TEMPS: u32 = 1;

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

/// Rebuild the shader chunk: widen or add the position's declaration, add the prologue's temp, and
/// put the prologue ahead of the first instruction.
fn rewrite(stream: &TokenStream, position: u32, band: StippleBand) -> Result<Vec<u8>, DxbcError> {
    let tokens = stream.tokens();
    let mut temps = None;
    let mut position_declared = false;
    for insn in stream.instructions() {
        let insn = insn?;
        match insn.opcode {
            OPCODE_DCL_TEMPS => temps = tokens.get(insn.start + 1).copied(),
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
            emit_prologue(&mut out, scratch, position, band)?;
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

/// Emit the prologue of the module docs into temp `s`, reading the pixel position from input
/// register `position`.
fn emit_prologue(
    out: &mut Vec<u32>,
    s: u32,
    position: u32,
    band: StippleBand,
) -> Result<(), DxbcError> {
    let [scale, bias] = band.depth_terms();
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
    let swizzle_xyxx = [OPERAND_TEMP_SWIZZLE_XYXX, s];
    let f = |value: f32| imm(value.to_bits());
    emit(OPCODE_FTOU, &[&dst_mask(s, 0b0011), &pixel])?;
    emit(OPCODE_AND, &[&dst_mask(s, 0b0011), &swizzle_xyxx, &tile])?;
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
        OPCODE_MAD | SATURATE,
        &[&dst(s, X), &input(position, W), &f(scale), &f(bias)],
    )?;
    emit(
        OPCODE_MAD,
        &[
            &dst(s, X),
            &src(s, X),
            &f(1.0 - band.min_coverage),
            &f(band.min_coverage),
        ],
    )?;
    emit(OPCODE_GE, &[&dst(s, X), &src(s, W), &src(s, X)])?;
    emit(OPCODE_DISCARD | TEST_NONZERO, &[&src(s, X)])?;
    Ok(())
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

    /// The position declaration's operand is an input's `.xyw`, as the generic builder spells it.
    #[test]
    fn the_position_declaration_reads_xyw() {
        let temp = dst_mask(0, POSITION_MASK)[0];
        assert_eq!(OPERAND_INPUT_MASK_XYW, temp | 1 << 12);
    }
}
