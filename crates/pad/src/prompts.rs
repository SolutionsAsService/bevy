use bevy::input::gamepad::GamepadButton;

/// Which maker's names to write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Xbox,
    PlayStation,
}

const SONY_VENDOR: u16 = 0x054c;

impl Style {
    pub fn of(vendor: Option<u16>, name: &str) -> Style {
        let name = name.to_ascii_lowercase();
        let sony = vendor == Some(SONY_VENDOR) || ["dualsense", "dualshock", "playstation", "054c"].iter().any(|s| name.contains(s));
        if sony { Style::PlayStation } else { Style::Xbox }
    }

    pub fn label(self, button: GamepadButton) -> &'static str {
        use GamepadButton::*;
        let sony = self == Style::PlayStation;
        let pick = |xbox, ps| if sony { ps } else { xbox };
        match button {
            South => pick("A", "CROSS"),
            East => pick("B", "CIRCLE"),
            West => pick("X", "SQUARE"),
            North => pick("Y", "TRIANGLE"),
            LeftTrigger => pick("LB", "L1"),
            RightTrigger => pick("RB", "R1"),
            LeftTrigger2 => pick("LT", "L2"),
            RightTrigger2 => pick("RT", "R2"),
            Select => pick("VIEW", "CREATE"),
            Start => pick("MENU", "OPTIONS"),
            LeftThumb => "L3",
            RightThumb => "R3",
            DPadUp => "D-PAD UP",
            DPadDown => "D-PAD DOWN",
            DPadLeft => "D-PAD LEFT",
            DPadRight => "D-PAD RIGHT",
            _ => "?",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_maker_has_its_own_names() {
        assert_eq!(Style::of(Some(0x054c), "Wireless Controller").label(GamepadButton::South), "CROSS");
        assert_eq!(Style::of(None, "Xbox Wireless Controller").label(GamepadButton::South), "A");
        for button in crate::BUTTONS {
            assert_ne!(Style::Xbox.label(button), "?");
            assert_ne!(Style::PlayStation.label(button), "?");
        }
    }
}
