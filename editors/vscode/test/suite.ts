// Runs inside VS Code. See run.ts

import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import * as vscode from 'vscode';

const PRETTY = 'Item {\n  x: 1\n}\n';

function inWorkspace(name: string): string {
    const folder = vscode.workspace.workspaceFolders?.[0];
    assert.ok(folder, 'no workspace is open');
    return path.join(folder.uri.fsPath, name);
}

function onDisk(name: string): string {
    return fs.readFileSync(inWorkspace(name), 'utf8');
}

async function open(name: string): Promise<vscode.TextDocument> {
    const document = await vscode.workspace.openTextDocument(inWorkspace(name));
    await vscode.window.showTextDocument(document);
    return document;
}

/** Makes a change and saves, as a person would */
async function save(document: vscode.TextDocument): Promise<void> {
    const edit = new vscode.WorkspaceEdit();
    const end = document.positionAt(document.getText().length);
    edit.insert(document.uri, end, '\n');
    await vscode.workspace.applyEdit(edit);
    assert.ok(await document.save());
}

/**
 * VS Code connects format on save a while after it starts, so saves before that
 * say nothing about the extension
 */
async function waitForFormatOnSave(): Promise<number> {
    const start = Date.now();
    const document = await open('app/Warmup.qml');
    while (onDisk('app/Warmup.qml') !== PRETTY) {
        assert.ok(Date.now() - start < 30_000, 'format on save never started');
        await new Promise((resolve) => setTimeout(resolve, 250));
        await save(document);
    }
    return Date.now() - start;
}

const tests: Record<string, () => Promise<void>> = {
    async 'format document uses the venv program and pyproject settings'() {
        const document = await open('app/Main.qml');
        await vscode.commands.executeCommand('editor.action.formatDocument');
        assert.equal(document.getText(), PRETTY);
    },
    async 'format on save works without choosing a formatter'() {
        await save(await open('app/Dirty.qml'));
        assert.equal(onDisk('app/Dirty.qml'), PRETTY);
    },
    async 'windows line endings survive'() {
        await save(await open('app/Windows.qml'));
        assert.equal(
            onDisk('app/Windows.qml'),
            PRETTY.replaceAll('\n', '\r\n'),
        );
    },
    async 'broken files still save, unchanged'() {
        await save(await open('app/Broken.qml'));
        assert.equal(onDisk('app/Broken.qml'), 'Item{x:)}\n');
    },
    async 'excluded files are not formatted'() {
        await save(await open('vendor/Other.qml'));
        assert.equal(onDisk('vendor/Other.qml'), 'Item{x:1}\n');
    },
    async 'qmldir files are not touched'() {
        const document = await open('app/qmldir');
        assert.equal(document.languageId, 'qml');
        const edits = await vscode.commands.executeCommand<
            vscode.TextEdit[] | undefined
        >('vscode.executeFormatDocumentProvider', document.uri, {});
        assert.equal(edits?.length ?? 0, 0);
    },
    async 'a missing program does not block saving, and the setting is used'() {
        const settings = vscode.workspace.getConfiguration('qmlfmt');
        const document = await open('app/Setting.qml');

        // biome-ignore lint/suspicious/noTemplateCurlyInString: VS Code's own syntax
        await settings.update('path', '${workspaceFolder}/nowhere');
        await save(document);
        assert.equal(onDisk('app/Setting.qml'), 'Item{x:1}\n');

        // biome-ignore lint/suspicious/noTemplateCurlyInString: VS Code's own syntax
        await settings.update('path', '${workspaceFolder}/.venv/bin/qmlfmt');
        await save(document);
        assert.equal(onDisk('app/Setting.qml'), PRETTY);

        await settings.update('path', undefined);
    },
};

function messageOf(error: unknown): string {
    return error instanceof Error ? error.message : String(error);
}

export async function run(): Promise<void> {
    const report = process.env.QMLFMT_TEST_REPORT;
    assert.ok(report, 'QMLFMT_TEST_REPORT is not set');
    const lines: string[] = [];
    let failed = 0;

    try {
        lines.push(
            `format on save ready after ${await waitForFormatOnSave()} ms`,
        );
    } catch (error) {
        failed += 1;
        lines.push(`FAIL  ${messageOf(error)}`);
    }

    for (const [name, test] of Object.entries(tests)) {
        try {
            await test();
            lines.push(`ok    ${name}`);
        } catch (error) {
            failed += 1;
            const message = messageOf(error).replaceAll('\n', '\n      ');
            lines.push(`FAIL  ${name}\n      ${message}`);
        }
    }

    lines.push(
        failed ? `${failed} failed` : `all ${Object.keys(tests).length} passed`,
    );
    fs.writeFileSync(report, `${lines.join('\n')}\n`);
}
