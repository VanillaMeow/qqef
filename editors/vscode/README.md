# qmlfmt for VS Code

Formats `.qml` files with qmlfmt, through Format Document or format on save.

It runs the `qmlfmt` in the nearest `.venv` above the file, then the one on `PATH`. Set `qmlfmt.path` to use another. Line length and the other settings come from `pyproject.toml`, so the editor and the command line always agree.

## Settings

It makes itself the default QML formatter. If your settings already name another one for QML, such as Qt's, change them to:

```json
"[qml]": {
    "editor.defaultFormatter": "VanillaMeow.qmlfmt",
    "editor.formatOnSave": true
}
```

The Qt extension can stay installed for everything else it does.

A file with a syntax error is left alone, with a note in the status bar. Run "qmlfmt: Show Log" for the full message.

## Install

```sh
npm run package
code --install-extension qmlfmt-0.1.0.vsix
```

## Test

`npm test` starts the installed VS Code with an empty profile and needs a debug build of qmlfmt (`cargo build`).
