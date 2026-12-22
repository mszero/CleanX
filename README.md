# CleanX

The open-source, Rust-powered macOS cleaner built for developers & AI Agents.

MIT License · Zero Telemetry · Native SwiftUI + CLI + MCP

[中文说明](README.zh-CN.md)

## Why CleanX

- One engine, three front ends: a single Rust core drives the native SwiftUI app, the CLI and the MCP server, so scanning and safety rules never diverge.
- Two-layer scanning: fixed cache templates give instant results, while project-aware scanning locates build artifacts through project markers (`package.json`, `Cargo.toml`, …) and only pre-selects them after 14 idle days.
- Physical-grade safety: session-scoped IDs, symlink and escape validation, TOCTOU re-checks, forced moves to the macOS Trash, and an append-only audit log.
- Built for the AI era: Claude Code / Cursor leftovers, Ollama / LM Studio / Hugging Face caches, and APFS clonefile deduplication for model weights.
- Rebuild cost estimates: not just "this folder is 5 GB" but how long rebuilding will take and whether it needs network.
- Auto-clean policies: per-category mode, idle threshold and minimum size, plus per-vendor toggles for model caches.
- 15 AI assistants supported out of the box.

## Screenshots

| Smart Scan | Storage Visualizer |
| --- | --- |
| ![Smart Scan](design/image.png) | ![Storage](design/image-1.png) |

| Uninstaller | Project Radar |
| --- | --- |
| ![Uninstaller](design/image-2.png) | ![Project Radar](design/image-3.png) |

| Automation | AI Integrations |
| --- | --- |
| ![Automation](design/image-4.png) | ![AI](design/image-5.png) |

## Quick start

Homebrew:

```bash
brew install --cask mszero/tap/cleanx
```

CLI:

```bash
cargo build --release
./target/release/cleanx doctor
./target/release/cleanx scan
./target/release/cleanx scan --scope projects --root ~/Code
./target/release/cleanx trash --session <session-id> --ids <item-id,item-id>
./target/release/cleanx dedup --dirs ~/.ollama/models,~/.cache/lm-studio/models
./target/release/cleanx audit
./target/release/cleanx settings set --category ai --mode auto --threshold 2 --unit months --min-mb 300
./target/release/cleanx autoclean --dry-run
./target/release/cleanx storage
./target/release/cleanx usage --path ~/Library
./target/release/cleanx apps
```

Desktop app:

```bash
xcodebuild -project macos-app/CleanX.xcodeproj -scheme CleanX -configuration Release build
```

The build phase compiles the Rust engine and embeds `cleanx-cli` into `Contents/MacOS`, so the app has no external dependencies.

### Uninstall options

The uninstall sheet preselects available options. Uncheck either one to keep those settings. The CLI leaves both off unless requested. Inspect `registrations` in `cleanx apps --json` before adding either flag to `cleanx apps uninstall --ids <app-id>`. MCP uninstall authorization remains limited to files.

- `--reset-privacy` resets the current user's grants and denials with `tccutil` after verifying the signed identifier and unique installation path. Review system-managed permissions separately.
- `--remove-startup` matches login items by exact path and removes eligible user launch agents whose programs live inside the app. macOS may request permission to automate System Events. Check shared, system and embedded services in Login Items & Extensions or use the vendor's uninstaller.

Privacy decisions and login items are handled before moving the bundle. If uninstall fails or you restore the app from the Trash, these settings do not automatically revert.

## AI integration

```json
{
  "mcpServers": {
    "cleanx": {
      "command": "/path/to/cleanx-cli",
      "args": ["mcp"]
    }
  }
}
```

The **AI Integrations** page can write this configuration into Claude Code, Cursor and a dozen other assistants with one click, and install the `skills/cleanx/SKILL.md` agent skill.

| Tool | Purpose |
| --- | --- |
| `scan_dev_storage` | Read-only scan returning items with a `session_id` |
| `analyze_project_bloat` | Read-only analysis of a project directory |
| `move_items_to_trash` | Only accepts `item_id`s from the current session |
| `deduplicate_ai_models` | APFS clonefile dedup, preview by default |
| `analyze_storage` | Read-only disk, partition and container report |
| `list_apps` / `uninstall_apps` | Enumerate and remove applications |
| `manage_startup_items` | List or toggle launch agents |
| `get_settings` / `update_settings` | Read and change auto-clean policies |
| `run_auto_clean` | Apply the policy, preview by default |
| `get_audit_log` | Read the local audit log |

## Safety commitments

