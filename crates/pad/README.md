# pad-kit

Controller support for a Bevy 0.20 game. It depends on Bevy only.

| Part | What it does |
|---|---|
| `stick` | round dead zone, full-deflection edge and response curve |
| `table` | buttons by context, a shift layer, a clash check, and a latch so a held button keeps the meaning it was pressed with |
| `focus` | the D-pad or left stick steps between UI nodes marked `PadFocusable`; the confirm button presses one; scrolled lists follow |
| `prompts` | button names for Xbox and PlayStation pads |
| `testing` | a controller that is not there, for tests with no window and no GPU |

## Use

```rust,ignore
app.add_plugins(pad_kit::PadPlugin);
// read `Res<pad_kit::PadState>` after `PadSystems::Read`
// for menus: mark buttons `PadFocusable` and set `PadMenu::open` before `PadSystems::Focus`
```

`PadState::active` is true from the first button or stick push until a key, mouse button or mouse movement.
A focused button is pressed by setting its `Interaction` to `Pressed` for one frame, so code written for the mouse works.

Enable the `gilrs` feature in the game binary to read real devices.

## Test

```sh
cargo test -p pad-kit
```

## Licence

MIT, see `LICENSE`. It covers this directory only.
