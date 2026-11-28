//! Bias the screen-space decal permutations' depth fetch into one eye's half of a double-wide target.
//!
//! The `ssdecal*` pixel shaders divide their interpolated projective screen coordinate by `w` and then
//! use the resulting UV for **two** different things:
//!
//! ```text
//! div r0.xy, v1.xyxx, v1.wwww          // uv, normalized over the viewport
//! mul r1.xyzw, r0.yyyy, cb1[1].xyzw    // uv through the pass's reconstruction basis ...
//! mad r1.xyzw, r0.xxxx, cb1[0].xyzw, r1.xyzw
//! mul r0.xy, r0.xyxx, cb1[12].xyxx     // ... and the scene-depth fetch UV
//! sample_indexable(texture2d) r0.x, r0.xyxx, t0.xyzw, s0
//! ```
//!
//! The basis rows want the *viewport-normalized* value; the depth fetch wants a UV over the whole
//! bound depth texture. Those coincide when the viewport covers the texture and differ when it does
//! not, and no scale applied to `cb1[12]` can reconcile them, because the two differ by an offset as
//! well as a scale.
//!
//! [`bias_ssdecal_depth_uv`] splits them by inserting one instruction between the last basis row and
//! the depth-UV multiply:
//!
//! ```text
//! mad r0.x, r0.x, l(0.5), cb1[13].x
//! ```
//!
//! and widening the `dcl_constantbuffer cb1[13]` declaration to `cb1[14]` so the new register is in
//! range. `cb1[13].x` is a caller-staged horizontal offset; with it at `0.0` the fetch addresses the
//! left half of the texture and at `0.5` the right half. The reconstruction rows are upstream of the
//! insertion and keep the untouched per-viewport value.
//!
//! The site is matched structurally, not by name: a multiply of a temp by `cb1[12].xyxx` whose result
//! is immediately sampled from `t0`, with that temp produced by an earlier `div`. In the game's
//! bundle that matches exactly the twelve `ssdecal*` fragment permutations.
//!
//! # One draw for both eyes
//!
//! [`localize_ssdecal`] is the rewrite for a decal drawn once over both halves of a double-wide
//! target, its box rasterized into each half by a reprojected vertex shader. The interpolated
//! coordinate is then the centred camera's, and one basis cannot serve both halves, so every pixel
//! works from its own position instead:
//!
//! ```text
//! ge  rE.x, v0.x, cb13[8].z                 // the eye is the half the pixel lies in
//! and rE.x, rE.x, l(4)                      // as the first row of the eye's block
//! mov r0.xy, v0.xyxx                        // was: div r0.xy, v1.xyxx, v1.wwww
//! mul r1.xyzw, r0.yyyy, cb13[rE.x + 1].xyzw // the eye's basis, over pixel coordinates
//! mad r1.xyzw, r0.xxxx, cb13[rE.x + 0].xyzw, r1.xyzw
//! mul r0.xy, r0.xyxx, cb13[8].xyxx          // the pixel as a UV over the whole target
//! mul r0.xy, r0.xyxx, cb1[12].xyxx
//! ```
//!
//! The buffer at [`SSDECAL_EYES_CB_REGISTER`] holds [`SSDECAL_ROWS_PER_EYE`] rows per eye, the eye's
//! reconstruction basis composed with the map from a pixel position to the eye's own viewport UV, so
//! the shader's four reads of `cb1[0..3]` become reads of the eye's block, and one more row
//! ([`SSDECAL_TARGET_ROW`]) with the scale from a pixel position to the target's UV in `.xy` and the
//! first pixel column of the right eye's half in `.z`. The pixel position is at the pixel's centre,
//! where the interpolated coordinate of an eye rendered on its own also is.

