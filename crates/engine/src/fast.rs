//! Fast scan: the NTFS file table is read by one elevated copy of this program, started once per
//! app run. Scans send it requests through a folder for this run; the helper answers in the same
//! folder. Windows shows its consent prompt once, when the helper starts.
//!
//! The helper accepts only drive volumes (`//./X:`), and only creates new files, with names it
//! picks itself, inside a folder it holds open (see `timberstat_diskprobe::helper_folder`).

use std::{
    io::{BufRead, BufReader, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use timberstat_diskprobe::elevate::{Elevated, LaunchError};
use timberstat_diskprobe::helper_folder::HelperFolder;
use timberstat_filesystem::FileTree;
use timberstat_ntfs::{SummaryProgress, VolumeSummary};

/// USN journal checkpoint (journal id, next USN) carried in a Fast scan answer.
pub type Checkpoint = Option<(u64, i64)>;

/// Minimum gap between progress-file writes while reading records.
const PROGRESS_EVERY: Duration = Duration::from_millis(200);
/// How long the consent prompt may stay open before a request gives up.
const CONSENT_WAIT: Duration = Duration::from_secs(180);
/// The window refreshes its heartbeat this often. The helper exits when the heartbeat goes stale.
const HEARTBEAT_EVERY: Duration = Duration::from_secs(5);
/// Without a fresh heartbeat for this long, the helper assumes the window is gone and exits.
const HELPER_IDLE_LIMIT: Duration = Duration::from_secs(30);
/// How often the helper checks its folder for a request, and the window checks for an answer.
const POLL: Duration = Duration::from_millis(100);

/// Most bytes read from a request. A real one is a volume name and a number.
const MAX_REQUEST_BYTES: u64 = 1024;

/// Separates the summary from the folder tree inside the one result file.
const TREE_MARKER: &str = "--tree--\n";

/// The folder shared with the helper, unique to this app run.
static SESSION_DIR: OnceLock<PathBuf> = OnceLock::new();
/// Gives each scan its own result file names.
static NEXT_RESULT: AtomicU64 = AtomicU64::new(1);
/// The running helper, if one was started and has not exited.
static HELPER: Mutex<Option<Helper>> = Mutex::new(None);
/// The heartbeat thread starts once per app run.
static HEARTBEAT: OnceLock<()> = OnceLock::new();

struct Helper {
    process: Elevated,
}

/// Files shared between the window and the elevated helper for one scan.
#[derive(Debug, Clone)]
pub struct FastPaths {
    /// The scan's number. The helper names the files below from it.
    id: u64,
    /// The helper writes one file: the summary, a `--tree--` line, then the folder tree.
    /// On failure it writes a single `error=` line instead.
    pub output: PathBuf,
    /// The helper creates this as soon as it starts the scan.
    pub started: PathBuf,
    /// The helper rewrites this with its current stage, for the progress bar.
    pub progress: PathBuf,
}

impl FastPaths {
    pub fn for_this_run() -> Self {
        let id = NEXT_RESULT.fetch_add(1, Ordering::Relaxed);
        let base = session_dir().join(format!("result-{id}"));
        Self {
            id,
            output: base.with_extension("txt"),
            started: base.with_extension("started"),
            progress: base.with_extension("progress"),
        }
    }

    pub fn clear(&self) {
        let _ = std::fs::remove_file(&self.output);
        let _ = std::fs::remove_file(&self.started);
        let _ = std::fs::remove_file(&self.progress);
    }
}

/// This app run's shared folder: `%LOCALAPPDATA%\TimberStat\fast\<pid>-<time>`, or
/// `<exe folder>\data\fast\<pid>-<time>` in portable mode (see `timberstat_core::paths`).
fn session_dir() -> &'static Path {
    SESSION_DIR.get_or_init(|| {
        let fast = match timberstat_core::paths::portable_root() {
            Some(root) => root.join("fast"),
            None => std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join("TimberStat")
                .join("fast"),
        };
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|time| time.as_nanos())
            .unwrap_or(0);
        fast.join(format!("{}-{nanos}", std::process::id()))
    })
}

/// Converts a drive path such as `C:\` into the raw device name `//./C:`.
pub fn raw_volume_name(drive: &Path) -> Option<String> {
    let letter = drive.to_string_lossy().chars().next()?;
    letter
        .is_ascii_alphabetic()
        .then(|| format!("//./{}:", letter.to_ascii_uppercase()))
}

