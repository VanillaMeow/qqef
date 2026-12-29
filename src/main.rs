use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Parser;
use rayon::prelude::*;
use similar::TextDiff;

use qmlfmt::config::Config;
use qmlfmt::{files, format_source};

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Formats QML files.
///
/// Exits with 1 if --check or --diff found changes, and with 2 on errors.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Files, folders or globs. Use `-` to read from standard input.
    #[arg(default_value = ".")]
    paths: Vec<PathBuf>,

    /// List the files that would change, without writing them.
    #[arg(long)]
    check: bool,

    /// Print the changes as a diff, without writing them.
    #[arg(long)]
    diff: bool,

    /// Path used to find settings and to name the input read from `-`.
    #[arg(long, value_name = "PATH")]
    stdin_filename: Option<PathBuf>,
}

struct Outcome {
    before: String,
    after: String,
}

fn main() -> ExitCode {
    // Long generated expressions nest deeply.
    let pool = rayon::ThreadPoolBuilder::new()
        .stack_size(64 << 20)
        .build_global();
    if let Err(error) = pool {
        eprintln!("error: {error}");
        return ExitCode::from(2);
    }
    let cli = Cli::parse();
    // Runs on a pool thread, for its stack.
    match rayon::scope(|_| run(&cli)) {
        Ok(code) => code,
        Err(error) if is_broken_pipe(&error) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::from(2)
        }
    }
}

fn is_broken_pipe(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|error| error.kind() == std::io::ErrorKind::BrokenPipe)
}

fn run(cli: &Cli) -> Result<ExitCode> {
    let directory = std::env::current_dir().context("cannot read the current folder")?;
    if cli.paths == [Path::new("-")] {
        return format_stdin(cli, &directory);
    }

    let files = files::collect(&cli.paths, &directory)?;
    let mut configs = HashMap::new();
    let mut jobs = Vec::new();
    for (path, named) in (files.named.iter().map(|path| (path, true)))
        .chain(files.found.iter().map(|path| (path, false)))
    {
        let folder = path.parent().unwrap_or(path);
        if !configs.contains_key(folder) {
            configs.insert(folder, Config::find(folder)?);
        }
        if named || !configs[folder].excludes(path) {
            jobs.push(path);
        }
    }
    jobs.sort();

    let results: Vec<_> = jobs
        .par_iter()
        .map(|path| {
            let config = &configs[path.parent().unwrap_or(path)];
            format_file(path, config, !cli.check && !cli.diff)
        })
        .collect();

    let mut out = std::io::stdout().lock();
    let (mut changed, mut unchanged, mut failed) = (0, 0, 0);
    for (path, result) in jobs.iter().zip(results) {
        let name = path.strip_prefix(&directory).unwrap_or(path).display();
        match result {
            Ok(outcome) if outcome.before == outcome.after => unchanged += 1,
            Ok(outcome) => {
                changed += 1;
                if cli.diff {
                    write_diff(&mut out, &name.to_string(), &outcome)?;
                } else if cli.check {
                    writeln!(out, "Would reformat: {name}")?;
                }
            }
            Err(error) => {
                failed += 1;
                eprintln!("error: {name}:{error:#}");
            }
        }
    }

    let dry = cli.check || cli.diff;
    eprintln!("{}", summary(dry, changed, unchanged, failed));
    Ok(match (failed, changed) {
        (1.., _) => ExitCode::from(2),
        (0, 1..) if dry => ExitCode::from(1),
        _ => ExitCode::SUCCESS,
    })
}

fn summary(dry: bool, changed: usize, unchanged: usize, failed: usize) -> String {
    let files = |count: usize| format!("{count} file{}", if count == 1 { "" } else { "s" });
    let mut parts = Vec::new();
    if changed > 0 {
        let verb = if dry {
            "would be reformatted"
        } else {
            "reformatted"
        };
        parts.push(format!("{} {verb}", files(changed)));
    }
    if unchanged > 0 {
        let verb = if dry {
            "already formatted"
        } else {
            "left unchanged"
        };
        parts.push(format!("{} {verb}", files(unchanged)));
    }
    if failed > 0 {
        parts.push(format!("{} failed", files(failed)));
    }
    if parts.is_empty() {
        "No QML files found".to_owned()
    } else {
        parts.join(", ")
    }
}

fn format_file(path: &Path, config: &Config, write: bool) -> Result<Outcome> {
    let read =
        || -> Result<String> { String::from_utf8(std::fs::read(path)?).context("not valid UTF-8") };
    let before = read().map_err(|error| error.context(" cannot read"))?;
    let after = format_source(&before, &config.options)?;
    if write && before != after {
        std::fs::write(path, &after).context(" cannot write")?;
    }
    Ok(Outcome { before, after })
}

fn format_stdin(cli: &Cli, directory: &Path) -> Result<ExitCode> {
    let name = cli
        .stdin_filename
        .as_deref()
        .unwrap_or(Path::new("<stdin>"));
    let path = files::normalize(&directory.join(name));
    let config = Config::find(path.parent().unwrap_or(directory))?;
    let mut before = String::new();
    std::io::stdin()
        .read_to_string(&mut before)
        .context("cannot read standard input")?;
    // Editors send whatever is open, which does not mean it was chosen.
    let after = if config.excludes(&path) {
        before.clone()
    } else {
        format_source(&before, &config.options)
            .map_err(|error| anyhow::anyhow!("{}:{error}", name.display()))?
    };

    let changed = before != after;
    let mut out = std::io::stdout().lock();
    if cli.diff {
        let outcome = Outcome { before, after };
        write_diff(&mut out, &name.display().to_string(), &outcome)?;
    } else if cli.check {
        if changed {
            writeln!(out, "Would reformat: {}", name.display())?;
        }
    } else {
        out.write_all(after.as_bytes())?;
        return Ok(ExitCode::SUCCESS);
    }
    Ok(ExitCode::from(u8::from(changed)))
}

fn write_diff(out: &mut impl Write, name: &str, outcome: &Outcome) -> Result<()> {
    let diff = TextDiff::from_lines(outcome.before.as_str(), outcome.after.as_str());
    write!(out, "{}", diff.unified_diff().header(name, name))?;
    Ok(())
}
