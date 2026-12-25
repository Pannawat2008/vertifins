"""Mesh extraction from OrcaSlicer host ModelObject / PrintObject graphs."""

from __future__ import annotations

import numpy as np


def _collect_volume_tris(model_obj, base_matrix: np.ndarray, extra_flip: bool = False) -> bytes:
    """Extract all printable model-part triangles transformed by `base_matrix @ vol.matrix()`."""
    chunks: list[np.ndarray] = []
    for vol in model_obj.volumes():
        if not vol.is_model_part():
            continue
        mesh = vol.mesh()
        if mesh.is_empty():
            continue
        verts = np.asarray(mesh.vertices(), dtype=np.float64)
        tris = np.asarray(mesh.triangles(), dtype=np.int32)
        if verts.size == 0 or tris.size == 0:
            continue

        vm = np.asarray(vol.matrix(), dtype=np.float64)
        mat = base_matrix @ vm
        hom = np.empty((verts.shape[0], 4), dtype=np.float64)
        hom[:, :3] = verts
        hom[:, 3] = 1.0
        world = (hom @ mat.T)[:, :3]

        det = float(np.linalg.det(mat[:3, :3]))
        if extra_flip ^ (det < 0.0):
            tris = tris[:, [0, 2, 1]]

        tri_coords = world[tris]  # (M, 3, 3) float64
        chunks.append(np.ascontiguousarray(tri_coords, dtype="<f8"))

    if not chunks:
        return b""
    combined = chunks[0] if len(chunks) == 1 else np.ascontiguousarray(np.concatenate(chunks, axis=0))
    return combined.tobytes()


def extract_print_object_tris(print_obj) -> bytes:
    """Extract transformed triangles for a `SlicingPipeline` PrintObject in print/slice space."""
    trafo = np.asarray(print_obj.trafo(), dtype=np.float64)
    return _collect_volume_tris(print_obj.model_object(), trafo, extra_flip=False)


def extract_model_object_tris(model_obj, instance_idx: int = 0) -> tuple[bytes, list[float] | None]:
    """Extract world-space triangles and inverse instance 4x4 matrix for a live ModelObject."""
    inst = model_obj.instance(instance_idx)
    inst_mat = np.asarray(inst.matrix(), dtype=np.float64)
    tris_bytes = _collect_volume_tris(
        model_obj,
        inst_mat,
        extra_flip=False,
    )
    inv_flat: list[float] | None = None
    try:
        inv_mat = np.linalg.inv(inst_mat)
        inv_flat = [float(x) for x in inv_mat.reshape(16)]
    except np.linalg.LinAlgError:
        inv_flat = None
    return tris_bytes, inv_flat


def compute_lslices_ref_center(layers, unscale_fn) -> tuple[float, tuple[float, float]] | None:
    """Compute `(slice_z, (cx_mm, cy_mm))` from the middle non-empty sliced layer for alignment."""
    non_empty = [layer for layer in layers if len(layer.lslices()) > 0]
    if not non_empty:
        return None
    mid = non_empty[len(non_empty) // 2]
    min_x: float | None = None
    max_x: float | None = None
    min_y: float | None = None
    max_y: float | None = None

    for ex in mid.lslices():
        arr = np.asarray(ex.contour.as_array(), dtype=np.float64)
        if arr.size == 0:
            continue
        lx0, ly0 = float(arr[:, 0].min()), float(arr[:, 1].min())
        lx1, ly1 = float(arr[:, 0].max()), float(arr[:, 1].max())
        min_x = lx0 if min_x is None else min(min_x, lx0)
        max_x = lx1 if max_x is None else max(max_x, lx1)
        min_y = ly0 if min_y is None else min(min_y, ly0)
        max_y = ly1 if max_y is None else max(max_y, ly1)

    if min_x is None or max_x is None or min_y is None or max_y is None:
        return None
    cx = float(unscale_fn(int(round(0.5 * (min_x + max_x)))))
    cy = float(unscale_fn(int(round(0.5 * (min_y + max_y)))))
    return float(mid.slice_z), (cx, cy)
