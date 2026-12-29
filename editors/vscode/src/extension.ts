import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import * as vscode from 'vscode';

interface Result {
    code: number | null;
    stdout: string;
    stderr: string;
}

const VENV_PROGRAM =
    process.platform === 'win32'
        ? path.join('.venv', 'Scripts', 'qmlfmt.exe')
        : path.join('.venv', 'bin', 'qmlfmt');

let log: vscode.LogOutputChannel;
let warnedAboutMissing = false;

export function activate(context: vscode.ExtensionContext): void {
    log = vscode.window.createOutputChannel('qmlfmt', { log: true });

    context.subscriptions.push(
        log,
        vscode.commands.registerCommand('qmlfmt.showLog', () => log.show()),
        // The pattern leaves out qmldir and .qmlproject files, which are often
        // given the QML language too
        vscode.languages.registerDocumentFormattingEditProvider(
            { language: 'qml', scheme: 'file', pattern: '**/*.qml' },
            // The editor's own options are unused, as qmlfmt has its settings
            {
                provideDocumentFormattingEdits: (document, _options, token) =>
                    format(document, token),
            },
        ),
    );
}

async function format(
    document: vscode.TextDocument,
    token: vscode.CancellationToken,
): Promise<vscode.TextEdit[]> {
    const program = findProgram(document.uri);
    const before = document.getText();

    let result: Result;
    try {
        result = await run(program, document.uri.fsPath, before, token);
    } catch (error) {
        // Not awaited, as saving would wait until the message is closed
        void reportStartFailure(program, error as NodeJS.ErrnoException);
        return [];
    }

    if (token.isCancellationRequested) {
        return [];
    }

    if (result.code !== 0) {
        // Mostly syntax errors in half-written code, so no popup on every save
        const message =
            result.stderr.trim() || `${program} exited with ${result.code}`;
        log.error(message);
        vscode.window.setStatusBarMessage(
            `$(warning) qmlfmt: ${firstLine(message)}`,
            6000,
        );
        return [];
    }

    if (result.stdout === before) {
        return [];
    }

    const everything = new vscode.Range(
        document.positionAt(0),
        document.positionAt(before.length),
    );
    return [vscode.TextEdit.replace(everything, result.stdout)];
}

/** The program from the settings, the nearest `.venv`, or `PATH` */
function findProgram(uri: vscode.Uri): string {
    const folder = vscode.workspace.getWorkspaceFolder(uri)?.uri.fsPath;
    const setting = vscode.workspace
        .getConfiguration('qmlfmt', uri)
        .get('path', '')
        .trim();

    if (setting) {
        return setting
            .replaceAll(
                // biome-ignore lint/suspicious/noTemplateCurlyInString: VS Code's own syntax
                '${workspaceFolder}',
                folder ?? path.dirname(uri.fsPath),
            )
            .replace(/^~(?=$|[\\/])/, os.homedir());
    }

    // Never look above the workspace, which is as far as it is trusted
    let directory = path.dirname(uri.fsPath);
    while (folder) {
        const program = path.join(directory, VENV_PROGRAM);
        if (fs.existsSync(program)) {
            return program;
        }
        if (directory === folder || path.dirname(directory) === directory) {
            break;
        }
        directory = path.dirname(directory);
    }

    return 'qmlfmt';
}

function run(
    program: string,
    file: string,
    input: string,
    token: vscode.CancellationToken,
): Promise<Result> {
    return new Promise((resolve, reject) => {
        const child = spawn(program, ['-', '--stdin-filename', file], {
            cwd: path.dirname(file),
        });
        const cancel = token.onCancellationRequested(() => child.kill());

        const stdout: Buffer[] = [];
        const stderr: Buffer[] = [];
        child.stdout.on('data', (chunk: Buffer) => stdout.push(chunk));
        child.stderr.on('data', (chunk: Buffer) => stderr.push(chunk));

        child.on('error', (error) => {
            cancel.dispose();
            reject(error);
        });
        child.on('close', (code) => {
            cancel.dispose();
            resolve({
                code,
                stdout: Buffer.concat(stdout).toString('utf8'),
                stderr: Buffer.concat(stderr).toString('utf8'),
            });
        });

        // The program may exit before reading everything, on a bad setting for
        // example. Its exit code says what went wrong
        child.stdin.on('error', () => {});
        child.stdin.end(input);
    });
}

async function reportStartFailure(
    program: string,
    error: NodeJS.ErrnoException,
): Promise<void> {
    log.error(`cannot run ${program}: ${error.message}`);
    if (warnedAboutMissing) {
        return;
    }
    warnedAboutMissing = true;

    const message =
        error.code === 'ENOENT'
            ? `qmlfmt was not found (${program}). Add it to the project with "uv add --dev", or set qmlfmt.path.`
            : `qmlfmt could not start: ${error.message}`;
    const settings = 'Open Settings';
    if (
        (await vscode.window.showErrorMessage(message, settings)) === settings
    ) {
        await vscode.commands.executeCommand(
            'workbench.action.openSettings',
            'qmlfmt.path',
        );
    }
}

function firstLine(text: string): string {
    return text.split('\n', 1)[0].replace(/^error: /, '');
}
