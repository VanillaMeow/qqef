//! A layout document and the printer that fits it to a line width.
//!
//! A group is printed on one line when it fits. Otherwise its own lines break
//! and the groups inside it are tried again, so the outermost level always
//! breaks first.

use std::rc::Rc;

use unicode_width::UnicodeWidthStr;

#[derive(Clone)]
pub struct Doc {
    kind: Rc<Kind>,
    /// Contains a newline that cannot be removed, so enclosing groups must break.
    pub hard: bool,
    /// Ends in a line comment, so anything after it must go on a new line.
    pub open: bool,
}

enum Kind {
    Empty,
    Text(String),
    /// Source text that may span lines and is never re-indented.
    Raw(String),
    /// Whole source lines, printed from column zero.
    Verbatim(String),
    Concat(Vec<Doc>),
    Group {
        doc: Doc,
        broken: bool,
    },
    Indent(Doc),
    Line(LineKind),
    /// Printed just before the next newline.
    Suffix(String),
    /// The first candidate that fits. The last one is the fallback.
    Best(Vec<Doc>),
    /// ` value` on this line, else moved to its own indented line, else
    /// on this line with its own breaks.
    Fluid(Doc),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LineKind {
    Soft,
    Space,
    Hard,
    /// A newline unless already at the start of a line.
    Fresh,
}

impl Doc {
    fn new(kind: Kind, hard: bool, open: bool) -> Self {
        Self {
            kind: Rc::new(kind),
            hard,
            open,
        }
    }