use crate::{
    container::{Dxbc, DxbcError},
    isa::{
        IDX_IMM32_PLUS_RELATIVE, INTERPOLATION_LINEAR_NOPERSPECTIVE, LENGTH_MASK, OPCODE_AND,
        OPCODE_DCL_CONSTANT_BUFFER, OPCODE_DCL_INPUT_PS_SIV, OPCODE_DCL_TEMPS, OPCODE_DIV,
        OPCODE_GE, OPCODE_MAD, OPCODE_MOV, OPCODE_MUL, OPCODE_SAMPLE, OPERAND_CB_2D_SELECT_X,
        OPERAND_CB_2D_SELECT_Z, OPERAND_IMM32_SCALAR, OPERAND_INPUT_MASK_XY,
        OPERAND_INPUT_SELECT_X, OPERAND_INPUT_SWIZZLE_XYXX, OPERAND_TEMP_MASK_X,
        OPERAND_TEMP_MASK_XY, OPERAND_TEMP_SELECT_X, OPERAND_TEMP_SWIZZLE_XYXX,
        OPERAND_TYPE_CONSTANT_BUFFER, OPERAND_TYPE_INPUT, OPERAND_TYPE_RESOURCE, OPERAND_TYPE_TEMP,
        SB_NAME_POSITION, instruction,
    },
    rewrite::{
        common::{
            CB_ACCESS_DYNAMIC_INDEXED, OPERAND_CB_2D_IMM, declared_register, reassemble,
            signature_register,
        },
        volume::mark_position_read,
    },
    tokens::{Instruction, ShaderStage, TokenStream, parse_operand},
};

/// The fragment `cb1` register the inserted `mad` reads its horizontal offset from. The `ssdecal*`
/// permutations declare `cb1[13]`, so register 13 is the first one past what they already use, and the
/// rewrite widens the declaration to cover it.
///
/// Widening the declaration is only half of what has to be in range: the caller must also be able to
/// *stage* the register. It can, and by more than one row -- the engine rounds the pass's declared
/// thirteen rows up to a sixteen-row pooled constant buffer and uploads all sixteen, so 13, 14, and 15
/// are all addressable. See the render crate's `EYE_BIAS_REGISTER` for the rest of that argument.
pub const SSDECAL_EYE_BIAS_REGISTER: u32 = 13;

/// Insert the depth-UV bias into an `ssdecal*` pixel shader, returning the rewritten container.
///
/// Returns [`DxbcError::NoDepthUvFetch`] for any shader that does not carry the site (every shader
/// that is not one of the decal permutations), which the caller treats as "leave this one alone".
pub fn bias_ssdecal_depth_uv(blob: &[u8]) -> Result<Vec<u8>, DxbcError> {
    let dxbc = Dxbc::parse(blob)?;
    if dxbc.chunk(b"SHEX").is_none() && dxbc.chunk(b"SHDR").is_some() {
        return Err(DxbcError::UnsupportedShaderModel);
    }
    let shex = dxbc.chunk(b"SHEX").ok_or(DxbcError::NoShaderChunk)?;
    let stream = TokenStream::new(shex.body(blob))?;
    if stream.stage() != ShaderStage::Pixel {
        return Err(DxbcError::NoDepthUvFetch);
    }
    let tokens = stream.tokens();

    let site = find_site(&stream)?;
    if site.cb1_size_token >= site.insert_at {
        // The declaration must precede the code for the widened size to be in force at the insertion,
        // and for the token index to survive the splice unshifted.
        return Err(DxbcError::NoDepthUvFetch);
    }

    let mut out = Vec::with_capacity(tokens.len() + BIAS_INSTRUCTION_DWORDS);
    out.extend_from_slice(&tokens[..site.insert_at]);
    out.extend_from_slice(&bias_instruction(site.temp));
    out.extend_from_slice(&tokens[site.insert_at..]);
    out[site.cb1_size_token] = out[site.cb1_size_token].max(SSDECAL_EYE_BIAS_REGISTER + 1);
    // The token array carries the chunk header, so the length dword has to grow with the splice.
    out[1] = u32::try_from(out.len()).map_err(|_| DxbcError::InstructionTooLong)?;

    let mut new_shex = Vec::with_capacity(out.len() * 4);
    for token in &out {
        new_shex.extend_from_slice(&token.to_le_bytes());
    }
    let chunk_body = |tag: &[u8; 4]| {
        dxbc.chunk(tag)
            .map(|chunk| chunk.body(blob).to_vec())
            .unwrap_or_default()
    };
    // No signature or feature-flag change: the rewrite adds arithmetic and a constant-buffer row, so
    // the two signature chunks are handed back exactly as they came in.
    crate::rewrite::common::reassemble(
        &dxbc,
        blob,
        chunk_body(b"ISGN"),
        chunk_body(b"OSGN"),
        new_shex,
        false,
    )
}

