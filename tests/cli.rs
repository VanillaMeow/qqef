use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use tempfile::TempDir;

const UGLY: &str = "Item{x:1}";
const PRETTY: &str = "Item {\n    x: 1\n}\n";

struct Run {
    code: i32,
    out: String,
    err: String,
}

fn project(files: &[(&str, &str)]) -> TempDir {
    let folder = tempfile::tempdir().expect("A temporary folder");
    for (name, text) in files {
        let path = folder.path().join(name);
        fs::create_dir_all(path.parent().expect("A parent folder")).expect("Create folder");
        fs::write(path, text).expect("Write file");
    }
    folder
}

fn run_with(folder: &Path, arguments: &[&str], input: &str) -> Run {
    let mut child = Command::new(env!("CARGO_BIN_EXE_qmlfmt"))
        .args(arguments)
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Start qmlfmt");
    // Fails when the program exits without reading, which some tests expect.
    let _ = child
        .stdin
        .take()
        .expect("Piped stdin")
        .write_all(input.as_bytes());
    let output = child.wait_with_output().expect("Wait for qmlfmt");
    Run {
        code: output.status.code().expect("An exit code"),
        out: String::from_utf8(output.stdout).expect("UTF-8 output"),
        err: String::from_utf8(output.stderr).expect("UTF-8 errors"),
    }
}

fn run(folder: &TempDir, arguments: &[&str]) -> Run {
    run_with(folder.path(), arguments, "")
}

fn read(folder: &TempDir, name: &str) -> String {
    fs::read_to_string(folder.path().join(name)).expect("Read file")
}

#[test]
fn folders_are_searched() {
    let folder = project(&[("a.qml", UGLY), ("b/c/d.qml", UGLY), ("e.js", UGLY)]);
    let result = run(&folder, &["."]);
    assert_eq!(result.code, 0);
    assert_eq!(result.err, "2 files reformatted\n");
    assert_eq!(read(&folder, "a.qml"), PRETTY);
    assert_eq!(read(&folder, "b/c/d.qml"), PRETTY);
    assert_eq!(read(&folder, "e.js"), UGLY);
    assert_eq!(run(&folder, &[]).err, "2 files left unchanged\n");
}

#[test]
fn globs_are_expanded() {
    let folder = project(&[("q/a.qml", UGLY), ("q/b/c/d.qml", UGLY), ("e.qml", UGLY)]);
    assert_eq!(run(&folder, &["q/**/*.qml"]).code, 0);
    assert_eq!(read(&folder, "q/a.qml"), PRETTY);
    assert_eq!(read(&folder, "q/b/c/d.qml"), PRETTY);
    assert_eq!(read(&folder, "e.qml"), UGLY);
    assert_eq!(run(&folder, &["./*.qml"]).code, 0);
    assert_eq!(read(&folder, "e.qml"), PRETTY);
}

#[test]
fn paths_that_match_nothing_are_errors() {
    let folder = project(&[]);
    let result = run(&folder, &["x/*.qml"]);
    assert_eq!(result.code, 2);
    assert_eq!(result.err, "error: no QML files match `x/*.qml`\n");
    let result = run(&folder, &["x.qml"]);
    assert_eq!(result.code, 2);
    assert_eq!(result.err, "error: `x.qml` does not exist\n");
}

#[test]
fn ignored_files_are_skipped_unless_named() {
    let folder = project(&[
        (".gitignore", "build/\n"),
        (
            "pyproject.toml",
            "[tool.qmlfmt]\nexclude = [\"vendor\", \"a/*.qml\"]\n",
        ),
        ("build/a.qml", UGLY),
        ("x/vendor/y/b.qml", UGLY),
        ("a/c.qml", UGLY),
        ("d.qml", UGLY),
    ]);
    assert_eq!(run(&folder, &["."]).err, "1 file reformatted\n");
    assert_eq!(read(&folder, "d.qml"), PRETTY);
    let named = ["build/a.qml", "x/vendor/y/b.qml", "a/c.qml"];
    assert_eq!(run(&folder, &named).err, "3 files reformatted\n");
}

