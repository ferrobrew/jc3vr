//! Write the tree impostors' pushed-back depth in the eye's depth rather than the render camera's.
//!
//! The tree impostor permutations that write depth push each pixel back from the card it lies on,
//! along the direction to the camera, by the depth the normal atlas stores for it, so a distant tree
//! reads as a volume against the terrain under it rather than as a flat card. They project the
//! pushed-back position through the `z` and `w` columns of the view-projection in their own constant
//! buffer and keep the farther of that depth and the card's rasterized one:
//!
//! ```text
//! mad r1.xyz, r0.zzzz, v6.xyzx, v5.xyzx      // the card point pushed back along the view direction
//! mul r0.xy, r1.yyyy, cb1[1].zwzz
//! mad r0.xy, r1.xxxx, cb1[0].zwzz, r0.xyxx
//! mad r0.xy, r1.zzzz, cb1[2].zwzz, r0.xyxx
//! add r0.xy, r0.xyxx, cb1[3].zwzz            // its clip-space z and w
//! div r0.x, r0.x, r0.y
//! min oDepthLE, r0.x, v0.z                   // reverse-Z: the farther of the two
//! ```
//!
//! That view-projection is the render camera's. Under the double-wide collapse the card is drawn into
//! each eye through the eye's own projection, so `SV_Position.z` is the eye's depth, but the
//! pushed-back depth is still the render camera's, which for a canted eye lies farther than the
//! eye's toward the eye's inner edge, by about the ratio of the cosines of the pixel's angle from
//! the two cameras' axes. There it lies behind the terrain the card stands on, the depth test drops
//! the tree, and the terrain shows through: toward each eye's inner edge the distant forests thin
//! out, and the slopes under them read lighter and flatter than in an eye-sized render.
//!
//! [`localize_impostor_depth`] scales the pushed-back depth by the ratio of the card point's depth
//! in the eye (`SV_Position.z`) to its depth through the same matrix, recomputed from the card point
//! the push starts from:
//!
//! ```text
//! mul r6.xy, v5.yyyy, cb1[1].zwzz            // the card point through the same columns
//! mad r6.xy, v5.xxxx, cb1[0].zwzz, r6.xyxx
//! mad r6.xy, v5.zzzz, cb1[2].zwzz, r6.xyxx
//! add r6.xy, r6.xyxx, cb1[3].zwzz
//! div r6.x, r6.x, r6.y                       // its depth through the matrix
//! div r6.y, v0.z, r6.x                       // the eye's depth over it
//! lt r6.z, l(0.0), r6.y
//! lt r6.w, r6.y, l(FLT_MAX)
//! and r6.z, r6.z, r6.w
//! movc r6.y, r6.z, r6.y, l(1.0)              // a ratio that is not finite and positive is one
//! mul r0.x, r0.x, r6.y
//! min oDepthLE, r0.x, v0.z
//! ```
//!
//! The push is short against the card's distance, so the ratio at the card point carries the eye's
//! depth to the pushed-back point to second order in the push over the distance. Wherever the
//! shader's matrix is the one the card was rasterized through (an eye-sized render, and every pass
//! outside the collapse) the ratio is one to rounding, and the depth is the engine's.
//!
//! The shader is found by its shape: the sequence above, with the pushed-back position last written
//! by a `mad` whose addend is an interpolated input, and the `min` taking `SV_Position.z`. The
//! shadow permutations, which write the pushed-back depth through the light's matrix with no `min`,
//! and the debug permutations, which choose between two positions before the projection, do not
//! match.