/// Reads a drive's file table through the elevated helper and returns the summary and the
/// folder tree. The first call starts the helper, which shows one consent prompt. Blocks until
/// the answer arrives, so call it off the UI thread.
pub fn run_elevated(
    volume: &str,
    paths: &FastPaths,
    baseline: Option<&Path>,
) -> Result<(VolumeSummary, FileTree, Checkpoint), String> {
    paths.clear();
    let started = Instant::now();
    tracing::info!(
        volume,
        output = %paths.output.display(),
        folder = %session_dir().display(),
        "fast scan: starting request"
    );
    let result = request_scan(volume, paths, baseline);
    match &result {
        Ok(_) => tracing::info!(
            volume,
            elapsed_ms = started.elapsed().as_millis() as u64,
            "fast scan: result read"
        ),
        Err(error) => tracing::error!(
            volume,
            %error,
            elapsed_ms = started.elapsed().as_millis() as u64,
            helper_exited = helper_exited(),
            "fast scan: request failed"
        ),
    }
    paths.clear();
    result
}

fn request_scan(
    volume: &str,
    paths: &FastPaths,
    baseline: Option<&Path>,
) -> Result<(VolumeSummary, FileTree, Checkpoint), String> {
    ensure_helper()?;
    let dir = session_dir();
    let temp = dir.join("request.tmp");
    let request = dir.join("request");
    let baseline_line = baseline
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    std::fs::write(&temp, format!("{volume}\n{}\n{baseline_line}\n", paths.id))
        .and_then(|()| std::fs::rename(&temp, &request))
        .map_err(|error| {
            tracing::error!(
                %error,
                request = %request.display(),
                "fast scan: could not write the request file"
            );
            format!("could not send the scan request: {error}")
        })?;
    tracing::debug!(request = %request.display(), "fast scan: request file in place");
    wait_for_output(paths)?;
    read_result(paths)
}

/// Starts the helper if it is not running. Only one helper runs per app run.
fn ensure_helper() -> Result<(), String> {
    let mut guard = HELPER
        .lock()
        .map_err(|_| "the helper state is unavailable".to_string())?;
    if let Some(helper) = guard.as_ref()
        && !helper.process.has_exited()
    {
        return Ok(());
    }
    let dir = session_dir();
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("could not create the helper folder: {error}"))?;
    let _ = std::fs::remove_file(dir.join("request"));
    let _ = std::fs::remove_file(dir.join("ready"));
    start_heartbeat(dir);

    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let arguments = format!("--fast-service \"{}\"", dir.display());
    let process =
        timberstat_diskprobe::elevate::launch(&exe, &arguments).map_err(|error| match error {
            LaunchError::Declined => "administrator permission was declined".to_string(),
            LaunchError::Failed(code) => {
                format!("could not start the elevated helper (Windows error {code})")
            }
        })?;
    let started = Instant::now();
    while !dir.join("ready").exists() {
        if process.has_exited() {
            return Err("the elevated helper exited before it was ready".to_string());
        }
        if started.elapsed() > CONSENT_WAIT {
            return Err("the elevated helper did not start in time".to_string());
        }
        std::thread::sleep(POLL);
    }
    *guard = Some(Helper { process });
    Ok(())
}

/// Keeps `alive` in the shared folder fresh while this app runs, so the helper stays up.
fn start_heartbeat(dir: &Path) {
    HEARTBEAT.get_or_init(|| {
        let dir = dir.to_path_buf();
        std::thread::spawn(move || {
            loop {
                let _ = std::fs::write(dir.join("alive"), "");
                std::thread::sleep(HEARTBEAT_EVERY);
            }
        });
    });
}

fn helper_exited() -> bool {
    HELPER
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().map(|helper| helper.process.has_exited()))
        .unwrap_or(true)
}

fn wait_for_output(paths: &FastPaths) -> Result<(), String> {
    let started = Instant::now();
    loop {
        if paths.output.exists() {
            tracing::debug!(
                output = %paths.output.display(),
                elapsed_ms = started.elapsed().as_millis() as u64,
                "fast scan: helper answer file appeared"
            );
            return Ok(());
        }
        if helper_exited() {
            tracing::error!(
                output = %paths.output.display(),
                started = paths.started.exists(),
                progress = paths.progress.exists(),
                "fast scan: helper exited before writing the answer"
            );
            return Err("the elevated helper stopped before it answered".to_string());
        }
        std::thread::sleep(POLL);
    }
}

