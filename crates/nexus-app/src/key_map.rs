//! gpui keystrokes to terminal key input.

use nexus_core::terminal::input::{Key, KeyInput, Mods};

/// Maps a gpui keystroke to what the terminal engine encodes. Returns
/// `None` for modifier-only presses and keys a terminal does not use.
pub fn key_input_from_keystroke(keystroke: &gpui::Keystroke) -> Option<KeyInput> {
    let m = &keystroke.modifiers;
    let mods = Mods { ctrl: m.control, alt: m.alt, shift: m.shift, meta: m.platform };
    let named = match keystroke.key.as_str() {
        "enter" => Some(Key::Enter),
        "tab" => Some(Key::Tab),
        "backspace" => Some(Key::Backspace),
        "escape" => Some(Key::Escape),
        "up" => Some(Key::Up),
        "down" => Some(Key::Down),
        "left" => Some(Key::Left),
        "right" => Some(Key::Right),
        "home" => Some(Key::Home),
        "end" => Some(Key::End),
        "pageup" => Some(Key::PageUp),
        "pagedown" => Some(Key::PageDown),
        "insert" => Some(Key::Insert),
        "delete" => Some(Key::Delete),
        name => function_key(name).map(Key::F),
    };
    if let Some(key) = named {
        return Some(KeyInput { key, mods, text: None });
    }

    let base = if keystroke.key == "space" { " " } else { keystroke.key.as_str() };
    let mut chars = base.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        // Modifier-only presses ("shift", "control") and unknown names.
        return None;
    };
    // The text the key types before Ctrl/Alt; gpui fills key_char when the
    // layout gives one, otherwise apply Shift to letters ourselves.
    let text = keystroke.key_char.clone().filter(|t| !t.is_empty()).or_else(|| {
        let shown = if mods.shift { c.to_uppercase().collect() } else { c.to_string() };
        Some(shown)
    });
    Some(KeyInput { key: Key::Char(c.to_ascii_lowercase()), mods, text })
}

fn function_key(name: &str) -> Option<u8> {
    let n: u8 = name.strip_prefix('f')?.parse().ok()?;
    (1..=24).contains(&n).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Keystroke;

    fn map(s: &'static str) -> KeyInput {
        key_input_from_keystroke(&Keystroke::parse(s).unwrap()).unwrap_or_else(|| panic!("{s} maps"))
    }

    #[test]
    fn printable_keys_carry_their_text() {
        let a = map("a");
        assert_eq!((a.key, a.text.as_deref()), (Key::Char('a'), Some("a")));
        assert_eq!(a.mods, Mods::default());
        let shift_a = map("shift-a");
        assert_eq!(shift_a.key, Key::Char('a'));
        assert_eq!(shift_a.text.as_deref(), Some("A"));
        assert!(shift_a.mods.shift);
        let space = map("space");
        assert_eq!((space.key, space.text.as_deref()), (Key::Char(' '), Some(" ")));
    }

    #[test]
    fn named_keys_map() {
        for (name, key) in [
            ("enter", Key::Enter),
            ("tab", Key::Tab),
            ("backspace", Key::Backspace),
            ("escape", Key::Escape),
            ("up", Key::Up),
            ("down", Key::Down),
            ("left", Key::Left),
            ("right", Key::Right),
            ("pageup", Key::PageUp),
            ("pagedown", Key::PageDown),
            ("f5", Key::F(5)),
            ("f12", Key::F(12)),
            ("delete", Key::Delete),
            ("insert", Key::Insert),
            ("home", Key::Home),
            ("end", Key::End),
        ] {
            let k = map(name);
            assert_eq!(k.key, key, "{name}");
            assert_eq!(k.text, None, "{name} sends no text");
        }
    }

    #[test]
    fn modifiers_map() {
        let c = map("ctrl-c");
        assert_eq!(c.key, Key::Char('c'));
        assert!(c.mods.ctrl && !c.mods.alt && !c.mods.shift);
        let left = map("alt-left");
        assert_eq!(left.key, Key::Left);
        assert!(left.mods.alt);
        let tab = map("shift-tab");
        assert_eq!(tab.key, Key::Tab);
        assert!(tab.mods.shift);
    }

    #[test]
    fn modifier_only_and_unknown_keys_are_ignored() {
        for s in ["shift", "control", "alt"] {
            let k = Keystroke { key: s.into(), ..Keystroke::parse("a").unwrap() };
            assert!(key_input_from_keystroke(&k).is_none(), "{s}");
        }
    }
}
