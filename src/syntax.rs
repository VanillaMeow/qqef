//! Parsing, and the table that ties every comment to a neighbouring token.

use std::fmt;
use std::ops::Range;

use tree_sitter::{Node, Parser, Tree};

/// Nodes that are always copied as one piece.
const ATOMS: &[&str] = &[
    "string",
    "template_string",
    "regex",
    "number",
    "nested_identifier",
    "nested_type_identifier",
    "ui_version_specifier",
    "hash_bang_line",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    pub line: usize,
    pub column: usize,
}

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: syntax error", self.line, self.column)
    }
}

#[derive(Debug, Clone)]
pub struct Comment {
    pub start: usize,
    pub end: usize,
    /// Nothing else is on its lines.
    pub own_line: bool,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub start: usize,
    pub end: usize,
    pub leading: Vec<Comment>,
    pub trailing: Vec<Comment>,
}

pub struct Source {
    pub text: String,
    pub tokens: Vec<Token>,
    /// Comments after the last token that are not on its line.
    pub eof_comments: Vec<Comment>,
    tree: Tree,
}

impl Source {
    /// Parses `text`, which must use `\n` line endings.
    pub fn parse(text: &str) -> Result<Self, SyntaxError> {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_qmljs::LANGUAGE.into())
            .expect("the bundled QML grammar matches the tree-sitter version");
        let tree = parser
            .parse(text, None)
            .expect("parsing without a timeout always returns a tree");
        if tree.root_node().has_error() {
            let point = first_error(tree.root_node()).start_position();
            return Err(SyntaxError {
                line: point.row + 1,
                column: point.column + 1,
            });
        }

        let mut source = Self {
            text: text.to_owned(),
            tokens: Vec::new(),
            eof_comments: Vec::new(),
            tree,
        };
        source.collect()?;
        Ok(source)
    }

    pub fn root(&self) -> Node<'_> {
        self.tree.root_node()
    }

    pub fn slice(&self, node: Node<'_>) -> &str {
        &self.text[node.byte_range()]
    }

    pub fn comment_text(&self, comment: &Comment) -> &str {
        self.text[comment.start..comment.end].trim_end()
    }

    pub fn first_token(&self, node: Node<'_>) -> &Token {
        &self.tokens[self.tokens.partition_point(|t| t.start < node.start_byte())]
    }

    pub fn last_token(&self, node: Node<'_>) -> &Token {
        &self.tokens[self.index_after(node) - 1]
    }

    /// Text of the token after `node`, or an empty string at the end.
    pub fn text_after(&self, node: Node<'_>) -> &str {
        self.tokens
            .get(self.index_after(node))
            .map_or("", |token| &self.text[token.start..token.end])
    }

    /// Index of the first token after `node`, whose range may end in a comment.
    fn index_after(&self, node: Node<'_>) -> usize {
        self.tokens.partition_point(|t| t.end <= node.end_byte())
    }

    pub fn newlines_between(&self, start: usize, end: usize) -> usize {
        self.text[start..end].matches('\n').count()
    }

    /// Whether a blank line separates the token, comments included, from what precedes it.
    pub fn blank_before(&self, token: &Token) -> bool {
        let start = token.leading.first().map_or(token.start, |c| c.start);
        self.blank_before_offset(start)
    }

    pub fn blank_before_offset(&self, offset: usize) -> bool {
        let before = &self.text[..offset];
        let content = before.trim_end().len();
        self.newlines_between(content, offset) >= 2
    }

    fn collect(&mut self) -> Result<(), SyntaxError> {
        let mut spans = Vec::new();
        let mut comments = Vec::new();
        let mut stack = vec![self.tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "comment" {
                comments.push(node.byte_range());
            } else if node.child_count() == 0 || ATOMS.contains(&node.kind()) {
                if !node.byte_range().is_empty() {
                    spans.push(node.byte_range());
                }
            } else {
                let mut cursor = node.walk();
                let children: Vec<_> = node.children(&mut cursor).collect();
                stack.extend(children.into_iter().rev());
            }
        }
        self.recover_comments(&spans, &mut comments)?;
        comments.sort_by_key(|range| range.start);

        self.tokens = spans
            .into_iter()
            .map(|range| Token {
                start: range.start,
                end: range.end,
                leading: Vec::new(),
                trailing: Vec::new(),
            })
            .collect();

        let mut next = 0;
        for (i, range) in comments.iter().enumerate() {
            while next < self.tokens.len() && self.tokens[next].start < range.start {
                next += 1;
            }
            let line_start = self.text[..range.start].rfind('\n').map_or(0, |at| at + 1);
            let starts_line = self.text[line_start..range.start].trim().is_empty();
            let following = comments
                .get(i + 1)
                .map_or(usize::MAX, |range| range.start)
                .min(self.tokens.get(next).map_or(self.text.len(), |t| t.start));
            let ends_line = next == self.tokens.len()
                || self.text[range.end..following].contains('\n')
                || self.text[range.clone()].starts_with("//");
            let trails = next > 0 && {
                let previous = &self.tokens[next - 1];
                let same_line = !self.text[previous.end..range.start].contains('\n');
                let opener = matches!(self.token_text(previous), "(" | "[" | "{");
                let before_closer = self.tokens.get(next).is_some_and(|token| {
                    matches!(self.token_text(token), ")" | "]" | "}" | "," | ";")
                });
                same_line && (ends_line || (before_closer && !opener))
            };
            let comment = Comment {
                start: range.start,
                end: range.end,
                own_line: starts_line && ends_line,
            };
            if trails {
                self.tokens[next - 1].trailing.push(comment);
            } else if let Some(token) = self.tokens.get_mut(next) {
                token.leading.push(comment);
            } else {
                self.eof_comments.push(comment);
            }
        }
        Ok(())
    }

    /// Finds comments that the grammar skips without a node, as it does before
    /// the `?` of a ternary. Any other text missing from the tree is an error.
    fn recover_comments(
        &self,
        tokens: &[Range<usize>],
        comments: &mut Vec<Range<usize>>,
    ) -> Result<(), SyntaxError> {
        let mut known: Vec<_> = tokens.iter().chain(comments.iter()).cloned().collect();
        known.push(self.text.len()..self.text.len());
        known.sort_by_key(|range| range.start);
        let mut at = 0;
        for range in known {
            while at < range.start {
                let gap = &self.text[at..range.start];
                let skipped = gap.len() - gap.trim_start().len();
                at += skipped;
                let rest = &gap[skipped..];
                if rest.is_empty() {
                    break;
                }
                let length = if rest.starts_with("//") {
                    Some(rest.find('\n').unwrap_or(rest.len()))
                } else if rest.starts_with("/*") {
                    rest.find("*/").map(|end| end + 2)
                } else {
                    None
                };
                let Some(length) = length else {
                    let before = &self.text[..at];
                    let line_start = before.rfind('\n').map_or(0, |at| at + 1);
                    return Err(SyntaxError {
                        line: before.matches('\n').count() + 1,
                        column: at - line_start + 1,
                    });
                };
                comments.push(at..at + length);
                at += length;
            }
            at = at.max(range.end);
        }
        Ok(())
    }

    /// Every comment, except those inside template strings.
    pub fn comments(&self) -> impl Iterator<Item = &Comment> {
        self.tokens
            .iter()
            .flat_map(|token| token.leading.iter().chain(&token.trailing))
            .chain(&self.eof_comments)
    }

    fn token_text(&self, token: &Token) -> &str {
        &self.text[token.start..token.end]
    }
}

