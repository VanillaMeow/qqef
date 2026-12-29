//! JavaScript statements.

use tree_sitter::Node;

use super::{Formatter, plain_entries};
use crate::doc::{Doc, concat, empty, hardline, indent, line, softline, text};
use crate::syntax::children;

impl<'s> Formatter<'s> {
    pub(super) fn statement(&self, node: Node<'s>) -> Doc {
        let parts = children(node);
        match node.kind() {
            "statement_block" => {
                let (open, close) = (parts[0], parts[parts.len() - 1]);
                let nodes = self.without_empty(&parts[1..parts.len() - 1]);
                self.statements(open, nodes, close)
            }
            "expression_statement" => concat([self.continued(parts[0]), self.semicolon(node)]),
            "lexical_declaration" | "variable_declaration" => {
                concat([self.declaration(&parts), self.semicolon(node)])
            }
            "return_statement" | "throw_statement" => {
                let mut docs = vec![self.token(parts[0])];
                if let Some(&value) = parts.get(1).filter(|part| part.kind() != ";") {
                    docs.extend([text(" "), self.continued(value)]);
                }
                docs.push(self.semicolon(node));
                concat(docs)
            }
            "break_statement" | "continue_statement" | "debugger_statement" => {
                let words = parts.iter().filter(|part| part.kind() != ";");
                concat([self.spaced(words.copied()), self.semicolon(node)])
            }
            "if_statement" => self.if_statement(&parts),
            "while_statement" | "with_statement" => concat([
                self.token(parts[0]),
                text(" "),
                self.expr(parts[1]),
                self.body(parts[2]),
            ]),
            "do_statement" => concat([
                self.token(parts[0]),
                self.body(parts[1]),
                self.after_body(parts[1]),
                self.token(parts[2]),
                text(" "),
                self.expr(parts[3]),
                self.semicolon(node),
            ]),
            "for_statement" => self.for_statement(&parts),
            "for_in_statement" => self.for_in_statement(&parts),
            "switch_statement" => concat([
                self.token(parts[0]),
                text(" "),
                self.expr(parts[1]),
                text(" "),
                self.switch_body(parts[2]),
            ]),
            "try_statement" => {
                let mut docs = vec![self.token(parts[0]), text(" "), self.statement(parts[1])];
                let mut before = parts[1];
                for &clause in &parts[2..] {
                    docs.push(self.after_body(before));
                    docs.push(self.try_clause(clause));
                    before = clause;
                }
                concat(docs)
            }
            "labeled_statement" => concat([
                self.token(parts[0]),
                self.token(parts[1]),
                text(" "),
                self.statement(parts[2]),
            ]),
            "function_declaration" | "generator_function_declaration" => self.function(node),
            // Empty statements, and anything QML files never contain.
            _ => self.token(node),
        }
    }

    fn spaced(&self, nodes: impl Iterator<Item = Node<'s>>) -> Doc {
        let mut docs = Vec::new();
        for node in nodes {
            if !docs.is_empty() {
                docs.push(text(" "));
            }
            docs.push(self.token(node));
        }
        concat(docs)
    }

