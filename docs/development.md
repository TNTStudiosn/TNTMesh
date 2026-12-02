# Development

## Windows x64

Use the MSVC Rust toolchain, Visual Studio Build Tools with Desktop development with C++, a Windows SDK, and CMake on `PATH`. CMake can be provided by Visual Studio. The shipped editor uses a wgpu graphics adapter.

```powershell
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release -p tntmesh-app
```

The executable is `target/release/TNTMesh.exe`. To open a file from Explorer or a terminal, pass an STL or `.tntmesh` path as the first argument.

## Windows packages

```powershell
$tools = ./scripts/release-tools.ps1
$env:Path += ';' + ($tools -join ';')
cargo deny --locked check advisories licenses sources
cargo build --locked --release -p tntmesh-app
./scripts/package-windows.ps1
```

The `dist` folder contains the per-user setup, portable ZIP, and SHA-256 manifest. The installed app saves preferences in the Windows application-data folder. The ZIP includes `portable.flag` to save preferences beside the executable. CI checks packaging, registration, and uninstallation under a disposable Windows account. Alpha packages are unsigned and distributed without an in-app updater.

## Architecture

`tntmesh-core` contains geometry, transforms and file I/O. It can be built and tested without a window or GPU. It uses 64-bit geometry and shared immutable meshes for undo snapshots. `tntmesh-app` contains the editor, desktop dialogs, preferences, localization, background tasks and the GPU viewport.

