//! The render-side pieces of the controllers: the overlay renderer and its pass, the scope's lens
//! pass and renderer, the pass of an enclosed cabin's camera screen, and the pipeline state they save and
//! restore around their draws. The
//! post-draw (`crate::hooks::graphics_engine::engine`) runs the passes itself. The controllers
//! themselves live in the layers above (the overlay's placement in the body crate, the scope in the
//! weapons crate), and the data the passes draw lives in the view crate.

pub mod cabin_screen;
pub(crate) mod draw_state;
pub mod overlay;
mod quad;
pub mod scope;
