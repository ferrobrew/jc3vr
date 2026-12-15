//! The phase of the game a frame belongs to, which the breakdown's log windows are split at, so
//! that a load that runs at a frame rate of its own and the play after it are not averaged
//! together.

use jc3gi::game::{GameState, GameStateFrontendSubState};

/// What the game is doing with the frames it ticks.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The boot, the frontend's loads, and the load state: full-screen UI with no world behind it,
    /// at whatever rate the load runs.
    Loading,
    /// The main menu over the loaded world, until the game starts.
    Menu,
    /// Interactive gameplay, the pause menu included.
    Play,
}

impl Phase {
    /// The phase's name in the log line.
    pub const fn name(self) -> &'static str {
        match self {
            Phase::Loading => "loading",
            Phase::Menu => "menu",
            Phase::Play => "play",
        }
    }

    /// The phase of the game now, read from the game's state words. Any thread; the game thread's
    /// frame tick reads it once a frame.
    pub(crate) fn current() -> Self {
        // SAFETY: reads the process-global game-state word and the frontend's sub-state word.
        let (state, sub_state) = unsafe { (GameState::get(), GameStateFrontendSubState::get()) };
        Self::of(state, sub_state)
    }

    /// The phase of a game state and, inside the frontend, its sub-state, which keeps its last
    /// value outside it.
    pub(crate) const fn of(state: GameState, sub_state: GameStateFrontendSubState) -> Self {
        match state {
            GameState::E_GAME_RUN => Phase::Play,
            GameState::E_GAME_FRONTEND => match sub_state {
                GameStateFrontendSubState::MAIN_MENU | GameStateFrontendSubState::DONE => {
                    Phase::Menu
                }
                _ => Phase::Loading,
            },
            _ => Phase::Loading,
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn play_is_the_run_state_and_the_menu_is_the_frontend_with_its_world_up() {
        use GameStateFrontendSubState::{DONE, LOAD_LANDSCAPE, MAIN_MENU, TITLE};

        assert_eq!(Phase::of(GameState::E_GAME_RUN, MAIN_MENU), Phase::Play);
        assert_eq!(
            Phase::of(GameState::E_GAME_FRONTEND, MAIN_MENU),
            Phase::Menu
        );
        assert_eq!(Phase::of(GameState::E_GAME_FRONTEND, DONE), Phase::Menu);
        assert_eq!(
            Phase::of(GameState::E_GAME_FRONTEND, LOAD_LANDSCAPE),
            Phase::Loading
        );
        assert_eq!(Phase::of(GameState::E_GAME_FRONTEND, TITLE), Phase::Loading);
        // The sub-state keeps its last value outside the frontend, so it says nothing there.
        assert_eq!(Phase::of(GameState::E_GAME_LOAD, MAIN_MENU), Phase::Loading);
        assert_eq!(Phase::of(GameState::E_GAME_INIT, DONE), Phase::Loading);
    }
}
