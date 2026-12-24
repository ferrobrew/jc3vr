//! The camera the scene passes read, answered with an extra view's camera on the thread that draws
//! one.
//!
//! Every pass sets its render context up from [`CameraManager::GetRenderCamera`], and so do the
//! global constants, the terrain's and the particles' constant bakes, and the water. The answer is
//! changed per thread, and the manager's pointer is left alone: game code preparing the next frame
//! on other threads calls the same function while the walk runs, and must keep seeing the eyes'
//! camera.

use detours_macro::detour;
use jc3gi::camera::{camera::Camera, camera_manager::CameraManager};
use jc3vr_view::stereo::extra_view;
use re_utilities::hook_library::HookLibrary;

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&GET_RENDER_CAMERA_BINDER)
}

#[detour(address = jc3gi::camera::camera_manager::CameraManager::GetRenderCamera_ADDRESS)]
fn get_render_camera(manager: *const CameraManager) -> *const Camera {
    // The function is a bare field read, whose body another class's getter may share, so only the
    // camera manager's own call is answered with the view's camera.
    if let Some(view) = extra_view::current()
        // SAFETY: the singleton lives for the process, and only its address is compared.
        && unsafe { CameraManager::get() }.is_some_and(|live| std::ptr::eq(live, manager))
    {
        return view.camera();
    }
    GET_RENDER_CAMERA.get().unwrap().call(manager)
}
