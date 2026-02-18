# mdserve

A lightweight markdown server with live reload. Serves a directory of markdown files as styled HTML in your browser, automatically refreshing when files change.

## Features

- **Live reload** - WebSocket-based auto-refresh on file changes
- **Auto browser open** - Opens the server URL automatically on start
- **Gitignore support** - Respects `.gitignore` when scanning for files
- **Beautiful styling** - Tailwind CSS + Typography plugin for clean, readable pages
- **Markdown extensions** - Tables, footnotes, strikethrough, and task lists
- **File watcher** - Detects create, modify, and delete operations with debouncing
- **Ephemeral port** - Automatically finds an available port

## Installation

### Homebrew (macOS)

```bash
brew tap fabiodcorreia/tap
brew install mdserve
```

### Build from source

```bash
git clone https://github.com/fabiodcorreia/mdserve.git
cd mdserve
cargo build --release
```

The binary will be available at `target/release/mdserve`.

## Usage

```bash
mdserve <directory>
```

Example:

```bash
mdserve ./docs
```

This will:

1. Scan the directory for `.md` files
2. Start a local HTTP server on an ephemeral port
3. Open your browser to the index page
4. Watch for file changes and auto-reload connected pages

### Index Page

The root URL shows a list of all discovered markdown files with their relative paths. Click any file to view its rendered HTML.

## License

AGPL-3.0-or-later

## Releasing

1. Update version in `Cargo.toml`
2. Run `make release` (requires `make setup-targets` once)
3. Tag and push:
   ```bash
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```
4. Create GitHub release and upload `dist/*.tar.gz`
5. Update `homebrew-tap` formula with checksums from `dist/sha256sums.txt`