The preview uses [eframe and egui](https://docs.rs/eframe/0.33.3/eframe/) with [wgpu](https://docs.rs/wgpu/27.0.1/wgpu/). eframe provides input, native windowing, accessibility integration and render callbacks for custom drawing. [Iced](https://docs.rs/iced/) was evaluated for its message-based layout and task model. eframe is the initial choice for direct integration with the 3D viewport.

The preview uses [Manifold](https://github.com/elalish/manifold) through its [Rust bindings](https://docs.rs/manifold-csg/0.4.2/manifold_csg/) for solid booleans and plane splits. It reports mesh topology errors and provides a 64-bit mesh interface. [Parry](https://docs.rs/parry3d-f64/) is a candidate for spatial queries and picking. A broader head-to-head benchmark and stress testing are pending. Current tests cover the selected kernel's cut, connector, STL and project round trip, including volume and dimensional conservation.

The nominal build volumes come from the manufacturer. [Elegoo Mars 5 Ultra](https://www.elegoo.com/pages/elegoo-mars-5-series) · [Bambu Lab A1 mini](https://cdn1.bambulab.com/documentation/quick-start-f507128172bdf/Quick%20start%20guide%20-%20A1%20mini-EN.pdf)

Text uses [HarfRust](https://github.com/harfbuzz/harfrust) for shaping and outline extraction. SVG uses [usvg](https://github.com/linebender/resvg) with networking and external file resolution disabled. Both feed the same Manifold cross-section and extrusion code. Surface tools sample the selected tangent region and run a solid validation and wall check before replacing the visible model.

The mesh inspector checks triangle connectivity after exact coordinate welding. It counts open and nonmanifold edges, inconsistent edge orientation, disconnected components, duplicates, and zero-area faces. The viewport displays a bounded sample of affected edges. Cleanup copies the mesh, removes exact duplicates and zero-area faces, and keeps the original in the project. This check does not certify self-intersection, wall thickness, or printability.

## File format

The preview writes an eight-byte versioned header followed by zlib-compressed JSON. Projects store input and derived meshes, transforms, printer and material selection, cut relationships, and the exact connector dimensions used. Schema 8 records pattern parameters and object relationships. Schema 7 records Boolean operands and derived objects. Schema 6 embeds assigned material profiles, and schema 5 adds printer presets and custom printer snapshots. The loader reads schemas 1–8 and writes the earliest supported format for the features used, starting with schema 4. Schema 4 added print assignments and grouping, schema 3 added print layout, and schema 2 added multiple connectors per cut. Local printer and material libraries and calibration measurements reside in application preferences. A same-directory temporary file is flushed before replacing the destination. Project loading bounds both on-disk and decompressed sizes and checks indices, dimensions, object IDs and relationships. The preview schema may change before 1.0.

Boolean operations use the assembly transforms of two visible objects. Results inherit the target's print assignment, except the tool exterior from extraction, which inherits the tool's assignment. The preview computes against an immutable project snapshot. Applying it records one undo entry and retains both operands as hidden objects. Volume division and extraction use [Manifold split](https://manifoldcad.org/docs/html/classmanifold_1_1_manifold.html) to return adjacent closed regions.

Pattern copies share immutable geometry in memory and retain independent transforms, print placements, and display state. While loading a project, copies with identical geometry resume sharing the source mesh. The viewport uploads shared geometry once and maintains a separate draw transform for each copy.

3MF exports use millimeters and the [3MF Core Specification](https://github.com/3MFConsortium/spec_core/blob/master/3MF%20Core%20Specification.md). Each visible part is a separate build item. Bed exports translate the centered workspace coordinates to the front-left bed origin. Assembly exports apply a common translation to bring negative coordinates into the positive octant. Base material resources store labels and display colors. The output is streamed into a temporary archive and promoted to the destination after a successful write.

### Printer profiles

Profile JSON stores a `version` and a `profile` object. Physical values ending in `_um` are integer micrometers. Each excluded rectangle is measured from the front-left corner of the bed envelope. The workspace stores centered XY coordinates internally. STL exports from a print bed use the profile origin. 3MF bed exports always use the front-left origin. Circular bed checks use the corners of each part's bounding box. Compensation and minimum wall values are retained as process references.

- Elegoo presets use the volumes and XY resolutions for [Mars 4 Ultra](https://us.elegoo.com/products/elegoo-mars-4-ultra-msla-resin-3d-printer-with-9k-mono-lcd), [Mars 5 series](https://eu.elegoo.com/en-ie/pages/elegoo-mars-5-series), [Saturn 4 Ultra 12K](https://www.elegoo.com/pages/elegoo-saturn-4-ultra), and [Saturn 4 Ultra 16K](https://us.elegoo.com/products/saturn-4-ultra-16k-10inch-monochrome-lcd-resin-3d-printer).
- Creality presets use official data for [Ender-3 V3](https://www.creality.com/products/creality-ender-3-v3), [Ender-3 V3 SE](https://cdn.creality.com/ow/official/283c1cdf-77de-4b47-84ec-125f394bf543.pdf#page=24), and [Ender-3 V3 KE](https://cdn.creality.com/ow/official/8b3ce46c-754d-4a8c-b5c2-8003b9f5e374.pdf#page=24).
- Bambu presets use the [A1](https://cdn1.bambulab.com/documentation/quick-start-b7f4999004153/Quick%20start%20guide-A1-German%20Version.pdf#page=22), [A1 mini](https://cdn1.bambulab.com/documentation/quick-start-f507128172bdf/Quick%20start%20guide%20-%20A1%20mini-EN.pdf#page=14), and [P1S](https://cdn1.bambulab.com/documentation/quick-start-59b0cefdc0fc4/P1S/English%20version-Quick%20Start%20Guide%20for%20P1S.pdf#page=13) guides. The P1S front-left exclusion comes from the [Bambu Studio factory profile](https://github.com/bambulab/BambuStudio/blob/master/resources/profiles/BBL/machine/Bambu%20Lab%20P1S%200.4%20nozzle.json).
- Additional data comes from the manufacturer specifications for [Anycubic Photon Mono](https://store.anycubic.com/blogs/3d-printing-guides/anycubic-photon-m3-vs-photon-mono) and [Prusa MK4S](https://www.prusa3d.com/product/original-prusa-mk4s-3d-printer/).

Recovery uses the same atomic writer in a background thread. The first checkpoint is scheduled after three seconds of unsaved work. Further writes are spaced at least fifteen seconds apart and run only when the revision changes. Copies live in the app-data recovery folder, or in `Data/Recovery` for portable builds. A per-session file lock excludes active or already claimed copies. An explicit save or discard removes the corresponding copy. Changes newer than the last completed checkpoint may be lost after a sudden exit.
