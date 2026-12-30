# qqef for VS Code

Formats `.qml` files with qqef, through Format Document or format on save.

It runs the `qqef` in the nearest `.venv` above the file, then the one on `PATH`. Set `qqef.path` to use another. Line length and the other settings come from `pyproject.toml`, so the editor and the command line always agree.

## Settings

It makes itself the default QML formatter. If your settings already name another one for QML, such as Qt's, change them to:

```json
"[qml]": {
    "editor.defaultFormatter": "VanillaMeow.qqef",
    "editor.formatOnSave": true
}
```

The Qt extension can stay installed for everything else it does.

A file with a syntax error is left alone, with a note in the status bar. Run "qqef: Show Log" for the full message.

## Install

The extension needs qqef itself, in the project or on `PATH`:

```sh
uv add --dev qqef
```

## Develop

The source is TypeScript in `src`, and [Bun](https://bun.sh) bundles it into `dist/extension.js`.

```sh
bun run check  # types, Biome and Prettier
bun run fmt    # fix and format
bun run test
```

`bun run test` starts the installed VS Code with an empty profile and needs a debug build of qqef (`cargo build`).

To install from source:

```sh
bun install
bun run package
code --install-extension qqef-0.1.1.vsix
```