/// The pixel-stage constant-buffer slot a decal drawn once reads each eye's basis and the target's
/// layout from. No game pixel shader declares it, and the mod's other buffers at the slot are bound
/// only inside their own passes.
pub const SSDECAL_EYES_CB_REGISTER: u32 = 13;
/// The rows each eye's block occupies: the four rows of its reconstruction basis over pixel
/// coordinates, in the order the pass stages its own basis at `cb1[0..3]`.
pub const SSDECAL_ROWS_PER_EYE: u32 = 4;
/// The row after both eyes' blocks: `.xy` scales a pixel position into the UV over the whole target,
/// and `.z` is the first pixel column of the right eye's half.
pub const SSDECAL_TARGET_ROW: u32 = 2 * SSDECAL_ROWS_PER_EYE;
/// The size of [`SSDECAL_EYES_CB_REGISTER`] in float4 rows.
pub const SSDECAL_EYES_CB_ROWS: u32 = SSDECAL_TARGET_ROW + 1;

/// Rewrite an `ssdecal*` pixel shader for a decal drawn once over both eyes' halves of a double-wide
/// target (see the module docs): each pixel takes its eye from its position, reads that eye's basis,
/// and fetches the scene depth at its own position.
///
/// Returns [`DxbcError::NoDepthUvFetch`] for any shader that is not one of the decal permutations,
/// or whose shape this rewrite does not recognise.
pub fn localize_ssdecal(blob: &[u8]) -> Result<Vec<u8>, DxbcError> {
    let dxbc = Dxbc::parse(blob)?;
    if dxbc.chunk(b"SHEX").is_none() && dxbc.chunk(b"SHDR").is_some() {
        return Err(DxbcError::UnsupportedShaderModel);
    }
    let shex = dxbc.chunk(b"SHEX").ok_or(DxbcError::NoShaderChunk)?;
    let stream = TokenStream::new(shex.body(blob))?;
    if stream.stage() != ShaderStage::Pixel {
        return Err(DxbcError::NoDepthUvFetch);
    }
    // The structural match the bias uses: only the decal permutations carry the site.
    find_site(&stream)?;
    let isgn = dxbc
        .chunk(b"ISGN")
        .ok_or(DxbcError::MissingInputSignature)?
        .body(blob);
    let (position, _) =
        signature_register(isgn, "SV_Position", 0).ok_or(DxbcError::NoDepthUvFetch)?;
    let (projective, _) =
        signature_register(isgn, "TEXCOORD", 0).ok_or(DxbcError::NoDepthUvFetch)?;

    let tokens = stream.tokens();
    let mut temps = None;
    let mut position_declared = false;
    for insn in stream.instructions() {
        let insn = insn?;
        match insn.opcode {
            OPCODE_DCL_TEMPS => temps = tokens.get(insn.start + 1).copied(),
            OPCODE_DCL_INPUT_PS_SIV if tokens.get(insn.end - 1) == Some(&SB_NAME_POSITION) => {
                let operand = *tokens
                    .get(insn.start + 1)
                    .ok_or(DxbcError::UnexpectedEndOfTokens)?;
                if (operand >> 4) & 0b0011 != 0b0011 {
                    return Err(DxbcError::NoDepthUvFetch);
                }
                position_declared = true;
            }
            OPCODE_DCL_CONSTANT_BUFFER
                if declared_register(tokens, &insn)? == SSDECAL_EYES_CB_REGISTER =>
            {
                return Err(DxbcError::NoDepthUvFetch);
            }
            _ => {}
        }
    }
    let eye = temps.ok_or(DxbcError::NoDepthUvFetch)?;

    let mut localizer = Localizer {
        tokens,
        eye,
        position,
        projective,
        out: tokens[..2].to_vec(),
        uvs: 0,
        basis_rows: [0; SSDECAL_ROWS_PER_EYE as usize],
        fetches: 0,
    };
    let mut prologue_emitted = false;
    for insn in stream.instructions() {
        let insn = insn?;
        if insn.is_declaration() {
            if insn.opcode == OPCODE_DCL_TEMPS {
                localizer.out.extend([tokens[insn.start], eye + 1]);
            } else {
                localizer
                    .out
                    .extend_from_slice(&tokens[insn.start..insn.end]);
            }
            continue;
        }
        if !prologue_emitted {
            localizer.emit_prologue(position_declared);
            prologue_emitted = true;
        }
        localizer.rewrite(&insn)?;
    }
    if localizer.uvs != 1 || localizer.fetches != 1 || localizer.basis_rows != [1; 4] {
        return Err(DxbcError::NoDepthUvFetch);
    }
    let mut out = localizer.out;
    out[1] = u32::try_from(out.len()).map_err(|_| DxbcError::InstructionTooLong)?;
    reassemble(
        &dxbc,
        blob,
        mark_position_read(isgn).map_err(|_| DxbcError::NoDepthUvFetch)?,
        dxbc.chunk(b"OSGN")
            .ok_or(DxbcError::MissingOutputSignature)?
            .body(blob)
            .to_vec(),
        out.iter().flat_map(|token| token.to_le_bytes()).collect(),
        false,
    )
}

