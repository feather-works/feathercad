# FeatherCAD

[![Discord](https://img.shields.io/badge/Discord-Maragon.Dev-5865F2?logo=discord&logoColor=white)](https://discord.gg/b4Epb4eSSH)

**2D CAD of the FeatherWorks suite, written entirely in Rust.** Alpha: still in development.

## Download

| System | File | How to install |
|---|---|---|
| **Windows 10/11** | [feathercad-windows-x64.exe](https://github.com/feather-works/feathercad/releases/latest/download/feathercad-windows-x64.exe) | run it (no installer) |
| **Linux** (Ubuntu 22.04+, Debian 12+, Mint 21+…) | [feathercad-linux-amd64.deb](https://github.com/feather-works/feathercad/releases/latest/download/feathercad-linux-amd64.deb) | `sudo apt install ./feathercad-linux-amd64.deb` |
| **Linux** (any distribution, no administrator) | [feathercad-linux-x86_64.tar.gz](https://github.com/feather-works/feathercad/releases/latest/download/feathercad-linux-x86_64.tar.gz) | extract it and run `sh instalar.sh` (installs to `~/.local`; this is the package the FeatherWorks Launcher uses) |

## Formats

- **`.dxf`**: the universal exchange format. Opens R12 and R2000+ files (R13/R14 are read as R2000); saves R2004 (`AC1018`), which keeps hatches, images, exact colors, lineweights, layer transparency and groups. R12 (`AC1009`) is still there for old programs (Output › Save DXF R12). Either way it tells you what the file would lose before writing it. Checked with ezdxf and the ODA File Converter; not yet opened in AutoCAD.
- **`.fcdz`**: FeatherCAD's own format.
- **PDF**: vector export, one page per sheet, drawn as the app shows it.

## Agents (MCP)

`feathercad-mcp` is an MCP server with 62 `cad_*` tools: open and save drawings, layers, entities, blocks, hatches,
title blocks, sheets, counts and analysis, and undo.

## Code

| Folder | What |
|---|---|
| `crates/feathercad-core` | engine: geometry, document, snap, command line, drawing frame |
| `crates/feathercad-io` | `.dxf`, `.fcdz`, PDF |
| `crates/feathercad-mcp` | MCP server |
| `crates/feathercad-ponte` | single command dispatch between the interface and the engine |
| `crates/feathercad` | the app: native interface ([pelicano](https://github.com/feather-works/pelicano)); texts in `idiomas/` |

## Build

```bash
cargo run --release --manifest-path crates/feathercad/Cargo.toml   # the app
scripts/deb-linux.sh                                              # Linux .deb/.tar.gz built on Ubuntu 22.04 (podman)
```

Internal notes (in Portuguese) live in `docs/`: interface, shortcuts, DXF reference and feature plan.

License: GPL-3.0.
