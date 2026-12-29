# qqef

The (Q)Cute QML Exceptional Formatter, for PySide6 and other Qt projects. It works like `ruff format`: one command, few settings, no surprises.

```qml
// before
palette.window: urgent ? Style.urgent : active ? Style.activeSurface : Style.neutralContainer

// after
palette.window:
    urgent ? Style.urgent
    : active ? Style.activeSurface
    : Style.neutralContainer
```

## Install

It is not on PyPI. Install it from a checkout, which needs a Rust toolchain:

```sh
uv add --dev /path/to/qqef
```

## Use

```sh
uv run qqef                    # every .qml file below this folder
uv run qqef src 'ui/**/*.qml'  # folders and globs, quoted or not
uv run qqef --check            # list what would change, exit 1 if anything
uv run qqef --diff             # show what would change
uv run qqef - --stdin-filename src/Main.qml < src/Main.qml
```

Folders and globs skip hidden files and anything in `.gitignore`. A file you name is always formatted. Input from `-` comes back unchanged if `exclude` covers its `--stdin-filename`, so editors can send any open file. Errors exit with 2, and a file with a syntax error is reported and left alone.

## VS Code

The extension is in [editors/vscode](editors/vscode/README.md).

## Settings

In `pyproject.toml`. These are the defaults:

```toml
[tool.qqef]
line-length = 88
indent-width = 4
semicolons = "essential"  # or "always", for JavaScript statements
group-members = true
exclude = []              # "vendor" matches anywhere, "src/generated" from this file's folder
```

## What it does

- **Groups members** in this order: `id`, enums, properties, signals, functions, bindings, signal handlers, child objects, inline components. Your order inside a group stays. `Behavior on x {}` and `anchors {}` count as bindings.
- **Breaks the outermost level first**, with normal indents. Nothing is aligned to a column.
- **Keeps objects and arrays open** if there is a newline after the bracket or a trailing comma. Join the first line to collapse one.
- **Drops semicolons** unless the program needs them.
- **Leaves alone** strings (even when too long), redundant parentheses, and the order of imports.

`// fmt: off` and `// fmt: on`, each on a line of its own, protect the lines between them. An object with such a region among its members is not regrouped.

Before writing, qqef parses its own output and compares it with the input. If anything but whitespace, optional semicolons and grouping changed, it reports a bug and leaves the file alone.

Known limit: with two comments around one token, or a block comment of several lines in the middle of an expression, the layout may still change on a second run.

## Develop

```sh
just fmt
just check
just test
just extension  # builds the .vsix, needs Bun
QQEF_CORPUS=/some/qml/folder cargo test --test corpus
```

The corpus test formats every QML file in `/usr/lib/qt6/qml` and in the folders you name, without writing to them.
