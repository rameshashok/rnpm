# rnpm

A fast, npm-compatible package manager written in Rust.

## Features

- **Fast** — parallel package downloads using async Rust
- **npm-compatible** — reads and writes standard `package.json` and `package-lock.json` (v3)
- **Platform-aware** — correctly handles optional native dependencies (e.g. `@rollup/rollup-win32-x64-msvc`) by filtering on `os` and `cpu` fields
- **Bin shims** — generates `.cmd` and shell shims in `node_modules/.bin` for packages with `bin` entries
- **Colored output** — spinners, progress indicators, and styled terminal output

## Installation

### Prerequisites

- [Rust](https://rustup.rs) 1.70+

### Build from source

```sh
git clone https://github.com/rameshashok/rnpm.git
cd rnpm
cargo build --release
```

The binary will be at `target/release/rnpm.exe` (Windows) or `target/release/rnpm` (macOS/Linux).

Add it to your PATH to use it globally.

## Usage

### Install dependencies

Reads `package.json` and installs all `dependencies` and `devDependencies`:

```sh
rnpm install
```

### Add packages

```sh
rnpm add react react-dom
rnpm add -D vite @vitejs/plugin-react   # save as devDependencies
rnpm i lodash@4.17.21                   # specific version
```

### Remove packages

```sh
rnpm remove lodash
rnpm rm react react-dom
```

### Run scripts

```sh
rnpm run build
rnpm run dev
rnpm run test -- --watch               # pass extra args
```

### Initialize a new project

```sh
rnpm init
rnpm init --dir ./my-app
```

## Project Structure

```
crates/
├── cli/        # Entry point, command parsing (clap), terminal UI (indicatif, console)
├── registry/   # npm registry HTTP client, packument deserialization
├── resolver/   # Dependency resolution with semver matching, platform filtering
├── installer/  # Parallel tarball download and extraction, .bin shim generation
└── lockfile/   # package-lock.json (v3) read/write
```

## How it works

1. **Resolve** — fetches packuments from `registry.npmjs.org` and resolves the full dependency tree using semver. Optional dependencies are filtered by `os`/`cpu` fields to only install platform-compatible packages.
2. **Install** — downloads and extracts tarballs in parallel into `node_modules/`.
3. **Shims** — creates `.cmd` (Windows) and shell shims in `node_modules/.bin` for any package with a `bin` field.
4. **Lockfile** — writes a `package-lock.json` v3 compatible lockfile.

## License

MIT