use crate::{
    container::{Dxbc, DxbcError},
    isa::{
        OPCODE_ADD, OPCODE_AND, OPCODE_DCL_TEMPS, OPCODE_DIV, OPCODE_LT, OPCODE_MAD, OPCODE_MIN,
        OPCODE_MOVC, OPCODE_MUL, OPERAND_EXTENDED, OPERAND_TYPE_CONSTANT_BUFFER,
        OPERAND_TYPE_INPUT, OPERAND_TYPE_TEMP, SELECTION_MASK, SELECTION_SWIZZLE, W, X, Y, Z, dst,
        imm, instruction, select, src,
    },
    rewrite::common::{reassemble, signature_register},
    tokens::{Instruction, ShaderStage, TokenStream},
};

/// Rewrite a tree impostor pixel shader so the depth it pushes back from its card is the eye's
/// (see the module docs). Returns [`DxbcError::NoImpostorDepth`] for a shader that writes no such
/// depth.
pub fn localize_impostor_depth(blob: &[u8]) -> Result<Vec<u8>, DxbcError> {
    let dxbc = Dxbc::parse(blob)?;
    let chunk = |tag: &[u8; 4]| dxbc.chunk(tag).map(|chunk| chunk.body(blob));
    let stream = TokenStream::new(chunk(b"SHEX").ok_or(DxbcError::UnsupportedShaderModel)?)?;
    if stream.stage() != ShaderStage::Pixel {
        return Err(DxbcError::NoImpostorDepth);
    }
    let isgn = chunk(b"ISGN").ok_or(DxbcError::MissingInputSignature)?;
    let (position, _) =
        signature_register(isgn, "SV_Position", 0).ok_or(DxbcError::NoImpostorDepth)?;
    let tokens = stream.tokens();
    let instructions = stream.instructions().collect::<Result<Vec<_>, _>>()?;
    let temps = instructions
        .iter()
        .find(|insn| insn.opcode == OPCODE_DCL_TEMPS)
        .and_then(|insn| tokens.get(insn.start + 1).copied())
        .ok_or(DxbcError::NoImpostorDepth)?;
    let site = find_site(tokens, &instructions, position)?;

    let added = temps;
    let mut out = tokens[..2].to_vec();
    for (index, insn) in instructions.iter().enumerate() {
        if insn.opcode == OPCODE_DCL_TEMPS {
            out.extend([tokens[insn.start], temps + 1]);
            continue;
        }
        if index == site.depth_min {
            emit_correction(&mut out, tokens, &instructions, &site, added)?;
        }
        out.extend_from_slice(&tokens[insn.start..insn.end]);
    }
    out[1] = u32::try_from(out.len()).map_err(|_| DxbcError::InstructionTooLong)?;
    reassemble(
        &dxbc,
        blob,
        isgn.to_vec(),
        chunk(b"OSGN")
            .ok_or(DxbcError::MissingOutputSignature)?
            .to_vec(),
        out.iter().flat_map(|token| token.to_le_bytes()).collect(),
        false,
    )
}

/// `oDepth`, the depth output.
const OPERAND_TYPE_OUTPUT_DEPTH: u32 = 0x0c;
/// `oDepthGE`, the conservative depth output no nearer than the rasterized depth.
const OPERAND_TYPE_OUTPUT_DEPTH_GREATER_EQUAL: u32 = 0x26;
/// `oDepthLE`, the conservative depth output no farther than the rasterized depth.
const OPERAND_TYPE_OUTPUT_DEPTH_LESS_EQUAL: u32 = 0x27;

/// The bit pattern of the largest finite `f32`.
const FLT_MAX_BITS: u32 = 0x7f7f_ffff;
/// The bit pattern of `1.0f32`.
const ONE_BITS: u32 = 0x3f80_0000;

/// Where in a matched shader the pushed-back depth is formed.
struct Site {
    /// The instruction index of the `min` writing the depth output.
    depth_min: usize,
    /// The instruction index of the first of the four instructions projecting the pushed-back
    /// position; the `div` follows them.
    projection: usize,
    /// The temp the projection accumulates into and the depth is divided into.
    accumulator: u32,
    /// The input register holding the card point the push starts from.
    card: u32,
}

