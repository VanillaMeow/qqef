//! Expressions, and how they wrap.

use tree_sitter::Node;

use super::Formatter;
use crate::doc::{Doc, best, broken, concat, fluid, group, indent, line, softline, text};
use crate::syntax::{children, is_atom};

const FUNCTIONS: &[&str] = &[
    "function_expression",
    "generator_function",
    "arrow_function",
];

impl<'s> Formatter<'s> {
    pub(super) fn expr(&self, node: Node<'s>) -> Doc {
        let (comments, doc) = self.expr_parts(node);
        concat([comments, doc])
    }

    /// The comments before an expression, and the expression. They stay outside
    /// its groups, so that a comment does not make it break.
    fn expr_parts(&self, node: Node<'s>) -> (Doc, Doc) {
        let token = self.source.first_token(node);
        if is_atom(node) {
            return (self.leading(token), self.bare_token(node));
        }
        if let Some(parts) = self.expressions.borrow().get(&node.id()) {
            return parts.clone();
        }
        let parts = self.hoisted(node, || self.compound(node));
        self.expressions
            .borrow_mut()
            .insert(node.id(), parts.clone());
        parts
    }

    /// The comments before `node`, and what `format` makes of it without them.
    fn hoisted(&self, node: Node<'s>, format: impl FnOnce() -> Doc) -> (Doc, Doc) {
        let token = self.source.first_token(node);
        let comments = self.leading(token);
        let outer = self.comments_from.replace(token.start);
        let doc = format();
        self.comments_from.set(outer);
        (comments, doc)
    }

    fn compound(&self, node: Node<'s>) -> Doc {
        let parts = children(node);
        match node.kind() {
            "binary_expression" => self.binary(node),
            "ternary_expression" => self.ternary(node),
            "parenthesized_expression" => self.parenthesized(&parts),
            "call_expression" | "member_expression" | "subscript_expression" => self.chain(node),
            "new_expression" => {
                let mut docs = vec![self.token(parts[0]), text(" "), self.expr(parts[1])];
                docs.extend(parts[2..].iter().map(|&part| self.expr(part)));
                concat(docs)
            }
            "unary_expression" => {
                let operator = self.source.slice(parts[0]);
                let operand = self.source.slice(parts[1]);
                let space = operator.starts_with(char::is_alphabetic)
                    || (matches!(operator, "+" | "-") && operand.starts_with(operator));
                concat([
                    self.token(parts[0]),
                    text(if space { " " } else { "" }),
                    self.continued(parts[1]),
                ])
            }
            "await_expression" | "yield_expression" => {
                let mut docs = Vec::new();
                for part in parts {
                    if !docs.is_empty() && part.kind() != "*" {
                        docs.push(text(" "));
                    }
                    docs.push(self.continued(part));
                }
                concat(docs)
            }
            "update_expression" | "spread_element" => {
                concat(parts.into_iter().map(|part| self.expr(part)))
            }
            "assignment_expression" | "augmented_assignment_expression" => concat([
                self.expr(parts[0]),
                text(" "),
                self.token(parts[1]),
                self.assigned(parts[2]),
            ]),
            "as_expression" => concat([
                self.continued(parts[0]),
                text(" "),
                self.token(parts[1]),
                text(" "),
                self.token(parts[2]),
            ]),
            "arrow_function" => self.arrow(&parts),
            "function_expression" | "generator_function" => self.function(node),
            "object" => self.object(node, false),
            "array" => self.array(node, false),
            "arguments" => self.arguments(node),
            "sequence_expression" => {
                let items = self.comma_items(&parts, |part| self.continued(part));
                let mut docs = Vec::new();
                for item in items {
                    if !docs.is_empty() {
                        docs.push(line());
                    }
                    docs.push(item);
                }
                group(concat(docs))
            }
            _ => self.token(node),
        }
    }

    /// An expression whose continuation lines need an indent of their own,
    /// such as the value of a `return` or one argument of several.
    pub(super) fn continued(&self, node: Node<'s>) -> Doc {
        let (comments, doc) = self.expr_parts(node);
        let flush = matches!(node.kind(), "binary_expression" | "sequence_expression")
            || is_ternary_chain(node);
        concat([comments, if flush { indent(doc) } else { doc }])
    }

