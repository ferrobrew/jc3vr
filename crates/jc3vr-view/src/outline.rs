//! The models the engine is to draw an outline round: the glow at the edge of what a hand can take.
//!
//! The gameplay layers say which each input tick ([`set`]), by the address of the model instance, and the
//! render crate's hook on the draw-list build asks for each instance it is given ([`of`]). An address is
//! only compared with those of live instances and never followed, so one that has gone names nothing, or
//! at worst outlines another model until the next tick.
//!
//! Only some of the engine's kinds of render block can be drawn as an outline, and how far one reaches is
//! a different measure from kind to kind ([`Reach`]), so a layer asks before it names a model.

use std::{
    ffi::CStr,
    sync::atomic::{AtomicU64, Ordering},
};

use jc3gi::graphics_engine::model_instance::{Model, ModelInstance};
use jc3vr_core::published::{Published, Stage, Stamp, Window};
use parking_lot::Mutex;

/// One model's outline.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Outline {
    /// The model instance's address.
    pub model: usize,
    /// The light the outline adds to the finished picture, red, green, and blue, each from 0 to 1,
    /// whatever the exposure.
    pub colour: [f32; 3],
    /// How thick it is, from 0 to 1, by the measure of the model's [`Reach`].
    pub thickness: f32,
}

/// How far the outline of a model can reach, by the kind of its render blocks.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Reach {
    /// The thickness is a share of the view: cars, people, and the older kind of block.
    Wide,
    /// The thickness is a share of a fine line: guns and most of the scenery.
    Fine,
}

impl Reach {
    /// What the model of `instance` has, or `None` where the engine cannot outline it.
    ///
    /// # Safety
    ///
    /// `instance` must be live.
    pub unsafe fn of(instance: &ModelInstance) -> Option<Self> {
        // SAFETY: per this function's contract; the instance holds its model alive.
        let model = unsafe { instance.m_spModel.px.as_ref() }?;
        let id = model.m_Id.m_Hash;
        if let Some((_, reach)) = REACHES.lock().iter().find(|(other, _)| *other == id) {
            return *reach;
        }
        // SAFETY: the model is live, and holds its blocks.
        let kinds = unsafe { block_kinds(model) };
        if kinds.is_empty() {
            // Nothing of it is loaded yet, so ask again.
            return None;
        }
        let reach = Self::of_kinds(kinds.iter().map(String::as_str));
        tracing::info!(
            model = format_args!("{id:#010x}"),
            blocks = kinds.join(", "),
            ?reach,
            "outline: a model in reach, and whether the engine can outline it"
        );
        let mut reaches = REACHES.lock();
        if reaches.len() == MAX_REACHES {
            reaches.remove(0);
        }
        reaches.push((id, reach));
        reach
    }

    fn of_kinds<'a>(kinds: impl Iterator<Item = &'a str>) -> Option<Self> {
        kinds
            .filter_map(|kind| {
                let is = |kinds: &[&str]| kinds.contains(&kind);
                if is(WIDE_KINDS) {
                    Some(Self::Wide)
                } else {
                    is(FINE_KINDS).then_some(Self::Fine)
                }
            })
            // One wide block among fine ones would fill the view at the fine ones' thickness.
            .min_by_key(|reach| *reach as u8)
    }
}

/// The names of the kinds of render block in `model`'s first level of detail.
///
/// # Safety
///
/// `model` must be live.
unsafe fn block_kinds(model: &Model) -> Vec<String> {
    let mut blocks = std::ptr::null_mut();
    let mut kinds = Vec::new();
    // SAFETY: the model holds its blocks alive, and a block's type lives for the process.
    unsafe {
        let count = model.GetRenderBlocks(0, &mut blocks) as usize;
        if blocks.is_null() {
            return kinds;
        }
        for index in 0..count {
            let Some(kind) = blocks
                .add(index)
                .read()
                .as_mut()
                .and_then(|block| block.GetType().as_ref())
            else {
                continue;
            };
            let name = kind.GetTypeName();
            if name.is_null() {
                continue;
            }
            let name = CStr::from_ptr(name.cast()).to_string_lossy().into_owned();
            if !kinds.contains(&name) {
                kinds.push(name);
            }
        }
    }
    kinds
}

/// The bits of a few models' addresses, to pass over nearly every other model for one load.
#[derive(Debug, Default)]
pub struct ModelFilter([AtomicU64; ModelFilter::WORDS]);

impl ModelFilter {
    /// Enough that a rack of guns within reach of both hands leaves nearly every bit clear.
    const WORDS: usize = 4;

    pub const fn new() -> Self {
        Self([const { AtomicU64::new(0) }; Self::WORDS])
    }

    /// Hold `models` and no others. One that was held and still is never reads as missing meanwhile.
    pub fn set(&self, models: impl IntoIterator<Item = usize>) {
        let mut words = [0; Self::WORDS];
        for (word, bit) in models.into_iter().map(place) {
            words[word] |= bit;
        }
        for (held, word) in self.0.iter().zip(words) {
            held.store(word, Ordering::Release);
        }
    }