/// Find the one depth-output `min` of the shape in the module docs, and check the instructions that
/// form its depth.
fn find_site(
    tokens: &[u32],
    instructions: &[Instruction<'_>],
    position: u32,
) -> Result<Site, DxbcError> {
    let mut found = None;
    for (index, insn) in instructions.iter().enumerate() {
        if insn.opcode != OPCODE_MIN || !writes_depth(tokens, insn) {
            continue;
        }
        if found.is_some() {
            return Err(DxbcError::NoImpostorDepth);
        }
        found = Some(match_site(tokens, instructions, index, position)?);
    }
    found.ok_or(DxbcError::NoImpostorDepth)
}

/// Whether `insn`'s destination is a depth output.
fn writes_depth(tokens: &[u32], insn: &Instruction<'_>) -> bool {
    tokens.get(insn.start + 1).is_some_and(|&token| {
        matches!(
            (token >> 12) & 0xff,
            OPERAND_TYPE_OUTPUT_DEPTH
                | OPERAND_TYPE_OUTPUT_DEPTH_GREATER_EQUAL
                | OPERAND_TYPE_OUTPUT_DEPTH_LESS_EQUAL
        )
    })
}

/// Match the instructions ahead of the depth `min` at `depth_min` against the shape in the module
/// docs.
fn match_site(
    tokens: &[u32],
    instructions: &[Instruction<'_>],
    depth_min: usize,
    position: u32,
) -> Result<Site, DxbcError> {
    let words = |insn: &Instruction<'_>| &tokens[insn.start..insn.end];
    let projection = depth_min.checked_sub(5).ok_or(DxbcError::NoImpostorDepth)?;
    // `min oDepth, rT.x, vPosition.z`: the depth output is a 0-D operand of one token.
    let [
        _,
        _,
        accumulator_x,
        accumulator,
        position_z,
        position_register,
    ] = *words(&instructions[depth_min])
    else {
        return Err(DxbcError::NoImpostorDepth);
    };
    if accumulator_x != select(OPERAND_TYPE_TEMP, X)
        || position_z != select(OPERAND_TYPE_INPUT, Z)
        || position_register != position
    {
        return Err(DxbcError::NoImpostorDepth);
    }
    // `div rT.x, rT.x, rT.y`.
    let divide = &instructions[depth_min - 1];
    let expected_divide = [
        instruction(OPCODE_DIV, 7)?,
        dst(accumulator, X)[0],
        accumulator,
        select(OPERAND_TYPE_TEMP, X),
        accumulator,
        select(OPERAND_TYPE_TEMP, Y),
        accumulator,
    ];
    if words(divide) != expected_divide {
        return Err(DxbcError::NoImpostorDepth);
    }
    // The projection of the pushed-back position through rows 1, 0, 2, and 3 of the matrix.
    let mul = words(&instructions[projection]);
    let [_, _, _, pushed_y, pushed, ..] = *mul else {
        return Err(DxbcError::NoImpostorDepth);
    };
    if pushed_y != replicate(OPERAND_TYPE_TEMP, Y) || pushed == accumulator {
        return Err(DxbcError::NoImpostorDepth);
    }
    let matrix = matrix_register(mul)?;
    let rows = [
        (OPCODE_MUL, Some(Y), 1),
        (OPCODE_MAD, Some(X), 0),
        (OPCODE_MAD, Some(Z), 2),
        (OPCODE_ADD, None, 3),
    ];
    for (offset, (opcode, component, row)) in rows.into_iter().enumerate() {
        let expected = projection_step(opcode, component, row, accumulator, pushed, matrix)?;
        if words(&instructions[projection + offset]) != expected {
            return Err(DxbcError::NoImpostorDepth);
        }
    }
    let card = card_point(tokens, &instructions[..projection], pushed)?;
    Ok(Site {
        depth_min,
        projection,
        accumulator,
        card,
    })
}

/// The constant-buffer register of the projection's `mul`, whose third operand is `cbK[1].zwzz`.
fn matrix_register(mul: &[u32]) -> Result<u32, DxbcError> {
    match *mul {
        [_, _, _, _, _, operand, register, 1] if operand == matrix_columns() => Ok(register),
        _ => Err(DxbcError::NoImpostorDepth),
    }
}

/// One instruction of the projection, as the engine's shaders write it: `mul rT.xy, rP.yyyy,
/// cbK[1].zwzz`, `mad rT.xy, rP.xxxx, cbK[0].zwzz, rT.xyxx`, `mad rT.xy, rP.zzzz, cbK[2].zwzz,
/// rT.xyxx`, or `add rT.xy, rT.xyxx, cbK[3].zwzz`. With `component` `None` the instruction is the
/// `add`, which reads no position.
fn projection_step(
    opcode: u32,
    component: Option<u32>,
    row: u32,
    accumulator: u32,
    position: u32,
    matrix: u32,
) -> Result<Vec<u32>, DxbcError> {
    projection_step_from(
        opcode,
        component.map(|component| [replicate(OPERAND_TYPE_TEMP, component), position]),
        row,
        accumulator,
        matrix,
    )
}

/// [`projection_step`] with the position given as a source operand.
fn projection_step_from(
    opcode: u32,
    position: Option<[u32; 2]>,
    row: u32,
    accumulator: u32,
    matrix: u32,
) -> Result<Vec<u32>, DxbcError> {
    let destination = [mask_xy(), accumulator];
    let accumulated = [swizzle_xyxx(), accumulator];
    let columns = [matrix_columns(), matrix, row];
    let mut body = destination.to_vec();
    match (opcode, position) {
        (OPCODE_MUL, Some(position)) => {
            body.extend(position);
            body.extend(columns);
        }
        (OPCODE_MAD, Some(position)) => {
            body.extend(position);
            body.extend(columns);
            body.extend(accumulated);
        }
        (OPCODE_ADD, None) => {
            body.extend(accumulated);
            body.extend(columns);
        }
        _ => return Err(DxbcError::NoImpostorDepth),
    }
    let mut words = vec![instruction(opcode, body.len() + 1)?];
    words.extend(body);
    Ok(words)
}

/// The input register of the card point: the addend of the last instruction ahead of the projection
/// that writes any of `.xyz` of the pushed-back position, which must be `mad rP.xyz, rS, vD.xyz,
/// vB.xyz` with no modifier on the addend.
fn card_point(
    tokens: &[u32],
    instructions: &[Instruction<'_>],
    pushed: u32,
) -> Result<u32, DxbcError> {
    let writer = instructions
        .iter()
        .rev()
        .find(|insn| {
            let at = insn.operands_start();
            !insn.is_declaration()
                && tokens.get(at).is_some_and(|&token| {
                    (token >> 12) & 0xff == OPERAND_TYPE_TEMP
                        && (token >> 2) & 0x3 == SELECTION_MASK
                        && (token >> 4) & 0b0111 != 0
                })
                && tokens.get(at + 1) == Some(&pushed)
        })
        .ok_or(DxbcError::NoImpostorDepth)?;
    let words = &tokens[writer.operands_start()..writer.end];
    let [destination, .., addend, card] = *words else {
        return Err(DxbcError::NoImpostorDepth);
    };
    if writer.opcode != OPCODE_MAD
        || destination & OPERAND_EXTENDED != 0
        || (destination >> 4) & 0b0111 != 0b0111
        || addend & OPERAND_EXTENDED != 0
        || (addend >> 12) & 0xff != OPERAND_TYPE_INPUT
        || !reads_xyz(addend)
    {
        return Err(DxbcError::NoImpostorDepth);
    }
    Ok(card)
}

/// Whether a swizzled source operand token reads `.xyz` in its first three components.
fn reads_xyz(token: u32) -> bool {
    let mode = (token >> 2) & 0x3;
    let swizzle = (token >> 4) & 0xff;
    mode == SELECTION_SWIZZLE && swizzle & 0x3f == (X | Y << 2 | Z << 4)
}

/// Emit, ahead of the depth `min`, the projection of the card point, the ratio of the eye's depth to
/// it, and the scaling of the pushed-back depth by that ratio (see the module docs), in the added
/// temp `added`.
fn emit_correction(
    out: &mut Vec<u32>,
    tokens: &[u32],
    instructions: &[Instruction<'_>],
    site: &Site,
    added: u32,
) -> Result<(), DxbcError> {
    let matrix = matrix_register(
        &tokens[instructions[site.projection].start..instructions[site.projection].end],
    )?;
    let card = |component| [replicate(OPERAND_TYPE_INPUT, component), site.card];
    out.extend(projection_step_from(
        OPCODE_MUL,
        Some(card(Y)),
        1,
        added,
        matrix,
    )?);
    out.extend(projection_step_from(
        OPCODE_MAD,
        Some(card(X)),
        0,
        added,
        matrix,
    )?);
    out.extend(projection_step_from(
        OPCODE_MAD,
        Some(card(Z)),
        2,
        added,
        matrix,
    )?);
    out.extend(projection_step_from(OPCODE_ADD, None, 3, added, matrix)?);
    let position = {
        let min = &instructions[site.depth_min];
        [tokens[min.end - 2], tokens[min.end - 1]]
    };
    let steps: [Vec<u32>; 7] = [
        [dst(added, X), src(added, X), src(added, Y)].concat(),
        [dst(added, Y), position, src(added, X)].concat(),
        [dst(added, Z), imm(0), src(added, Y)].concat(),
        [dst(added, W), src(added, Y), imm(FLT_MAX_BITS)].concat(),
        [dst(added, Z), src(added, Z), src(added, W)].concat(),
        [dst(added, Y), src(added, Z), src(added, Y), imm(ONE_BITS)].concat(),
        [
            dst(site.accumulator, X),
            src(site.accumulator, X),
            src(added, Y),
        ]
        .concat(),
    ];
    let opcodes = [
        OPCODE_DIV,
        OPCODE_DIV,
        OPCODE_LT,
        OPCODE_LT,
        OPCODE_AND,
        OPCODE_MOVC,
        OPCODE_MUL,
    ];
    for (opcode, body) in opcodes.into_iter().zip(steps) {
        out.push(instruction(opcode, body.len() + 1)?);
        out.extend(body);
    }
    Ok(())
}

/// A four-component, one-dimensional operand token of `operand_type` with `component` replicated
/// into every lane.
fn replicate(operand_type: u32, component: u32) -> u32 {
    let swizzle = component | component << 2 | component << 4 | component << 6;
    2 | SELECTION_SWIZZLE << 2 | swizzle << 4 | operand_type << 12 | 1 << 20
}

/// `cbK[i].zwzz`: a two-dimensional constant-buffer operand token with immediate indices.
fn matrix_columns() -> u32 {
    let swizzle = Z | W << 2 | Z << 4 | Z << 6;
    2 | SELECTION_SWIZZLE << 2 | swizzle << 4 | OPERAND_TYPE_CONSTANT_BUFFER << 12 | 2 << 20
}

/// `rN.xy` as a destination's operand token.
fn mask_xy() -> u32 {
    2 | SELECTION_MASK << 2 | (1 << X | 1 << Y) << 4 | OPERAND_TYPE_TEMP << 12 | 1 << 20
}

/// `rN.xyxx` as a source's operand token.
fn swizzle_xyxx() -> u32 {
    let swizzle = X | Y << 2 | X << 4 | X << 6;
    2 | SELECTION_SWIZZLE << 2 | swizzle << 4 | OPERAND_TYPE_TEMP << 12 | 1 << 20
}