    /// The right side of `:`, `=` or `=>`, with the space before it.
    pub(super) fn assigned(&self, node: Node<'s>) -> Doc {
        let value = self.expr(node);
        let commented = self
            .source
            .first_token(node)
            .leading
            .iter()
            .any(|comment| comment.own_line);
        if commented {
            return indent(concat([crate::doc::hardline(), value]));
        }
        match node.kind() {
            "object"
            | "array"
            | "parenthesized_expression"
            | "template_string"
            | "assignment_expression"
            | "class" => concat([text(" "), value]),
            kind if FUNCTIONS.contains(&kind) => concat([text(" "), value]),
            // Not a group of its own, so a chain never moves without splitting.
            "ternary_expression" if is_ternary_chain(node) => {
                let (comments, chain) = self.hoisted(node, || self.ternary_chain(node));
                group(indent(concat([line(), comments, chain])))
            }
            "binary_expression" | "ternary_expression" | "sequence_expression" => {
                group(indent(concat([line(), value])))
            }
            "call_expression" | "member_expression" if self.is_chain(node) => {
                if value.hard && self.ends_in_function(node) {
                    concat([text(" "), value])
                } else {
                    group(indent(concat([line(), value])))
                }
            }
            _ => fluid(value),
        }
    }

    /// Operators of one precedence level break together, each leading its line.
    fn binary(&self, node: Node<'s>) -> Doc {
        let level = self.precedence(node);
        let mut tail = Vec::new();
        let mut left = node;
        while left.kind() == "binary_expression" && self.precedence(left) == level {
            let parts = children(left);
            tail.push((parts[1], parts[2]));
            left = parts[0];
            if level == Precedence::Power {
                break;
            }
        }
        let mut docs = vec![self.continued(left)];
        for (operator, right) in tail.into_iter().rev() {
            // A comment after the operator was at the end of the previous line,
            // and still is once the operator moves down.
            let (operator, comments) = self.split_trailing(operator);
            docs.extend([comments, line(), operator, text(" "), self.continued(right)]);
        }
        group(concat(docs))
    }

    /// A line starting with `operator`. A comment after the operator was at the
    /// end of the previous line, and still is once the operator moves down.
    fn led_by(&self, operator: Node<'s>, operand: Node<'s>) -> Doc {
        let (operator, comments) = self.split_trailing(operator);
        concat([
            comments,
            line(),
            operator,
            text(" "),
            self.continued(operand),
        ])
    }

    fn precedence(&self, node: Node<'s>) -> Precedence {
        let operator = node
            .child_by_field_name("operator")
            .map_or("", |operator| self.source.slice(operator));
        match operator {
            "??" => Precedence::Coalesce,
            "||" => Precedence::Or,
            "&&" => Precedence::And,
            "|" => Precedence::BitOr,
            "^" => Precedence::BitXor,
            "&" => Precedence::BitAnd,
            "==" | "!=" | "===" | "!==" => Precedence::Equality,
            "<<" | ">>" | ">>>" => Precedence::Shift,
            "+" | "-" => Precedence::Sum,
            "*" | "/" | "%" => Precedence::Product,
            "**" => Precedence::Power,
            _ => Precedence::Relational,
        }
    }

    fn ternary(&self, node: Node<'s>) -> Doc {
        if is_ternary_chain(node) {
            return group(self.ternary_chain(node));
        }
        let parts = children(node);
        group(concat([
            self.continued(parts[0]),
            indent(concat([
                self.led_by(parts[1], parts[2]),
                self.led_by(parts[3], parts[4]),
            ])),
        ]))
    }

    /// `a ? b`, `: c ? d`, `: e`, one per line.
    fn ternary_chain(&self, node: Node<'s>) -> Doc {
        let mut docs = Vec::new();
        let mut current = node;
        loop {
            let parts = children(current);
            docs.push(group(concat([
                self.continued(parts[0]),
                indent(self.led_by(parts[1], parts[2])),
            ])));
            let (colon, comments) = self.split_trailing(parts[3]);
            docs.extend([comments, line(), colon, text(" ")]);
            current = parts[4];
            if current.kind() != "ternary_expression" {
                docs.push(self.continued(current));
                return concat(docs);
            }
        }
    }

