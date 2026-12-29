//! Lowers a syntax tree to a layout document.
//!
//! Every token is emitted through [`Formatter::token`] or one of its relatives,
//! which also emit the comments attached to it. That is what keeps comments
//! from getting lost.

mod expr;
mod js;
pub mod qml;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use tree_sitter::Node;

use crate::Options;
use crate::doc::{
    self, Doc, blankline, concat, empty, freshline, hardline, indent, line_suffix, raw, softline,
    text, verbatim,
};
use crate::syntax::{Comment, Source, Token, children};

pub fn format(source: &Source, options: &Options) -> String {
    let formatter = Formatter {
        source,
        options,
        comments_from: Cell::new(0),
        expressions: RefCell::default(),
    };
    let doc = formatter.program(source.root());
    let mut out = doc::print(&doc, options.line_length, options.indent_width);
    out.truncate(out.trim_end().len());
    out.push('\n');
    out
}

struct Formatter<'s> {
    source: &'s Source,
    options: &'s Options,
    /// Leading comments before this offset were already emitted by a
    /// `fmt: off` region.
    comments_from: Cell<usize>,
    /// Finished expressions by node. Choosing a layout looks at the same
    /// expression several times, which would multiply with nesting.
    expressions: RefCell<HashMap<usize, (Doc, Doc)>>,
}

/// The part of a list that a separator is chosen for.
struct Entry<'s> {
    node: Node<'s>,
    /// Always put a blank line before this entry.
    spaced: bool,
    /// This entry also follows the previous one in the source.
    adjacent: bool,
}

impl<'s> Formatter<'s> {
    // Tokens and comments

    /// A node copied from the source, with its comments.
    fn token(&self, node: Node<'s>) -> Doc {
        concat([
            self.leading(self.source.first_token(node)),
            self.bare_token(node),
        ])
    }

    /// Like `token`, without the comments before it.
    fn bare_token(&self, node: Node<'s>) -> Doc {
        let last = self.source.last_token(node);
        let slice = &self.source.text[self.source.first_token(node).start..last.end];
        let body = if slice.contains('\n') {
            raw(slice)
        } else {
            text(slice)
        };
        concat([body, self.trailing(last)])
    }

    /// A token with the comments before it, and separately those after it.
    fn split_trailing(&self, node: Node<'s>) -> (Doc, Doc) {
        let token = self.source.first_token(node);
        let doc = concat([self.leading(token), text(self.source.slice(node))]);
        (doc, self.trailing(token))
    }

    /// The comments of a token that is itself left out.
    fn dropped(&self, node: Node<'s>) -> Doc {
        let token = self.source.first_token(node);
        concat([self.leading(token), self.trailing(token)])
    }

    fn leading(&self, token: &Token) -> Doc {
        self.comments_before(&token.leading, token.start)
    }

    fn comments_before(&self, comments: &[Comment], end: usize) -> Doc {
        let mut docs = Vec::new();
        for (i, comment) in comments.iter().enumerate() {
            if comment.start < self.comments_from.get() {
                continue;
            }
            if comment.own_line {
                docs.push(freshline());
            }
            docs.push(self.comment(comment, comment.own_line));
            let next = comments.get(i + 1).map_or(end, |next| next.start);
            docs.push(match self.source.newlines_between(comment.end, next) {
                0 => text(" "),
                1 => hardline(),
                _ => blankline(),
            });
        }
        concat(docs)
    }

    fn trailing(&self, token: &Token) -> Doc {
        concat(token.trailing.iter().map(|comment| {
            let body = self.source.comment_text(comment);
            if body.starts_with("//") {
                line_suffix(format!(" {body}"))
            } else if body.contains('\n') {
                doc::raw_end(format!(" {body}"))
            } else {
                text(format!(" {body}"))
            }
        }))
    }

    /// A comment of several lines keeps its shape relative to its first line.
    fn comment(&self, comment: &Comment, own_line: bool) -> Doc {
        let body = self.source.comment_text(comment);
        if !body.contains('\n') {
            return text(body);
        }
        if !own_line {
            return raw(body);
        }
        let line = &self.source.text[self.line_start(comment.start)..];
        let margin = line.chars().take_while(|c| c.is_whitespace()).count();
        let mut docs = Vec::new();
        for (i, line) in body.lines().enumerate() {
            if i > 0 {
                docs.push(hardline());
            }
            let extra = line
                .char_indices()
                .take(if i == 0 { 0 } else { margin })
                .take_while(|(_, c)| c.is_whitespace())
                .map(|(at, c)| at + c.len_utf8())
                .last()
                .unwrap_or(0);
            docs.push(text(line[extra..].trim_end()));
        }
        concat(docs)
    }

