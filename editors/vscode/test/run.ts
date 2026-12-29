// Runs suite.ts inside VS Code, with a throwaway profile and workspace

import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const extension = path.dirname(import.meta.dirname);
const program = path.resolve(extension, '../../target/debug/qmlfmt');
if (!fs.existsSync(program)) {
    console.error(`${program} is missing, run cargo build`);
    process.exit(2);
}

const temporary = fs.mkdtempSync(path.join(os.tmpdir(), 'qmlfmt-vscode-'));
const workspace = path.join(temporary, 'workspace');
const report = path.join(temporary, 'report.txt');

const settings = {
    '[qml]': { 'editor.formatOnSave': true },
    'files.associations': { qmldir: 'qml' },
};
const files = {
    '.vscode/settings.json': JSON.stringify(settings),
    'pyproject.toml': '[tool.qmlfmt]\nindent-width = 2\nexclude = ["vendor"]\n',
    'app/Warmup.qml': 'Item{x:1}',
    'app/Main.qml': 'Item{x:1}',
    'app/Dirty.qml': 'Item{x:1}',
    'app/Broken.qml': 'Item{x:)}',
    'app/Setting.qml': 'Item{x:1}',
    'app/Windows.qml': 'Item{\r\nx:1\r\n}\r\n',
    'app/qmldir': 'module App\nMain 1.0 Main.qml\n',
    'vendor/Other.qml': 'Item{x:1}',
};
for (const [name, text] of Object.entries(files)) {
    const file = path.join(workspace, name);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, text);
}
fs.mkdirSync(path.join(workspace, '.venv/bin'), { recursive: true });
fs.symlinkSync(program, path.join(workspace, '.venv/bin/qmlfmt'));

const result = spawnSync(
    process.env.VSCODE ?? 'code',
    [
        '--wait',
        '--no-sandbox',
        '--disable-gpu',
        '--ozone-platform=x11',
        '--disable-workspace-trust',
        '--skip-welcome',
        '--skip-release-notes',
        `--user-data-dir=${path.join(temporary, 'profile')}`,
        `--extensions-dir=${path.join(temporary, 'extensions')}`,
        `--extensionDevelopmentPath=${path.join(extension, 'test/language')}`,
        `--extensionDevelopmentPath=${extension}`,
        `--extensionTestsPath=${path.join(extension, 'dist/test/suite.js')}`,
        workspace,
    ],
    {
        encoding: 'utf8',
        timeout: 90_000,
        env: { ...process.env, QMLFMT_TEST_REPORT: report },
    },
);

const text = fs.existsSync(report) ? fs.readFileSync(report, 'utf8') : '';
process.stdout.write(
    text ||
        `VS Code did not run the tests\n${result.error ?? ''}${result.stdout}${result.stderr}`,
);
fs.rmSync(temporary, { recursive: true, force: true });
process.exit(text.endsWith('passed\n') ? 0 : 1);
