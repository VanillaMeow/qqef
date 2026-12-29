// Runs suite.js inside VS Code, with a throwaway profile and workspace.
'use strict'

const { spawnSync } = require('node:child_process')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')

const extension = path.dirname(__dirname)
const program = path.resolve(extension, '../../target/debug/qmlfmt')
if (!fs.existsSync(program)) {
    console.error(`${program} is missing, run cargo build`)
    process.exit(2)
}

const temporary = fs.mkdtempSync(path.join(os.tmpdir(), 'qmlfmt-vscode-'))
const workspace = path.join(temporary, 'workspace')
const write = (name, text) => {
    const file = path.join(workspace, name)
    fs.mkdirSync(path.dirname(file), { recursive: true })
    fs.writeFileSync(file, text)
}
write('.vscode/settings.json', JSON.stringify({
    '[qml]': { 'editor.formatOnSave': true },
    'files.associations': { qmldir: 'qml' },
}))
write('pyproject.toml', '[tool.qmlfmt]\nindent-width = 2\nexclude = ["vendor"]\n')
write('app/Warmup.qml', 'Item{x:1}')
write('app/Main.qml', 'Item{x:1}')
write('app/Dirty.qml', 'Item{x:1}')
write('app/Broken.qml', 'Item{x:)}')
write('app/Setting.qml', 'Item{x:1}')
write('app/Windows.qml', 'Item{\r\nx:1\r\n}\r\n')
write('app/qmldir', 'module App\nMain 1.0 Main.qml\n')
write('vendor/Other.qml', 'Item{x:1}')
fs.mkdirSync(path.join(workspace, '.venv/bin'), { recursive: true })
fs.symlinkSync(program, path.join(workspace, '.venv/bin/qmlfmt'))

const code = process.env.VSCODE ?? 'code'
const result = spawnSync(code, [
    '--wait',
    '--no-sandbox',
    '--disable-gpu',
    '--ozone-platform=x11',
    '--disable-workspace-trust',
    '--skip-welcome',
    '--skip-release-notes',
    `--user-data-dir=${path.join(temporary, 'profile')}`,
    `--extensions-dir=${path.join(temporary, 'extensions')}`,
    `--extensionDevelopmentPath=${path.join(__dirname, 'language')}`,
    `--extensionDevelopmentPath=${extension}`,
    `--extensionTestsPath=${path.join(__dirname, 'suite.js')}`,
    workspace,
], {
    encoding: 'utf8',
    timeout: 90_000,
    env: { ...process.env, QMLFMT_TEST_REPORT: path.join(temporary, 'report.txt') },
})

const report = path.join(temporary, 'report.txt')
const text = fs.existsSync(report) ? fs.readFileSync(report, 'utf8') : ''
process.stdout.write(text || `VS Code did not run the tests\n${result.stdout}${result.stderr}`)
fs.rmSync(temporary, { recursive: true, force: true })
process.exit(text.endsWith('passed\n') ? 0 : 1)
