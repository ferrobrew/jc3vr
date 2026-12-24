//! The scope's render half: the lens pass, the lens renderer, and the mask of what is before the lens,
//! which read the view layer's lens frame.

mod mask;
pub mod pass;
pub mod renderer;

#[cfg(test)]
mod gpu_tests;
