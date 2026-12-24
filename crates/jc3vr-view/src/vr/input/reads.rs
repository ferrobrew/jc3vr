//! Where a frame's inputs are read from: the runtime's actions, or a script standing in for the
//! controllers ([`crate::vr::input::scripted`]).

use glam::Vec2;
use jc3vr_input::{frame::Hand, semantic::SemanticSet};
use openxr as xr;
use tracking_format::input::RuntimeChange;

use crate::vr::input::{
    actions::{Actions, State},
    layout::{BoolInput, FloatInput, HandsAction, Input, Vec2Input},
    scripted::Controllers,
    semantic::frame::ActionState,
};

/// One frame's source of raw inputs and semantic actions. A script's reads never fail, are always
/// active on the inputs its controllers have, and carry no runtime change metadata.
#[derive(Copy, Clone)]
pub(super) enum Reads<'a> {
    Runtime {
        actions: &'a Actions,
        session: &'a xr::Session<xr::D3D11>,
    },
    Script {
        controllers: &'a Controllers,
        /// The dominant hand the default bindings are read for.
        dominant: Hand,
    },
}

impl Reads<'_> {
    pub(super) fn bool_state(&self, input: BoolInput, hand: Hand) -> anyhow::Result<State<bool>> {
        match self {
            Self::Runtime { actions, session } => actions.bool_state(session, input, hand),
            Self::Script { controllers, .. } => {
                Ok(scripted(controllers.bool(Input::Bool(input), hand)))
            }
        }
    }

    pub(super) fn float_state(&self, input: FloatInput, hand: Hand) -> anyhow::Result<State<f32>> {
        match self {
            Self::Runtime { actions, session } => actions.float_state(session, input, hand),
            Self::Script { controllers, .. } => {
                Ok(scripted(controllers.float(Input::Float(input), hand)))
            }
        }
    }

    pub(super) fn vec2_state(&self, input: Vec2Input, hand: Hand) -> anyhow::Result<State<Vec2>> {
        match self {
            Self::Runtime { actions, session } => actions.vec2_state(session, input, hand),
            Self::Script { controllers, .. } => {
                Ok(scripted(controllers.vec2(Input::Vec2(input), hand)))
            }
        }
    }

    pub(super) fn grip_active(&self, hand: Hand) -> anyhow::Result<bool> {
        match self {
            Self::Runtime { actions, session } => {
                actions.pose_active(session, HandsAction::GripPose, hand)
            }
            Self::Script { .. } => Ok(true),
        }
    }

    pub(super) fn semantic(
        &self,
        set: SemanticSet,
        index: usize,
        hand: Hand,
    ) -> anyhow::Result<(ActionState, Option<RuntimeChange>)> {
        match self {
            Self::Runtime { actions, session } => {
                actions.semantic_observation(session, set, index, hand)
            }
            Self::Script {
                controllers,
                dominant,
            } => Ok((controllers.semantic(set, index, hand, *dominant), None)),
        }
    }
}

fn scripted<T>(value: T) -> State<T> {
    State {
        value,
        active: true,
        change: None,
    }
}
