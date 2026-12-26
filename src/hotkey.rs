use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

const MODIFIERS: [(u16, u32, &str); 3] = [
    (VK_CONTROL, MOD_CONTROL, "Ctrl"),
    (VK_MENU, MOD_ALT, "Alt"),
    (VK_SHIFT, MOD_SHIFT, "Shift"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: u32,
    pub key: u16,
}

impl Hotkey {
    fn new(modifiers: u32, key: u16) -> Option<Self> {
        match key {
            VK_0..=VK_9 | VK_A..=VK_Z if modifiers != 0 => {}
            VK_F1..=VK_F24 if key != VK_F12 && !(key == VK_F4 && modifiers == MOD_ALT) => {}
            _ => return None,
        }
        Some(Self { modifiers, key })
    }

    pub unsafe fn pressed(key: u16) -> Option<Self> {
        let mut modifiers = 0;
        for (vk, flag, _) in MODIFIERS {
            if GetKeyState(vk as i32) < 0 {
                modifiers |= flag;
            }
        }
        Self::new(modifiers, key)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('+').map(str::trim);
        let last = parts.next_back()?.to_ascii_uppercase();
        let mut modifiers = 0;
        for part in parts {
            let (_, flag, _) = MODIFIERS
                .iter()
                .find(|(_, _, name)| name.eq_ignore_ascii_case(part))?;
            if modifiers & flag != 0 {
                return None;
            }
            modifiers |= flag;
        }
        let key = match last.as_bytes() {
            [b @ (b'A'..=b'Z' | b'0'..=b'9')] => *b as u16,
            _ => {
                let n = last.strip_prefix('F')?.parse::<u16>().ok()?;
                if !(1..=24).contains(&n) {
                    return None;
                }
                VK_F1 + n - 1
            }
        };
        Self::new(modifiers, key)
    }

    pub fn name(self) -> String {
        let mut name = String::new();
        for (_, flag, label) in MODIFIERS {
            if self.modifiers & flag != 0 {
                name.push_str(label);
                name.push('+');
            }
        }
        if self.key >= VK_F1 {
            name.push_str(&format!("F{}", self.key - VK_F1 + 1));
        } else {
            name.push(self.key as u8 as char);
        }
        name
    }
}

#[test]
fn saved_shortcuts_match_windows_keys() {
    for (text, modifiers, key, label) in [
        ("alt+F10", MOD_ALT, VK_F10, "Alt+F10"),
        ("Alt + z", MOD_ALT, VK_Z, "Alt+Z"),
        (
            "shift+ctrl+7",
            MOD_CONTROL | MOD_SHIFT,
            VK_7,
            "Ctrl+Shift+7",
        ),
        ("F9", 0, VK_F9, "F9"),
    ] {
        let bind = Hotkey::parse(text).unwrap();
        assert_eq!(bind, Hotkey { modifiers, key });
        assert_eq!(bind.name(), label);
        assert_eq!(Hotkey::parse(label), Some(bind));
    }
    for invalid in [
        "Alt",
        "Z",
        "Alt+Alt+Z",
        "F0",
        "F12",
        "F25",
        "Alt+F4",
        "Alt+Z+Q",
    ] {
        assert!(Hotkey::parse(invalid).is_none());
    }
}
