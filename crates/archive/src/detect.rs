//! Host detection: finds archive programs on PATH and in well-known install
//! locations, then verifies each one by running its version command.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::handler::{HandlerFamily, HandlerKind, HandlerSpec};
use crate::runner::{self, RunOptions};

/// Directories and explicit paths used for detection. Injectable so tests can
/// point at a temp directory of fake executables.
#[derive(Debug, Clone, Default)]
pub struct SearchPaths {
    pub dirs: Vec<PathBuf>,
    pub extra: Vec<PathBuf>,
}

impl SearchPaths {
    pub fn from_env() -> Self {
        // Relative PATH entries (`.`, `bin`) resolve against whatever folder the app runs in,
        // which could hold a planted `7z.exe`. Only absolute entries are searched.
        let dirs = std::env::var_os("PATH")
            .map(|value| {
                std::env::split_paths(&value)
                    .filter(|dir| dir.is_absolute())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            dirs,
            extra: known_extra_paths(),
        }
    }

    pub fn new(dirs: Vec<PathBuf>) -> Self {
        Self {
            dirs,
            extra: Vec::new(),
        }
    }
}

struct Candidate {
    family: HandlerFamily,
    kind: HandlerKind,
    names: &'static [&'static str],
    known_paths: Vec<PathBuf>,
}

fn program_files_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if cfg!(windows) {
        for key in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(root) = std::env::var_os(key) {
                roots.push(PathBuf::from(root));
            }
        }
    }
    roots
}

fn known_extra_paths() -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = Vec::new();
    for root in program_files_roots() {
        paths.push(root.join("7-Zip").join("7z.exe"));
        paths.push(root.join("NanaZip").join("NanaZipC.exe"));
        paths.push(root.join("NanaZip").join("NanaZip.Universal.Console.exe"));
        paths.push(root.join("WinRAR").join("UnRAR.exe"));
        paths.push(root.join("WinRAR").join("WinRAR.exe"));
    }
    if cfg!(windows) {
        paths.push(PathBuf::from(r"C:\Windows\System32\tar.exe"));
    }
    paths
}

fn candidates() -> Vec<Candidate> {
    let roots = program_files_roots();
    let mut result = Vec::new();

    let mut sevenzip_paths = Vec::new();
    for root in &roots {
        sevenzip_paths.push(root.join("7-Zip").join("7z.exe"));
        sevenzip_paths.push(root.join("NanaZip").join("NanaZipC.exe"));
        sevenzip_paths.push(root.join("NanaZip").join("NanaZip.Universal.Console.exe"));
    }
    result.push(Candidate {
        family: HandlerFamily::SevenZip,
        kind: HandlerKind::Console,
        names: &["7z", "7za", "7zz", "7zr"],
        known_paths: sevenzip_paths,
    });

    let mut tar_paths = Vec::new();
    if cfg!(windows) {
        tar_paths.push(PathBuf::from(r"C:\Windows\System32\tar.exe"));
    }
    result.push(Candidate {
        family: HandlerFamily::Tar,
        kind: HandlerKind::Console,
        names: &["tar"],
        known_paths: tar_paths,
    });

    result.push(Candidate {
        family: HandlerFamily::Unzip,
        kind: HandlerKind::Console,
        names: &["unzip"],
        known_paths: Vec::new(),
    });
    result.push(Candidate {
        family: HandlerFamily::Zip,
        kind: HandlerKind::Console,
        names: &["zip"],
        known_paths: Vec::new(),
    });
    result.push(Candidate {
        family: HandlerFamily::Gzip,
        kind: HandlerKind::Console,
        names: &["gzip"],
        known_paths: Vec::new(),
    });
    result.push(Candidate {
        family: HandlerFamily::Bzip2,
        kind: HandlerKind::Console,
        names: &["bzip2"],
        known_paths: Vec::new(),
    });
    result.push(Candidate {
        family: HandlerFamily::Xz,
        kind: HandlerKind::Console,
        names: &["xz"],
        known_paths: Vec::new(),
    });
    result.push(Candidate {
        family: HandlerFamily::Zstd,
        kind: HandlerKind::Console,
        names: &["zstd"],
        known_paths: Vec::new(),
    });

    result.push(Candidate {
        family: HandlerFamily::UnRar,
        kind: HandlerKind::Console,
        names: &["unrar"],
        known_paths: roots
            .iter()
            .map(|root| root.join("WinRAR").join("UnRAR.exe"))
            .collect(),
    });
    result.push(Candidate {
        family: HandlerFamily::SevenZip,
        kind: HandlerKind::GuiOnly,
        names: &["NanaZip"],
        known_paths: roots
            .iter()
            .map(|root| root.join("NanaZip").join("NanaZip.exe"))
            .collect(),
    });
    result.push(Candidate {
        family: HandlerFamily::UnRar,
        kind: HandlerKind::GuiOnly,
        names: &["WinRAR"],
        known_paths: roots
            .iter()
            .map(|root| root.join("WinRAR").join("WinRAR.exe"))
            .collect(),
    });

    result
}

