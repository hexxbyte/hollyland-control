//! The system-wide "speak battery" hotkey, registered and edited with `wx-utils`.

use crate::config::Config;
use wx_utils::global_hotkeys::GlobalHotkeys;
use wx_utils::shortcuts::{KeyChord, ShortcutModel, TabScope};

pub fn default_chord() -> KeyChord {
    KeyChord::new(false, true, true, "H")
}

/// Reads the config file's spelling. `Ok(None)` is "none", a deliberately cleared hotkey.
pub fn parse(text: &str) -> Result<Option<KeyChord>, ()> {
    if text.trim().eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    // Without Ctrl, Alt or Win a hotkey would take that key from every other program.
    KeyChord::parse(text)
        .filter(|c| c.ctrl || c.raw_ctrl || c.alt || c.win)
        .map(Some)
        .ok_or(())
}

/// What the shortcuts dialog edits: the one hotkey.
#[derive(Clone)]
pub struct Shortcuts(pub Option<KeyChord>);

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SpeakBattery;

impl ShortcutModel for Shortcuts {
    type Action = SpeakBattery;

    fn tabs(&self) -> Vec<String> {
        vec!["Global".into()]
    }

    fn tab_scope(&self, _tab: usize) -> TabScope {
        TabScope::Global
    }

    fn actions(&self, _tab: usize) -> Vec<SpeakBattery> {
        vec![SpeakBattery]
    }

    fn action_name(&self, _action: SpeakBattery) -> String {
        "Speak battery".into()
    }

    fn chord(&self, _tab: usize, _action: SpeakBattery) -> Option<KeyChord> {
        self.0.clone()
    }

    fn set_chord(&mut self, _tab: usize, _action: SpeakBattery, chord: Option<KeyChord>) {
        self.0 = chord;
    }

    fn reset_action(&mut self, _tab: usize, _action: SpeakBattery) {
        self.0 = Some(default_chord());
    }

    fn reset_all(&mut self, _tab: usize) {
        self.0 = Some(default_chord());
    }
}

/// The saved hotkey and its registration with Windows.
pub struct Hotkey {
    pub shortcuts: Shortcuts,
    /// Dropping this gives the key back to the system.
    registration: Option<GlobalHotkeys>,
    on_press: fn(),
}

impl Hotkey {
    pub fn new(config: &Config, on_press: fn()) -> (Self, Option<String>) {
        let (chord, problem) = match parse(&config.hotkey) {
            Ok(chord) => (chord, None),
            Err(()) => (
                Some(default_chord()),
                Some(format!(
                    "The settings file has an unusable hotkey, {}. Using Alt+Shift+H.",
                    config.hotkey
                )),
            ),
        };
        let hotkey = Hotkey {
            shortcuts: Shortcuts(chord),
            registration: None,
            on_press,
        };
        (hotkey, problem)
    }

    pub fn unregister(&mut self) {
        self.registration = None;
    }

    /// Fails with a message if Windows will not give us the key.
    pub fn register(&mut self) -> Result<(), String> {
        self.unregister();
        let Some(chord) = self.shortcuts.0.clone() else {
            return Ok(());
        };
        let on_press = self.on_press;
        let (registration, failed) =
            GlobalHotkeys::register(vec![(chord, ())], move |()| on_press());
        self.registration = registration;
        match failed.first() {
            None => Ok(()),
            Some(chord) => Err(format!(
                "Could not register {}. Another program is probably using it.",
                chord.to_display_string()
            )),
        }
    }

    /// The config file's spelling of the current hotkey.
    pub fn saved_form(&self) -> String {
        self.shortcuts
            .0
            .as_ref()
            .map_or_else(|| "none".into(), KeyChord::to_shortcut_string)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_config_spelling() {
        assert_eq!(parse("alt+shift+h"), Ok(Some(default_chord())));
        assert_eq!(parse("none"), Ok(None));
        assert_eq!(parse("Shift+H"), Err(()));
        assert_eq!(parse("H"), Err(()));
        assert_eq!(parse(""), Err(()));
    }

    #[test]
    fn a_cleared_hotkey_is_saved_as_none_and_registers_nothing() {
        let config = Config {
            hotkey: "none".into(),
        };
        let (mut hotkey, problem) = Hotkey::new(&config, || {});
        assert_eq!(problem, None);
        assert_eq!(hotkey.register(), Ok(()));
        assert_eq!(hotkey.saved_form(), "none");
    }
}