pub fn is_atom(node: Node<'_>) -> bool {
    node.child_count() == 0 || ATOMS.contains(&node.kind())
}

/// All children except comments and zero-width nodes.
pub fn children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .filter(|child| child.kind() != "comment" && !child.byte_range().is_empty())
        .collect()
}

fn first_error(root: Node<'_>) -> Node<'_> {
    let mut node = root;
    loop {
        if node.is_error() || node.is_missing() {
            return node;
        }
        let mut cursor = node.walk();
        let Some(child) = node.children(&mut cursor).find(Node::has_error) else {
            return node;
        };
        node = child;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comments(source: &Source, list: &[Comment]) -> Vec<String> {
        list.iter()
            .map(|c| source.comment_text(c).to_owned())
            .collect()
    }

    #[test]
    fn comments_attach_to_neighbouring_tokens() {
        let source = Source::parse("Item { // open\n    // above\n    x: 1 // same\n}\n// end\n")
            .expect("Valid QML");
        let find = |text: &str| {
            source
                .tokens
                .iter()
                .find(|t| source.token_text(t) == text)
                .expect("A matching token")
        };
        assert_eq!(comments(&source, &find("{").trailing), ["// open"]);
        assert_eq!(comments(&source, &find("x").leading), ["// above"]);
        assert_eq!(comments(&source, &find("1").trailing), ["// same"]);
        assert_eq!(comments(&source, &source.eof_comments), ["// end"]);
    }

    #[test]
    fn comments_missing_from_the_tree_are_recovered() {
        let text = "Item { a: b\n /* one */ // two\n /* three */ ? 1 : 2 }";
        let source = Source::parse(text).expect("Valid QML");
        let mut found: Vec<_> = source.comments().map(|c| source.comment_text(c)).collect();
        found.sort_unstable();
        assert_eq!(found, ["/* one */", "/* three */", "// two"]);
    }

    #[test]
    fn syntax_errors_have_a_position() {
        let error = Source::parse("Item {\n    x: )\n}\n")
            .err()
            .expect("A syntax error");
        assert_eq!(error.line, 2);
    }
}
