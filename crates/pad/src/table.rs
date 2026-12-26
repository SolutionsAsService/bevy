//! Which button does what, by context. Contexts are listed from the most particular to the most general. A button is looked up in the
//! contexts that hold, first one first; a context with `own` keeps everything below it out, the others let what they do not name shine
//! through.
use bevy::input::gamepad::GamepadButton;

use crate::PadState;

pub struct Context<A: 'static> {
    pub name: &'static str,
    pub own: bool,
    pub plain: &'static [(GamepadButton, A)],
    /// While the shift button is held.
    pub shifted: &'static [(GamepadButton, A)],
}

pub struct Table<A: 'static> {
    pub shift: Option<GamepadButton>,
    pub contexts: &'static [Context<A>],
}

impl<A: Copy + PartialEq + 'static> Table<A> {
    pub fn resolve(&self, holds: impl Fn(&str) -> bool, button: GamepadButton, shifted: bool) -> Option<A> {
        for context in self.contexts.iter().filter(|c| holds(c.name)) {
            let layer = if shifted { context.shifted } else { context.plain };
            if let Some(&(_, action)) = layer.iter().find(|(b, _)| *b == button) {
                return Some(action);
            }
            if context.own {
                return None;
            }
        }
        None
    }

    /// The button (and whether it needs the shift) that does `action` here, for writing prompts.
    pub fn button_for(&self, holds: impl Fn(&str) -> bool + Copy, action: A) -> Option<(bool, GamepadButton)> {
        [false, true].into_iter().find_map(|shifted| {
            crate::BUTTONS.into_iter().find(|&b| self.resolve(holds, b, shifted) == Some(action)).map(|b| (shifted, b))
        })
    }

    /// Faults in the table itself. A sound table gives an empty list.
    pub fn clashes(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (at, context) in self.contexts.iter().enumerate() {
            if self.contexts[..at].iter().any(|c| c.name == context.name) {
                out.push(format!("context {} is listed twice", context.name));
            }
            for (layer, binds) in [("", context.plain), ("shift + ", context.shifted)] {
                for (i, (button, _)) in binds.iter().enumerate() {
                    if binds[..i].iter().any(|(b, _)| b == button) {
                        out.push(format!("{}: {layer}{button:?} is bound twice", context.name));
                    }
                    if Some(*button) == self.shift {
                        out.push(format!("{}: {layer}{button:?} is the shift button", context.name));
                    }
                }
            }
        }
        out
    }
}

/// Remembers what each held button meant when it went down, so a change of context or shift cannot strand a held action.
pub struct Latch<A> {
    held: Vec<(GamepadButton, A)>,
}

impl<A> Default for Latch<A> {
    fn default() -> Self {
        Latch { held: Vec::new() }
    }
}

impl<A: Copy + PartialEq + 'static> Latch<A> {
    /// The actions that started and ended this frame. When the pad is not in charge everything held is dropped without ending.
    pub fn update(&mut self, table: &Table<A>, holds: impl Fn(&str) -> bool, pad: &PadState) -> (Vec<A>, Vec<A>) {
        if !pad.active {
            self.held.clear();
            return (Vec::new(), Vec::new());
        }
        let shifted = table.shift.is_some_and(|b| pad.held(b));
        let mut ended = Vec::new();
        self.held.retain(|&(button, action)| {
            let keep = !pad.released.contains(&button);
            if !keep {
                ended.push(action);
            }
            keep
        });
        let mut started = Vec::new();
        for &button in &pad.pressed {
            if let Some(action) = table.resolve(&holds, button, shifted) {
                self.held.push((button, action));
                started.push(action);
            }
        }
        (started, ended)
    }

    pub fn holding(&self, action: A) -> bool {
        self.held.iter().any(|&(_, a)| a == action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use GamepadButton::{East, LeftTrigger, South, West};

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Act {
        Jump,
        Back,
        Roll,
        Open,
    }

    const TABLE: Table<Act> = Table {
        shift: Some(LeftTrigger),
        contexts: &[
            Context { name: "menu", own: true, plain: &[(East, Act::Back)], shifted: &[] },
            Context { name: "door", own: false, plain: &[(West, Act::Open)], shifted: &[] },
            Context { name: "foot", own: true, plain: &[(South, Act::Jump), (West, Act::Roll)], shifted: &[(South, Act::Roll)] },
        ],
    };

    #[test]
    fn an_owning_context_shuts_out_the_rest_and_others_let_through() {
        assert_eq!(TABLE.resolve(|c| c != "door", South, false), None);
        assert_eq!(TABLE.resolve(|c| c != "menu", South, false), Some(Act::Jump));
        assert_eq!(TABLE.resolve(|c| c != "menu", West, false), Some(Act::Open));
        assert_eq!(TABLE.resolve(|c| c == "foot", South, true), Some(Act::Roll));
        assert_eq!(TABLE.button_for(|c| c == "foot", Act::Jump), Some((false, South)));
    }

    #[test]
    fn clashes_are_found() {
        assert!(TABLE.clashes().is_empty());
        let bad: Table<Act> = Table {
            shift: Some(LeftTrigger),
            contexts: &[Context { name: "a", own: true, plain: &[(South, Act::Jump), (South, Act::Back), (LeftTrigger, Act::Roll)], shifted: &[] }],
        };
        assert_eq!(bad.clashes().len(), 2);
    }
}
