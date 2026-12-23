# mojiroku — dev orchestration
# Run just <recipe> after brew install just, or use npm directly.
# Run npm install at the root first to install the Tauri CLI.

# List recipes
default:
    @just --list

# Build both sidecars and run Tauri, which starts Vite via beforeDevCommand.
# The Cargo runner scripts/dev-sign-run.sh signs dev builds to avoid repeat prompts.
# Run scripts/dev-codesign-setup.sh once to configure signing.
dev:
    bash scripts/build-sidecar.sh
    npm run tauri dev

# Bundle the app and sidecars. Release CI handles Apple signing and notarization.
# Local builds are unsigned unless you set APPLE_SIGNING_IDENTITY etc. (ADR-0022).
build:
    bash scripts/build-sidecar.sh
    npm run tauri build

# Start the frontend only
dev-frontend:
    npm --prefix frontend run dev

# Check types and run Clippy
lint:
    npm --prefix frontend exec tsc -- --noEmit
    cargo clippy --workspace --all-targets

# Format（Rust）
fmt:
    cargo fmt --all

# Test the Rust workspace
test:
    cargo test --workspace

# Show the directory tree for comparison with the documented layout
tree:
    tree -a -I 'node_modules|target|dist|.git' -L 4
