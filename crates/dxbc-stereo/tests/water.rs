//! Corpus tests for the water-lookup rewrite, run against the game's extracted shader bundle. The emitted
//! coordinates are evaluated, not matched, so the tests say where each lookup lands.

use dxbc_stereo::{Dxbc, DxbcError, TokenStream, localize_water_lookups};

mod common;
use common::shader_dir;

const BELOW: &str = "sh_0708_002bd950.dxbc";
const SEA: &str = "sh_0709_002c1cf0.dxbc";
const LAKE: &str = "sh_0710_002c71f0.dxbc";

/// The width of the target both eyes share, and its inverse.
const WIDTH: f32 = 2048.0;

/// Every pixel shader that bends the scene behind the water is rewritten for both eyes, and no other is.
#[test]
fn corpus_rewrite_covers_every_shader_that_bends_the_scene() {
    let Some(dir) = shader_dir() else { return };
    let (mut rewritten, mut binding) = (Vec::new(), Vec::new());
    for entry in std::fs::read_dir(dir).expect("read the shader directory") {
        let path = entry.expect("read a directory entry").path();
        let blob = std::fs::read(&path).expect("read a shader");
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        if blob
            .windows(20)
            .any(|window| window == b"g_RefractionTexture\0")
        {
            binding.push(name.clone());
        }
        for right in [false, true] {
            if let Ok(out) = localize_water_lookups(&blob, right) {
                Dxbc::parse(&out).expect("the rewrite parses");
                rewritten.push(name.clone());
            }
        }
    }
    rewritten.sort();
    rewritten.dedup();
    binding.sort();
    assert_eq!(rewritten, binding);
    assert_eq!(rewritten.len(), 5);
    assert!(
        [BELOW, SEA, LAKE]
            .iter()
            .all(|name| rewritten.iter().any(|r| r == name))
    );
}

/// A lookup the waves do not bend lands on its own pixel.
#[test]
fn an_unbent_lookup_stays_where_it_was() {
    for (right, pixel) in [
        (false, 700.5),
        (false, 1023.5),
        (true, 1024.5),
        (true, 1500.5),
    ] {
        for lookup in lookups(SEA, right) {
            let u = pixel / WIDTH;
            let [x, y] = lookup.lands(pixel, u, 0.3);
            assert!((x - u).abs() < 1e-6, "{pixel}: {x} vs {u}");
            assert_eq!(y, 0.3);
        }
    }
}

/// The waves bend a lookup as far across an eye as they do on a target of the eye's own size.
#[test]
fn the_bend_is_halved_sideways_alone() {
    for name in [BELOW, SEA, LAKE] {
        for lookup in lookups(name, true) {
            let u = 1500.5 / WIDTH;
            let [x, y] = lookup.lands(1500.5, u + 0.04, 0.7);
            assert!((x - (u + 0.02)).abs() < 1e-6, "{name}: {x}");
            assert_eq!(y, 0.7);
        }
    }
}

/// A lookup bent across the middle of the target is mirrored there, and stays in its eye.
#[test]
fn a_lookup_never_reaches_the_other_eye() {
    for name in [BELOW, SEA, LAKE] {
        for right in [false, true] {
            for lookup in lookups(name, right) {
                for step in 0..=40 {
                    let bend = step as f32 / 100.0;
                    let (pixel, bend) = if right {
                        (1100.5, -bend)
                    } else {
                        (900.5, bend)
                    };
                    let base = pixel / WIDTH;
                    let [x, _] = lookup.lands(pixel, base + bend, 0.5);
                    let straight = base + bend / 2.0;
                    let mirrored = if right {
                        straight.max(1.0 - straight)
                    } else {
                        straight.min(1.0 - straight)
                    };
                    assert_eq!(x >= 0.5, right, "{name}: {x}");
                    assert!((x - mirrored).abs() <= 0.5 / WIDTH + 1e-6, "{name}: {x}");
                }
            }
        }
    }
}