/// The state of one [`localize_ssdecal`] pass over a shader's instructions.
struct Localizer<'a> {
    tokens: &'a [u32],
    /// The temporary whose `.x` holds the first row of the pixel's eye's block.
    eye: u32,
    /// The `SV_Position` input register.
    position: u32,
    /// The input register of the interpolated projective screen coordinate.
    projective: u32,
    out: Vec<u32>,
    /// How many projective divides became reads of the pixel position.
    uvs: usize,
    /// How many times each basis row was read.
    basis_rows: [usize; SSDECAL_ROWS_PER_EYE as usize],
    /// How many depth-fetch UVs were formed.
    fetches: usize,
}

impl Localizer<'_> {
    fn emit_prologue(&mut self, position_declared: bool) {
        self.out.extend([
            (4 << 24) | CB_ACCESS_DYNAMIC_INDEXED | OPCODE_DCL_CONSTANT_BUFFER,
            OPERAND_CB_2D_IMM,
            SSDECAL_EYES_CB_REGISTER,
            SSDECAL_EYES_CB_ROWS,
        ]);
        if !position_declared {
            self.out.extend([
                (4 << 24) | (INTERPOLATION_LINEAR_NOPERSPECTIVE << 11) | OPCODE_DCL_INPUT_PS_SIV,
                OPERAND_INPUT_MASK_XY,
                self.position,
                SB_NAME_POSITION,
            ]);
        }
        self.emit(
            OPCODE_GE,
            &[
                &[OPERAND_TEMP_MASK_X, self.eye],
                &[OPERAND_INPUT_SELECT_X, self.position],
                &[
                    OPERAND_CB_2D_SELECT_Z,
                    SSDECAL_EYES_CB_REGISTER,
                    SSDECAL_TARGET_ROW,
                ],
            ],
        );
        self.emit(
            OPCODE_AND,
            &[
                &[OPERAND_TEMP_MASK_X, self.eye],
                &[OPERAND_TEMP_SELECT_X, self.eye],
                &[OPERAND_IMM32_SCALAR, SSDECAL_ROWS_PER_EYE],
            ],
        );
    }

    fn rewrite(&mut self, insn: &Instruction<'_>) -> Result<(), DxbcError> {
        let tokens = self.tokens;
        let offsets: Vec<usize> = insn
            .operands()
            .map(|operand| operand.map(|operand| operand.token_offset))
            .collect::<Result<_, _>>()?;
        let span = |index: usize| {
            let end = offsets.get(index + 1).copied().unwrap_or(insn.end);
            offsets[index]..end
        };
        let reads_projective = |index: usize| {
            matches!(tokens[span(index)], [token, register]
                if (token >> 12) & 0xff == OPERAND_TYPE_INPUT && register == self.projective)
        };

        // `div rN.xy, vP.xyxx, vP.wwww`: the viewport UV, replaced by the pixel position.
        if insn.opcode == OPCODE_DIV
            && offsets.len() == 3
            && reads_projective(1)
            && reads_projective(2)
        {
            let destination = &tokens[span(0)];
            if destination.len() != 2 || destination[0] != OPERAND_TEMP_MASK_XY {
                return Err(DxbcError::NoDepthUvFetch);
            }
            self.emit(
                OPCODE_MOV,
                &[destination, &[OPERAND_INPUT_SWIZZLE_XYXX, self.position]],
            );
            self.uvs += 1;
            return Ok(());
        }
        if (1..offsets.len()).any(reads_projective) {
            return Err(DxbcError::NoDepthUvFetch);
        }

        // `mul rN.xy, rN.xyxx, cb1[12].xyxx`: the depth-fetch UV, formed from the pixel position.
        let instance_row = |index: usize| match tokens[span(index)] {
            [token, DEPTH_UV_CB, row]
                if (token >> 12) & 0xff == OPERAND_TYPE_CONSTANT_BUFFER
                    && token >> 31 == 0
                    && (token >> 25) & 0x7 == 0 =>
            {
                Some(row)
            }
            _ => None,
        };
        if (1..offsets.len()).any(|index| instance_row(index) == Some(DEPTH_UV_SCALE_REGISTER)) {
            let (OPCODE_MUL, [destination, source]) =
                (insn.opcode, [&tokens[span(0)], &tokens[span(1)]])
            else {
                return Err(DxbcError::NoDepthUvFetch);
            };
            if offsets.len() != 3
                || destination.len() != 2
                || destination[0] != OPERAND_TEMP_MASK_XY
                || *source != [OPERAND_TEMP_SWIZZLE_XYXX, destination[1]]
            {
                return Err(DxbcError::NoDepthUvFetch);
            }
            self.emit(
                OPCODE_MUL,
                &[
                    destination,
                    source,
                    &[
                        OPERAND_CB_2D_XYXX,
                        SSDECAL_EYES_CB_REGISTER,
                        SSDECAL_TARGET_ROW,
                    ],
                ],
            );
            self.out.extend_from_slice(&tokens[insn.start..insn.end]);
            self.fetches += 1;
            return Ok(());
        }

        // A read of a basis row becomes a read of the same row of the eye's block.
        let basis_reads: Vec<(usize, u32)> = (1..offsets.len())
            .filter_map(|index| {
                instance_row(index)
                    .filter(|&row| row < SSDECAL_ROWS_PER_EYE)
                    .map(|row| (index, row))
            })
            .collect();
        if basis_reads.is_empty() {
            self.out.extend_from_slice(&tokens[insn.start..insn.end]);
            return Ok(());
        }
        let start = self.out.len();
        self.out
            .extend_from_slice(&tokens[insn.start..insn.operands_start()]);
        for index in 0..offsets.len() {
            match basis_reads.iter().find(|(read, _)| *read == index) {
                Some(&(_, row)) => {
                    let token = tokens[offsets[index]];
                    self.out.extend([
                        (token & !(0x7 << 25)) | IDX_IMM32_PLUS_RELATIVE << 25,
                        SSDECAL_EYES_CB_REGISTER,
                        row,
                        OPERAND_TEMP_SELECT_X,
                        self.eye,
                    ]);
                    self.basis_rows[row as usize] += 1;
                }
                None => self.out.extend_from_slice(&tokens[span(index)]),
            }
        }
        let length = self.out.len() - start;
        self.out[start] = (self.out[start] & !LENGTH_MASK) | instruction(0, length)?;
        Ok(())
    }

    /// Append one instruction of `opcode` with `operands`.
    fn emit(&mut self, opcode: u32, operands: &[&[u32]]) {
        let length = 1 + operands.iter().map(|operand| operand.len()).sum::<usize>();
        self.out
            .push(instruction(opcode, length).expect("injected instructions are short"));
        for operand in operands {
            self.out.extend_from_slice(operand);
        }
    }
}

