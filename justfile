set positional-arguments

# List project commands
[private]
default:
    @just --list

# Build a release
build *args:
    cargo build --locked --release "$@"

# Format Rust sources and the VS Code extension
fmt:
    just --fmt
    cargo fmt
    cd editors/vscode && bun run fmt

# Check formatting, lints and types
check:
    cargo fmt --check
    cargo clippy --locked --all-targets -- -D warnings
    cd editors/vscode && bun run check

# Run the Rust tests, optionally passing Cargo test arguments
test *args:
    cargo test --locked "$@"

# Run the extension's tests in a real VS Code window
test-extension:
    cargo build --locked
    cd editors/vscode && bun run test

# Package the VS Code extension as a .vsix
extension:
    cd editors/vscode && bun install --frozen-lockfile && bun run package
