# TNTMesh

TNTMesh is a free, open-source desktop editor by TNTStudios for preparing 3D models for resin and FDM printing. It runs locally and works offline.

[Español (México)](README.es.md) · [Development](docs/development.md) · [Roadmap](ROADMAP.md)

![TNTMesh viewport with the sample figure split into two parts and a connector socket visible](docs/desktop-preview.jpg)

## Try the desktop preview

Download the Windows x64 installer or portable ZIP from [GitHub Releases](https://github.com/TNTStudiosn/TNTMesh/releases). For the portable edition, extract the whole archive and run `TNTMesh.exe`. Preferences are stored in the extracted folder's `Data` directory.

1. Import a binary or ASCII STL. Coordinates are interpreted as millimeters. You can also try the included sample figure.
2. Select a printer and inspect its build volume. Use **Transform** to set position, rotation, scale, or an exact target height.
3. Choose **Cut** and drag a line in the viewport, or enter an axis and position. Apply the cut to generate two closed sides and preserve the source in the project.
4. Choose **Connector** and click a cut surface, or use the cut center. Set the pin dimensions and clearance per side, then apply.
5. Use **Inspect** to validate the visible solids. The assembly slider separates the pieces in the viewport while retaining their export positions.
6. Save the self-contained `.tntmesh` project, or export the visible pieces as separate binary STL files for your slicer.

Right-drag to orbit, middle-drag to pan, and scroll to zoom. The viewport toolbar provides front, right, top and isometric views.

Starting with alpha 3, switch from **Assembly** to **Print layout** to orient parts for printing. Choose the printer and minimum gap, then use **Auto arrange** to place the visible pieces across one or more beds. Select a part to adjust its position and rotation or move it to another bed. Bed exports write only the active bed's pieces using their print positions. The layout check uses rectangular footprints and the printer's nominal volume. Check supports and toolpaths in your slicer.

Use **Calibration Lab** to export a reference pin and labeled sockets as STLs. Print them upright, test the fit, and record the result. Choose **Use printer and material in project** to apply the measured clearance to new vertical connectors with the same shape, width, length and axial clearance.

Starting with alpha 6, choose **Dimensional accuracy** in Calibration Lab to export an engraved XYZ coupon. Align the X and Y marks with the slicer axes. After printing and finishing, use calipers to measure across each marked arm and the height of the center. Enter any measured axes to record the difference from the nominal size for that printer and material.

Starting with alpha 4, select a part in **Print layout** and use **Print assignment** to set its printer, material and color. Parts without a printer or material assignment use the project defaults. Open **Grouping and defaults** to group by material, color and 25 mm bands on each axis. **Auto arrange** separates printers into different beds and uses each printer’s build volume.

**Export bed → 3MF file** saves each closed solid as a separate object in one file. The file retains positions on the bed, names, material labels and preview colors. **Export** in the Assembly workspace preserves the relative positions of the assembled parts. Choose **STL pieces** for separate geometry files. Select the print process settings in your slicer.

Starting with alpha 5, **Printers** opens the printer manager. Create an FDM or resin profile or duplicate a factory profile. Set its build volume, bed shape, origin, margins and any excluded regions. Save the profile, then choose **Use in project** to apply it to the open project or **Make default** to use it in new projects. Profiles assigned to a project are saved with it. The **Print assignment** panel also lists these profiles for individual parts.

Select a part with a bed warning and use **Fit to printer** to try right-angle orientations at its current size. The tool can place the selected part on an empty bed. The assembly and other parts keep their positions.

Open **Materials** and choose a resin or filament template. Enter your product's properties and save the profile. Use it as the project default or pick it under **Saved materials** in a part's print assignment. Saved projects retain the assigned properties when you edit the library. The material's preview color appears in the viewport and on 3MF exports unless the part has a custom color. In **Calibration Lab**, select the saved material before recording fits to view the measurements in its profile. Dimensional compensation and minimum wall thickness are recorded as reference values.

**Text and SVG** creates a separate extrusion or applies **Raised**, **Engraved**, or **Inlay** to a surface you select on a model. Apply the design before cutting the model. Inlaid designs export as a separate part alongside the modified model.

Starting with alpha 6, use **Shapes** to start a project with a box, sphere, cylinder, cone, torus, prism, pyramid, capsule, tube, ring, plate, or rounded box. Enter its dimensions and choose **Add shape** to create a closed mesh on the bed. Use **Transform** to position it and **Export** to save it as a printable part.

Open **Boolean** and choose two visible, closed solids. **Divide target** splits the target into the volume inside the tool and the volume outside it. **Extract shared region** also keeps any volume outside the target from the tool. Use **Preview operation** to inspect the result, then select a result name to isolate it. After **Apply operation**, the resulting pieces are visible and the project retains both original meshes.

In the development build, select a model in **Transform** and use **Duplicate** to place a copy beside it. Open **Pattern** to place more copies. Linear patterns use a step along X, Y and Z. Circular patterns use a pivot, an axis and a sweep. With a 360° sweep, the original occupies one position in the circle. Each copy can be moved independently.

TNTMesh creates recovery copies of unsaved edits. After an unexpected exit, choose a copy at startup or open **Project → Recover unsaved project**. A recovered project opens as an unsaved copy.

This is an early Windows x64 preview. Cutting and connectors work on closed, consistently oriented solids. Starting with alpha 3, a cut can have multiple cylindrical or hexagonal connectors. Physical fit depends on the printer, material and process settings.

## Build from source

Install stable Rust, the MSVC C++ build tools, a Windows SDK and CMake. Then run:

```powershell
cargo run --locked --release -p tntmesh-app
```

The source is licensed under [GPL-3.0-or-later](LICENSE).