fn read_result(paths: &FastPaths) -> Result<(VolumeSummary, FileTree, Checkpoint), String> {
    let file = std::fs::File::open(&paths.output).map_err(|error| {
        tracing::error!(
            %error,
            output = %paths.output.display(),
            "fast scan: could not open the helper answer"
        );
        format!("could not read the helper answer: {error}")
    })?;
    let bytes = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    tracing::debug!(output = %paths.output.display(), bytes, "fast scan: reading answer");
    let mut reader = BufReader::with_capacity(1 << 20, file);
    let mut head = String::new();
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).map_err(|error| {
            tracing::error!(%error, output = %paths.output.display(), "fast scan: read failed");
            format!("could not read the helper answer: {error}")
        })?;
        if read == 0 {
            let message = head
                .lines()
                .find_map(|line| line.strip_prefix("error="))
                .unwrap_or("the helper result was incomplete");
            tracing::error!(
                output = %paths.output.display(),
                bytes,
                %message,
                "fast scan: answer ended before the tree marker"
            );
            return Err(message.to_string());
        }
        if line == TREE_MARKER {
            break;
        }
        head.push_str(&line);
    }
    let summary = VolumeSummary::from_text(&head).ok_or_else(|| {
        tracing::error!(
            output = %paths.output.display(),
            "fast scan: summary block did not parse"
        );
        "the helper summary was incomplete".to_string()
    })?;
    let checkpoint = parse_checkpoint(&head);
    let tree = timberstat_ntfs::read_tree(reader).map_err(|error| {
        tracing::error!(%error, output = %paths.output.display(), "fast scan: tree did not parse");
        format!("could not read the folder tree: {error}")
    })?;
    tracing::debug!(
        volume = %summary.volume,
        files = summary.files,
        "fast scan: answer parsed"
    );
    Ok((summary, tree, checkpoint))
}

fn parse_checkpoint(head: &str) -> Checkpoint {
    let field = |key: &str| {
        head.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
    };
    Some((
        field("journal_id")?.parse().ok()?,
        field("journal_usn")?.parse().ok()?,
    ))
}

/// Entry point for the elevated helper: runs the requests in its folder until the window stops
/// refreshing the heartbeat. `args[0]` is the shared folder.
pub fn service_main(args: &[String]) -> i32 {
    let Some(folder) = args
        .first()
        .and_then(|dir| open_run_folder(Path::new(dir)).ok())
    else {
        return 2;
    };
    let _ = folder.create("ready");
    loop {
        std::thread::sleep(POLL);
        if let Some((volume, id, baseline)) = take_request(folder.path()) {
            let _ = answer_request(&folder, &volume, id, baseline.as_deref());
        }
        let idle = heartbeat_age(folder.path()).is_none_or(|age| age > HELPER_IDLE_LIMIT);
        if idle {
            break;
        }
    }
    clean_up(folder);
    0
}

/// Holds the folder in `dir`, if it is one this app makes: named `<pid>-<time>`, and with
/// nothing in it but run files. Any other folder is refused, so the elevated helper cannot be
/// pointed at a folder that belongs to something else.
fn open_run_folder(dir: &Path) -> std::io::Result<HelperFolder> {
    let refused = || std::io::Error::other("not a Fast scan folder");
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let named = dir
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.split_once('-'))
        .is_some_and(|(pid, time)| digits(pid) && digits(time));
    if !named {
        return Err(refused());
    }
    let folder = HelperFolder::open(dir)?;
    if folder.names()?.iter().all(|name| is_run_file(name)) {
        Ok(folder)
    } else {
        Err(refused())
    }
}

/// True for the names the window and the helper use in the shared folder.
fn is_run_file(name: &str) -> bool {
    matches!(name, "alive" | "ready" | "request" | "request.tmp") || name.starts_with("result-")
}

/// Removes the run files, then the folder if nothing else is in it.
fn clean_up(folder: HelperFolder) {
    for name in folder.names().unwrap_or_default() {
        if is_run_file(&name)
            && let Ok(path) = folder.child(&name)
        {
            let _ = std::fs::remove_file(path);
        }
    }
    let path = folder.path().to_path_buf();
    drop(folder);
    let _ = std::fs::remove_dir(path);
}

