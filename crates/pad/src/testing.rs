//! A controller that is not there. Its events go in the way a real one's do, so Bevy's own gamepad systems run on them.
//! No window, no GPU.
use bevy::input::gamepad::*;
use bevy::input::InputPlugin;
use bevy::prelude::*;

use crate::PadPlugin;

pub fn app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, InputPlugin, PadPlugin));
    app
}

pub fn connect(app: &mut App) -> Entity {
    connect_as(app, "test pad", None)
}

pub fn connect_as(app: &mut App, name: &str, vendor_id: Option<u16>) -> Entity {
    let gamepad = app.world_mut().spawn_empty().id();
    let connection = GamepadConnection::Connected { name: name.into(), vendor_id, product_id: None };
    app.world_mut().write_message(GamepadConnectionEvent::new(gamepad, connection));
    app.update();
    gamepad
}

pub fn unplug(app: &mut App, gamepad: Entity) {
    app.world_mut().write_message(GamepadConnectionEvent::new(gamepad, GamepadConnection::Disconnected));
    app.update();
}

fn button(app: &mut App, gamepad: Entity, button: GamepadButton, value: f32) {
    app.world_mut().write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(gamepad, button, value)));
}

/// Takes effect at the next update.
pub fn press(app: &mut App, gamepad: Entity, b: GamepadButton) {
    button(app, gamepad, b, 1.0);
}

pub fn release(app: &mut App, gamepad: Entity, b: GamepadButton) {
    button(app, gamepad, b, 0.0);
}

/// Down for one frame, up the next.
pub fn tap(app: &mut App, gamepad: Entity, b: GamepadButton) {
    press(app, gamepad, b);
    app.update();
    release(app, gamepad, b);
    app.update();
}

/// Takes effect at the next update. `y` is up.
pub fn left_stick(app: &mut App, gamepad: Entity, x: f32, y: f32) {
    axes(app, gamepad, [(GamepadAxis::LeftStickX, x), (GamepadAxis::LeftStickY, y)]);
}

pub fn right_stick(app: &mut App, gamepad: Entity, x: f32, y: f32) {
    axes(app, gamepad, [(GamepadAxis::RightStickX, x), (GamepadAxis::RightStickY, y)]);
}

fn axes(app: &mut App, gamepad: Entity, values: [(GamepadAxis, f32); 2]) {
    for (axis, value) in values {
        app.world_mut().write_message(RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(gamepad, axis, value)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Context, Latch, PadState, Style, Table};
    use bevy::input::keyboard::{Key, KeyboardInput};
    use bevy::input::ButtonState;

    const TABLE: Table<u8> = Table {
        shift: Some(GamepadButton::LeftTrigger),
        contexts: &[Context { name: "play", own: true, plain: &[(GamepadButton::West, 1)], shifted: &[(GamepadButton::West, 2)] }],
    };

    #[test]
    fn the_pad_takes_over_and_the_keyboard_takes_back() {
        let mut app = app();
        let pad = connect_as(&mut app, "DualSense", Some(0x054c));
        assert!(!app.world().resource::<PadState>().active);
        left_stick(&mut app, pad, 0.0, 1.0);
        app.update();
        let state = app.world().resource::<PadState>();
        assert!(state.active && state.left.y > 0.99 && state.style == Style::PlayStation);
        left_stick(&mut app, pad, 0.0, 0.0);
        app.update();
        assert!(app.world().resource::<PadState>().active);
        app.world_mut().write_message(KeyboardInput { key_code: KeyCode::KeyQ, logical_key: Key::Character("q".into()), state: ButtonState::Pressed, text: None, repeat: false, window: Entity::PLACEHOLDER });
        app.update();
        assert!(!app.world().resource::<PadState>().active);
    }

    #[test]
    fn a_held_button_keeps_its_meaning_and_unplugging_drops_it() {
        let mut app = app();
        let pad = connect(&mut app);
        let mut latch = Latch::default();
        let mut step = |app: &mut App| {
            app.update();
            latch.update(&TABLE, |_| true, app.world().resource::<PadState>())
        };
        press(&mut app, pad, GamepadButton::LeftTrigger);
        step(&mut app);
        press(&mut app, pad, GamepadButton::West);
        assert_eq!(step(&mut app), (vec![2], vec![]));
        release(&mut app, pad, GamepadButton::LeftTrigger);
        assert_eq!(step(&mut app), (vec![], vec![]));
        release(&mut app, pad, GamepadButton::West);
        assert_eq!(step(&mut app), (vec![], vec![2]));
        press(&mut app, pad, GamepadButton::West);
        assert_eq!(step(&mut app), (vec![1], vec![]));
        unplug(&mut app, pad);
        assert_eq!(step(&mut app), (vec![], vec![]));
        assert!(!app.world().resource::<PadState>().active);
    }
}