    pub fn is_empty(&self) -> bool {
        matches!(*self.kind, Kind::Empty)
    }
}

pub fn empty() -> Doc {
    Doc::new(Kind::Empty, false, false)
}

pub fn text(text: impl Into<String>) -> Doc {
    Doc::new(Kind::Text(text.into()), false, false)
}

pub fn raw(text: impl Into<String>) -> Doc {
    Doc::new(Kind::Raw(text.into()), false, false)
}

/// Raw text that anything after it should go below.
pub fn raw_end(text: impl Into<String>) -> Doc {
    Doc::new(Kind::Raw(text.into()), false, true)
}

pub fn verbatim(text: impl Into<String>) -> Doc {
    Doc::new(Kind::Verbatim(text.into()), true, false)
}

pub fn concat(docs: impl IntoIterator<Item = Doc>) -> Doc {
    let docs: Vec<_> = docs.into_iter().filter(|doc| !doc.is_empty()).collect();
    if docs.is_empty() {
        return empty();
    }
    let mut hard = false;
    let mut open = false;
    for doc in &docs {
        hard |= doc.hard || open;
        open = doc.open;
    }
    Doc::new(Kind::Concat(docs), hard, open)
}

pub fn group(doc: Doc) -> Doc {
    let (hard, open) = (doc.hard, doc.open);
    Doc::new(Kind::Group { doc, broken: hard }, hard, open)
}

/// A group that always breaks.
pub fn broken(doc: Doc) -> Doc {
    let open = doc.open;
    Doc::new(Kind::Group { doc, broken: true }, true, open)
}

pub fn indent(doc: Doc) -> Doc {
    let (hard, open) = (doc.hard, doc.open);
    Doc::new(Kind::Indent(doc), hard, open)
}

/// A space, or a newline when the group breaks.
pub fn line() -> Doc {
    Doc::new(Kind::Line(LineKind::Space), false, false)
}

/// Nothing, or a newline when the group breaks.
pub fn softline() -> Doc {
    Doc::new(Kind::Line(LineKind::Soft), false, false)
}

pub fn hardline() -> Doc {
    Doc::new(Kind::Line(LineKind::Hard), true, false)
}

pub fn blankline() -> Doc {
    concat([hardline(), hardline()])
}

pub fn freshline() -> Doc {
    Doc::new(Kind::Line(LineKind::Fresh), true, false)
}

pub fn line_suffix(text: impl Into<String>) -> Doc {
    Doc::new(Kind::Suffix(text.into()), false, true)
}

pub fn best(candidates: Vec<Doc>) -> Doc {
    let (hard, open) = (candidates[0].hard, candidates[0].open);
    Doc::new(Kind::Best(candidates), hard, open)
}

pub fn fluid(value: Doc) -> Doc {
    let (hard, open) = (value.hard, value.open);
    Doc::new(Kind::Fluid(value), hard, open)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Flat,
    Break,
}

struct Printer<'d> {
    width: usize,
    indent_width: usize,
    out: String,
    column: usize,
    /// Indent owed to the current line, written with its first text.
    pending_indent: Option<usize>,
    suffixes: Vec<&'d str>,
    commands: Vec<(usize, Mode, &'d Doc)>,
}

pub fn print(doc: &Doc, width: usize, indent_width: usize) -> String {
    let mut printer = Printer {
        width,
        indent_width,
        out: String::new(),
        column: 0,
        pending_indent: Some(0),
        suffixes: Vec::new(),
        commands: vec![(0, Mode::Break, doc)],
    };
    printer.run();
    printer.out
}

impl<'d> Printer<'d> {
    fn run(&mut self) {
        // Set after a newline inside flat content: later groups there were
        // never measured, so they have to be.
        let mut remeasure = false;
        while let Some((indent, mode, doc)) = self.commands.pop() {
            match &*doc.kind {
                Kind::Empty => {}
                Kind::Text(text) => self.write(text),
                Kind::Raw(text) => {
                    self.write(text);
                    if let Some(at) = text.rfind('\n') {
                        self.column = text[at + 1..].width();
                        remeasure = true;
                    }
                }
                Kind::Verbatim(text) => {
                    if self.pending_indent.is_none() {
                        self.newline(indent);
                    }
                    self.pending_indent = None;
                    self.out.push_str(text);
                    remeasure = true;
                }
                Kind::Suffix(text) => self.suffixes.push(text),
                Kind::Concat(docs) => {
                    self.commands
                        .extend(docs.iter().rev().map(|doc| (indent, mode, doc)));
                }
                Kind::Indent(doc) => {
                    self.commands.push((indent + self.indent_width, mode, doc));
                }
                Kind::Line(kind) => match (kind, mode) {
                    (LineKind::Soft, Mode::Flat) => {}
                    (LineKind::Space, Mode::Flat) => self.write(" "),
                    (LineKind::Fresh, _) if self.pending_indent.is_some() => {}
                    _ => {
                        self.newline(indent);
                        remeasure = true;
                    }
                },
                Kind::Group { doc, broken } => {
                    let mode = if *broken {
                        Mode::Break
                    } else if mode == Mode::Flat && !remeasure {
                        Mode::Flat
                    } else {
                        remeasure = false;
                        if self.fits(doc, self.column) {
                            Mode::Flat
                        } else {
                            Mode::Break
                        }
                    };
                    self.commands.push((indent, mode, doc));
                }
                Kind::Best(candidates) => {
                    if mode == Mode::Flat && !remeasure {
                        self.commands.push((indent, Mode::Flat, &candidates[0]));
                        continue;
                    }
                    remeasure = false;
                    let (fallback, rest) = candidates.split_last().expect("best is never empty");
                    let command = rest
                        .iter()
                        .find(|candidate| self.fits(candidate, self.column))
                        .map_or((indent, Mode::Break, fallback), |candidate| {
                            (indent, Mode::Flat, candidate)
                        });
                    self.commands.push(command);
                }
                Kind::Fluid(value) => {
                    let moved = indent + self.indent_width;
                    if (mode == Mode::Flat && !remeasure) || self.fits(value, self.column + 1) {
                        self.write(" ");
                        self.commands.push((indent, Mode::Flat, value));
                    } else if !value.hard && self.fits(value, moved) {
                        self.newline(moved);
                        self.commands.push((moved, Mode::Flat, value));
                    } else {
                        self.write(" ");
                        self.commands.push((indent, Mode::Break, value));
                    }
                    remeasure = false;
                }
            }
        }
        self.flush_suffixes(0);
    }

    fn write(&mut self, text: &str) {
        if let Some(indent) = self.pending_indent {
            if text == " " {
                return;
            }
            self.pending_indent = None;
            self.out.extend(std::iter::repeat_n(' ', indent));
        }
        self.out.push_str(text);
        self.column += text.width();
    }

    /// Writes the comments that end this line. `next_indent` is for the next one.
    fn flush_suffixes(&mut self, next_indent: usize) {
        for (i, suffix) in std::mem::take(&mut self.suffixes).into_iter().enumerate() {
            if i == 0 || suffix.is_empty() {
                self.write(suffix);
            } else {
                // A second comment on the line would become part of the first.
                self.out.push('\n');
                self.pending_indent = Some(next_indent);
                self.write(suffix.trim_start());
            }
        }
    }

