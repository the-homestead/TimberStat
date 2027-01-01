//! The Settings switch that puts "Scan with TimberStat" on a folder's right-click menu in
//! Explorer. The registry is the only record of it, so the switch reads it every time.

use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem};
use gpui_kit::*;
use timberstat_diskprobe::shell_menu;

use super::Shell;

/// What the uninstallers run, `timberstat --remove-explorer-menu`: takes the command off when it
/// opens this copy of the app, then returns the exit code. No window.
pub fn uninstall_helper_main() -> i32 {
    let done =
        std::env::current_exe().and_then(|exe| shell_menu::remove_if_opens(&classes(), &exe));
    // There is no log yet in this mode, and an uninstall carries on whatever the answer.
    i32::from(done.is_err())
}

/// The classes key the menu is written under. Tests use a throwaway one, so they never change
/// what is on the user's own menu.
fn classes() -> String {
    #[cfg(not(test))]
    {
        shell_menu::USER_CLASSES.to_owned()
    }
    #[cfg(test)]
    {
        format!(
            r"Software\TimberStatTestMenuApp{}\Classes",
            std::process::id()
        )
    }
}

impl Shell {
    /// Adds the Explorer command for this copy of the app, or takes it off.
    pub fn set_explorer_menu(&mut self, on: bool, cx: &mut Context<Self>) {
        let done = if on {
            std::env::current_exe().and_then(|exe| shell_menu::add(&classes(), &exe))
        } else {
            shell_menu::remove(&classes())
        };
        // The switch reads the registry, so a failed change shows as the switch not moving.
        if let Err(error) = done {
            tracing::error!(%error, on, "could not change the Explorer menu");
        }
        cx.notify();
    }
}

/// The settings group holding the switch. Empty where there is no Explorer.
pub(super) fn settings_group(shell: &Entity<Shell>) -> Option<SettingGroup> {
    if !cfg!(windows) {
        return None;
    }
    let write_shell = shell.clone();
    Some(SettingGroup::new().title("Explorer").items(vec![
            SettingItem::new(
                "Show \"Scan with TimberStat\" in Explorer",
                SettingField::switch(
                    |_: &App| shell_menu::is_added(&classes()),
                    move |on: bool, cx: &mut App| {
                        write_shell.update(cx, |shell, cx| shell.set_explorer_menu(on, cx));
                    },
                ),
            )
            .description(
                "Adds the command to a folder's right-click menu for your account. Windows 11 \
                 lists it under Show more options. The installers remove it when you uninstall. \
                 With the portable or Scoop copy, turn it off first. After moving the program, \
                 turn it off and on again.",
            ),
        ]))
}

#[cfg(all(test, windows))]
mod tests {
    use gpui_kit::TestAppContext;
    use timberstat_diskprobe::shell_menu;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    use super::classes;
    use crate::shell::render_tests::new_shell;

    struct Scratch;
    impl Drop for Scratch {
        fn drop(&mut self) {
            let classes = classes();
            let root = classes.trim_end_matches(r"\Classes");
            let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(root);
        }
    }

    #[gpui_kit::test]
    fn the_switch_adds_and_removes_the_command(cx: &mut TestAppContext) {
        let _scratch = Scratch;
        let shell = new_shell(cx);

        shell.update(cx, |shell, cx| shell.set_explorer_menu(true, cx));
        assert!(shell_menu::is_added(&classes()), "switched on");

        shell.update(cx, |shell, cx| shell.set_explorer_menu(false, cx));
        assert!(!shell_menu::is_added(&classes()), "switched off");

        // The uninstallers' helper takes the command this copy added.
        shell.update(cx, |shell, cx| shell.set_explorer_menu(true, cx));
        assert_eq!(super::uninstall_helper_main(), 0);
        assert!(!shell_menu::is_added(&classes()), "removed on uninstall");
    }
}
