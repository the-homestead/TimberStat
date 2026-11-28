//! Keyboard shortcuts. Each command a user can bind has a default key, and `shortcuts` in
//! config.json replaces it by command id. An empty value removes the key. Keys GPUI cannot
//! parse are logged and the default is used instead.

use std::collections::{BTreeMap, HashMap};

use gpui_kit::*;

use super::menubar::{
    FindFiles, GoBack, GoForward, OpenPlaces, OpenScanFolder, OpenSettings, StartDuplicates,
    StopScan, ToggleDarkTheme,
};

/// One bindable command: its id in config, its default keys, and how to build its binding.
/// The builder returns `None` when GPUI does not understand the keys.
pub struct Command {
    pub id: &'static str,
    /// Empty when the command has no default key.
    pub default_keys: &'static str,
    bind: fn(&str, &App) -> Option<KeyBinding>,
}

/// Every command that can take a key, in the order they are listed.
pub fn commands() -> Vec<Command> {
    vec![
        Command {
            id: "go_back",
            default_keys: "alt-left",
            bind: |keys: &str, cx: &App| {
                KeyBinding::load(keys, Box::new(GoBack), None, false, None, cx).ok()
            },
        },
        Command {
            id: "go_forward",
            default_keys: "alt-right",
            bind: |keys: &str, cx: &App| {
                KeyBinding::load(keys, Box::new(GoForward), None, false, None, cx).ok()
            },
        },
        Command {
            id: "places",
            default_keys: "ctrl-b",
            bind: |keys: &str, cx: &App| {
                KeyBinding::load(keys, Box::new(OpenPlaces), None, false, None, cx).ok()
            },
        },
        Command {
            id: "command_palette",
            default_keys: "ctrl-shift-p",
            bind: |keys: &str, cx: &App| {
                KeyBinding::load(
                    keys,
                    Box::new(crate::OpenCommandPalette),
                    None,
                    false,
                    None,
                    cx,
                )
                .ok()
            },
        },
        Command {
            id: "find_files",
            default_keys: "ctrl-f",
            bind: |keys: &str, cx: &App| {
                KeyBinding::load(keys, Box::new(FindFiles), None, false, None, cx).ok()
            },
        },
        Command {
            id: "open_settings",
            default_keys: "ctrl-,",
            bind: |keys: &str, cx: &App| {
                KeyBinding::load(keys, Box::new(OpenSettings), None, false, None, cx).ok()
            },
        },
        Command {
            id: "open_scan_folder",
            default_keys: "ctrl-o",
            bind: |keys: &str, cx: &App| {
                KeyBinding::load(keys, Box::new(OpenScanFolder), None, false, None, cx).ok()
            },
        },
        Command {
            id: "find_duplicates",
            default_keys: "ctrl-shift-d",
            bind: |keys: &str, cx: &App| {
                KeyBinding::load(keys, Box::new(StartDuplicates), None, false, None, cx).ok()
            },
        },
        Command {
            id: "stop_scan",
            default_keys: "ctrl-shift-x",
            bind: |keys: &str, cx: &App| {
                KeyBinding::load(keys, Box::new(StopScan), None, false, None, cx).ok()
            },
        },
        Command {
            id: "toggle_dark_theme",
            default_keys: "",
            bind: |keys: &str, cx: &App| {
                KeyBinding::load(keys, Box::new(ToggleDarkTheme), None, false, None, cx).ok()
            },
        },
    ]
}

/// The keys a command ends up with: its override when the config has one (an empty override
/// means no key), otherwise its default.
fn keys_for<'a>(overrides: &'a BTreeMap<String, String>, command: &'a Command) -> &'a str {
    match overrides.get(command.id) {
        Some(keys) => keys.trim(),
        None => command.default_keys,
    }
}

/// The key bindings for the window: defaults, with the user's `shortcuts` applied on top.
pub fn bindings(overrides: &BTreeMap<String, String>, cx: &App) -> Vec<KeyBinding> {
    let commands = commands();
    for id in overrides.keys() {
        if !commands.iter().any(|command| command.id == id.as_str()) {
            tracing::warn!(shortcut = %id, "unknown command in shortcuts, ignored");
        }
    }

    let mut bound = Vec::new();
    let mut owner: HashMap<&str, &str> = HashMap::new();
    for command in &commands {
        let keys = keys_for(overrides, command);
        if keys.is_empty() {
            continue;
        }
        let (keys, binding) = match (command.bind)(keys, cx) {
            Some(binding) => (keys, binding),
            None => {
                tracing::warn!(
                    shortcut = command.id,
                    keys,
                    "not a key combination GPUI understands, using the default"
                );
                if command.default_keys.is_empty() {
                    continue;
                }
                match (command.bind)(command.default_keys, cx) {
                    Some(binding) => (command.default_keys, binding),
                    None => continue,
                }
            }
        };
        // Two commands on one key would fight over it; the later one in the list wins.
        if let Some(other) = owner.insert(keys, command.id) {
            tracing::warn!(
                shortcut = command.id,
                keys,
                other,
                "key is also bound to another command"
            );
        }
        bound.push(binding);
    }
    bound
}

#[cfg(test)]
mod tests {
    // Explicit imports: a glob would bring gpui's `test` macro into scope and shadow `#[test]`.
    use super::{commands, keys_for};
    use gpui_kit::Keystroke;
    use std::collections::{BTreeMap, HashSet};

    #[test]
    fn command_ids_are_unique() {
        let mut seen = HashSet::new();
        for command in commands() {
            assert!(seen.insert(command.id), "{} is listed twice", command.id);
        }
    }

    #[test]
    fn every_default_key_parses_and_is_unique() {
        let mut seen = HashSet::new();
        for command in commands() {
            if command.default_keys.is_empty() {
                continue;
            }
            assert!(
                Keystroke::parse(command.default_keys).is_ok(),
                "{} default does not parse",
                command.id
            );
            assert!(
                seen.insert(command.default_keys),
                "{} repeats a key",
                command.id
            );
        }
    }

    #[test]
    fn no_override_uses_the_default() {
        let find = commands()
            .into_iter()
            .find(|c| c.id == "find_files")
            .unwrap();
        assert_eq!(keys_for(&BTreeMap::new(), &find), "ctrl-f");
    }

    #[test]
    fn an_override_replaces_the_default_and_is_trimmed() {
        let find = commands()
            .into_iter()
            .find(|c| c.id == "find_files")
            .unwrap();
        let mut overrides = BTreeMap::new();
        overrides.insert("find_files".to_string(), "  ctrl-alt-f ".to_string());
        assert_eq!(keys_for(&overrides, &find), "ctrl-alt-f");
    }

    #[test]
    fn an_empty_override_removes_the_key() {
        let find = commands()
            .into_iter()
            .find(|c| c.id == "find_files")
            .unwrap();
        let mut overrides = BTreeMap::new();
        overrides.insert("find_files".to_string(), String::new());
        assert_eq!(keys_for(&overrides, &find), "");
    }
}
