# VertiFins

**Breakaway vertical-side support fins for FDM 3D printing — built in Rust & WebAssembly.**

VertiFins is a 100% client-side browser studio that stabilizes tall, slender, curved, leaning, or small-footprint 3D prints by baking breakaway vertical-side support fins directly into STL or multi-body 3MF files. Inspired by the print-tested vertical sway brace and anchor fin geometry from [`gittrahan/support-fins`](https://github.com/gittrahan/support-fins) and Slant3D's designed-in fin methodology.

Nothing uploads to a server. All geometry math runs locally inside your browser via Rust compiled to WebAssembly.

## Features

- **Vertical-Side Support Fins**
  - **Sway braces**: edge-on tapered ribs standing perpendicular to upright walls (`±30°` lean, `>= 20 mm` height, depth `5–50%` of height, optional `60 mm` cap or uncapped).
  - **Anchor & Doorstop fins**: supports upright walls or upward-facing leaning backs up to `45°`, including short base anti-tip doorstops down to `5 mm` tall with depth up to `200%`.
  - **1 mm Z-banded curved contouring**: follows sculpted or curved vertical walls, lifts inner-edge jogs steeper than `45°`, and trims below overhanging ledges or `>45°` rollovers.
  - **Full-height Connected Line seam (default) & optional Breakaway Tines**: connects the fin to the wall with a continuous 1-extrusion-line (`~0.46 mm` on a `0.4 mm` nozzle) vertical seam ribbon embedded `0.20 mm` (`Wall overlap`) into the near wall with a thin-wall guard so it never pierces through. Classic 1-layer horizontal surface-kissing **Breakaway Tines** (snapped strictly to `first_layer_height + k * layer_height`) remain selectable.
  - **Slim, directly controllable thickness**: defaults to `0.84 mm` (2 walls) or `0.46 mm` (1 wall) on a `0.4 mm` nozzle with no hidden height thickening, plus an explicit `Fin thickness` override (`0.30–6.00 mm`) and wall-line presets (`1 / 2 / 3 / 4 / 6 / 8`).
  - **Bed feet & tall cross-ribs**: proportional flange feet trimmed automatically around flared bases (optional rounded corners), plus optional sheared outer cross-ribs for fins taller than `100 mm`.
- **Interactive Slicer Studio**
  - Orient models (free X/Y/Z rotation, `±90°` steps, click-to-lay-flat-on-face, auto-drop to build plate `z = 0`).
  - Smart wobble/tip stability scoring (bed contact area, center of mass, slenderness ratio, risk level, filament mass estimate) and multi-axis auto-placement (`>= 60°` bearing separation, up to 4 faces).
  - Live hover ghost preview (teal when valid, crimson with refusal reason when blocked), click-to-place Sway or Anchor/Doorstop fins, select fins for live per-fin overrides (including thickness), instant real-time slider updates (`on:input` preview + `on:change` undo commit), Undo/Redo (`Ctrl+Z` / `Ctrl+Shift+Z`).
  - **Z-Layer Clipping Inspector**: step layer-by-layer or jump straight to a contact/tine layer to visually inspect the continuous seam or 1-layer tine contact before exporting.
  - 5 built-in procedural demo models: *Tall Slender Blade*, *Gabled Fence-Post Cap*, *Leaning 30° Bracket*, *Curved Tapered Tower*, and *Narrow-Base Obelisk*.
- **Formats & Slicer Integration**
  - Import: Binary/ASCII **STL**, **OBJ**, **3MF** (automatically restores embedded VertiFins editable sessions), and **STEP (`.step` / `.stp`, AP203/AP214/AP242)** via a lazy-loaded OpenCASCADE WebAssembly worker (`0.01 mm` chord tolerance, automatic unit conversion to millimeters, and multi-body assembly picker).
  - Export: Binary **STL** and **Multi-body 3MF** (`unit="millimeter"`, Locked Assembly by default so slicers fuse perimeters, or Separate Objects; Bambu Studio / OrcaSlicer / PrusaSlicer 3 component assemblies or PrusaSlicer 2 named triangle ranges, optional separate tine material part, and embedded `Metadata/vertifins_session.json`).

## Calibration Guide

| Parameter | Default (PLA) | Notes |
| --- | --- | --- |
| Nozzle | `0.4 mm` | 1-wall fins = `0.46 mm` (single extruded line); 2-wall fins = `0.84 mm`. Select `1 / 2 / 3 / 4 / 6 / 8` wall lines or set an explicit **Fin thickness** (`0.30–6.00 mm`, `0` = Auto) with no hidden height thickening. |
| Contact mode | `Connected Line` | Full-height continuous 1-line seam ribbon embedded by **Wall overlap** (`0.20 mm` default, bisected against thin walls so it never pierces through). Switch to **Breakaway Tines** for sparse 1-layer tabs. |
| Layer height / First layer | `0.20 mm` / `0.20 mm` | Tines snap strictly onto `[first_layer + k * layer_h, first_layer + (k + 1) * layer_h]` so single-layer beads never split across two layers. |
| Breakaway gap | `0.20 mm` (`0.25 mm` PETG) | Standoff distance from the rib body's inner edge to the model wall (`0.00–0.80 mm`). |
| Brace depth | `15%` of height | Tapered from base depth (`min 8 mm`, capped at `60 mm` unless *Uncapped*) to a flat `4.0 mm` top edge. |
| Tine spacing | `6.0 mm` | Evenly spaced from `Grip from Z` up to the top in **Breakaway Tines** mode; short doorstops squeeze spacing to keep at least 3 tines (`>= 2 * layer_h`). |

> **3MF Notice in Bambu Studio / PrusaSlicer**: VertiFins exports pure millimeter geometry without overriding your printer/filament profile. The slicer's "geometry only / no config" notice is expected and harmless — slice with **slicer supports disabled**.

## OrcaSlicer Plugin (v2.5.4+)

VertiFins also ships as a native Rust-backed Python `.whl` plugin ([`crates/vertifins-orca`](crates/vertifins-orca/README.md)) bundling three capabilities in one package:

- **`VertiFins`** (top-level tab) — live build-plate monitor and local **`Start Live Bridge`** (`127.0.0.1:47123`) connecting the [Web Studio](https://pannawat2008.github.io/vertifins/) directly to OrcaSlicer with **1-click `Sync to Orca`**, **`Live`** realtime sync, and **`Pull`** from plate. Editing any geometry parameter in OrcaSlicer automatically overrides stale synced Web Studio fins so the next **Slice Plate** uses your updated settings.
- **`VertiFins Auto-Fins (Slice)`** (`SlicingPipeline` at `Step.posSlice`) — works on **OrcaSlicer v2.5.4 stable**. Defaults to **`Fuse Connected Line` (`fused`)**, unioning fin polygons directly into `regions[0].slices` so OrcaSlicer extrudes a continuous connected perimeter line from model into fin (`flush_zero` and `separate_wall` remain selectable). Uses synced Web Studio custom fins or auto-generated slim braces, feet, cross-ribs, and contact seams/tines.
- **`VertiFins Add Fins`** (`Script` / Speed Dial + right-docked panel) — analyzes stability, auto-syncs parameters to the slice pipeline, exports `.3mf` (locked assembly by default) + fins-only `.stl`, and calls `orca.host.tools.call("part_add", ...)` directly on **OrcaSlicer Nightly / 2.6+**.

**Windows Install (OrcaSlicer v2.5.4 Stable):**
1. Download **`vertifins_orca-0.3.0-cp312-cp312-win_amd64.whl`** from [GitHub Releases](https://github.com/Pannawat2008/vertifins/releases).
2. In OrcaSlicer open **File > Plugins** → click the arrow next to **Browse plugins** → **Install local plugin**, and choose the `.whl`.
3. Check **Activate** and confirm all three capabilities are enabled (`VertiFins`, `VertiFins Auto-Fins (Slice)`, `VertiFins Add Fins`).
4. For **1-click / realtime Web Studio sync**, open the **`VertiFins`** tab, click **`Start Live Bridge`**, then click **`Sync to Orca`** (or toggle **`Live`**) in the web app. Use **`Pull`** to load the active plate model into the browser.
5. For zero-click slice-time injection, enable **Advanced** mode and add `VertiFins Auto-Fins (Slice)` under **Process Preset > Others > Slicing Pipeline Plugin** (`slicing_pipeline_plugin`).
6. For 1-click Speed Dial access, press **`Space`**, search `VertiFins Add Fins`, and press **`Ctrl+B`** to pin it to **`Alt+1`**.

## Architecture

- `crates/vertifins-core`: Pure Rust geometry, BVH spatial queries, curved-strip tracing, fin builder, clash checks, stability solver, horizontal 2D slicing (`slice2d`), procedural samples, and STL/OBJ/3MF I/O. Zero browser dependencies.
- `crates/vertifins-web`: Leptos 0.8 (CSR) web UI compiled to WASM via Trunk, paired with a locally vendored Three.js 0.188 Z-up WebGL2 viewport (`web/viewport.js`) and lazy-loaded `occt-import-js@0.0.23` STEP Web Worker (`web/step.js`, `web/step_worker.js`).
- `crates/vertifins-orca`: Standalone PyO3 + Maturin Python wheel plugin (`cp312`) wrapping `vertifins-core` for OrcaSlicer v2.5.4+ (excluded from default Cargo workspace so web/Docker builds never need Python dev headers).

## Local Development

```bash
# Run geometry & 3MF round-trip tests
cargo test --workspace

# Check lints & formatting
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p vertifins-web --target wasm32-unknown-unknown -- -D warnings

# Install WASM target & Trunk, then build or serve
rustup target add wasm32-unknown-unknown
cargo install --locked trunk --version 0.22.3
trunk build --release --public-url "./"
trunk serve
```

## Docker

```bash
docker build -t vertifins .
docker run --rm -p 8080:8080 vertifins
```

## GitHub Pages Deployment

`.github/workflows/deploy.yml` builds the release WASM bundle with `--public-url "./"` and deploys `dist/` directly to GitHub Pages on every push to `main`.

## Credits & License

Licensed under the [MIT License](LICENSE). Designed-in breakaway fin dimensions and vertical sway-brace principles are credited to Slant3D and Matthew Trahan's [`gittrahan/support-fins`](https://github.com/gittrahan/support-fins).

STEP import uses [`occt-import-js`](https://github.com/kovacsv/occt-import-js) `0.0.23` (Open CASCADE compiled to WebAssembly), vendored unmodified under `crates/vertifins-web/vendor/occt-import-js-0.0.23/` under the **LGPL-2.1** license (see bundled `LICENSE.md`). It is only fetched when importing or dragging a file.