fn program_names(base: &str) -> Vec<String> {
    #[cfg(windows)]
    {
        vec![
            base.to_owned(),
            format!("{base}.exe"),
            format!("{base}.cmd"),
            format!("{base}.bat"),
        ]
    }
    #[cfg(not(windows))]
    {
        vec![base.to_owned()]
    }
}

fn is_program_file(path: &Path) -> bool {
    path.is_file()
}

fn locate(candidate: &Candidate, paths: &SearchPaths) -> Option<PathBuf> {
    for path in &candidate.known_paths {
        if is_program_file(path) {
            return Some(path.clone());
        }
    }
    for dir in &paths.dirs {
        for base in candidate.names {
            for name in program_names(base) {
                let path = dir.join(name);
                if is_program_file(&path) {
                    return Some(path);
                }
            }
        }
    }
    for path in &paths.extra {
        if is_program_file(path) {
            return Some(path.clone());
        }
    }
    None
}

fn verify_argv(family: HandlerFamily) -> &'static [&'static str] {
    match family {
        HandlerFamily::SevenZip => &["i"],
        HandlerFamily::Tar => &["--version"],
        HandlerFamily::Unzip => &["-v"],
        HandlerFamily::Zip => &["-v"],
        HandlerFamily::Gzip => &["--version"],
        HandlerFamily::Bzip2 => &["--version"],
        HandlerFamily::Xz => &["--version"],
        HandlerFamily::Zstd => &["--version"],
        HandlerFamily::UnRar => &["-?"],
    }
}

fn banner_from(outcome: &runner::ProcessOutcome) -> Option<String> {
    for text in [&outcome.stdout, &outcome.stderr] {
        for line in text.lines() {
            let line = line.trim();
            if !line.is_empty() {
                return Some(line.to_owned());
            }
        }
    }
    None
}

fn verify(family: HandlerFamily, program: &Path) -> Option<Option<String>> {
    let args: Vec<String> = verify_argv(family)
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    match runner::run(
        program,
        &args,
        Duration::from_secs(10),
        RunOptions::default(),
    ) {
        Ok(outcome) => {
            if outcome.cancelled || outcome.timed_out {
                return None;
            }
            let ok = if family == HandlerFamily::UnRar {
                banner_from(&outcome).is_some()
            } else {
                outcome.status == Some(0)
            };
            if ok {
                Some(banner_from(&outcome))
            } else {
                None
            }
        }
        Err(_) => None,
    }
}

fn display_name(family: HandlerFamily, program: &Path, banner: Option<&str>) -> String {
    let file = program
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let banner = banner.unwrap_or("");
    match family {
        HandlerFamily::SevenZip => {
            if banner.contains("NanaZip") {
                format!("NanaZip console ({file})")
            } else if banner.contains("7-Zip") {
                format!("7-Zip ({file})")
            } else {
                format!("7-Zip compatible ({file})")
            }
        }
        HandlerFamily::Tar => {
            if banner.contains("bsdtar") {
                format!("tar.exe bsdtar ({file})")
            } else {
                format!("GNU tar ({file})")
            }
        }
        _ => format!("{} ({file})", family.label()),
    }
}

/// Find and verify every handler on this host. Returns the usable handlers
/// and a note for each program that was found but did not answer.
pub(crate) fn detect_handlers(paths: &SearchPaths) -> (Vec<HandlerSpec>, Vec<String>) {
    let mut handlers: Vec<HandlerSpec> = Vec::new();
    let mut rejected: Vec<String> = Vec::new();

    for candidate in candidates() {
        if handlers
            .iter()
            .any(|handler| handler.family == candidate.family && handler.usable())
        {
            continue;
        }
        let Some(program) = locate(&candidate, paths) else {
            continue;
        };
        if candidate.kind == HandlerKind::GuiOnly {
            let name = display_name(candidate.family, &program, None);
            handlers.push(HandlerSpec {
                family: candidate.family,
                kind: HandlerKind::GuiOnly,
                program,
                name,
                banner: None,
            });
            continue;
        }
        match verify(candidate.family, &program) {
            Some(banner) => {
                let name = display_name(candidate.family, &program, banner.as_deref());
                handlers.push(HandlerSpec {
                    family: candidate.family,
                    kind: HandlerKind::Console,
                    program,
                    name,
                    banner,
                });
            }
            None => rejected.push(format!(
                "{} at {} did not answer its version command",
                candidate.family.label(),
                program.display()
            )),
        }
    }
    (handlers, rejected)
}
