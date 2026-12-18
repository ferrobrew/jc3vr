//! Corpus tests for the tree impostors' depth rewrite, run against the game's extracted shader
//! bundle, and a check of the correction's arithmetic.

use dxbc_stereo::{
    Dxbc, DxbcError, LocalLights, ShaderStage, TokenStream, localize_eye_camera,
    localize_impostor_depth, localize_projected_screen_door, refresh_checksum,
};

mod common;
use common::shader_dir;

/// Exactly the camera impostor permutations that write a pushed-back depth are rewritten, over the
/// eye-camera and projected screen-door rewrites the fragment hook runs before it, and every other
/// shader is declined. Each rewrite re-parses as a pixel shader, adds one temp and the correction's
/// instructions ahead of the depth `min`, carries a self-consistent checksum, and is declined if
/// offered again.
#[test]
fn corpus_rewrite_covers_the_impostor_depth_writers() {
    let Some(dir) = shader_dir() else {
        return;
    };
    let mut rewritten = 0;
    for path in shader_paths(&dir) {
        let blob = std::fs::read(&path).expect("read a shader");
        let camera =
            localize_eye_camera(&blob, LocalLights::PerEye).unwrap_or_else(|_| blob.clone());
        let code = localize_projected_screen_door(&camera).unwrap_or(camera);
        match localize_impostor_depth(&code) {
            Ok(out) => {
                rewritten += 1;
                let before = Shader::parse(&code);
                let after = Shader::parse(&out);
                assert_eq!(after.stage, ShaderStage::Pixel, "{}", path.display());
                assert_eq!(after.temps, before.temps + 1, "{}", path.display());
                assert_eq!(
                    after.instructions,
                    before.instructions + CORRECTION_INSTRUCTIONS,
                    "{}",
                    path.display()
                );
                let mut refreshed = out.clone();
                refresh_checksum(&mut refreshed);
                assert_eq!(refreshed, out, "{}: stale checksum", path.display());
                assert!(
                    matches!(
                        localize_impostor_depth(&out),
                        Err(DxbcError::NoImpostorDepth)
                    ),
                    "{}: rewritten twice",
                    path.display()
                );
            }
            Err(DxbcError::NoImpostorDepth) => {}
            Err(error) => panic!("{}: {error}", path.display()),
        }
    }
    assert_eq!(rewritten, IMPOSTOR_DEPTH_WRITERS);
}

/// The pristine permutations match as well, so the rewrite does not depend on running after the
/// others.
#[test]
fn corpus_rewrite_takes_the_pristine_permutations() {
    let Some(dir) = shader_dir() else {
        return;
    };
    let rewritten = shader_paths(&dir)
        .into_iter()
        .filter(|path| {
            localize_impostor_depth(&std::fs::read(path).expect("read a shader")).is_ok()
        })
        .count();
    assert_eq!(rewritten, IMPOSTOR_DEPTH_WRITERS);
}

/// The correction carries the eye's depth to the pushed-back point: for a canted, offset eye, a card
/// point anywhere across the eye, and a push of up to 15 m at 150 m or more, the render camera's
/// depth of the pushed-back point scaled by the eye's depth of the card point over the render
/// camera's lands within a part in ten thousand of the eye's own depth, while unscaled it lands
/// farther than the eye's toward the eye's inner edge.
#[test]
fn the_ratio_carries_the_eye_depth_to_the_pushed_back_point() {
    let centre = Camera::new([0.0, 0.0, 0.0], 0.0);
    // The left eye, 32 mm to the left and turned 6 degrees outward (to the left).
    let eye = Camera::new([-0.032, 0.0, 0.0], 6f64.to_radians());
    let mut worst = 0.0f64;
    let mut inner_farther = 0;
    for distance in [150.0, 400.0, 1500.0] {
        for degrees in -50..=50 {
            // Angles across the eye, from its outer (left) to its inner (right) edge.
            let angle = (f64::from(degrees)).to_radians() - 6f64.to_radians();
            let card = [
                eye.position[0] + distance * angle.sin(),
                1.5,
                eye.position[2] - distance * angle.cos(),
            ];
            for push in [0.5, 5.0, 15.0] {
                let away = normalize(sub(card, centre.position));
                let pushed = add(card, scale(away, push));
                let corrected = centre.depth(pushed) * eye.depth(card) / centre.depth(card);
                let error = (corrected - eye.depth(pushed)).abs() / eye.depth(pushed);
                worst = worst.max(error);
                if degrees > 30 && centre.depth(pushed) < eye.depth(pushed) * 0.99 {
                    inner_farther += 1;
                }
            }
        }
    }
    assert!(worst < 1e-4, "the corrected depth is off by {worst}");
    assert!(inner_farther > 0, "the uncorrected depth is never farther");
}

/// A camera looking down `-z`, turned `yaw` radians to the left, with a reverse-Z projection.
struct Camera {
    position: [f64; 3],
    forward: [f64; 3],
}

impl Camera {
    fn new(position: [f64; 3], yaw: f64) -> Self {
        Self {
            position,
            forward: [-yaw.sin(), 0.0, -yaw.cos()],
        }
    }

    /// The reverse-Z depth of `point`, with the near plane at 0.1 m and the far at 20 km.
    fn depth(&self, point: [f64; 3]) -> f64 {
        let (near, far) = (0.1, 20_000.0);
        let view = dot(sub(point, self.position), self.forward);
        // Reverse Z: the near plane at one, the far at zero.
        (near * far / view - near) / (far - near)
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize(a: [f64; 3]) -> [f64; 3] {
    scale(a, 1.0 / dot(a, a).sqrt())
}

/// How many pixel shaders write an impostor's pushed-back depth through the camera: the plain and
/// simple impostors, each with a conservative and an exact depth output. The shadow and debug
/// permutations are declined.
const IMPOSTOR_DEPTH_WRITERS: usize = 4;
/// The instructions the correction adds: the card point's projection (four), its depth, the ratio,
/// the two range checks and their conjunction, the fallback, and the scaling.
const CORRECTION_INSTRUCTIONS: usize = 11;

struct Shader {
    stage: ShaderStage,
    temps: u32,
    instructions: usize,
}

impl Shader {
    fn parse(blob: &[u8]) -> Self {
        let dxbc = Dxbc::parse(blob).expect("the shader parses");
        let body = dxbc.shader_chunk().expect("a shader chunk").body(blob);
        let stream = TokenStream::new(body).expect("the shader tokenizes");
        let tokens: Vec<u32> = body
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect();
        let mut temps = 0;
        let mut instructions = 0;
        for insn in stream.instructions() {
            let insn = insn.expect("the instruction decodes");
            if insn.opcode == DCL_TEMPS {
                temps = tokens[insn.start + 1];
            } else if !insn.is_declaration() {
                instructions += 1;
            }
        }
        Self {
            stage: stream.stage(),
            temps,
            instructions,
        }
    }
}

/// The `dcl_temps` opcode.
const DCL_TEMPS: u32 = 0x68;

fn shader_paths(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .expect("read the shader directory")
        .map(|entry| entry.expect("read a directory entry").path())
        .collect();
    paths.sort();
    paths
}