/// A constant-buffer operand with two immediate indices, swizzled `.xyxx`.
const OPERAND_CB_2D_XYXX: u32 = 0x0020_8046;

/// The dwords of the inserted `mad`: the opcode, a two-dword destination and two-dword temp source, a
/// two-dword scalar immediate, and a three-dword `cbN[r]` source.
const BIAS_INSTRUCTION_DWORDS: usize = 10;

/// The horizontal scale the bias applies: the whole viewport-normalized UV maps onto half of the bound
/// texture, and `cb1[13].x` chooses which half.
const HALF: f32 = 0.5;

/// `mad r<temp>.x, r<temp>.x, l(0.5), cb1[13].x`.
fn bias_instruction(temp: u32) -> [u32; BIAS_INSTRUCTION_DWORDS] {
    [
        ((BIAS_INSTRUCTION_DWORDS as u32) << 24) | OPCODE_MAD,
        OPERAND_TEMP_MASK_X,
        temp,
        OPERAND_TEMP_SELECT_X,
        temp,
        OPERAND_IMM32_SCALAR,
        HALF.to_bits(),
        OPERAND_CB_2D_SELECT_X,
        DEPTH_UV_CB,
        SSDECAL_EYE_BIAS_REGISTER,
    ]
}

/// Where the rewrite acts on one shader.
struct Site {
    /// The token index of the `mul` that forms the depth-fetch UV; the bias goes immediately before it.
    insert_at: usize,
    /// The temp register the UV lives in, whose `.x` the bias rewrites.
    temp: u32,
    /// The token index of the `dcl_constantbuffer cb1[N]` size dword, widened to cover the new register.
    cb1_size_token: usize,
}