/// Reads and removes the request in the helper's folder, if there is one: the volume, then the
/// number of the scan, which names its result files.
fn take_request(dir: &Path) -> Option<(String, u64, Option<PathBuf>)> {
    let request = dir.join("request");
    let mut text = String::new();
    let read = std::fs::File::open(&request)
        .ok()?
        .take(MAX_REQUEST_BYTES)
        .read_to_string(&mut text);
    let _ = std::fs::remove_file(&request);
    read.ok()?;
    let mut lines = text.lines();
    let volume = lines.next()?.trim().to_string();
    let id = lines.next()?.trim().parse().ok()?;
    let baseline = lines
        .next()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from);
    Some((volume, id, baseline))
}

/// True for `//./X:` where X is a letter.
fn valid_volume(volume: &str) -> bool {
    let bytes = volume.as_bytes();
    bytes.len() == 6
        && volume.starts_with("//./")
        && bytes[4].is_ascii_alphabetic()
        && bytes[5] == b':'
}

fn heartbeat_age(dir: &Path) -> Option<Duration> {
    std::fs::metadata(dir.join("alive"))
        .ok()?
        .modified()
        .ok()?
        .elapsed()
        .ok()
}

/// Performs one scan for the helper. Writes `started` first, the progress file while reading,
/// then the tree and the summary. The summary is written last, under its final name, so the
/// window only reads a finished answer. The helper picks every file name from the scan's number.
fn answer_request(folder: &HelperFolder, volume: &str, id: u64, baseline: Option<&Path>) -> i32 {
    if !valid_volume(volume) {
        return save_answer(folder, id, |file| {
            file.write_all(b"error=the request was not valid\n")
        });
    }
    let started = Instant::now();
    let _ = folder.create(&format!("result-{id}.started"));
    // One open file for all progress lines, so nothing put at that name later is ever opened.
    let mut progress = folder.create(&format!("result-{id}.progress")).ok();
    let letter = volume_letter(volume);
    let ignore = timberstat_diskprobe::usn::file_reference(folder.path()).unwrap_or(0);

    if let Some(baseline) = baseline
        && let Some((summary, tree, checkpoint)) =
            try_incremental(volume, letter, baseline, ignore, started)
    {
        let checkpoint = Some((checkpoint.journal_id, checkpoint.next_usn));
        return save_answer(folder, id, |file| {
            save_result(file, &summary, &tree, checkpoint)
        });
    }
    let before = timberstat_diskprobe::usn::status(letter)
        .ok()
        .map(|status| (status.journal_id, status.next_usn));

    let mut last_write: Option<Instant> = None;
    // The helper writes its progress into the run folder. Those writes are not changes to the
    // scanned files, so that folder is left out of change detection.
    let mut journal = DriveJournal { letter, ignore };
    let result = timberstat_ntfs::summarize_volume_checked(volume, &mut journal, |stage| {
        // Record reads come thousands of times a second; write the file at most every
        // PROGRESS_EVERY. Stage changes (such as building the tree) are always written.
        let reading = matches!(stage, SummaryProgress::Reading { .. });
        if reading && last_write.is_some_and(|at| at.elapsed() < PROGRESS_EVERY) {
            return;
        }
        last_write = Some(Instant::now());
        if let Some(file) = &mut progress {
            let _ = rewrite(file, &stage_line(stage));
        }
    });
    match result {
        Ok((summary, tree, _check)) => save_answer(folder, id, |file| {
            save_result(file, &summary, &tree, before)
        }),
        Err(error) => save_answer(folder, id, |file| {
            writeln!(file, "error={}", error.to_string().replace('\n', " "))
        }),
    }
}

/// Tries a USN-incremental refresh of a saved baseline tree. Returns `None` when the
/// baseline or journal cannot be used, so the caller falls back to a full MFT read.
fn try_incremental(
    volume: &str,
    letter: char,
    baseline: &Path,
    ignore: u64,
    started: Instant,
) -> Option<(
    VolumeSummary,
    FileTree,
    timberstat_scan_history::JournalCheckpoint,
)> {
    use timberstat_filesystem::NodeId;
    use timberstat_scan_history::ScanMethod;

    let load = || timberstat_scan_history::load_tree_with_journal(baseline).ok();
    let (mut tree, provenance, checkpoint) = load()?;
    let checkpoint = checkpoint?;
    if provenance.method != ScanMethod::NtfsMft {
        return None;
    }
    let saved_letter = provenance
        .root
        .to_string_lossy()
        .chars()
        .next()
        .map(|c| c.to_ascii_uppercase())?;
    if saved_letter != letter.to_ascii_uppercase() {
        return None;
    }
    let root = std::path::PathBuf::from(format!("{}:\\", letter.to_ascii_uppercase()));
    let checkpoint =
        crate::incremental::apply_journal_changes(&mut tree, &root, letter, checkpoint, ignore)
            .ok()?;
    let totals = tree.node(NodeId::ROOT)?.totals();
    let summary = VolumeSummary {
        volume: volume.to_string(),
        files: totals.files,
        directories: totals.directories,
        logical: totals.logical,
        physical: if totals.physical_known {
            totals.physical
        } else {
            0
        },
        complete: totals.complete,
        orphans: 0,
        bad_records: 0,
        read_secs: 0.0,
        total_secs: started.elapsed().as_secs_f64(),
    };
    Some((summary, tree, checkpoint))
}