    /// Whether the model at `model` may be held; never `false` for one that is.
    #[inline]
    pub fn may_hold(&self, model: usize) -> bool {
        let (word, bit) = place(model);
        self.0[word].load(Ordering::Acquire) & bit != 0
    }

    fn is_empty(&self) -> bool {
        self.0.iter().all(|word| word.load(Ordering::Acquire) == 0)
    }
}

/// Outline `models` until the next call, or until they are older than `stale`.
pub fn set(models: Vec<Outline>, stale: Window) {
    let named: Vec<usize> = models.iter().map(|outline| outline.model).collect();
    OUTLINES.publish(Outlines { models, stale });
    FILTER.set(named);
}

/// Outline nothing.
pub fn clear() {
    if !FILTER.is_empty() {
        FILTER.set([]);
        OUTLINES.clear();
    }
}

/// The outline of the model instance at `model`, if it has one. Any thread; costs one load for nearly
/// every model that has none.
#[inline]
pub fn of(model: usize) -> Option<Outline> {
    if !FILTER.may_hold(model) {
        return None;
    }
    OUTLINES.read(|latest| {
        let latest = latest?;
        let current = latest.fresh(Stamp::now(), latest.value.stale)?;
        current
            .models
            .iter()
            .find(|outline| outline.model == model)
            .copied()
    })
}

#[derive(Clone)]
struct Outlines {
    models: Vec<Outline>,
    stale: Window,
}

/// The word and the bit a model instance's address sets in a [`ModelFilter`]. The low bits of an address are
/// its alignment, so a multiplicative hash spreads the rest over the words.
#[inline]
const fn place(model: usize) -> (usize, u64) {
    let hash = (model as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
    let bit = hash as usize % (ModelFilter::WORDS * u64::BITS as usize);
    (bit / u64::BITS as usize, 1 << (bit % u64::BITS as usize))
}

/// The kinds of render block whose outline has a [`Reach::Wide`] thickness.
const WIDE_KINDS: &[&str] = &[
    "CarPaintMM",
    "CarLight",
    "Character",
    "CharacterSkin",
    "General",
    // The engine has no outline for it, and the render crate draws one.
    "Prop",
];
/// The kinds whose outline has a [`Reach::Fine`] thickness.
const FINE_KINDS: &[&str] = &["GeneralMkIII"];
/// How many models' reaches are remembered: more than a player handles in a long while.
const MAX_REACHES: usize = 256;

/// The reach of each model asked about, by the hash of its name, oldest first.
static REACHES: Mutex<Vec<(u32, Option<Reach>)>> = Mutex::new(Vec::new());
static OUTLINES: Published<Outlines> = Published::new(Stage::InputGame);
static FILTER: ModelFilter = ModelFilter::new();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_models_named_are_outlined_and_only_while_fresh() {
        let outline = Outline {
            model: 0x1_2340,
            colour: [1.0, 0.5, 0.25],
            thickness: 0.5,
        };
        set(vec![outline], Window::from_millis(60_000));
        assert_eq!(of(0x1_2340), Some(outline));
        for other in (0..4096).map(|i| 0x9_0000 + i * size_of::<ModelInstance>()) {
            assert_eq!(of(other), None);
        }
        set(vec![outline], Window::from_millis(0));
        std::thread::sleep(std::time::Duration::from_millis(2));
        assert_eq!(of(0x1_2340), None, "a list nobody renews runs out");
        clear();
        assert_eq!(of(0x1_2340), None);
    }

    #[test]
    fn a_model_is_outlined_by_the_widest_of_its_blocks_that_can_be() {
        let of = |kinds: &[&str]| Reach::of_kinds(kinds.iter().copied());
        assert_eq!(of(&["GeneralMkIII"]), Some(Reach::Fine));
        assert_eq!(of(&["GeneralMkIII", "CarPaintMM"]), Some(Reach::Wide));
        assert_eq!(of(&["Window", "GeneralMkIII"]), Some(Reach::Fine));
        assert_eq!(of(&["Prop"]), Some(Reach::Wide));
        assert_eq!(of(&["Window"]), None);
        assert_eq!(of(&[]), None);
    }

    #[test]
    fn a_filter_holds_what_it_was_given_and_passes_over_most_of_the_rest() {
        // Instances of one pool, as far apart as the type is large.
        let instance = |i: usize| 0x7FF6_1000_0000 + i * size_of::<ModelInstance>();
        let filter = ModelFilter::new();
        assert!(filter.is_empty());
        filter.set((0..20).map(instance));
        assert!((0..20).all(|i| filter.may_hold(instance(i))));
        let mistaken = (20..2020).filter(|i| filter.may_hold(instance(*i))).count();
        assert!(mistaken < 250, "{mistaken} of 2000");
        filter.set([]);
        assert!(filter.is_empty() && !filter.may_hold(instance(0)));
    }
}
