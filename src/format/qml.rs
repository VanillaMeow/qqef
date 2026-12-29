//! QML objects and their members.

use tree_sitter::Node;

use super::{Entry, Formatter, plain_entries};
use crate::doc::{Doc, concat, group, hardline, indent, softline, text};
use crate::syntax::{Source, children};

/// Where a member goes in its object. The order of the variants is the output order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Id,
    Enum,
    Property,
    Signal,
    Function,
    Binding,
    Handler,
    Child,
    Component,
}

pub fn member_group(source: &Source, member: Node<'_>) -> Group {
    let name = |field| {
        member
            .child_by_field_name(field)
            .map_or("", |node| source.slice(node))
            .rsplit('.')
            .next()
            .unwrap_or("")
            .trim()
    };
    match member.kind() {
        "ui_annotated_object_member" => member
            .child_by_field_name("definition")
            .map_or(Group::Child, |node| member_group(source, node)),
        "enum_declaration" => Group::Enum,
        "ui_property" | "ui_required" => Group::Property,
        "ui_signal" => Group::Signal,
        "function_declaration" | "generator_function_declaration" | "variable_declaration" => {
            Group::Function
        }
        "ui_inline_component" => Group::Component,
        "ui_object_definition_binding" => Group::Binding,
        "ui_binding" => {
            let name = name("name");
            let handler = name
                .strip_prefix("on")
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_uppercase() || c == '_'));
            if handler {
                Group::Handler
            } else if name == "id" {
                Group::Id
            } else {
                Group::Binding
            }
        }
        // `anchors { ... }` sets properties, `Item { ... }` is a child.
        _ if name("type_name").starts_with(char::is_lowercase) => Group::Binding,
        _ => Group::Child,
    }
}

impl<'s> Formatter<'s> {
    pub(super) fn program(&self, root: Node<'s>) -> Doc {
        let mut previous = "";
        let entries: Vec<_> = children(root)
            .into_iter()
            .map(|node| {
                let spaced = !previous.is_empty() && previous != node.kind();
                previous = node.kind();
                Entry {
                    node,
                    spaced,
                    adjacent: true,
                }
            })
            .collect();
        self.list(
            &entries,
            &self.source.eof_comments,
            self.source.text.len(),
            |node| match node.kind() {
                "ui_pragma" | "ui_import" => self.header(node),
                _ => self.member(node),
            },
        )
    }

    /// `import Foo 1.0 as Bar` or `pragma Name: Value`.
    fn header(&self, node: Node<'s>) -> Doc {
        let mut docs = Vec::new();
        for child in children(node) {
            match child.kind() {
                ";" => docs.push(self.dropped(child)),
                ":" | "," => docs.push(self.token(child)),
                _ => {
                    if !docs.is_empty() {
                        docs.push(text(" "));
                    }
                    docs.push(self.token(child));
                }
            }
        }
        concat(docs)
    }

    fn member(&self, node: Node<'s>) -> Doc {
        let parts = children(node);
        match node.kind() {
            "ui_object_definition" | "ui_object_definition_binding" => self.words(&parts),
            "ui_binding" => concat([
                self.token(parts[0]),
                self.token(parts[1]),
                self.binding_value(parts[2]),
            ]),
            "ui_property" => self.property(&parts),
            "ui_required" => concat([
                self.words(&parts[..2]),
                self.optional_semicolon(&parts[2..]),
            ]),
            "ui_signal" => self.signal(&parts),
            "ui_inline_component" => concat([
                self.words(&parts[..2]),
                self.token(parts[2]),
                text(" "),
                self.member(parts[3]),
            ]),
            "enum_declaration" => self.words(&parts),
            "ui_annotated_object" | "ui_annotated_object_member" => {
                let mut docs = Vec::new();
                for part in parts {
                    if !docs.is_empty() {
                        docs.push(hardline());
                    }
                    docs.push(self.member(part));
                }
                concat(docs)
            }
            "ui_annotation" => concat([self.token(parts[0]), self.words(&parts[1..])]),
            "ui_object_initializer" => self.object_body(node),
            "enum_body" => self.enum_body(&parts),
            "function_declaration"
            | "generator_function_declaration"
            | "variable_declaration"
            | "lexical_declaration" => self.statement(node),
            _ => self.token(node),
        }
    }

