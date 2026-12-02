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

The preview writes an eight-byte versioned header followed by zlib-compressed JSON. Projects store input and derived meshes, transforms, printer and material selection, cut relationships, and the exact connector dimensions used. Schema 4 adds per-part print assignments and project grouping options. It reads schemas 1–3. Schema 3 added print clearance and layout, and schema 2 added multiple connectors per cut. Earlier releases require their corresponding project schema. Calibration measurements are stored in the application preferences. A same-directory temporary file is flushed before replacing the destination. Project loading bounds both on-disk and decompressed sizes and checks indices, dimensions, object IDs and relationships. The preview schema may change before 1.0.

3MF exports use millimeters and the [3MF Core Specification](https://github.com/3MFConsortium/spec_core/blob/master/3MF%20Core%20Specification.md). Each visible part is a separate build item. Bed exports translate the centered workspace coordinates to the front-left bed origin. Assembly exports apply a common translation to bring negative coordinates into the positive octant. Base material resources store labels and display colors. The output is streamed into a temporary archive and promoted to the destination after a successful write.

Recovery uses the same atomic writer in a background thread. The first checkpoint is scheduled after three seconds of unsaved work. Further writes are spaced at least fifteen seconds apart and run only when the revision changes. Copies live in the app-data recovery folder, or in `Data/Recovery` for portable builds. A per-session file lock excludes active or already claimed copies. An explicit save or discard removes the corresponding copy. Changes newer than the last completed checkpoint may be lost after a sudden exit.