1. Cleanup moves items into the same volume's Trash through directory descriptors. Move an item back to its original directory to restore it.
2. Session-scoped only: the cleanup API rejects arbitrary paths, IDs must come from the current scan, sessions expire after 24 hours.
3. Symlink defence: real paths are resolved and must stay inside `$HOME`; symlinks and symlink directory escapes are rejected.
4. TOCTOU re-checks: path and file identity are verified again immediately before the move.
5. Fail-closed: a corrupted ruleset or an unwritable audit log stops the operation instead of taking a risk.
6. Auditable: every operation is appended to `~/.cleanx/audit.jsonl` with its source (UI, CLI, AI agent).
7. Zero telemetry: no network calls, no accounts.

## Repository layout

```
core/        Rust core: rules, parallel scanning, safety checks, trash, APFS dedup
core/rules/  Embedded rule table (compiled into the binary)
cli/         Single binary: CLI commands plus the stdio JSON-RPC MCP server
macos-app/   Native SwiftUI app with a menu bar disk pulse
skills/      Agent skill for Claude Code / Cursor
Casks/       Homebrew cask
scripts/     Universal build, signing, notarization and DMG packaging
```

## Quality

Test coverage is measured, not estimated. Run `./scripts/coverage.sh` for the current numbers.

| Module | Line coverage |
| --- | --- |
| `core/src/scanner.rs` | ~90% |
| `core/src/safety.rs` | ~88% |
| `core/src/dedup.rs` | ~73% |
| `core/src/trash_ops.rs` | ~60% |
| workspace total | ~36% |

The safety-critical paths (path validation, symlink escape, TOCTOU re-check, audit fail-closed,
APFS clone) are covered; the CLI and the UI layer are not.

`cleanx scan --diff` and `cleanx diff` compare the latest scan against the previous
one by path, so the report shows what actually grew, appeared or disappeared on disk
rather than which identifiers changed.

`cleanx watch` records FSEvents invalidations in `~/.cleanx/dirty.json`.
Each independent scan recomputes artifact sizes because continuous event coverage
between scans cannot be verified.

Debug builds expose a loopback socket (`$TMPDIR/cleanx-test-<uid>.sock`, mode 0600) that
accepts a fixed list of commands mirroring the buttons, so interaction can be checked
without a UI session. `scripts/test-app-interaction.py` drives it. Release builds
compile the endpoint out entirely.

Engineering notes live in [`docs/engineering/`](docs/engineering/): the incremental scan
feasibility study and an empirical FSEvents drop-rate measurement.

The size index in `~/.cleanx/index.json` expires entries after five minutes.
Each scan starts with an empty index and records its new measurements.

Benchmark (`./scripts/bench.sh`, global cache scope on a 500 GB SSD):

| Metric | Value |
| --- | --- |
| Scan time | ~3.5 s |
| Peak memory | ~41 MB |
| Items found | 9 |

Reproduce with your own disks:

```bash
SCAN_SCOPE=global ./scripts/bench.sh
SCAN_ROOT=~/Code SCAN_SCOPE=projects ./scripts/bench.sh
```

## Release verification

Release DMGs are built by GitHub Actions. Each release lists:

- **SHA-256** of the DMG — verify with `shasum -a 256 CleanX-<version>-Universal.dmg`
- **Signature status** — Apple Developer ID + notarized, or explicitly unsigned

An unsigned DMG will still launch (Gatekeeper may warn), so CI success alone does **not**
mean the build is notarized. Check the signature status in the release notes and run
`spctl -a -vv` / `codesign -dv --verbose=4` on the app before trusting it.

## Languages

The app follows the system language and can be switched at any time from the
sidebar (globe icon): **简体中文 / English**. All UI strings live in
`macos-app/Resources/Localization.json`.

Adding or changing a string:

```bash
python3 -I scripts/extract-strings.py   # collect new Chinese literals
# fill in the "en" value in scripts/translations-en.json, then merge
python3 -I scripts/check-localization.py # CI blocks untranslated strings
```

## Supply chain

`cargo deny` runs in CI and checks advisories, licenses, bans and sources (`deny.toml`).
CodeQL analyses both Swift and Rust on every push and weekly. The dependency audit
found and removed `chrono` (unmaintained) and upgraded `serde_json` past two advisories.

## Development

`macos-app/Version.xcconfig` is generated, not tracked. Run `./scripts/configure-version.sh`
once after cloning, before opening the Xcode project.

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
./scripts/coverage.sh
./scripts/bench.sh
```

See [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md) and [THREAT_MODEL.md](THREAT_MODEL.md).

## License

MIT. See [LICENSE](LICENSE).
