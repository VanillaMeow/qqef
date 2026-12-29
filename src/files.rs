//! Turns command line paths into a list of files.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use globset::GlobBuilder;
use ignore::WalkBuilder;

/// Files to format, as absolute paths.
#[derive(Debug, Default)]
pub struct Files {
    /// Named on the command line, so ignores do not apply.
    pub named: BTreeSet<PathBuf>,
    /// Found in a folder or by a glob.
    pub found: BTreeSet<PathBuf>,
}

pub fn collect(arguments: &[PathBuf], directory: &Path) -> Result<Files> {
    let mut files = Files::default();
    for argument in arguments {
        let path = normalize(&directory.join(argument));
        let shown = argument.display();
        if path.is_dir() {
            walk(&path, |_| true, &mut files.found);
        } else if path.is_file() {
            files.named.insert(path);
        } else if argument.to_string_lossy().contains(['*', '?', '[', '{']) {
            let matcher = GlobBuilder::new(&path.to_string_lossy())
                .literal_separator(true)
                .build()
                .with_context(|| format!("invalid glob `{shown}`"))?
                .compile_matcher();
            let mut matched = BTreeSet::new();
            walk(
                &fixed_part(&path),
                |file| matcher.is_match(file),
                &mut matched,
            );
            if matched.is_empty() {
                bail!("no QML files match `{shown}`");
            }
            files.found.extend(matched);
        } else {
            bail!("`{shown}` does not exist");
        }
    }
    files.found.retain(|file| !files.named.contains(file));
    Ok(files)
}

/// The folders of a glob before its first special character.
fn fixed_part(glob: &Path) -> PathBuf {
    glob.components()
        .take_while(|part| {
            !part
                .as_os_str()
                .to_string_lossy()
                .contains(['*', '?', '[', '{'])
        })
        .collect()
}

/// Removes `.` and `..` without touching the disk, since globs may not exist on it.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

fn walk(folder: &Path, accept: impl Fn(&Path) -> bool, files: &mut BTreeSet<PathBuf>) {
    if !folder.is_dir() {
        return;
    }
    for entry in WalkBuilder::new(folder).require_git(false).build() {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                eprintln!("warning: {error}");
                continue;
            }
        };
        let is_file = entry.file_type().is_some_and(|kind| kind.is_file());
        let is_qml = entry.path().extension().is_some_and(|ext| ext == "qml");
        if is_file && is_qml && accept(entry.path()) {
            files.insert(entry.into_path());
        }
    }
}
