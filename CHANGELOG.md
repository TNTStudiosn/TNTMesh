# Changelog

## Unreleased

- Added object duplication and linear and circular patterns. Copies keep their original material assignment and get independent transforms and print placements.

## 0.1.0-alpha.6

- Added a labeled XYZ calibration coupon with a configurable nominal size and separate axis measurements by printer and material.
- Added twelve printable primitives with editable dimensions and wall thickness checks for annular shapes.
- Added union, difference, intersection, solid division and shared-region extraction, with isolated previews and project history for both operands and the resulting pieces.

## 0.1.0-alpha.5

- Added a printer manager with factory presets, editable FDM and resin profiles, favorites, a default for new projects, and JSON import and export.
- Added rectangular and circular bed checks, side and top margins, excluded regions, and profile-based origins for STL. Projects retain copies of their custom printer settings.
- Added per-part printer fitting across right-angle orientations, with a separate bed when needed.
- Added reusable resin and filament profiles with density, price, color, connector clearance, dimensional compensation and minimum wall thickness. Projects and parts retain the settings they were assigned.
- Added material compatibility checks to print beds and linked measured connector fits to saved material profiles.

## 0.1.0-alpha.4

- Added per-part printer, material and color assignments. Automatic layout uses each assigned printer's volume and can group beds by material, color and 25 mm dimension bands.
- Added multicomponent 3MF export for the active print bed, the assembly, or a selected part. The archive preserves dimensions, names, material labels and preview colors.

## 0.1.0-alpha.3

- Added mesh topology inspection, viewport highlights for problem edges, and cleanup of exact duplicate vertices and faces and zero-area triangles.
- Added repeated pin-and-socket placement on a cut, with spacing checks between existing and proposed cavities.
- Added an independent print workspace with automatic arrangement over multiple beds, manual placement and rotation, footprint clearance checks, and STL export per bed.

## 0.1.0-alpha.2

- Added printable multilingual text and SVG outlines, with standalone extrusion and surface placement for relief, engraving and inlays.
- Added cancellation for background imports, validation, and geometry edits. Canceled edits leave the active project intact.
- Added automatic recovery copies and a project recovery dialog for unsaved work.

## 0.1.0-alpha.1

- Added the native Windows desktop editor with English and Mexican Spanish UI.
- Added binary and ASCII STL import, printer volumes, and exact transforms.
- Added planar splitting, round and hexagonal pin-and-socket connectors, and solid validation.
- Added an assembly preview, atomic project saves, undo and redo, and separate binary STL exports.
- Added printable vertical calibration kits with a reference pin and labeled sockets.
- Added local fit measurements by printer, material and connector dimensions. Matching vertical connectors use the measured clearance by default.
- Added a Windows x64 setup program and a portable ZIP with optional local preferences.
