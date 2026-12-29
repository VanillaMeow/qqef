// Runs inside VS Code. See run.js.
'use strict'

const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const vscode = require('vscode')

const root = () => vscode.workspace.workspaceFolders[0].uri.fsPath
const onDisk = name => fs.readFileSync(path.join(root(), name), 'utf8')

async function open(name) {
    const document = await vscode.workspace.openTextDocument(path.join(root(), name))
    await vscode.window.showTextDocument(document)
    return document
}

/** Makes a change and saves, as a person would. */
async function save(document) {
    const edit = new vscode.WorkspaceEdit()
    edit.insert(document.uri, document.positionAt(document.getText().length), '\n')
    await vscode.workspace.applyEdit(edit)
    assert.ok(await document.save())
}

/**
 * VS Code connects format on save a while after it starts, so saves before that
 * say nothing about the extension.
 */
async function waitForFormatOnSave() {
    const start = Date.now()
    const document = await open('app/Warmup.qml')
    while (onDisk('app/Warmup.qml') !== PRETTY) {
        assert.ok(Date.now() - start < 30_000, 'format on save never started')
        await new Promise(resolve => setTimeout(resolve, 250))
        await save(document)
    }
    return Date.now() - start
}

const PRETTY = 'Item {\n  x: 1\n}\n'

const tests = {
    async 'format document uses the venv program and pyproject settings'() {
        const document = await open('app/Main.qml')
        await vscode.commands.executeCommand('editor.action.formatDocument')
        assert.equal(document.getText(), PRETTY)
    },
    async 'format on save works without choosing a formatter'() {
        await save(await open('app/Dirty.qml'))
        assert.equal(onDisk('app/Dirty.qml'), PRETTY)
    },
    async 'windows line endings survive'() {
        await save(await open('app/Windows.qml'))
        assert.equal(onDisk('app/Windows.qml'), PRETTY.replaceAll('\n', '\r\n'))
    },
    async 'broken files still save, unchanged'() {
        await save(await open('app/Broken.qml'))
        assert.equal(onDisk('app/Broken.qml'), 'Item{x:)}\n')
    },
    async 'excluded files are not formatted'() {
        await save(await open('vendor/Other.qml'))
        assert.equal(onDisk('vendor/Other.qml'), 'Item{x:1}\n')
    },
    async 'qmldir files are not touched'() {
        const document = await open('app/qmldir')
        assert.equal(document.languageId, 'qml')
        const edits = await vscode.commands.executeCommand(
            'vscode.executeFormatDocumentProvider', document.uri, {},
        )
        assert.equal(edits?.length ?? 0, 0)
    },
    async 'a missing program does not block saving, and the setting is used'() {
        const settings = vscode.workspace.getConfiguration('qmlfmt')
        const document = await open('app/Setting.qml')
        await settings.update('path', '${workspaceFolder}/nowhere')
        await save(document)
        assert.equal(onDisk('app/Setting.qml'), 'Item{x:1}\n')
        await settings.update('path', '${workspaceFolder}/.venv/bin/qmlfmt')
        await save(document)
        assert.equal(onDisk('app/Setting.qml'), PRETTY)
        await settings.update('path', undefined)
    },
}

exports.run = async () => {
    const lines = []
    let failed = 0
    try {
        lines.push(`format on save ready after ${await waitForFormatOnSave()} ms`)
    } catch (error) {
        failed += 1
        lines.push(`FAIL  ${error.message}`)
    }
    for (const [name, test] of Object.entries(tests)) {
        try {
            await test()
            lines.push(`ok    ${name}`)
        } catch (error) {
            failed += 1
            lines.push(`FAIL  ${name}\n      ${error.message.replaceAll('\n', '\n      ')}`)
        }
    }
    lines.push(failed ? `${failed} failed` : `all ${Object.keys(tests).length} passed`)
    fs.writeFileSync(process.env.QMLFMT_TEST_REPORT, `${lines.join('\n')}\n`)
}
