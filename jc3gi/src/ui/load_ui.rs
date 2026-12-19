#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(8))]
/// The loading screen (`CLoadUI`, a [`UIBase`](crate::ui::ui_base::UIBase)): the movie with the loading image, the tips, and
/// the progress bar. Entering the load state (`CGameStateLoad::OnEnter`), a teleport that uses the
/// loading screen, and a restart point activate it. It is closed either at once
/// ([`UIBase::Deactivate`](crate::ui::ui_base::UIBase::Deactivate)) or after a delay ([`DeactivateTimed`](crate::ui::load_ui::LoadUI::DeactivateTimed)): leaving
/// the load state (`CGameStateLoad::OnExit`) arms the delay
/// [`GAME_LOAD_EXIT_DEACTIVATE_TIME`](crate::ui::load_ui::LoadUI::GAME_LOAD_EXIT_DEACTIVATE_TIME) unless the mission
/// system holds the screen, so the screen stays fully drawn for that long into the run state. No
/// native code fades it. While it is active or wanted active, the UI manager refuses to open the
/// pause menu.
pub struct LoadUI {
    pub base: crate::ui::ui_base::UIBase,
    /// The progress last sent to the movie's `SetLoadProgress`, from zero to one. It only rises;
    /// [`OnActiveImpl`](crate::ui::load_ui::LoadUI::OnActiveImpl) resets it below zero before sending zero.
    pub m_CurrentProgress: f32,
    /// The pending timed close's delay, seconds, or zero when none is pending. Set by
    /// [`DeactivateTimed`](crate::ui::load_ui::LoadUI::DeactivateTimed); [`UpdateImpl`](crate::ui::load_ui::LoadUI::UpdateImpl) clears it when
    /// it closes the screen, and [`OnActiveImpl`](crate::ui::load_ui::LoadUI::OnActiveImpl) clears it.
    pub m_DeactivateTime: f32,
    /// The UI time accumulated toward [`m_DeactivateTime`](crate::ui::load_ui::LoadUI::m_DeactivateTime).
    pub m_DeactivateTimeProgress: f32,
    _field_fc: [u8; 20],
}
fn _LoadUI_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x110], LoadUI>([0u8; 0x110]);
    }
    unreachable!()
}
impl LoadUI {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5418223688usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl LoadUI {
    pub fn vftable(&self) -> *const crate::ui::ui_base::UIBaseVftable {
        self.base.vftable() as *const crate::ui::ui_base::UIBaseVftable
    }
    /// The base [`HandleCommand`](crate::ui::ui_base::UIBase::HandleCommand): the commands shared by every screen.
    /// [`COMMAND_ACTIVE`](crate::ui::ui_base::UIBase::COMMAND_ACTIVE) stores the clip and calls
    /// [`OnActive`](crate::ui::ui_base::UIBase::OnActive); [`COMMAND_INACTIVE`](crate::ui::ui_base::UIBase::COMMAND_INACTIVE) calls
    /// [`OnInactive`](crate::ui::ui_base::UIBase::OnInactive) and releases it; [`COMMAND_EVENT`](crate::ui::ui_base::UIBase::COMMAND_EVENT) posts an engine event;
    /// the rest cover activation of other screens, tweens, localized-string lookups, and input
    /// priority.
    pub unsafe fn BaseHandleCommand(
        &mut self,
        command: u32,
        args: *const crate::ui::scaleform::Value,
        num_args: u32,
        movie: *mut crate::ui::scaleform::MovieImpl,
    ) {
        unsafe { self.base.BaseHandleCommand(command, args, num_args, movie) }
    }
    /// Requests the screen's deactivation: sets [`m_Desired`](crate::ui::ui_base::UIBase::m_Desired) to
    /// [`INACTIVE`](crate::ui::overlay_ui::UIBaseState::INACTIVE) and, unless the screen is already
    /// inactive, calls [`OnDeactivate`](crate::ui::ui_base::UIBase::OnDeactivate), moves
    /// [`m_Current`](crate::ui::ui_base::UIBase::m_Current) to
    /// [`DEACTIVATING`](crate::ui::overlay_ui::UIBaseState::DEACTIVATING), clears the command queue and
    /// the tweens, and, when `unload` is set, has the root movie unload the clip (its
    /// `root.Deactivate` or `root.DeactivateDyn`), which ends in
    /// [`COMMAND_INACTIVE`](crate::ui::ui_base::UIBase::COMMAND_INACTIVE). The engine's deactivation requests go
    /// through it: the movies' deactivate commands, `CUIManager::ForceDeactivatePause`, the UI manager's
    /// event handling, and the game-state transitions.
    pub unsafe fn Deactivate(&mut self, unload: bool) {
        unsafe { self.base.Deactivate(unload) }
    }
    /// The [`Invoke`](crate::ui::ui_base::UIBase::Invoke) implementation. When the screen is
    /// [`ACTIVE`](crate::ui::overlay_ui::UIBaseState::ACTIVE), `delay` is zero, and the caller is the
    /// UI manager's capture thread (or asks for a `result`), it calls the method on
    /// [`m_Clip`](crate::ui::ui_base::UIBase::m_Clip) at once through
    /// [`ValueObjectInterface::Invoke`](crate::ui::scaleform::ValueObjectInterface::Invoke). Otherwise,
    /// and only when no `result` is wanted, it copies the call into the screen's command queue,
    /// which the screen's update drains on the capture thread; a queued call from another thread
    /// gets a minimal delay. Returns false only for a deferred call that wants a result.
    pub unsafe fn InvokeImpl(
        &mut self,
        method: *const u8,
        args: *const crate::ui::scaleform::Value,
        num_args: u32,
        result: *mut crate::ui::scaleform::Value,
        delay: f32,
    ) -> bool {
        unsafe { self.base.InvokeImpl(method, args, num_args, result, delay) }
    }
    /// The base [`OnManageInput`](crate::ui::ui_base::UIBase::OnManageInput): maps the steering's UI actions to the
    /// clip's AS3 input handlers.
    pub unsafe fn BaseOnManageInput(
        &mut self,
        steering: *mut crate::input::steering::Steering,
        dt: f32,
        check_for_freeze: bool,
    ) {
        unsafe { self.base.BaseOnManageInput(steering, dt, check_for_freeze) }
    }
    /// Creates an empty AS3 `Object` in [`m_Movie`](crate::ui::ui_base::UIBase::m_Movie) into `value`.
    pub unsafe fn CreateObject(&mut self, value: *mut crate::ui::scaleform::Value) {
        unsafe { self.base.CreateObject(value) }
    }
    /// Creates an empty AS3 `Array` in [`m_Movie`](crate::ui::ui_base::UIBase::m_Movie) into `value`.
    pub unsafe fn CreateArray(&mut self, value: *mut crate::ui::scaleform::Value) {
        unsafe { self.base.CreateArray(value) }
    }
    pub const DeactivateTimed_ADDRESS: usize = 0x140DFB450;
    /// Arms the timed close: sets [`m_DeactivateTime`](crate::ui::load_ui::LoadUI::m_DeactivateTime) to `time` and
    /// zeroes [`m_DeactivateTimeProgress`](crate::ui::load_ui::LoadUI::m_DeactivateTimeProgress). The screen stays
    /// active, and drawn, until [`UpdateImpl`](crate::ui::load_ui::LoadUI::UpdateImpl) has accumulated `time`.
    pub unsafe fn DeactivateTimed(&mut self, time: f32) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, time: f32) = ::std::mem::transmute(
                Self::DeactivateTimed_ADDRESS,
            );
            f(self as *mut Self as _, time)
        }
    }
    pub const OnActiveImpl_ADDRESS: usize = 0x140E4E5F0;
    /// The `OnActive` override: resets the progress and the timed close, stops the rumble and the
    /// slow motion, and disables the player's steering.
    pub unsafe fn OnActiveImpl(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::OnActiveImpl_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
    pub const UpdateImpl_ADDRESS: usize = 0x140E4E670;
    /// The `Update` override, which the UI manager's pre-render runs only while the screen is
    /// [`ACTIVE`](crate::ui::overlay_ui::UIBaseState::ACTIVE), before the root movie advances: it lifts
    /// a fully black overlay when a script fade raised the screen, advances the automatic
    /// progress, and, while a timed close is pending, adds `dt` to
    /// [`m_DeactivateTimeProgress`](crate::ui::load_ui::LoadUI::m_DeactivateTimeProgress) and deactivates the screen
    /// once it reaches [`m_DeactivateTime`](crate::ui::load_ui::LoadUI::m_DeactivateTime).
    pub unsafe fn UpdateImpl(&mut self, dt: f32, dtf: f32) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, dt: f32, dtf: f32) = ::std::mem::transmute(
                Self::UpdateImpl_ADDRESS,
            );
            f(self as *mut Self as _, dt, dtf)
        }
    }
    /// Runs the screen's per-frame input: reads the steering's UI actions and calls the
    /// matching AS3 handler on the clip through [`Invoke`](crate::ui::ui_base::UIBase::Invoke) (`OnUp`, `OnDown`,
    /// `OnLeft`, `OnRight`, the `OnDpad*` family, `OnSelect`, `OnCancel`, `OnSpecialButton`,
    /// `OnYButton`, `OnNextTabButton`, `OnPrevTabButton`, `OnNextPageButton`,
    /// `OnPrevPageButton`, and the rest of the `uibase` input methods). Only the screen with
    /// the highest input priority is called each frame.
    pub unsafe fn OnManageInput(
        &mut self,
        steering: *mut crate::input::steering::Steering,
        dt: f32,
        check_for_freeze: bool,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).OnManageInput).read();
            f(self as *mut Self as _, steering, dt, check_for_freeze)
        }
    }
    /// Called when the screen's clip has loaded and been stored in [`m_Clip`](crate::ui::ui_base::UIBase::m_Clip),
    /// with [`m_Current`](crate::ui::ui_base::UIBase::m_Current) already
    /// [`ACTIVE`](crate::ui::overlay_ui::UIBaseState::ACTIVE). Screens push their initial data to
    /// the clip here.
    pub unsafe fn OnActive(&mut self) {
        unsafe {
            let f = (&raw const (*self.vftable()).OnActive).read();
            f(self as *mut Self as _)
        }
    }
    /// Called by [`Deactivate`](crate::ui::ui_base::UIBase::Deactivate) when a deactivation is requested while the
    /// screen is not [`INACTIVE`](crate::ui::overlay_ui::UIBaseState::INACTIVE), before
    /// [`m_Current`](crate::ui::ui_base::UIBase::m_Current) moves to
    /// [`DEACTIVATING`](crate::ui::overlay_ui::UIBaseState::DEACTIVATING) and the root movie is asked
    /// to unload the clip. The clip is still loaded. Runs on the thread that requested the
    /// deactivation, which is not necessarily the capture thread.
    pub unsafe fn OnDeactivate(&mut self) {
        unsafe {
            let f = (&raw const (*self.vftable()).OnDeactivate).read();
            f(self as *mut Self as _)
        }
    }
    /// Called by the [`COMMAND_INACTIVE`](crate::ui::ui_base::UIBase::COMMAND_INACTIVE) handling once the root
    /// movie has unloaded the clip, before [`m_Clip`](crate::ui::ui_base::UIBase::m_Clip) is released.
    pub unsafe fn OnInactive(&mut self) {
        unsafe {
            let f = (&raw const (*self.vftable()).OnInactive).read();
            f(self as *mut Self as _)
        }
    }
    /// Handles an ExternalInterface command from the clip. `command` is the `hashlittle` hash
    /// of the command name (the part after the colon), `args` the call's arguments, and
    /// `movie` the calling movie, through which a command that returns a value sets it with
    /// [`SetExternalInterfaceRetVal`](crate::ui::scaleform::MovieImpl::SetExternalInterfaceRetVal).
    /// The base implementation is [`BaseHandleCommand`](crate::ui::ui_base::UIBase::BaseHandleCommand); screens
    /// override it and fall back to it for commands they do not handle.
    pub unsafe fn HandleCommand(
        &mut self,
        command: u32,
        args: *const crate::ui::scaleform::Value,
        num_args: u32,
        movie: *mut crate::ui::scaleform::MovieImpl,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).HandleCommand).read();
            f(self as *mut Self as _, command, args, num_args, movie)
        }
    }
    /// Calls the AS3 method `method` on the clip. The implementation is
    /// [`InvokeImpl`](crate::ui::ui_base::UIBase::InvokeImpl), shared by every screen.
    pub unsafe fn Invoke(
        &mut self,
        method: *const u8,
        args: *const crate::ui::scaleform::Value,
        num_args: u32,
        result: *mut crate::ui::scaleform::Value,
        delay: f32,
    ) -> bool {
        unsafe {
            let f = (&raw const (*self.vftable()).Invoke).read();
            f(self as *mut Self as _, method, args, num_args, result, delay)
        }
    }
}
impl LoadUI {
    /// The delay, seconds, that leaving the load state passes to
    /// [`DeactivateTimed`](crate::ui::load_ui::LoadUI::DeactivateTimed) when the mission system does not hold the
    /// screen.
    pub const GAME_LOAD_EXIT_DEACTIVATE_TIME: f32 = 0.25;
    /// The `CLoadUI` vtable (the [`UIBase`](crate::ui::ui_base::UIBase) virtuals).
    pub const VFTABLE: u64 = 5407164984;
}
impl std::convert::AsRef<crate::ui::ui_base::UIBase> for LoadUI {
    fn as_ref(&self) -> &crate::ui::ui_base::UIBase {
        &self.base
    }
}
impl std::convert::AsMut<crate::ui::ui_base::UIBase> for LoadUI {
    fn as_mut(&mut self) -> &mut crate::ui::ui_base::UIBase {
        &mut self.base
    }
}
impl std::convert::AsRef<LoadUI> for LoadUI {
    fn as_ref(&self) -> &LoadUI {
        self
    }
}
impl std::convert::AsMut<LoadUI> for LoadUI {
    fn as_mut(&mut self) -> &mut LoadUI {
        self
    }
}
