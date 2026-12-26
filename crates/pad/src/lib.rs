//! Controller support for a Bevy game. `PadPlugin` reads the pad last touched into `PadState`; `table` says what its buttons mean,
//! `focus` drives menus, `prompts` names the buttons and `testing` stands in for a controller.
use bevy::input::gamepad::{Gamepad, GamepadButton};
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{MouseButtonInput, MouseMotion};
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::ui::UiSystems;

pub mod focus;
pub mod prompts;
pub mod stick;
pub mod table;
pub mod testing;

pub use focus::{PadFocus, PadFocusable, PadMenu};
pub use prompts::Style;
pub use stick::StickShape;
pub use table::{Context, Latch, Table};

/// The buttons this crate follows.
pub const BUTTONS: [GamepadButton; 16] = [
    GamepadButton::South,
    GamepadButton::East,
    GamepadButton::West,
    GamepadButton::North,
    GamepadButton::LeftTrigger,
    GamepadButton::RightTrigger,
    GamepadButton::LeftTrigger2,
    GamepadButton::RightTrigger2,
    GamepadButton::Select,
    GamepadButton::Start,
    GamepadButton::LeftThumb,
    GamepadButton::RightThumb,
    GamepadButton::DPadUp,
    GamepadButton::DPadDown,
    GamepadButton::DPadLeft,
    GamepadButton::DPadRight,
];

/// A button goes down above the first and comes up below the second, so a resting trigger does not flutter.
const DOWN_AT: f32 = 0.5;
const UP_AT: f32 = 0.35;
/// A mouse knocked by less than this many pixels in a frame does not take over from the pad.
const MOUSE_NUDGE: f32 = 3.0;

#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct PadSettings {
    pub stick: StickShape,
}

#[derive(Resource, Default, Debug)]
pub struct PadState {
    /// The controller in use.
    pub gamepad: Option<Entity>,
    /// The controller was the last thing touched.
    pub active: bool,
    pub style: Style,
    /// Shaped sticks, y up.
    pub left: Vec2,
    pub right: Vec2,
    /// Buttons that went down and came up this frame.
    pub pressed: Vec<GamepadButton>,
    pub released: Vec<GamepadButton>,
    down: [bool; BUTTONS.len()],
}

impl PadState {
    pub fn held(&self, button: GamepadButton) -> bool {
        BUTTONS.iter().position(|&b| b == button).is_some_and(|i| self.down[i])
    }

    pub fn just_pressed(&self, button: GamepadButton) -> bool {
        self.pressed.contains(&button)
    }
}

#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub enum PadSystems {
    /// `PadState` is filled.
    Read,
    /// Menu focus moves and presses; decide `PadMenu::open` before this.
    Focus,
}

pub struct PadPlugin;

impl Plugin for PadPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PadSettings>()
            .init_resource::<PadState>()
            .init_resource::<PadMenu>()
            .init_resource::<PadFocus>()
            .add_message::<KeyboardInput>()
            .add_message::<MouseButtonInput>()
            .add_message::<MouseMotion>()
            .configure_sets(PreUpdate, (PadSystems::Read.after(InputSystems), PadSystems::Focus.after(PadSystems::Read).after(UiSystems::Focus)))
            .add_systems(PreUpdate, (read_pad.in_set(PadSystems::Read), focus::drive_focus.in_set(PadSystems::Focus)));
    }
}

fn read_pad(
    pads: Query<(Entity, &Gamepad, Option<&Name>)>,
    settings: Res<PadSettings>,
    mut keys: MessageReader<KeyboardInput>,
    mut clicks: MessageReader<MouseButtonInput>,
    mut moves: MessageReader<MouseMotion>,
    mut state: ResMut<PadState>,
) {
    // every reader is drained each frame, so none keeps an old press for later
    let typed = keys.read().filter(|k| k.state.is_pressed()).count() > 0;
    let clicked = clicks.read().filter(|c| c.state.is_pressed()).count() > 0;
    let moved = moves.read().map(|m| m.delta.length()).sum::<f32>() > MOUSE_NUDGE;
    let desk = typed || clicked || moved;
    let touched = |g: &Gamepad| {
        settings.stick.apply(g.left_stick()) != Vec2::ZERO
            || settings.stick.apply(g.right_stick()) != Vec2::ZERO
            || BUTTONS.iter().any(|&b| g.get(b).unwrap_or(0.0) > DOWN_AT || g.just_pressed(b))
    };
    let current = state.gamepad.filter(|&e| pads.get(e).is_ok());
    // the pad in use stays in charge while it is touched; otherwise the first one that is
    let fresh = current
        .filter(|&e| pads.get(e).is_ok_and(|p| touched(p.1)))
        .or_else(|| pads.iter().find(|p| touched(p.1)).map(|p| p.0));
    let gamepad = fresh.or(current);
    let switched = state.gamepad != gamepad;
    if switched {
        state.down = Default::default();
    }
    state.gamepad = gamepad;
    state.pressed.clear();
    state.released.clear();
    if fresh.is_some() {
        state.active = true;
    } else if desk || gamepad.is_none() {
        state.active = false;
    }
    let Some((_, pad, name)) = gamepad.and_then(|e| pads.get(e).ok()) else {
        state.down = Default::default();
        state.left = Vec2::ZERO;
        state.right = Vec2::ZERO;
        return;
    };
    state.style = Style::of(pad.vendor_id(), name.map_or("", Name::as_str));
    state.left = settings.stick.apply(pad.left_stick());
    state.right = settings.stick.apply(pad.right_stick());
    for (i, button) in BUTTONS.into_iter().enumerate() {
        let was = state.down[i];
        let now = pad.get(button).unwrap_or(0.0) > if was { UP_AT } else { DOWN_AT } || pad.just_pressed(button);
        if now && !was {
            state.pressed.push(button);
        }
        if was && !now {
            state.released.push(button);
        }
        state.down[i] = now;
    }
}