/// Locate the depth-fetch site: a `mul` of a temp by `cb1[12].xyxx` whose result the next instruction
/// samples from `t0`, with that temp written by an earlier `div`.
///
/// All three conditions are load-bearing. The `div` is what makes the temp a *projective* screen UV
/// rather than an arbitrary pair; the `cb1[12]` multiply is the depth-texture scale; and the `t0`
/// sample is what says the UV addresses the scene depth buffer rather than a material texture.
fn find_site(stream: &TokenStream) -> Result<Site, DxbcError> {
    let tokens = stream.tokens();
    let instructions = stream
        .instructions()
        .map(|insn| {
            insn.map(|insn| Insn {
                opcode: insn.opcode,
                operands_start: insn.operands_start(),
                start: insn.start,
                end: insn.end,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    let mut cb1_size_token = None;
    let mut divided: Vec<u32> = Vec::new();
    for (index, insn) in instructions.iter().enumerate() {
        if insn.opcode == OPCODE_DCL_CONSTANT_BUFFER {
            if let Some(at) = constant_buffer_size_token(tokens, insn) {
                cb1_size_token = Some(at);
            }
            continue;
        }
        let operands = decode_operands(tokens, insn)?;
        if insn.opcode == OPCODE_DIV {
            if let Some(dest) = operands.first().filter(|o| o.ty == OPERAND_TYPE_TEMP) {
                divided.extend(dest.index0);
            }
            continue;
        }
        if insn.opcode != OPCODE_MUL {
            continue;
        }
        let [dest, source, scale] = operands.as_slice() else {
            continue;
        };
        let (Some(temp), Some(from)) = (dest.index0, source.index0) else {
            continue;
        };
        let is_depth_uv = dest.ty == OPERAND_TYPE_TEMP
            && source.ty == OPERAND_TYPE_TEMP
            && temp == from
            && divided.contains(&temp)
            && scale.ty == OPERAND_TYPE_CONSTANT_BUFFER
            && scale.index0 == Some(DEPTH_UV_CB)
            && scale.index1 == Some(DEPTH_UV_SCALE_REGISTER);
        if !is_depth_uv {
            continue;
        }
        let Some(next) = instructions.get(index + 1) else {
            continue;
        };
        if next.opcode != OPCODE_SAMPLE || !samples_scene_depth(tokens, next, temp)? {
            continue;
        }
        let cb1_size_token = cb1_size_token.ok_or(DxbcError::NoDepthUvFetch)?;
        return Ok(Site {
            insert_at: insn.start,
            temp,
            cb1_size_token,
        });
    }
    Err(DxbcError::NoDepthUvFetch)
}

/// Whether a `sample` reads texture `t0` through the given temp as its address.
fn samples_scene_depth(tokens: &[u32], insn: &Insn, address: u32) -> Result<bool, DxbcError> {
    let operands = decode_operands(tokens, insn)?;
    // `sample dest, address, resource, sampler`.
    let [_, source, resource, _] = operands.as_slice() else {
        return Ok(false);
    };
    Ok(source.ty == OPERAND_TYPE_TEMP
        && source.index0 == Some(address)
        && resource.ty == OPERAND_TYPE_RESOURCE
        && resource.index0 == Some(SCENE_DEPTH_TEXTURE))
}

/// The token index of a `dcl_constantbuffer cb<DEPTH_UV_CB>[N]`'s size dword, or `None` for any other
/// declaration. The declaration's operand is `cb<register>[<size>]` with both indices immediate, so
/// the size is the dword after the register.
fn constant_buffer_size_token(tokens: &[u32], insn: &Insn) -> Option<usize> {
    let token = *tokens.get(insn.start + 1)?;
    let extended = ((token >> 31) & 1) as usize;
    let register_at = insn.start + 2 + extended;
    let size_at = register_at + 1;
    (size_at < insn.end && *tokens.get(register_at)? == DEPTH_UV_CB).then_some(size_at)
}

/// One instruction, reduced to what the matcher needs.
struct Insn {
    opcode: u32,
    operands_start: usize,
    start: usize,
    end: usize,
}

/// One decoded operand: its type and its immediate indices, which is all the matcher discriminates on.
struct DecodedOperand {
    ty: u32,
    index0: Option<u32>,
    index1: Option<u32>,
}

fn decode_operands(tokens: &[u32], insn: &Insn) -> Result<Vec<DecodedOperand>, DxbcError> {
    let mut operands = Vec::new();
    let mut pos = insn.operands_start;
    while pos < insn.end {
        let (_, next) = parse_operand(tokens, pos)?;
        if next <= pos {
            return Err(DxbcError::UnexpectedEndOfTokens);
        }
        let token = tokens[pos];
        let dimensions = (token >> 20) & 0x3;
        let first_index = pos + 1 + ((token >> 31) & 1) as usize;
        let mut index = [None, None];
        for (d, slot) in index
            .iter_mut()
            .enumerate()
            .take(dimensions.min(2) as usize)
        {
            // Only immediate indices are decoded; a relative one leaves the rest `None`, which no
            // match arm accepts.
            if (token >> (22 + 3 * d)) & 0x7 != 0 {
                break;
            }
            *slot = tokens.get(first_index + d).copied();
        }
        operands.push(DecodedOperand {
            ty: (token >> 12) & 0xFF,
            index0: index[0],
            index1: index[1],
        });
        pos = next;
    }
    Ok(operands)
}

/// The fragment constant-buffer slot the decal permutations read: their instance constants, and the
/// slot the rewrite's new register is appended to.
const DEPTH_UV_CB: u32 = 1;

/// The register within [`DEPTH_UV_CB`] holding the depth texture's UV scale, which the depth-fetch
/// multiply is recognised by.
const DEPTH_UV_SCALE_REGISTER: u32 = 12;

/// The texture slot the decal permutations sample the scene depth from.
const SCENE_DEPTH_TEXTURE: u32 = 0;

#[cfg(test)]
mod tests {
    use super::*;

    /// The injected `mad` must decode as exactly one well-formed instruction of the declared length,
    /// with the operand shapes the rewrite intends -- a token-level typo here would be a shader that
    /// fails to create at runtime, far from this crate.
    #[test]
    fn the_bias_instruction_is_well_formed() {
        let mad = bias_instruction(7);
        assert_eq!(mad[0] & 0x7FF, OPCODE_MAD);
        assert_eq!(((mad[0] >> 24) & 0x7F) as usize, BIAS_INSTRUCTION_DWORDS);
        assert_eq!(mad.len(), BIAS_INSTRUCTION_DWORDS);

        let insn = Insn {
            opcode: OPCODE_MAD,
            operands_start: 1,
            start: 0,
            end: mad.len(),
        };
        let operands = decode_operands(&mad, &insn).expect("the injected mad decodes");
        assert_eq!(operands.len(), 4, "dest, temp, immediate, constant");
        assert_eq!(operands[0].ty, OPERAND_TYPE_TEMP);
        assert_eq!(operands[0].index0, Some(7));
        assert_eq!(operands[1].ty, OPERAND_TYPE_TEMP);
        assert_eq!(operands[1].index0, Some(7));
        assert_eq!(operands[3].ty, OPERAND_TYPE_CONSTANT_BUFFER);
        assert_eq!(operands[3].index0, Some(DEPTH_UV_CB));
        assert_eq!(operands[3].index1, Some(SSDECAL_EYE_BIAS_REGISTER));
    }

    /// A shader with no depth-fetch site must be declined rather than mangled -- the rewrite is offered
    /// every fragment shader the engine creates.
    #[test]
    fn a_shader_without_the_site_is_declined() {
        assert_eq!(
            bias_ssdecal_depth_uv(&[]).unwrap_err(),
            DxbcError::NotDxbc,
            "a non-container is rejected before any token walk",
        );
    }

    /// A minimal DXBC container holding only an `SHDR` (SM4) chunk, no other chunks needed since the
    /// SM4 guard is meant to reject the container before anything reads the body.
    fn sm4_only_container() -> Vec<u8> {
        let mut blob = Vec::new();
        blob.extend_from_slice(b"DXBC");
        blob.extend_from_slice(&[0u8; 16]); // checksum, unchecked by `Dxbc::parse`.
        blob.extend_from_slice(&1u32.to_le_bytes()); // format version, unused by the guard.
        blob.extend_from_slice(&0u32.to_le_bytes()); // total size, filled in below.
        blob.extend_from_slice(&1u32.to_le_bytes()); // chunk count.
        let table_offset = blob.len();
        blob.extend_from_slice(&0u32.to_le_bytes()); // chunk offset, filled in below.
        let chunk_offset = blob.len() as u32;
        blob.extend_from_slice(b"SHDR");
        blob.extend_from_slice(&0u32.to_le_bytes()); // chunk body length: empty, never read.
        blob[table_offset..table_offset + 4].copy_from_slice(&chunk_offset.to_le_bytes());
        let total_size = blob.len() as u32;
        blob[0x18..0x1C].copy_from_slice(&total_size.to_le_bytes());
        blob
    }

    /// An SM4 (`SHDR`) container must be rejected up front, matching every other rewrite entry point --
    /// see `rewrite::remap::patch_vertex_shader`, `rewrite::reproject::reproject_vertex_shader`, and
    /// `rewrite::terrain`. Without the guard, [`bias_ssdecal_depth_uv`] would fall through to
    /// [`Dxbc::shader_chunk`], which accepts `SHDR` as a fallback, and silently reassemble the
    /// original bytes unmodified, because [`crate::rewrite::common::reassemble`] substitutes only an
    /// `SHEX` body.
    #[test]
    fn an_sm4_container_is_rejected() {
        assert_eq!(
            bias_ssdecal_depth_uv(&sm4_only_container()).unwrap_err(),
            DxbcError::UnsupportedShaderModel,
        );
    }
}
