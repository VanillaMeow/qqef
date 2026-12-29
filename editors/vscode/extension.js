// @ts-check
'use strict'

const { spawn } = require('node:child_process')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const vscode = require('vscode')

const WINDOWS = process.platform === 'win32'
const VENV_PROGRAM = WINDOWS
    ? path.join('.venv', 'Scripts', 'qmlfmt.exe')
    : path.join('.venv', 'bin', 'qmlfmt')

/** @type {vscode.LogOutputChannel} */
let log
let warnedAboutMissing = false

/** @param {vscode.ExtensionContext} context */
function activate(context) {
    log = vscode.window.createOutputChannel('qmlfmt', { log: true })
    context.subscriptions.push(
        log,
        vscode.commands.registerCommand('qmlfmt.showLog', () => log.show()),
        // The pattern leaves out qmldir and .qmlproject files, which are often
        // given the QML language too.
        vscode.languages.registerDocumentFormattingEditProvider(
            { language: 'qml', scheme: 'file', pattern: '**/*.qml' },
            { provideDocumentFormattingEdits: format },
        ),
    )
}

/**
 * @param {vscode.TextDocument} document
 * @param {vscode.FormattingOptions} _options qmlfmt has its own settings.
 * @param {vscode.CancellationToken} token
 * @returns {Promise<vscode.TextEdit[]>}
 */
async function format(document, _options, token) {
    const file = document.uri.fsPath
    const program = findProgram(document.uri)
    const before = document.getText()

    let result
    try {
        result = await run(program, file, before, token)
    } catch (error) {
        reportStartFailure(program, /** @type {NodeJS.ErrnoException} */ (error))
        return []
    }
    if (token.isCancellationRequested) return []

    if (result.code !== 0) {
        // Mostly syntax errors in half-written code, so no popup on every save.
        const message = result.stderr.trim() || `${program} exited with ${result.code}`
        log.error(message)
        vscode.window.setStatusBarMessage(`$(warning) qmlfmt: ${firstLine(message)}`, 6000)
        return []
    }
    if (result.stdout === before) return []
    const everything = new vscode.Range(
        document.positionAt(0),
        document.positionAt(before.length),
    )
    return [vscode.TextEdit.replace(everything, result.stdout)]
}

/**
 * The program from the settings, the nearest `.venv`, or `PATH`.
 * @param {vscode.Uri} uri
 */
function findProgram(uri) {
    const folder = vscode.workspace.getWorkspaceFolder(uri)?.uri.fsPath
    const setting = vscode.workspace.getConfiguration('qmlfmt', uri).get('path', '').trim()
    if (setting) {
        return setting
            .replaceAll('${workspaceFolder}', folder ?? path.dirname(uri.fsPath))
            .replace(/^~(?=$|[\\/])/, os.homedir())
    }
    // Never look above the workspace, which is as far as it is trusted.
    let directory = path.dirname(uri.fsPath)
    while (folder) {
        const program = path.join(directory, VENV_PROGRAM)
        if (fs.existsSync(program)) return program
        if (directory === folder || path.dirname(directory) === directory) break
        directory = path.dirname(directory)
    }
    return 'qmlfmt'
}

/**
 * @param {string} program
 * @param {string} file
 * @param {string} input
 * @param {vscode.CancellationToken} token
 * @returns {Promise<{ code: number | null, stdout: string, stderr: string }>}
 */
function run(program, file, input, token) {
    return new Promise((resolve, reject) => {
        const child = spawn(program, ['-', '--stdin-filename', file], {
            cwd: path.dirname(file),
        })
        const cancel = token.onCancellationRequested(() => child.kill())
        /** @type {Buffer[]} */
        const stdout = []
        /** @type {Buffer[]} */
        const stderr = []
        child.stdout.on('data', chunk => stdout.push(chunk))
        child.stderr.on('data', chunk => stderr.push(chunk))
        child.on('error', error => {
            cancel.dispose()
            reject(error)
        })
        child.on('close', code => {
            cancel.dispose()
            resolve({
                code,
                stdout: Buffer.concat(stdout).toString('utf8'),
                stderr: Buffer.concat(stderr).toString('utf8'),
            })
        })
        // The program may exit before reading everything, on a bad setting for
        // example. Its exit code says what went wrong.
        child.stdin.on('error', () => {})
        child.stdin.end(input)
    })
}

/**
 * @param {string} program
 * @param {NodeJS.ErrnoException} error
 */
async function reportStartFailure(program, error) {
    log.error(`cannot run ${program}: ${error.message}`)
    if (warnedAboutMissing) return
    warnedAboutMissing = true
    const missing =
        error.code === 'ENOENT'
            ? `qmlfmt was not found (${program}). Add it to the project with "uv add --dev", or set qmlfmt.path.`
            : `qmlfmt could not start: ${error.message}`
    const settings = 'Open Settings'
    if ((await vscode.window.showErrorMessage(missing, settings)) === settings) {
        vscode.commands.executeCommand('workbench.action.openSettings', 'qmlfmt.path')
    }
}

/** @param {string} text */
function firstLine(text) {
    return text.split('\n', 1)[0].replace(/^error: /, '')
}

module.exports = { activate }