    fn parenthesized(&self, parts: &[Node<'s>]) -> Doc {
        let (open, inner, close) = (parts[0], parts[1], parts[2]);
        let hugs = matches!(inner.kind(), "object" | "array") || FUNCTIONS.contains(&inner.kind());
        if hugs && self.closing_comments(close).is_empty() {
            concat([self.token(open), self.expr(inner), self.bare_token(close)])
        } else {
            self.bracket(open, vec![self.expr(inner)], close, softline(), false)
        }
    }

    fn arrow(&self, parts: &[Node<'s>]) -> Doc {
        let mut docs = Vec::new();
        for &part in parts {
            match part.kind() {
                "async" => docs.extend([self.token(part), text(" ")]),
                "formal_parameters" => docs.push(self.parameters(part)),
                "=>" => docs.extend([text(" "), self.token(part)]),
                "statement_block" => docs.extend([text(" "), self.statement(part)]),
                _ if docs.len() < 2 || part.kind() == "type_annotation" => {
                    docs.push(self.token(part));
                }
                _ => docs.push(self.assigned(part)),
            }
        }
        concat(docs)
    }

    // Calls and member access

    /// Splits `a.b(c).d[e]` into `a` and what is applied to it, in order.
    fn segments(&self, node: Node<'s>) -> (Node<'s>, Vec<Node<'s>>) {
        let mut segments = Vec::new();
        let mut base = node;
        while matches!(
            base.kind(),
            "call_expression" | "member_expression" | "subscript_expression"
        ) {
            let parts = children(base);
            segments.extend(parts[1..].iter().rev());
            base = parts[0];
        }
        segments.reverse();
        (base, segments)
    }

    /// Two or more calls joined by dots.
    fn is_chain(&self, node: Node<'s>) -> bool {
        let (_, segments) = self.segments(node);
        self.links(&segments).len() > 1
    }

    /// Cuts the segments into the start of the chain and one link per further call.
    fn links<'a>(&self, segments: &'a [Node<'s>]) -> Vec<&'a [Node<'s>]> {
        let mut links = Vec::new();
        let mut start = 0;
        let mut called = false;
        for (i, segment) in segments.iter().enumerate() {
            let dot = matches!(segment.kind(), "." | "?.")
                || (segment.kind() == "optional_chain"
                    && segments
                        .get(i + 1)
                        .is_some_and(|next| next.kind() == "property_identifier"));
            let calls_again = || segments[i..].iter().any(|s| s.kind() == "arguments");
            if dot && called && calls_again() {
                links.push(&segments[start..i]);
                start = i;
                called = false;
            }
            called |= segment.kind() == "arguments";
        }
        links.push(&segments[start..]);
        links
    }

    fn ends_in_function(&self, node: Node<'s>) -> bool {
        let (_, segments) = self.segments(node);
        let Some((last, rest)) = segments.split_last() else {
            return false;
        };
        last.kind() == "arguments"
            && !rest.iter().any(|&segment| {
                let doc = self.expr(segment);
                doc.hard || doc.open
            })
    }

    fn chain(&self, node: Node<'s>) -> Doc {
        let (base, segments) = self.segments(node);
        let base = self.expr(base);
        let link =
            |segments: &[Node<'s>]| concat(segments.iter().map(|&segment| self.expr(segment)));
        let links = self.links(&segments);
        if links.len() < 2 {
            return concat([base, link(&segments)]);
        }
        let mut docs = vec![base.clone(), link(links[0])];
        docs.push(indent(concat(
            links[1..]
                .iter()
                .flat_map(|segments| [softline(), link(segments)]),
        )));
        let split = group(concat(docs));
        if split.hard && self.ends_in_function(node) {
            best(vec![concat([base, link(&segments)]), split])
        } else {
            split
        }
    }

    fn arguments(&self, node: Node<'s>) -> Doc {
        let parts = children(node);
        let (open, close) = (parts[0], parts[parts.len() - 1]);
        let inner = &parts[1..parts.len() - 1];
        let nodes: Vec<_> = inner.iter().copied().filter(|n| n.kind() != ",").collect();
        let trailing_comma = inner.last().is_some_and(|n| n.kind() == ",");
        let comments = !self.closing_comments(close).is_empty();

        if let ([only], false, false) = (&nodes[..], trailing_comma, comments) {
            let doc = self.expr(*only);
            let hugs = matches!(
                only.kind(),
                "object" | "array" | "string" | "template_string"
            ) || (FUNCTIONS.contains(&only.kind()) && has_block(*only));
            if hugs {
                return concat([self.token(open), doc, self.bare_token(close)]);
            }
            return self.bracket(open, vec![doc], close, softline(), false);
        }

        let items = self.comma_items(inner, |argument| self.continued(argument));
        let expanded = |force| self.bracket(open, items.clone(), close, softline(), force);
        if nodes.len() < 2 || trailing_comma || comments {
            return expanded(trailing_comma);
        }

        // `f(a, function () { ... })` keeps the function on the opening line.
        let one_line = |items: &[Doc]| {
            let mut docs = vec![self.token(open)];
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    docs.push(text(" "));
                }
                docs.push(item.clone());
            }
            docs.push(self.bare_token(close));
            concat(docs)
        };
        let last = nodes[nodes.len() - 1];
        let (last_item, others) = items.split_last().expect("there are two or more items");
        let others_flat = !others.iter().any(|item| item.hard || item.open);
        if others_flat && !last_item.open {
            if FUNCTIONS.contains(&last.kind()) && has_block(last) {
                return best(vec![one_line(&items), expanded(true)]);
            }
            if matches!(last.kind(), "object" | "array") && children(last).len() > 2 {
                let mut hugged = items.clone();
                let end = hugged.len() - 1;
                hugged[end] = if last.kind() == "object" {
                    self.object(last, true)
                } else {
                    self.array(last, true)
                };
                return best(vec![one_line(&items), one_line(&hugged), expanded(true)]);
            }
        }
        let first_hugs = FUNCTIONS.contains(&nodes[0].kind())
            && has_block(nodes[0])
            && !items[0].open
            && !items[1..].iter().any(|item| item.hard || item.open);
        if first_hugs {
            return best(vec![one_line(&items), expanded(true)]);
        }
        expanded(false)
    }

    // Literals

    /// Stays open if the source has a newline after the bracket or a trailing comma.
    fn stays_open(&self, parts: &[Node<'s>]) -> bool {
        let (open, close) = (parts[0], parts[parts.len() - 1]);
        let first = self.source.first_token(parts[1]);
        close.start_byte() != parts[1].start_byte()
            && (self.source.newlines_between(open.end_byte(), first.start) > 0
                || parts[parts.len() - 2].kind() == ",")
    }

    fn object(&self, node: Node<'s>, force: bool) -> Doc {
        let parts = children(node);
        let (open, close) = (parts[0], parts[parts.len() - 1]);
        let items = self.comma_items(&parts[1..parts.len() - 1], |member| {
            if member.kind() == "pair" {
                let parts = children(member);
                concat([
                    self.token(parts[0]),
                    self.token(parts[1]),
                    self.assigned(parts[2]),
                ])
            } else {
                self.expr(member)
            }
        });
        let force = force || self.stays_open(&parts);
        self.bracket(open, items, close, line(), force)
    }

    fn array(&self, node: Node<'s>, force: bool) -> Doc {
        let parts = children(node);
        let (open, close) = (parts[0], parts[parts.len() - 1]);
        let inner = &parts[1..parts.len() - 1];
        // `[, a]` has holes that only the commas show.
        let holes = inner.first().is_some_and(|n| n.kind() == ",")
            || inner
                .windows(2)
                .any(|pair| pair[0].kind() == "," && pair[1].kind() == ",");
        if holes {
            return self.token(node);
        }
        let items = self.comma_items(inner, |item| self.continued(item));
        let force = force || self.stays_open(&parts);
        let doc = self.bracket(open, items, close, softline(), force);
        if force { broken(doc) } else { doc }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Precedence {
    Coalesce,
    Or,
    And,
    BitOr,
    BitXor,
    BitAnd,
    Equality,
    Relational,
    Shift,
    Sum,
    Product,
    Power,
}

fn is_ternary_chain(node: Node<'_>) -> bool {
    node.kind() == "ternary_expression"
        && node
            .child_by_field_name("alternative")
            .is_some_and(|alternative| alternative.kind() == "ternary_expression")
}

fn has_block(function: Node<'_>) -> bool {
    function
        .child_by_field_name("body")
        .is_some_and(|body| body.kind() == "statement_block")
}