    fn words(&self, parts: &[Node<'s>]) -> Doc {
        let mut docs = Vec::new();
        for &part in parts {
            if !docs.is_empty() {
                docs.push(text(" "));
            }
            docs.push(match part.kind() {
                "ui_object_initializer" | "enum_body" => self.member(part),
                _ => self.token(part),
            });
        }
        concat(docs)
    }

    fn optional_semicolon(&self, parts: &[Node<'s>]) -> Doc {
        concat(parts.iter().map(|&part| self.dropped(part)))
    }

    fn property(&self, parts: &[Node<'s>]) -> Doc {
        match parts.iter().position(|part| part.kind() == ":") {
            Some(colon) => concat([
                self.words(&parts[..colon]),
                self.token(parts[colon]),
                self.binding_value(parts[colon + 1]),
                self.optional_semicolon(&parts[colon + 2..]),
            ]),
            None => {
                let end = parts.iter().position(|part| part.kind() == ";");
                let (head, tail) = parts.split_at(end.unwrap_or(parts.len()));
                concat([self.words(head), self.optional_semicolon(tail)])
            }
        }
    }

    fn signal(&self, parts: &[Node<'s>]) -> Doc {
        let mut docs = vec![self.words(&parts[..2])];
        for &part in &parts[2..] {
            docs.push(if part.kind() == ";" {
                self.dropped(part)
            } else {
                let inner = children(part);
                let (open, close) = (inner[0], inner[inner.len() - 1]);
                let items = self.comma_items(&inner[1..inner.len() - 1], |parameter| {
                    let mut docs = Vec::new();
                    for part in children(parameter) {
                        if !docs.is_empty() && part.kind() != ":" {
                            docs.push(text(" "));
                        }
                        docs.push(self.token(part));
                    }
                    concat(docs)
                });
                self.bracket(open, items, close, softline(), false)
            });
        }
        concat(docs)
    }

    fn enum_body(&self, parts: &[Node<'s>]) -> Doc {
        let (open, close) = (parts[0], parts[parts.len() - 1]);
        let items = self.comma_items(&parts[1..parts.len() - 1], |item| {
            if item.kind() == "enum_assignment" {
                self.words(&children(item))
            } else {
                self.token(item)
            }
        });
        self.bracket(open, items, close, softline(), true)
    }

    fn object_body(&self, node: Node<'s>) -> Doc {
        let parts = children(node);
        let (open, close) = (parts[0], parts[parts.len() - 1]);
        let members = &parts[1..parts.len() - 1];

        let mut order: Vec<_> = members
            .iter()
            .enumerate()
            .map(|(i, &member)| (member_group(self.source, member), i, member))
            .collect();
        let regroup = self.options.group_members && !self.has_fmt_off(members, close);
        if regroup {
            order.sort_by_key(|&(group, i, _)| (group, i));
        }

        let mut previous: Option<(Group, usize)> = None;
        let entries: Vec<_> = order
            .into_iter()
            .map(|(group, i, member)| {
                let entry = Entry {
                    node: member,
                    spaced: previous.is_some_and(|(before, _)| {
                        let stands_apart = |group| {
                            matches!(group, Group::Function | Group::Child | Group::Component)
                        };
                        stands_apart(group) || stands_apart(before) || (regroup && before != group)
                    }),
                    adjacent: previous.is_none_or(|(_, before)| before + 1 == i),
                };
                previous = Some((group, i));
                entry
            })
            .collect();
        self.block(open, &entries, close, |member| self.member(member))
    }

    /// What follows the colon of a binding or property, with the space before it.
    fn binding_value(&self, value: Node<'s>) -> Doc {
        match value.kind() {
            "expression_statement" => {
                let parts = children(value);
                concat([
                    self.assigned(parts[0]),
                    self.optional_semicolon(&parts[1..]),
                ])
            }
            "ui_object_array" => {
                let parts = children(value);
                let (open, close) = (parts[0], parts[parts.len() - 1]);
                let items =
                    self.comma_items(&parts[1..parts.len() - 1], |object| self.member(object));
                concat([
                    text(" "),
                    self.bracket(open, items, close, softline(), true),
                ])
            }
            "ui_object_definition" => concat([text(" "), self.member(value)]),
            _ => concat([text(" "), self.statement(value)]),
        }
    }

    pub(super) fn statements(&self, open: Node<'s>, nodes: Vec<Node<'s>>, close: Node<'s>) -> Doc {
        self.block(open, &plain_entries(nodes), close, |node| {
            self.statement(node)
        })
    }

    pub(super) fn indented_line(&self, doc: Doc) -> Doc {
        group(indent(concat([hardline(), doc])))
    }
}