#[test]
fn a_shader_without_water_is_declined() {
    let Some(dir) = shader_dir() else { return };
    let blob = std::fs::read(dir.join("sh_0538_001d1590.dxbc")).expect("read a fog shader");
    assert_eq!(
        localize_water_lookups(&blob, false),
        Err(DxbcError::NoWaterLookups)
    );
}

/// The instructions the rewrite put before one lookup.
struct Lookup {
    /// The added temporary.
    temp: u32,
    instructions: Vec<Vec<u32>>,
}

/// The lookups of the rewritten shader `name`; none when the corpus is not there.
fn lookups(name: &str, right: bool) -> Vec<Lookup> {
    let Some(dir) = shader_dir() else {
        return Vec::new();
    };
    let blob = std::fs::read(dir.join(name)).expect("read a water shader");
    let out = localize_water_lookups(&blob, right).expect("the shader is rewritten");
    let shex = Dxbc::parse(&out).unwrap().shader_chunk().unwrap();
    let body = shex.body(&out);
    let words: Vec<u32> = body
        .as_chunks::<4>()
        .0
        .iter()
        .map(|word| u32::from_le_bytes(*word))
        .collect();
    let stream = TokenStream::new(body).unwrap();
    let insns: Vec<_> = stream.instructions().map(Result::unwrap).collect();
    let temps = insns
        .iter()
        .find(|insn| insn.opcode == 0x68)
        .map(|insn| words[insn.start + 1])
        .unwrap();
    let temp = temps - 1;
    let mut found = Vec::new();
    let mut pending: Vec<Vec<u32>> = Vec::new();
    for insn in insns.iter().filter(|insn| !insn.is_declaration()) {
        let tokens = words[insn.start..insn.end].to_vec();
        if matches!(insn.opcode, 0x00 | 0x32 | 0x33 | 0x34 | 0x36 | 0x38)
            && words[insn.start + 2] == temp
        {
            pending.push(tokens);
        } else if insn.opcode == 0x45 && !pending.is_empty() {
            found.push(Lookup {
                temp,
                instructions: std::mem::take(&mut pending),
            });
        }
    }
    assert!(found.len() >= 3, "{name}: {} lookups", found.len());
    found
}

impl Lookup {
    /// Where the lookup of the pixel column `pixel` lands when the shader bent it to `u` and `v`.
    fn lands(&self, pixel: f32, u: f32, v: f32) -> [f32; 2] {
        let mut temp = [0.0f32; 4];
        for tokens in &self.instructions {
            let destination = ((tokens[1] >> 4) & 0xf).trailing_zeros() as usize;
            let mut at = 3;
            let mut sources = Vec::new();
            while at < tokens.len() {
                let token = tokens[at];
                let component = ((token >> 4) & 3) as usize;
                let extended = token >> 31 == 1;
                let index = at + 1 + usize::from(extended);
                let (value, next) = match (token >> 12) & 0xff {
                    // The added temporary, or the shader's own holding the bent coordinate.
                    0 if tokens[index] == self.temp => (temp[component], index + 1),
                    0 => (if destination == 1 { v } else { u }, index + 1),
                    1 => (pixel, index + 1),
                    4 => (f32::from_bits(tokens[index]), index + 1),
                    // The inverse size in the globals, or the G-buffer's UV scale, which is one here.
                    8 if tokens[index] == 0 => (1.0 / WIDTH, index + 2),
                    8 => (1.0, index + 2),
                    other => panic!("an operand of type {other}"),
                };
                sources.push(if extended { -value } else { value });
                at = next;
            }
            temp[destination] = match (tokens[0] & 0x7ff, sources.as_slice()) {
                (0x00, [a, b]) => a + b,
                (0x32, [a, b, c]) => a * b + c,
                (0x33, [a, b]) => a.min(*b),
                (0x34, [a, b]) => a.max(*b),
                (0x36, [a]) => *a,
                (0x38, [a, b]) => a * b,
                (opcode, _) => panic!("opcode {opcode:#x}"),
            };
        }
        [temp[0], temp[1]]
    }
}