    fn newline(&mut self, indent: usize) {
        if !self.suffixes.is_empty() {
            self.trim();
            self.flush_suffixes(indent);
        }
        self.trim();
        self.out.push('\n');
        self.column = indent;
        self.pending_indent = Some(indent);
    }

    fn trim(&mut self) {
        self.out.truncate(self.out.trim_end_matches(' ').len());
    }

    /// Whether `doc` printed flat at `column`, plus whatever follows it on the
    /// same line, stays within the width.
    fn fits(&self, doc: &Doc, column: usize) -> bool {
        let Some(mut remaining) = self.width.checked_sub(column) else {
            return false;
        };
        let mut rest = self.commands.iter().rev();
        let mut stack = vec![(Mode::Flat, doc)];
        loop {
            let (mode, doc) = match stack.pop() {
                Some(command) => command,
                None => match rest.next() {
                    Some((_, mode, doc)) => (*mode, *doc),
                    None => return true,
                },
            };
            let used = match &*doc.kind {
                Kind::Empty | Kind::Suffix(_) => 0,
                Kind::Text(text) => text.width(),
                Kind::Raw(text) => match text.split_once('\n') {
                    Some((first, _)) => return first.width() <= remaining,
                    None => text.width(),
                },
                Kind::Verbatim(_) => return true,
                Kind::Concat(docs) => {
                    stack.extend(docs.iter().rev().map(|doc| (mode, doc)));
                    0
                }
                Kind::Indent(doc) => {
                    stack.push((mode, doc));
                    0
                }
                Kind::Line(kind) => match (kind, mode) {
                    (LineKind::Soft, Mode::Flat) => 0,
                    (LineKind::Space, Mode::Flat) => 1,
                    _ => return true,
                },
                Kind::Group { doc, broken } => {
                    stack.push((if *broken { Mode::Break } else { mode }, doc));
                    0
                }
                Kind::Best(candidates) => {
                    let pick = match mode {
                        Mode::Flat => candidates.first(),
                        Mode::Break => candidates.last(),
                    };
                    stack.push((mode, pick.expect("best is never empty")));
                    0
                }
                Kind::Fluid(value) => {
                    stack.push((mode, value));
                    1
                }
            };
            match remaining.checked_sub(used) {
                Some(left) => remaining = left,
                None => return false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[Doc]) -> Doc {
        let mut inner = vec![softline()];
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                inner.extend([text(","), line()]);
            }
            inner.push(item.clone());
        }
        group(concat([
            text("("),
            indent(concat(inner)),
            softline(),
            text(")"),
        ]))
    }

    #[test]
    fn groups_break_outermost_first() {
        let inner = args(&[text("aa"), text("bb")]);
        let doc = args(&[text("first"), inner]);
        assert_eq!(print(&doc, 80, 4), "(first, (aa, bb))");
        assert_eq!(print(&doc, 14, 4), "(\n    first,\n    (aa, bb)\n)");
        assert_eq!(
            print(&doc, 10, 4),
            "(\n    first,\n    (\n        aa,\n        bb\n    )\n)"
        );
    }

    #[test]
    fn line_comments_break_only_when_something_follows() {
        let commented = concat([text("a"), line_suffix(" // why")]);
        let doc = group(concat([commented.clone(), line(), text("b")]));
        assert_eq!(print(&doc, 80, 4), "a // why\nb");
        assert!(!group(commented).hard);
    }

    #[test]
    fn newlines_leave_no_trailing_spaces() {
        let doc = concat([text("a"), text(" "), hardline(), hardline(), text("b")]);
        assert_eq!(print(&doc, 80, 4), "a\n\nb");
    }

    #[test]
    fn fluid_values_move_only_when_that_helps() {
        let doc = |value: &str| concat([text("name:"), fluid(text(value))]);
        assert_eq!(print(&doc("abc"), 10, 4), "name: abc");
        assert_eq!(print(&doc("abcdef"), 10, 4), "name:\n    abcdef");
        assert_eq!(print(&doc("abcdefgh"), 10, 4), "name: abcdefgh");
    }
}
