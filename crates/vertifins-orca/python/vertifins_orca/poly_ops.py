"""2D polygon union and breakaway wall-clipping helpers using OrcaSlicer ExPolygon."""

from __future__ import annotations

import numpy as np


def _union_all_ex(polys: list) -> list:
    """Fold a list of ExPolygons into pairwise-disjoint ExPolygons via binary union_ex."""
    acc: list = []
    for cand in polys:
        if not cand.is_valid() or abs(cand.area()) <= 0:
            continue
        current = cand
        changed = True
        while changed:
            changed = False
            next_acc: list = []
            for other in acc:
                if changed:
                    next_acc.append(other)
                    continue
                merged = current.union_ex(other)
                if len(merged) == 1:
                    current = merged[0]
                    changed = True
                else:
                    next_acc.append(other)
            acc = next_acc
        acc.append(current)
    return acc


def _subtract_obstacles(fin_polys: list, obstacles: list) -> list:
    """Subtract every obstacle ExPolygon from every fin ExPolygon."""
    remaining = fin_polys
    for obs in obstacles:
        if not remaining:
            break
        next_remaining: list = []
        for fin in remaining:
            diff = fin.diff_ex(obs)
            next_remaining.extend(diff)
        remaining = next_remaining
    return remaining


def merge_and_clip_layer_fins(
    raw_loops: list[list[tuple[int, int]]],
    part_lslices: list,
    scale_per_mm: float,
    kiss_mode: str,
    host_mod,
) -> list:
    """Build valid disjoint fin ExPolygons for one layer and clip against part contours."""
    min_area_scaled = (0.05 * scale_per_mm) ** 2
    built: list = []

    for loop in raw_loops:
        if len(loop) < 3:
            continue
        arr = np.asarray(loop, dtype=np.int64)
        try:
            ex = host_mod.ExPolygon(arr)
        except Exception:
            continue
        if ex.area() <= 0:
            continue
        built.append(ex)

    if not built:
        return []

    merged = _union_all_ex(built)

    obstacles: list = []
    if kiss_mode == "separate_wall":
        pad = max(1, int(round(0.005 * scale_per_mm)))  # 5 um air gap keeps part wall unbroken
        for part_ex in part_lslices:
            try:
                expanded = part_ex.offset(pad)
                if expanded:
                    obstacles.extend(expanded)
                else:
                    obstacles.append(part_ex)
            except Exception:
                obstacles.append(part_ex)
    else:
        obstacles.extend(part_lslices)

    clipped = _subtract_obstacles(merged, obstacles) if obstacles else merged
    return [ex for ex in clipped if ex.area() >= min_area_scaled]


def apply_layer_fins(
    raw_loops: list[list[tuple[int, int]]],
    layer,
    region,
    scale_per_mm: float,
    kiss_mode: str,
    host_mod,
) -> bool:
    """Apply fin polygons onto a live OrcaSlicer layer in fused, flush_zero, or separate_wall mode."""
    min_area_scaled = (0.05 * scale_per_mm) ** 2
    built: list = []
    for loop in raw_loops:
        if len(loop) < 3:
            continue
        arr = np.asarray(loop, dtype=np.int64)
        try:
            ex = host_mod.ExPolygon(arr)
        except Exception:
            continue
        if ex.area() <= 0:
            continue
        built.append(ex)
    if not built:
        return False

    if kiss_mode == "fused":
        part_exes: list = []
        surfaces = getattr(region.slices, "surfaces", None)
        if surfaces:
            for surf in surfaces:
                src = getattr(surf, "expolygon", None)
                if src is None:
                    continue
                try:
                    cloned = host_mod.ExPolygon(src.contour, src.holes)
                    if cloned.is_valid() and abs(cloned.area()) > 0:
                        part_exes.append(cloned)
                except Exception:
                    continue
        if not part_exes:
            for src in layer.lslices():
                try:
                    cloned = host_mod.ExPolygon(src.contour, src.holes)
                    if cloned.is_valid() and abs(cloned.area()) > 0:
                        part_exes.append(cloned)
                except Exception:
                    continue
        merged = _union_all_ex(part_exes + built)
        merged = [ex for ex in merged if ex.area() >= min_area_scaled]
        if not merged:
            return False
        region.slices.set(merged, host_mod.SurfaceType.stInternal)
        layer.make_slices()
        return True

    fin_exes = merge_and_clip_layer_fins(
        raw_loops,
        layer.lslices(),
        scale_per_mm,
        kiss_mode,
        host_mod,
    )
    if not fin_exes:
        return False
    region.slices.append(fin_exes, host_mod.SurfaceType.stInternal)
    layer.make_slices()
    return True
