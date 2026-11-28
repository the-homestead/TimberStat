//! State of the archive browser widget: the path field, the listing read in the background, and
//! folder navigation. Reading an archive starts external handler programs, so it always runs on
//! the background executor. Nothing here writes to the archive or extracts anything; the
//! Extract buttons hand the ticked entries to `tools::archive_jobs`.

use std::path::{Path, PathBuf};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use timberstat_archive::{ArchiveManager, browse::ArchiveTree};

use super::Shell;

/// One archive read successfully: its tree and the totals the listing reported.
pub struct Loaded {
    pub path: PathBuf,
    pub format: &'static str,
    pub tree: ArchiveTree,
    pub total_original: Option<u64>,
    pub total_compressed: Option<u64>,
}

/// The browser's state. `input` is created once, from the render loop, like the search box.
#[derive(Default)]
pub struct ArchiveUi {
    pub(super) input: Option<Entity<InputState>>,
    _input_sub: Option<Subscription>,
    pub(super) loaded: Option<Loaded>,
    /// Folder on show, `""` for the archive root.
    pub(super) dir: String,
    /// Entries ticked for "Extract ticked", by their path in the archive. Folders end in `/`.
    pub(super) ticked: std::collections::BTreeSet<String>,
    /// Last failure, such as a missing handler or an unreadable file.
    pub(super) error: Option<String>,
    /// The path being read, while a listing is in flight.
    pub(super) reading: Option<PathBuf>,
    /// Dropping the running task cancels it, so it lives here.
    task: Option<Task<()>>,
    /// Identifies the newest read. A result from an older read is dropped.
    generation: u64,
}

impl Shell {
    /// Creates the path field once. Enter opens the path typed in it.
    pub fn ensure_archive_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.archive.input.is_some() {
            return;
        }
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Archive path, then Enter (ZIP, 7z, RAR, TAR, GZ, XZ, ZST)")
        });
        let sub = cx.subscribe_in(
            &input,
            window,
            |shell: &mut Shell, input, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    let text = input.read(cx).value().to_string();
                    shell.open_archive(path_from_field(&text), cx);
                }
            },
        );
        self.archive.input = Some(input);
        self.archive._input_sub = Some(sub);
    }

    /// Opens the path currently typed in the field (the Open button).
    pub(super) fn open_archive_from_field(&mut self, cx: &mut Context<Self>) {
        let text = self
            .archive
            .input
            .as_ref()
            .map(|input| input.read(cx).value().to_string())
            .unwrap_or_default();
        self.open_archive(path_from_field(&text), cx);
    }

    /// Reads the archive's listing in the background. A newer request replaces an older one.
    pub(super) fn open_archive(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if path.as_os_str().is_empty() {
            self.archive.error = Some("Type the path to an archive first.".to_owned());
            cx.notify();
            return;
        }
        self.archive.generation += 1;
        let generation = self.archive.generation;
        self.archive.reading = Some(path.clone());
        self.archive.error = None;
        let job_path = path;
        let job = cx
            .background_executor()
            .spawn(async move { read_archive(&job_path) });
        self.archive.task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |shell, cx| {
                if shell.archive.generation != generation {
                    return;
                }
                shell.archive.reading = None;
                shell.archive.dir = String::new();
                shell.archive.ticked.clear();
                match result {
                    Ok(loaded) => {
                        shell.archive.loaded = Some(loaded);
                        shell.archive.error = None;
                    }
                    Err(message) => {
                        shell.archive.loaded = None;
                        shell.archive.error = Some(message);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Ticks or unticks one entry for extraction.
    pub(super) fn tick_archive_entry(&mut self, path: String, on: bool, cx: &mut Context<Self>) {
        if on {
            self.archive.ticked.insert(path);
        } else {
            self.archive.ticked.remove(&path);
        }
        cx.notify();
    }

    /// Shows another folder of the open archive. Only folder paths from the tree reach here.
    pub(super) fn archive_go_to(&mut self, dir: String, cx: &mut Context<Self>) {
        self.archive.dir = dir;
        cx.notify();
    }
}

/// Trims spaces and the quotes Explorer adds when a path is copied as text.
fn path_from_field(text: &str) -> PathBuf {
    PathBuf::from(text.trim().trim_matches('"').trim())
}

/// Lists the archive and builds its tree. Runs on the background executor.
fn read_archive(path: &Path) -> Result<Loaded, String> {
    if !path.is_file() {
        return Err(format!("No such file: {}", path.display()));
    }
    let listing = ArchiveManager::new()
        .list(path)
        .map_err(|error| error.to_string())?;
    Ok(Loaded {
        path: path.to_path_buf(),
        format: listing.format.label(),
        total_original: listing.total_original,
        total_compressed: listing.total_compressed,
        tree: ArchiveTree::from_listing(&listing),
    })
}

#[cfg(test)]
mod tests {
    use super::path_from_field;
    use std::path::PathBuf;

    #[test]
    fn field_text_is_trimmed_and_unquoted() {
        assert_eq!(
            path_from_field(r#"  "C:\Downloads\backup.zip"  "#),
            PathBuf::from(r"C:\Downloads\backup.zip")
        );
        assert_eq!(path_from_field("   "), PathBuf::from(""));
    }
}
