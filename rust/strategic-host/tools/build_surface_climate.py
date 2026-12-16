"""Reduce CRU CL 2.0 (New et al., 1961–90) land normals to a 0.5 degree grid.

Source files grid_10min_{pre,tmp,elv}.dat.gz from
https://crudata.uea.ac.uk/cru/data/hrg/tmc/ . Derived grid under ODbL 1.0.
Run with the input directory and output .rgba.zst as arguments.
"""
import gzip
from pathlib import Path
import sys

import numpy as np
import zstandard


def read(root, band, count):
    with gzip.open(root / f"grid_10min_{band}.dat.gz") as f:
        return np.loadtxt(f, usecols=range(count + 2), dtype=np.float64)


def build(root):
    rain = read(root, "pre", 12)
    temperature = read(root, "tmp", 12)
    elevation = read(root, "elv", 1)
    # The source bands have different coastal omissions and record order.
    def keys(band):
        return ((90-band[:, 0])*6).astype(int)*2160 + ((band[:, 1]+180)*6).astype(int)

    common, r, t = np.intersect1d(keys(rain), keys(temperature), return_indices=True)
    _, both, e = np.intersect1d(common, keys(elevation), return_indices=True)
    rain, temperature, elevation = rain[r[both]], temperature[t[both]], elevation[e]
    cells = ((90 - rain[:, 0]) * 2).astype(int)*720 + ((rain[:, 1] + 180)*2).astype(int)
    counts = np.bincount(cells, minlength=360*720)

    def mean(data):
        return np.bincount(cells, data, minlength=counts.size) / np.maximum(1, counts)

    # Remove the coarse terrain lapse rate before applying the local DEM.
    temp = mean(temperature[:, 2:].mean(axis=1))
    sea = temp + 6.5 * mean(elevation[:, 2])
    monthly = np.stack([mean(m) for m in rain[:, 2:].T], axis=1)
    annual = monthly.sum(axis=1)
    # Bounded moisture index and first harmonic of the wet season.
    moisture = annual / (annual + 22 * np.maximum(6, temp + 10))
    angle = np.arange(12) * np.pi / 6
    harmonic = monthly @ np.exp(1j*angle) / np.maximum(60, annual)
    grid = np.stack((moisture, (sea+45)/90, .5+.5*harmonic.real, .5+.5*harmonic.imag), axis=1)
    grid = grid.reshape(360, 720, 4)
    land = counts.reshape(360, 720) > 0
    # Extend the coastal samples for interpolation only. QWG owns shorelines.
    for _ in range(4):
        total = np.zeros_like(grid)
        n = np.zeros_like(land, dtype=int)
        for step, axis in ((1, 1), (-1, 1), (1, 0), (-1, 0)):
            valid = np.roll(land, step, axis)
            if axis == 0:
                valid[0 if step == 1 else -1] = False
            total += np.roll(grid, step, axis) * valid[:, :, None]
            n += valid
        fill = ~land & (n > 0)
        grid[fill] = total[fill] / n[fill, None]
        land |= fill
    grid[~land] = 0  # shader uses the latitude fallback on unobserved islands and ice
    return np.clip(np.rint(grid * 255), 0, 255).astype("u1").tobytes()


if __name__ == "__main__":
    data = build(Path(sys.argv[1]))
    Path(sys.argv[2]).write_bytes(zstandard.ZstdCompressor(level=12).compress(data))
