//! An opinionated QML formatter.

pub mod config;
pub mod doc;
pub mod files;
mod format;
pub mod syntax;
mod verify;

use std::fmt;

use serde::Deserialize;

use syntax::{Source, SyntaxError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Semicolons {
    /// Only where leaving one out would change the program.
    Essential,
    /// After every JavaScript statement.
    Always,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub line_length: usize,
    pub indent_width: usize,
    pub semicolons: Semicolons,
    pub group_members: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            line_length: 88,
            indent_width: 4,
            semicolons: Semicolons::Essential,
            group_members: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    Syntax(SyntaxError),
    /// The output would not have been the same program. Always a bug here.
    Changed(String),
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => error.fmt(f),
            Self::Changed(what) => write!(
                f,
                " not formatted, because the result would differ ({what}). This is a bug in qmlfmt"
            ),
        }
    }
}

impl std::error::Error for FormatError {}

/// Formats a QML document, keeping its line endings and byte order mark.
pub fn format_source(text: &str, options: &Options) -> Result<String, FormatError> {
    const BOM: char = '\u{feff}';
    let body = text.strip_prefix(BOM).unwrap_or(text);
    let crlf = body.find('\n').is_some_and(|at| body[..at].ends_with('\r'));

    let source = Source::parse(&body.replace("\r\n", "\n")).map_err(FormatError::Syntax)?;
    let mut out = format::format(&source, options);

    // Identical text is the same program, and checking takes almost half the time
    if out != source.text {
        let formatted = Source::parse(&out).map_err(|error| {
            FormatError::Changed(format!("syntax error at {}:{}", error.line, error.column))
        })?;
        verify::same_program(&source, &formatted).map_err(FormatError::Changed)?;
    }

    if crlf {
        out = out.replace('\n', "\r\n");
    }
    if body.len() != text.len() {
        out.insert(0, BOM);
    }
    Ok(out)
}