#[test]
fn check_and_diff_do_not_write() {
    let folder = project(&[("a.qml", UGLY), ("b.qml", PRETTY)]);
    let result = run(&folder, &["--check"]);
    assert_eq!(result.code, 1);
    assert_eq!(result.out, "Would reformat: a.qml\n");
    assert_eq!(
        result.err,
        "1 file would be reformatted, 1 file already formatted\n"
    );
    let result = run(&folder, &["--diff"]);
    assert_eq!(result.code, 1);
    assert!(result.out.contains("--- a.qml"), "{}", result.out);
    assert!(result.out.contains("+    x: 1\n"), "{}", result.out);
    assert_eq!(read(&folder, "a.qml"), UGLY);
    assert_eq!(run(&folder, &["--check", "b.qml"]).code, 0);
}

#[test]
fn standard_input() {
    let folder = project(&[("sub/pyproject.toml", "[tool.qmlfmt]\nindent-width = 2\n")]);
    let result = run_with(folder.path(), &["-"], UGLY);
    assert_eq!((result.code, result.out.as_str()), (0, PRETTY));
    let arguments = ["-", "--stdin-filename", "sub/a.qml"];
    let result = run_with(folder.path(), &arguments, UGLY);
    assert_eq!(result.out, "Item {\n  x: 1\n}\n");
    let result = run_with(folder.path(), &arguments, "Item {\n  x: (\n}");
    assert_eq!((result.code, result.out.as_str()), (2, ""));
    assert!(
        result.err.starts_with("error: sub/a.qml:"),
        "{}",
        result.err
    );
}

#[test]
fn excluded_standard_input_is_unchanged() {
    let folder = project(&[("pyproject.toml", "[tool.qmlfmt]\nexclude = [\"vendor\"]\n")]);
    for (name, expected) in [
        ("vendor/a.qml", UGLY),
        ("x/../vendor/a.qml", UGLY),
        ("a.qml", PRETTY),
    ] {
        let result = run_with(folder.path(), &["-", "--stdin-filename", name], UGLY);
        assert_eq!((result.code, result.out.as_str()), (0, expected), "{name}");
    }
}

#[test]
fn broken_files_do_not_stop_the_others() {
    let folder = project(&[
        ("a.qml", "Item {\n  x: )\n}"),
        ("b.qml", UGLY),
        ("e.qml", ""),
    ]);
    fs::write(folder.path().join("c.qml"), b"Item { x: \"\xff\" }").expect("Write file");
    let result = run(&folder, &["."]);
    assert_eq!(result.code, 2);
    assert!(result.err.contains("error: a.qml:2:"), "{}", result.err);
    assert!(
        result.err.contains("error: c.qml: cannot read"),
        "{}",
        result.err
    );
    assert_eq!(read(&folder, "a.qml"), "Item {\n  x: )\n}");
    assert_eq!(read(&folder, "b.qml"), PRETTY);
    assert_eq!(read(&folder, "e.qml"), "");
}

#[test]
fn settings_are_validated() {
    let folder = project(&[
        ("a.qml", UGLY),
        ("pyproject.toml", "[tool.qmlfmt]\nline-lenght = 100\n"),
    ]);
    let result = run(&folder, &["."]);
    assert_eq!(result.code, 2);
    assert!(result.err.contains("line-lenght"), "{}", result.err);
    assert_eq!(read(&folder, "a.qml"), UGLY);
}

#[test]
fn deep_nesting_is_not_slow() {
    let depth = 40;
    let nested = format!(
        "Item {{ onA: {{ {}b(){} }} }}",
        "a(1).then(x => { c = d.e(2).f(3, function() { ".repeat(depth),
        " }) })".repeat(depth)
    );
    let sum = format!("Item {{ a: {}1 }}", "\"b\" + ".repeat(5000));
    let folder = project(&[("nested.qml", &nested), ("sum.qml", &sum)]);
    let start = std::time::Instant::now();
    let result = run(&folder, &["."]);
    assert_eq!(result.err, "2 files reformatted\n");
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}
