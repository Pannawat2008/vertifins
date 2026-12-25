# VertiFins for OrcaSlicer (v2.5.4+ on Windows, macOS & Linux)

A native Rust-powered OrcaSlicer plugin wrapping `vertifins-core` (PyO3 + Maturin, CPython 3.12) with **two capabilities** in a single `.whl`:

1. **`VertiFins Auto-Fins (Slice)`** (`SlicingPipeline` at `Step.posSlice`) — works today on **OrcaSlicer v2.5.4 stable**. Automatically injects vertical braces, feet, cross-ribs, and 1-layer breakaway tines into layer slices right before perimeter generation.
2. **`VertiFins Add Fins`** (`Script` / Speed Dial + right-docked Studio panel) — analyzes every printable object on the plate, syncs settings with the slicing pipeline, exports ready-to-import `.3mf` + fins-only `.stl` files, and on **OrcaSlicer Nightly / 2.6+** attaches fins directly to the object via `orca.host.tools.call("part_add", ...)`.

## Install on Windows (OrcaSlicer v2.5.4 Stable)

1. Download **`vertifins_orca-0.1.0-cp312-cp312-win_amd64.whl`** from the latest [GitHub Release](https://github.com/Pannawat2008/vertifins/releases).
2. Open OrcaSlicer → **File > Plugins**.
3. Click the dropdown arrow next to **Browse plugins** → **Install local plugin**.
4. Select `vertifins_orca-0.1.0-cp312-cp312-win_amd64.whl`.
5. Check **Activate** for the plugin and expand its row to verify both capabilities are enabled:
   - `VertiFins Auto-Fins (Slice)`
   - `VertiFins Add Fins`

## Usage

### Option A: Zero-Click Auto-Fins at Slice Time (v2.5.4 Stable)
1. Enable **Advanced** mode in OrcaSlicer.
2. In your **Process Preset > Others > Slicing pipeline plugins** (`slicing_pipeline_plugin`), add `VertiFins Auto-Fins (Slice)`.
3. Click **Slice Plate** — the fins and 1-layer breakaway tines appear directly in the **Preview** tab with real perimeters and toolpaths.
4. *(Optional)* Customize parameters in **File > Plugins > VertiFins > Config**, or via the docked panel's **Save (Sync to Slice)** button.

### Option B: 1-Click Speed Dial (`VertiFins Add Fins`)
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
