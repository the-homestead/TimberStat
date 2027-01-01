//! Keyboard shortcuts. Each command a user can bind has a default key, and `shortcuts` in
//! config.json (or the shortcut editor, `?`) replaces it by command id. An empty value removes
//! the key. Keys GPUI cannot parse are logged and the default is used instead.
//!
//! Single keys (`t`, `[`, `delete`...) are *browse* keys: they only fire when focus is in the
//! window and not in a text field or the command palette, so typing a search never triggers
//! them. Modified keys (`ctrl-f`) fire anywhere in the window.

use std::{
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

use gpui_kit::*;

use super::menubar::{
    ClearMarks, CycleColors, CycleLegend, DeleteSelected, DepthLess, DepthMore, FindFiles,
    FocusSearch, GoBack, GoForward, GoUp, InvertMarks, MarkAllHere, MarkSelected, OpenPlaces,
    OpenScanFolder, OpenSettings, PropertiesSelected, RefreshScan, RevealSelected, ShowShortcuts,
    StartDuplicates, StopScan, ToggleBasis, ToggleDarkTheme, ToggleHidden, ZoomReset,
};

/// The key context on the shell's root element.
pub const ROOT_CONTEXT: &str = "TimberStat";
/// Where browse keys fire: inside the window, never while typing.
const BROWSE: &str = "TimberStat && !Input && !Command";

/// The key context inside a dialog whose buttons are pressed with Enter. The kit's dialog takes
/// Enter for itself as "confirm and close", before the focused button sees it, so [`bindings`]
/// switches that off here.
pub const DIALOG_CONTEXT: &str = "TimberStatDialog";

/// One bindable command.
pub struct Command {
    pub id: &'static str,
    /// What it does, for the shortcut list.
    pub label: &'static str,
    /// Empty when the command has no default key.
    pub default_keys: &'static str,
    /// A browse key: off while a text field or the palette has focus.
    pub browse: bool,
    action: fn() -> Box<dyn Action>,
}

impl Command {
    const fn new(
        id: &'static str,
        label: &'static str,
        default_keys: &'static str,
        browse: bool,
        action: fn() -> Box<dyn Action>,
    ) -> Self {
        Self {
            id,
            label,
            default_keys,
            browse,
            action,
        }
    }

    fn bind(&self, keys: &str, cx: &App) -> Option<KeyBinding> {
        let context = self
            .browse
            .then(|| KeyBindingContextPredicate::parse(BROWSE).ok().map(Rc::new))
            .flatten();
        KeyBinding::load(keys, (self.action)(), context, false, None, cx).ok()
    }
}

/// Every command that can take a key, in the order the shortcut list shows them.
pub fn commands() -> Vec<Command> {
    vec![
        Command::new(
            "command_palette",
            "Command palette",
            "ctrl-shift-p",
            false,
            || Box::new(crate::OpenCommandPalette),
        ),
        Command::new(
            "show_shortcuts",
            "Show and change shortcuts",
            "?",
            true,
            || Box::new(ShowShortcuts),
        ),
        Command::new("find_files", "Find files", "ctrl-f", false, || {
            Box::new(FindFiles)
        }),
        Command::new(
            "focus_search",
            "Search (filter by query)",
            "/",
            true,
            || Box::new(FocusSearch),
        ),
        Command::new("open_settings", "Settings", "ctrl-,", false, || {
            Box::new(OpenSettings)
        }),
        Command::new(
            "open_scan_folder",
            "Open the scanned folder",
            "ctrl-o",
            false,
            || Box::new(OpenScanFolder),
        ),
        Command::new("refresh", "Rescan the scanned folder", "r", true, || {
            Box::new(RefreshScan)
        }),
        Command::new("refresh_f5", "Rescan (F5)", "f5", false, || {
            Box::new(RefreshScan)
        }),
        Command::new("stop_scan", "Stop the scan", "ctrl-shift-x", false, || {
            Box::new(StopScan)
        }),
        Command::new(
            "find_duplicates",
            "Find duplicates",
            "ctrl-shift-d",
            false,
            || Box::new(StartDuplicates),
        ),
        Command::new("go_back", "Back", "alt-left", false, || Box::new(GoBack)),
        Command::new("go_forward", "Forward", "alt-right", false, || {
            Box::new(GoForward)
        }),
        Command::new("go_up", "Up one folder", "backspace", true, || {
            Box::new(GoUp)
        }),
        Command::new(
            "places",
            "Places: bookmarks and recent folders",
            "ctrl-b",
            false,
            || Box::new(OpenPlaces),
        ),
        Command::new(
            "mark",
            "Mark or unmark the selected item",
            "x",
            true,
            || Box::new(MarkSelected),
        ),
        Command::new(
            "mark_all",
            "Mark everything in this folder",
            "ctrl-a",
            true,
            || Box::new(MarkAllHere),
        ),
        Command::new(
            "invert_marks",
            "Invert marks in this folder",
            "ctrl-i",
            true,
            || Box::new(InvertMarks),
        ),
        Command::new("clear_marks", "Clear marks", "ctrl-shift-a", true, || {
            Box::new(ClearMarks)
        }),
        Command::new(
            "delete",
            "Delete to the Recycle Bin (asks first)",
            "delete",
            true,
            || Box::new(DeleteSelected),
        ),
        Command::new(
            "properties",
            "Properties of the selected item",
            "alt-enter",
            true,
            || Box::new(PropertiesSelected),
        ),
        Command::new(
            "reveal",
            "Show in Explorer / file manager",
            "o",
            true,
            || Box::new(RevealSelected),
        ),
        Command::new(
            "cycle_colors",
            "Colors: kind, age, folder",
            "t",
            true,
            || Box::new(CycleColors),
        ),
        Command::new(
            "cycle_legend",
            "Color key: footer, header, floating, hidden",
            "shift-t",
            true,
            || Box::new(CycleLegend),
        ),
        Command::new("toggle_basis", "Size or size on disk", "d", true, || {
            Box::new(ToggleBasis)
        }),
        Command::new(
            "toggle_hidden",
            "Show or hide hidden items",
            "i",
            true,
            || Box::new(ToggleHidden),
        ),
        Command::new("depth_less", "Draw fewer levels", "[", true, || {
            Box::new(DepthLess)
        }),
        Command::new("depth_more", "Draw more levels", "]", true, || {
            Box::new(DepthMore)
        }),
        Command::new("zoom_reset", "Reset detail", "0", true, || {
            Box::new(ZoomReset)
        }),
        Command::new(
            "toggle_dark_theme",
            "Light or dark theme",
            "",
            false,
            || Box::new(ToggleDarkTheme),
        ),
    ]
}

/// The keys a command ends up with: its override when the config has one (an empty override
/// means no key), otherwise its default.
pub fn keys_for<'a>(overrides: &'a BTreeMap<String, String>, command: &'a Command) -> &'a str {
    match overrides.get(command.id) {
        Some(keys) => keys.trim(),
        None => command.default_keys,
    }
}

/// True when GPUI understands `keys` (one or more keystrokes separated by spaces).
pub fn keys_parse(keys: &str) -> bool {
    !keys.trim().is_empty() && keys.split_whitespace().all(keystroke_ok)
}

/// One keystroke: modifiers joined with `-`, then a key. `ctrl--` is Ctrl and the minus key.
fn keystroke_ok(part: &str) -> bool {
    const MODIFIERS: [&str; 7] = ["ctrl", "alt", "shift", "cmd", "super", "win", "fn"];
    let mut rest = part;
    loop {
        match rest.split_once('-') {
            Some((head, tail)) if MODIFIERS.contains(&head) && !tail.is_empty() => rest = tail,
            _ => break,
        }
    }
    !rest.is_empty()
        && (rest.chars().count() == 1 || rest.chars().all(|c| c.is_ascii_alphanumeric()))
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
        let (keys, binding) = match command.bind(keys, cx) {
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
                match command.bind(command.default_keys, cx) {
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
    bound.push(KeyBinding::new("enter", NoAction {}, Some(DIALOG_CONTEXT)));
    bound
}

/// Ids whose keys collide under `overrides`, as `(keys, [ids])`, for the shortcut editor.
pub fn conflicts(overrides: &BTreeMap<String, String>) -> Vec<(String, Vec<&'static str>)> {
    let mut by_keys: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
    for command in commands() {
        let keys = keys_for(overrides, &command).to_ascii_lowercase();
        if !keys.is_empty() {
            by_keys.entry(keys).or_default().push(command.id);
        }
    }
    by_keys
        .into_iter()
        .filter(|(_, ids)| ids.len() > 1)
        .collect()
}

#[cfg(test)]
mod tests {
    // Explicit imports: a glob would bring gpui's `test` macro into scope and shadow `#[test]`.
    use super::{commands, conflicts, keys_for, keys_parse};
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
        assert!(conflicts(&BTreeMap::new()).is_empty());
    }

    #[test]
    fn plain_single_keys_are_browse_keys() {
        // A key with no modifier must never fire while typing.
        for command in commands() {
            let keys = command.default_keys;
            let modified = ["ctrl-", "alt-", "shift-", "cmd-", "f5"]
                .iter()
                .any(|m| keys.contains(m));
            if !keys.is_empty() && !modified {
                assert!(
                    command.browse,
                    "{} uses a plain key outside browse",
                    command.id
                );
            }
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

    #[test]
    fn conflicts_and_parsing_are_reported() {
        let mut overrides = BTreeMap::new();
        overrides.insert("find_files".to_string(), "t".to_string());
        let clashes = conflicts(&overrides);
        assert_eq!(clashes.len(), 1);
        assert!(clashes[0].1.contains(&"cycle_colors"));
        assert!(keys_parse("ctrl-shift-p"));
        assert!(keys_parse("g g"));
        assert!(!keys_parse("ctrl-"));
        assert!(!keys_parse("   "));
    }
}