/// Writes one answer under a temporary name, then gives it its final name. When `write` fails,
/// the answer is that error. Returns 0, or 3 when no answer could be left.
fn save_answer(
    folder: &HelperFolder,
    id: u64,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> i32 {
    let temp = format!("result-{id}.writing");
    let saved = folder.create(&temp).and_then(|mut file| {
        write(&mut file).or_else(|error| {
            rewrite(
                &mut file,
                &format!("error=could not save the result: {error}\n"),
            )
        })?;
        drop(file);
        std::fs::rename(
            folder.child(&temp)?,
            folder.child(&format!("result-{id}.txt"))?,
        )
    });
    match saved {
        Ok(()) => 0,
        Err(_) => 3,
    }
}

/// Replaces everything in an open file with `text`.
fn rewrite(file: &mut std::fs::File, text: &str) -> std::io::Result<()> {
    file.set_len(0)?;
    file.rewind()?;
    file.write_all(text.as_bytes())
}

/// The drive letter of a raw volume path such as `\\.\C:`, or `?` if there is none.
fn volume_letter(volume: &str) -> char {
    volume.chars().rev().nth(1).unwrap_or('?')
}

/// A drive's USN change journal, read through `diskprobe`. Records inside the helper's own
/// run folder (`ignore`, by file reference) are not counted: the helper writes its progress
/// files there while it scans, and those are not changes to the scanned files.
struct DriveJournal {
    letter: char,
    ignore: u64,
}

impl timberstat_ntfs::ChangeJournal for DriveJournal {
    fn position(&mut self) -> std::io::Result<timberstat_ntfs::JournalPosition> {
        let (journal_id, next_usn) = timberstat_diskprobe::usn::position(self.letter)?;
        Ok(timberstat_ntfs::JournalPosition {
            journal_id,
            next_usn,
        })
    }

    fn count_changes(&mut self, from: timberstat_ntfs::JournalPosition) -> std::io::Result<u64> {
        timberstat_diskprobe::usn::changes_since(
            self.letter,
            from.journal_id,
            from.next_usn,
            self.ignore,
        )
    }
}

/// Writes the summary, the tree marker and the tree into one file, in that order.
fn save_result(
    file: &mut std::fs::File,
    summary: &VolumeSummary,
    tree: &FileTree,
    checkpoint: Checkpoint,
) -> std::io::Result<()> {
    let mut file = std::io::BufWriter::with_capacity(1 << 20, file);
    file.write_all(summary.to_text().as_bytes())?;
    if let Some((journal_id, next_usn)) = checkpoint {
        writeln!(file, "journal_id={journal_id}")?;
        writeln!(file, "journal_usn={next_usn}")?;
    }
    file.write_all(TREE_MARKER.as_bytes())?;
    timberstat_ntfs::write_tree(tree, &mut file)?;
    file.flush()
}

/// One line for the progress file: `done total`, or `build`.
fn stage_line(stage: SummaryProgress) -> String {
    match stage {
        SummaryProgress::Reading { done, total } => format!("{done} {total}\n"),
        SummaryProgress::Building => "build\n".to_string(),
    }
}

/// Reads the latest stage the helper wrote. `None` until the helper has written one.
pub fn read_stage(path: &Path) -> Option<SummaryProgress> {
    let text = std::fs::read_to_string(path).ok()?;
    let line = text.trim();
    if line == "build" {
        return Some(SummaryProgress::Building);
    }
    let mut parts = line.split_whitespace();
    let done = parts.next()?.parse().ok()?;
    let total = parts.next()?.parse().ok()?;
    Some(SummaryProgress::Reading { done, total })
}

#[cfg(test)]
#[path = "fast_tests.rs"]
mod tests;
