# VertiFins for OrcaSlicer (v2.5.4+ on Windows, macOS & Linux)

A native Rust-powered OrcaSlicer plugin wrapping `vertifins-core` (PyO3 + Maturin, CPython 3.12) with **three capabilities** in a single `.whl`:

1. **`VertiFins`** (top-level tab next to *Prepare / Preview / Device*) — always-visible studio dashboard with live build-plate monitoring (`on_lifecycle_event`), **Start Live Bridge** (`127.0.0.1:47123`) for **1-click & realtime Web Studio sync**, synced custom fin status, and **Sync Fins Now**.
2. **`VertiFins Auto-Fins (Slice)`** (`SlicingPipeline` at `Step.posSlice`) — works on **OrcaSlicer v2.5.4 stable**. Automatically injects your **synced Web Studio custom fins** (when present & size-matched) or auto-generated vertical braces, feet, cross-ribs, and 1-layer breakaway tines right before perimeter generation.
3. **`VertiFins Add Fins`** (`Script` / Speed Dial + right-docked Studio panel) — analyzes every printable object on the plate, syncs settings with the slicing pipeline, exports ready-to-import `.3mf` + fins-only `.stl` files, and on **OrcaSlicer Nightly / 2.6+** attaches fins directly to the object via `orca.host.tools.call("part_add", ...)`.

## Install on Windows (OrcaSlicer v2.5.4 Stable)

1. Download **`vertifins_orca-0.2.0-cp312-cp312-win_amd64.whl`** from the latest [GitHub Release](https://github.com/Pannawat2008/vertifins/releases).
2. Open OrcaSlicer → **File > Plugins**.
3. Click the dropdown arrow next to **Browse plugins** → **Install local plugin**.
4. Select `vertifins_orca-0.2.0-cp312-cp312-win_amd64.whl`.
5. Check **Activate** for the plugin and expand its row to verify all three capabilities are enabled:
   - `VertiFins` (top-level tab)
   - `VertiFins Auto-Fins (Slice)`
   - `VertiFins Add Fins`

## Usage

### Option A: 1-Click & Realtime Sync with VertiFins Web Studio (v2.5.4 Stable)
1. Click the **`VertiFins`** top-level tab in OrcaSlicer (next to *Prepare / Preview / Device*).
2. Click **`Start Live Bridge`** (binds locally to `127.0.0.1:47123` with CORS + Private Network Access headers).
3. Open [VertiFins Web Studio](https://pannawat2008.github.io/vertifins/) in your browser — the status dot beside **`Sync to Orca`** turns green automatically.
4. *(Optional)* Click **`Pull`** in the web app to load the active OrcaSlicer build-plate model right into the 3D viewport.
5. Design or auto-place fins, then click **`Sync to Orca`** once (or toggle **`Live`** on to push every fin edit automatically in real time).
6. Back in OrcaSlicer, click **Slice Plate** (with `VertiFins Auto-Fins (Slice)` enabled in **Process > Others > Slicing Pipeline Plugin**) — your exact custom web fins are injected into **Preview**. On **Nightly / 2.6+**, synced fins also attach directly in **Prepare** via `part_add`.

### Option B: Zero-Click Auto-Fins at Slice Time (v2.5.4 Stable)
1. Enable **Advanced** mode in OrcaSlicer.
2. In your **Process Preset > Others > Slicing Pipeline Plugin** (`slicing_pipeline_plugin`), add `VertiFins Auto-Fins (Slice)`.
3. Click **Slice Plate** — the fins and 1-layer breakaway tines appear directly in the **Preview** tab with real perimeters and toolpaths.
4. *(Optional)* Customize parameters in the **`VertiFins`** tab (auto-syncs live), docked panel, or **File > Plugins > vertifins-orca > Config**.

### Option C: 1-Click Speed Dial (`VertiFins Add Fins`)
1. Press **`Space`** to open Speed Dial, type `VertiFins Add Fins`.
2. Press **`Ctrl+B`** to pin it to your Favorites bar — now **`Alt+1`** launches it in one shortcut.
3. On **v2.5.4 stable**, it opens the docked **VertiFins** panel with stability diagnostics and exports `<model>_with_vertifins.3mf` and `<model>_vertifins_only.stl` to the plugin's `exports/` folder.
4. On **OrcaSlicer Nightly / 2.6+** (when `orca.host.tools` is present), it also calls `part_add` automatically to attach the fins directly as a part in **Prepare**.

## Development & Tests

```bash
uv venv .venv --python 3.12
uv pip install --python .venv/bin/python maturin numpy pytest
maturin build --release --manifest-path crates/vertifins-orca/Cargo.toml --interpreter .venv/bin/python --out /tmp/vertifins-wheels
uv pip install --python .venv/bin/python /tmp/vertifins-wheels/*.whl --force-reinstall
VERTIFINS_WHEEL_PATH=$(ls /tmp/vertifins-wheels/*.whl) .venv/bin/pytest crates/vertifins-orca/tests/test_orca_plugin.py -v
```

## License

MIT — uses `vertifins-core` from the [VertiFins](https://github.com/Pannawat2008/vertifins) repository.