    fn line_start(&self, offset: usize) -> usize {
        self.source.text[..offset]
            .rfind('\n')
            .map_or(0, |at| at + 1)
    }

    // Brackets

    /// Comments on their own line before a closing bracket.
    fn closing_comments(&self, close: Node<'s>) -> &'s [Comment] {
        &self.source.first_token(close).leading
    }

    /// `(items)` on one line, or one item per line.
    fn bracket(
        &self,
        open: Node<'s>,
        items: Vec<Doc>,
        close: Node<'s>,
        edge: Doc,
        force: bool,
    ) -> Doc {
        let comments = self.closing_comments(close);
        let mut inner = Vec::new();
        for item in items {
            inner.push(if inner.is_empty() {
                edge.clone()
            } else {
                doc::line()
            });
            inner.push(item);
        }
        if inner.is_empty() && comments.is_empty() {
            return concat([self.token(open), self.bare_token(close)]);
        }
        if !comments.is_empty() {
            inner.push(if inner.is_empty() {
                softline()
            } else {
                doc::line()
            });
            inner.push(self.closing_comments_doc(comments));
        }
        let body = concat([
            self.token(open),
            indent(concat(inner)),
            edge,
            self.bare_token(close),
        ]);
        if force {
            doc::broken(body)
        } else {
            doc::group(body)
        }
    }

    /// Comments with nothing after them in their list, each on its own line.
    fn closing_comments_doc(&self, comments: &[Comment]) -> Doc {
        let mut docs = Vec::new();
        for (i, comment) in comments.iter().enumerate() {
            if i > 0 {
                let blank = self.source.blank_before_offset(comment.start);
                docs.push(if blank { blankline() } else { hardline() });
            }
            docs.push(self.comment(comment, true));
        }
        if comments
            .last()
            .is_some_and(|last| self.source.comment_text(last).starts_with("//"))
        {
            docs.push(line_suffix(""));
        }
        concat(docs)
    }

    /// Joins each item with the comma that follows it.
    fn comma_items(&self, nodes: &[Node<'s>], mut format: impl FnMut(Node<'s>) -> Doc) -> Vec<Doc> {
        let mut items: Vec<Doc> = Vec::new();
        for &node in nodes {
            if node.kind() == "," {
                let comma = self.token(node);
                match items.last_mut() {
                    Some(item) => *item = concat([item.clone(), comma]),
                    None => items.push(comma),
                }
            } else {
                items.push(format(node));
            }
        }
        items
    }

    // Lists of members and statements

    /// `{`, one entry per line, `}`.
    fn block(
        &self,
        open: Node<'s>,
        entries: &[Entry<'s>],
        close: Node<'s>,
        format: impl Fn(Node<'s>) -> Doc,
    ) -> Doc {
        let comments = self.closing_comments(close);
        let body = self.list(entries, comments, close.start_byte(), format);
        if body.is_empty() {
            return concat([self.token(open), self.bare_token(close)]);
        }
        concat([
            self.token(open),
            indent(concat([hardline(), body])),
            hardline(),
            self.bare_token(close),
        ])
    }

    /// Entries on lines of their own, then the comments between the last entry
    /// and `end`. Handles `fmt: off` regions.
    fn list(
        &self,
        entries: &[Entry<'s>],
        last_comments: &[Comment],
        end: usize,
        format: impl Fn(Node<'s>) -> Doc,
    ) -> Doc {
        let outer = self.comments_from.get();
        let mut docs = Vec::new();
        let mut push = |blank: bool, doc: Doc| {
            if !docs.is_empty() {
                docs.push(if blank { blankline() } else { hardline() });
            }
            docs.push(doc);
        };

        for entry in entries {
            let token = self.source.first_token(entry.node);
            if token.start < self.comments_from.get() {
                continue;
            }
            let comments = &token.leading;
            while let Some(off) = self.fmt_off(comments) {
                self.region(entries, comments, off, last_comments, end, &mut push);
            }
            if token.start < self.comments_from.get() {
                continue;
            }
            let start = comments
                .iter()
                .map(|comment| comment.start)
                .find(|&start| start >= self.comments_from.get())
                .unwrap_or(token.start);
            let blank = entry.adjacent && self.source.blank_before_offset(start);
            push(entry.spaced || blank, format(entry.node));
        }

        while let Some(off) = self.fmt_off(last_comments) {
            self.region(entries, last_comments, off, last_comments, end, &mut push);
        }
        let rest: Vec<_> = last_comments
            .iter()
            .filter(|comment| comment.start >= self.comments_from.get())
            .cloned()
            .collect();
        if let Some(first) = rest.first() {
            push(
                self.source.blank_before_offset(first.start),
                self.closing_comments_doc(&rest),
            );
        }
        self.comments_from.set(outer);
        concat(docs)
    }

    fn is_marker(&self, comment: &Comment, marker: &str) -> bool {
        comment.own_line
            && comment.start >= self.comments_from.get()
            && self
                .source
                .comment_text(comment)
                .strip_prefix("//")
                .is_some_and(|body| body.trim() == marker)
    }

    fn fmt_off(&self, comments: &[Comment]) -> Option<usize> {
        comments
            .iter()
            .position(|comment| self.is_marker(comment, "fmt: off"))
    }

    fn has_fmt_off(&self, nodes: &[Node<'s>], close: Node<'s>) -> bool {
        nodes.iter().chain([&close]).any(|&node| {
            self.fmt_off(&self.source.first_token(node).leading)
                .is_some()
        })
    }

    /// Emits the comments before `comments[off]`, then the source from there to
    /// the matching `fmt: on` or the end of the list.
    fn region(
        &self,
        entries: &[Entry<'s>],
        comments: &[Comment],
        off: usize,
        last_comments: &[Comment],
        end: usize,
        push: &mut impl FnMut(bool, Doc),
    ) {
        let from = self.comments_from.get();
        let before: Vec<_> = comments[..off]
            .iter()
            .filter(|comment| comment.start >= from)
            .cloned()
            .collect();
        if let Some(first) = before.first() {
            push(
                self.source.blank_before_offset(first.start),
                self.closing_comments_doc(&before),
            );
        }

        let start = comments[off].start;
        let stop = entries
            .iter()
            .flat_map(|entry| &self.source.first_token(entry.node).leading)
            .chain(last_comments)
            .find(|comment| comment.start > start && self.is_marker(comment, "fmt: on"))
            .map_or(end, |comment| comment.start);
        let slice = self.source.text[self.line_start(start)..stop].trim_end();
        push(self.source.blank_before_offset(start), verbatim(slice));
        self.comments_from.set(stop);
    }

    // Semicolons

    /// The semicolon after a statement: kept, added, or left out.
    fn semicolon(&self, statement: Node<'s>) -> Doc {
        let existing = children(statement).into_iter().rfind(|n| n.kind() == ";");
        let keep = match self.options.semicolons {
            crate::Semicolons::Always => true,
            crate::Semicolons::Essential => {
                // `{ a: 1; }` is a block, `{ a: 1 }` is an object.
                let labeled = statement
                    .parent()
                    .is_some_and(|parent| parent.kind() == "labeled_statement");
                existing.is_some()
                    && (labeled || continues_statement(self.source.text_after(statement)))
            }
        };
        match existing {
            Some(node) if keep => self.token(node),
            Some(node) => self.dropped(node),
            None if keep => text(";"),
            None => empty(),
        }
    }
}

/// Whether a line starting with `next` would be read as part of the statement
/// before it.
fn continues_statement(next: &str) -> bool {
    next.starts_with(['(', '[', '`', '/', '*', '+', '-'])
        && !next.starts_with("++")
        && !next.starts_with("--")
}

/// Entries in source order with no forced blank lines.
fn plain_entries(nodes: Vec<Node<'_>>) -> Vec<Entry<'_>> {
    nodes
        .into_iter()
        .map(|node| Entry {
            node,
            spaced: false,
            adjacent: true,
        })
        .collect()
}