    /// `let a = 1, b`, without the semicolon.
    fn declaration(&self, parts: &[Node<'s>]) -> Doc {
        let declarators: Vec<_> = parts[1..]
            .iter()
            .copied()
            .filter(|part| part.kind() != ";")
            .collect();
        let items = self.comma_items(&declarators, |declarator| {
            let parts = children(declarator);
            match parts.iter().position(|part| part.kind() == "=") {
                Some(at) => concat([
                    concat(parts[..at].iter().map(|&part| self.pattern(part))),
                    text(" "),
                    self.token(parts[at]),
                    self.assigned(parts[at + 1]),
                ]),
                None => concat(parts.iter().map(|&part| self.pattern(part))),
            }
        });
        let mut docs = Vec::new();
        for item in items {
            docs.push(if docs.is_empty() { text(" ") } else { line() });
            docs.push(item);
        }
        let single = docs.len() == 2;
        let list = concat(docs);
        let declaration = |list| concat([self.token(parts[0]), list]);
        if single {
            declaration(list)
        } else {
            crate::doc::group(declaration(indent(list)))
        }
    }

    /// The body of a loop or branch, with the space or newline before it.
    fn body(&self, node: Node<'s>) -> Doc {
        match node.kind() {
            "statement_block" => concat([text(" "), self.statement(node)]),
            "empty_statement" => self.token(node),
            _ => self.indented_line(self.statement(node)),
        }
    }

    /// What goes between a body and the keyword after it.
    fn after_body(&self, body: Node<'s>) -> Doc {
        let last = self.source.last_token(body);
        let commented = last
            .trailing
            .iter()
            .any(|comment| self.source.comment_text(comment).starts_with("//"));
        let block = matches!(
            body.kind(),
            "statement_block" | "catch_clause" | "finally_clause"
        );
        if block && !commented {
            text(" ")
        } else {
            hardline()
        }
    }

    fn if_statement(&self, parts: &[Node<'s>]) -> Doc {
        let mut docs = vec![
            self.token(parts[0]),
            text(" "),
            self.expr(parts[1]),
            self.body(parts[2]),
        ];
        if let Some(&clause) = parts.get(3) {
            let inner = children(clause);
            docs.push(self.after_body(parts[2]));
            docs.push(self.token(inner[0]));
            docs.push(if inner[1].kind() == "if_statement" {
                concat([text(" "), self.statement(inner[1])])
            } else {
                self.body(inner[1])
            });
        }
        concat(docs)
    }

    fn for_statement(&self, parts: &[Node<'s>]) -> Doc {
        let close = parts
            .iter()
            .rposition(|part| part.kind() == ")")
            .expect("a for statement has a closing parenthesis");
        // Each clause ends in a semicolon of its own or the one after it.
        let mut clauses: Vec<Doc> = Vec::new();
        let mut current = Vec::new();
        for &part in &parts[2..close] {
            let inner = children(part);
            match part.kind() {
                ";" | "empty_statement" => {
                    current.push(self.token(part));
                    clauses.push(concat(std::mem::take(&mut current)));
                }
                "lexical_declaration" | "variable_declaration" | "expression_statement" => {
                    current.push(if part.kind() == "expression_statement" {
                        self.expr(inner[0])
                    } else {
                        self.declaration(&inner)
                    });
                    if let Some(&semicolon) = inner.last().filter(|n| n.kind() == ";") {
                        current.push(self.token(semicolon));
                        clauses.push(concat(std::mem::take(&mut current)));
                    }
                }
                _ => current.push(self.expr(part)),
            }
        }
        if !current.is_empty() {
            clauses.push(concat(current));
        }
        let header = if parts[2..close]
            .iter()
            .all(|part| part.kind() == "empty_statement" || part.kind() == ";")
        {
            concat([
                self.token(parts[1]),
                concat(clauses),
                self.bare_token(parts[close]),
            ])
        } else {
            self.bracket(parts[1], clauses, parts[close], softline(), false)
        };
        concat([
            self.token(parts[0]),
            text(" "),
            header,
            self.body(parts[close + 1]),
        ])
    }

    fn for_in_statement(&self, parts: &[Node<'s>]) -> Doc {
        let open = parts
            .iter()
            .position(|part| part.kind() == "(")
            .expect("a for statement has an opening parenthesis");
        let close = parts.len() - 2;
        let mut docs = vec![
            self.spaced(parts[..open].iter().copied()),
            text(" "),
            self.token(parts[open]),
        ];
        for (i, &part) in parts[open + 1..close].iter().enumerate() {
            if i > 0 {
                docs.push(text(" "));
            }
            docs.push(self.expr(part));
        }
        docs.push(self.token(parts[close]));
        docs.push(self.body(parts[close + 1]));
        concat(docs)
    }

    fn switch_body(&self, node: Node<'s>) -> Doc {
        let parts = children(node);
        let (open, close) = (parts[0], parts[parts.len() - 1]);
        let cases = plain_entries(parts[1..parts.len() - 1].to_vec());
        // Cases line up with their switch, as in Qt's own style.
        let comments = self.closing_comments(close);
        let body = self.list(&cases, comments, close.start_byte(), |case| {
            self.switch_case(case)
        });
        if body.is_empty() {
            return concat([self.token(open), self.bare_token(close)]);
        }
        concat([
            self.token(open),
            hardline(),
            body,
            hardline(),
            self.bare_token(close),
        ])
    }

    fn switch_case(&self, node: Node<'s>) -> Doc {
        let parts = children(node);
        let colon = parts
            .iter()
            .position(|part| part.kind() == ":")
            .expect("a switch case has a colon");
        let mut docs = vec![self.token(parts[0])];
        for &value in &parts[1..colon] {
            docs.extend([text(" "), self.expr(value)]);
        }
        docs.push(self.token(parts[colon]));
        let body = self.without_empty(&parts[colon + 1..]);
        docs.push(match body[..] {
            [] => empty(),
            [block] if block.kind() == "statement_block" => {
                concat([text(" "), self.statement(block)])
            }
            _ => {
                let list = self.list(&plain_entries(body), &[], node.end_byte(), |statement| {
                    self.statement(statement)
                });
                indent(concat([hardline(), list]))
            }
        });
        concat(docs)
    }

    fn try_clause(&self, node: Node<'s>) -> Doc {
        let parts = children(node);
        let block = parts[parts.len() - 1];
        let mut docs = vec![self.token(parts[0]), text(" ")];
        if parts.len() > 2 {
            docs.extend(
                parts[1..parts.len() - 1]
                    .iter()
                    .map(|&part| self.pattern(part)),
            );
            docs.push(text(" "));
        }
        docs.push(self.statement(block));
        concat(docs)
    }

    /// Any function with a block body: declarations and expressions.
    pub(super) fn function(&self, node: Node<'s>) -> Doc {
        let mut docs = Vec::new();
        let mut named = false;
        for part in children(node) {
            match part.kind() {
                "async" => docs.extend([self.token(part), text(" ")]),
                "identifier" => {
                    named = true;
                    docs.extend([text(" "), self.token(part)]);
                }
                "formal_parameters" => {
                    if !named {
                        docs.push(text(" "));
                    }
                    docs.push(self.parameters(part));
                }
                "statement_block" => docs.extend([text(" "), self.statement(part)]),
                _ => docs.push(self.pattern(part)),
            }
        }
        concat(docs)
    }

    pub(super) fn parameters(&self, node: Node<'s>) -> Doc {
        let parts = children(node);
        let (open, close) = (parts[0], parts[parts.len() - 1]);
        let items = self.comma_items(&parts[1..parts.len() - 1], |parameter| {
            let parts = children(parameter);
            match parts.iter().position(|part| part.kind() == "=") {
                Some(at) => concat([
                    concat(parts[..at].iter().map(|&part| self.pattern(part))),
                    text(" "),
                    self.token(parts[at]),
                    text(" "),
                    self.expr(parts[at + 1]),
                ]),
                None if parts.is_empty() => self.token(parameter),
                None => concat(parts.iter().map(|&part| self.pattern(part))),
            }
        });
        let trailing_comma = parts[parts.len() - 2].kind() == ",";
        self.bracket(open, items, close, softline(), trailing_comma)
    }

    /// A name being declared, or the type after it.
    fn pattern(&self, node: Node<'s>) -> Doc {
        if node.kind() == "type_annotation" {
            let parts = children(node);
            let mut docs = vec![self.token(parts[0]), text(" ")];
            docs.extend(parts[1..].iter().map(|&part| self.token(part)));
            concat(docs)
        } else {
            self.token(node)
        }
    }

    /// Leaves out stray semicolons between statements.
    fn without_empty(&self, nodes: &[Node<'s>]) -> Vec<Node<'s>> {
        let stray = |node: &Node<'s>| {
            let token = self.source.first_token(*node);
            node.kind() == "empty_statement"
                && token.leading.is_empty()
                && token.trailing.is_empty()
        };
        nodes.iter().copied().filter(|node| !stray(node)).collect()
    }
}
