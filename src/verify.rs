//! Checks that formatting did not change the program.
//!
//! Both texts are parsed and reduced to a list of node kinds and token texts.
//! The only differences allowed are whitespace, optional semicolons, and the
//! order of object members between groups.

use tree_sitter::Node;

use crate::format::qml::member_group;
use crate::syntax::{Source, children, is_atom};

/// Returns a description of the first difference.
pub fn same_program(before: &Source, after: &Source) -> Result<(), String> {
    let (old, new) = (tokens(before), tokens(after));
    if let Some((old, new)) = old.iter().zip(&new).find(|(old, new)| old != new) {
        return Err(format!("`{old}` became `{new}`"));
    }
    if old.len() != new.len() {
        return Err(format!("{} tokens became {}", old.len(), new.len()));
    }
    let (old, new) = (comments(before), comments(after));
    if old != new {
        let lost = old.iter().find(|comment| !new.contains(comment));
        return Err(match lost {
            Some(comment) => format!("comment lost: {comment}"),
            None => "comments differ".to_owned(),
        });
    }
    Ok(())
}

fn tokens(source: &Source) -> Vec<String> {
    let mut out = Vec::new();
    collect(source, source.root(), &mut out);
    out
}

fn collect(source: &Source, node: Node<'_>, out: &mut Vec<String>) {
    if is_atom(node) {
        out.push(source.slice(node).to_owned());
        return;
    }
    out.push(node.kind().to_owned());
    let mut parts = children(node);
    match node.kind() {
        // These semicolons separate the clauses of the loop.
        "for_statement" => {}
        "ui_object_initializer" => {
            parts.retain(|part| part.kind() != ";");
            let end = parts.len() - 1;
            parts[1..end].sort_by_key(|member| member_group(source, *member));
        }
        "statement_block" | "switch_case" | "switch_default" => {
            parts.retain(|part| part.kind() != "empty_statement");
        }
        _ => parts.retain(|part| part.kind() != ";"),
    }
    for part in parts {
        collect(source, part, out);
    }
    // Marks where the node ends, so that nesting is compared too.
    out.push(")".to_owned());
}

/// Comment texts without their indentation, sorted because members may move.
fn comments(source: &Source) -> Vec<String> {
    let mut stack = vec![source.root()];
    let mut out = Vec::new();
    while let Some(node) = stack.pop() {
        if node.kind() == "comment" {
            let lines: Vec<_> = source.slice(node).lines().map(str::trim).collect();
            out.push(lines.join("\n"));
        } else if !is_atom(node) {
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(before: &str, after: &str) -> Result<(), String> {
        same_program(
            &Source::parse(before).unwrap(),
            &Source::parse(after).unwrap(),
        )
    }

    #[test]
    fn layout_semicolons_and_grouping_are_allowed() {
        check(
            "Item { Text {} width: 1; onFoo: { a(); b() } id: x }",
            "Item {\n    id: x\n    width: 1\n    onFoo: {\n        a()\n        b()\n    }\n    Text {}\n}\n",
        )
        .unwrap();
    }

    #[test]
    fn real_changes_are_caught() {
        for (before, after) in [
            ("Item { x: a + b }", "Item { x: a - b }"),
            ("Item { x: a - (b - c) }", "Item { x: a - b - c }"),
            ("Item { x: \"a  b\" }", "Item { x: \"a b\" }"),
            ("Item { onA: { b(); c() } }", "Item { onA: { c(); b() } }"),
            (
                "Item { onA: { b(); (c)() } }",
                "Item { onA: { b()\n(c)() } }",
            ),
            (
                "Item { width: 1; height: 2 }",
                "Item { height: 2; width: 1 }",
            ),
            ("Item { onA: { return a } }", "Item { onA: { return\na } }"),
            ("Item { x: 1 } // c", "Item { x: 1 }"),
        ] {
            assert!(check(before, after).is_err(), "{before} -> {after}");
        }
    }
}
