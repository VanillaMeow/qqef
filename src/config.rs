//! `[tool.qmlfmt]` in `pyproject.toml`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde::Deserialize;

use crate::{Options, Semicolons};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Settings {
    line_length: Option<usize>,
    indent_width: Option<usize>,
    semicolons: Option<Semicolons>,
    group_members: Option<bool>,
    #[serde(default)]
    exclude: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Config {
    pub options: Options,
    /// The folder that `exclude` patterns are relative to.
    root: PathBuf,
    exclude: GlobSet,
}

impl Config {
    /// Settings from the nearest `pyproject.toml` with a `[tool.qmlfmt]` table,
    /// searching `directory` and its parents.
    pub fn find(directory: &Path) -> Result<Self> {
        for folder in directory.ancestors() {
            let path = folder.join("pyproject.toml");
            if !path.is_file() {
                continue;
            }
            let read = || -> Result<Option<Self>> {
                let text = std::fs::read_to_string(&path)?;
                let mut document: toml::Table = toml::from_str(&text)?;
                let table = document
                    .get_mut("tool")
                    .and_then(|tool| tool.as_table_mut()?.remove("qmlfmt"));
                table
                    .map(|table| Self::new(folder, table.try_into()?))
                    .transpose()
            };
            if let Some(config) = read().with_context(|| path.display().to_string())? {
                return Ok(config);
            }
        }
        Ok(Self::default())
    }

    fn new(root: &Path, settings: Settings) -> Result<Self> {
        let mut exclude = GlobSetBuilder::new();
        for pattern in &settings.exclude {
            let pattern = pattern.trim_start_matches("./").trim_end_matches('/');
            // A bare name matches at any depth, a path only from the root.
            let pattern = if pattern.contains('/') {
                pattern.to_owned()
            } else {
                format!("**/{pattern}")
            };
            exclude.add(GlobBuilder::new(&pattern).literal_separator(true).build()?);
        }
        let defaults = Options::default();
        Ok(Self {
            options: Options {
                line_length: settings.line_length.unwrap_or(defaults.line_length),
                indent_width: settings.indent_width.unwrap_or(defaults.indent_width),
                semicolons: settings.semicolons.unwrap_or(defaults.semicolons),
                group_members: settings.group_members.unwrap_or(defaults.group_members),
            },
            root: root.to_owned(),
            exclude: exclude.build()?,
        })
    }

    /// Whether `exclude` covers this path or a folder it is in.
    pub fn excludes(&self, path: &Path) -> bool {
        path.strip_prefix(&self.root).is_ok_and(|relative| {
            relative
                .ancestors()
                .any(|part| part != Path::new("") && self.exclude.is_match(part))
        })
    }
}
