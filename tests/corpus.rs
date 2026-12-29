//! Formats every QML file that ships with the installed Qt.
//!
//! `QMLFMT_CORPUS` adds more directories, separated by colons.

use std::path::{Path, PathBuf};

use qmlfmt::{Options, Semicolons, format_source};
use rayon::prelude::*;

fn corpus() -> Vec<PathBuf> {
    let extra = std::env::var("QMLFMT_CORPUS").unwrap_or_default();
    std::iter::once("/usr/lib/qt6/qml")
        .chain(extra.split(':'))
        .filter(|root| Path::new(root).is_dir())
        .flat_map(ignore::Walk::new)
        .filter_map(Result::ok)
        .map(ignore::DirEntry::into_path)
        .filter(|path| path.extension().is_some_and(|extension| extension == "qml"))
        .collect()
}

fn check(options: &Options) {
    let failures: Vec<String> = corpus()
        .par_iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(path).ok()?;
            let name = path.display();
            let once = match format_source(&text, options) {
                Ok(once) => once,
                Err(error) => return Some(format!("{name}: {error}")),
            };
            let twice = match format_source(&once, options) {
                Ok(twice) => twice,
                Err(error) => return Some(format!("{name}: second run: {error}")),
            };
            let differs = || once.lines().zip(twice.lines()).find(|(a, b)| a != b);
            (once != twice).then(|| format!("{name}: not stable: {:?}", differs()))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        failures[..failures.len().min(25)].join("\n")
    );
}

#[test]
fn default_options() {
    check(&Options::default());
}

#[test]
fn narrow_lines() {
    check(&Options {
        line_length: 40,
        ..Options::default()
    });
}

#[test]
fn ungrouped_with_all_semicolons() {
    check(&Options {
        semicolons: Semicolons::Always,
        group_members: false,
        ..Options::default()
    });
}
