"""Sample the formal WWOWAT01 water pack at district terrain pixel centers."""

from pathlib import Path

import numpy as np


_ROWS, _COLUMNS = 128, 256
_CENTERS = (np.arange(64) + 0.5) * (65472 / 64)
_X = _CENTERS.reshape(8, 8)


def land_at(source, lon: float, lat: float) -> bool:
    """Resolve a subpixel district's interior point against the original geometry."""
    x = (lon + 180) % 360 * _COLUMNS / 360
    y = min(np.nextafter(float(_ROWS), 0), (90 - lat) * _ROWS / 180)
    page = int(y) * _COLUMNS + int(x)
    source.seek(8 + (_ROWS * _COLUMNS + 1) * 8 + page)
    kind = source.read(1)[0]
    if kind:
        return kind == 1
    source.seek(8 + page * 8)
    start, end = map(int, np.frombuffer(source.read(16), "<u8"))
    source.seek(start)
    words = np.frombuffer(source.read(end - start), "<u4")
    px = (x % 1) * 65472
    py = min(1 - 2**-52, 1 - y % 1) * 65472
    band = int(py * 64 / 65472)
    entry = int(words[band // 8 * 8 + int(px * 8 / 65472)])
    if entry <= 3:
        return entry == 1
    cell = words[entry - 4:]
    a, b, flag = cell[cell[1 + band % 8]:cell[2 + band % 8]].reshape(-1, 3).T
    lo, hi = a >> 16, b >> 16
    active = (lo <= py) & (py < hi)
    ax, bx = (a[active] & 65535).astype(float), b[active] & 65535
    hit = px < ax + (bx - ax) * (py - lo[active]) / (hi[active] - lo[active])
    bits = int(cell[0] ^ np.bitwise_xor.reduce(flag[active][hit]))
    return not (bits >> 4 or bits & 8 or not bits & 4 and (bits & 2 or not bits & 1))


def _sample_page(payload: bytes) -> np.ndarray:
    """Vectorized water_payload_cells and water_samples from build_natural_terrain."""
    if len(payload) < 64 * 4 or len(payload) % 4:
        raise ValueError("Invalid water page envelope")
    words = np.frombuffer(payload, dtype="<u4")
    entries = words[:64].astype(np.int64)
    if np.any(entries == 0):
        raise ValueError("Missing water cell class")
    cells = np.flatnonzero(entries > 3)
    values = np.broadcast_to(entries.astype(np.uint8)[:, None, None], (64, 8, 8)).copy()
    if cells.size:
        start = entries[cells] - 4
        if np.any((start < 64) | (start + 10 > words.size)):
            raise ValueError("Invalid water cell pointer")
        offsets = words[start[:, None] + np.arange(1, 10)].astype(np.int64)
        sizes = np.diff(offsets, axis=1)
        if (np.any(offsets[:, 0] != 10) or np.any(start + offsets[:, -1] > words.size)
                or np.any((sizes < 0) | (sizes % 3 != 0))):
            raise ValueError("Invalid water band offsets")

        # One center row per band. Expand the ragged edge lists in band order.
        counts = sizes.ravel() // 3
        band = np.repeat(np.arange(counts.size), counts)
        first = (start[:, None] + offsets[:, :-1]).ravel()
        edge = first[band] + 3 * (np.arange(band.size) - (counts.cumsum() - counts)[band])
        a, b = words[edge], words[edge + 1]
        lo, hi = a >> 16, b >> 16
        cell = cells[band // 8]
        y = _CENTERS[(cell // 8) * 8 + band % 8]
        active = (lo <= y) & (y < hi)
        ax = (a[active] & 65535).astype(float)
        bx = (b[active] & 65535).astype(float)
        crossing = ax + (bx - ax) * (y[active] - lo[active]) / (hi[active] - lo[active])
        crosses = _X[cell[active] % 8] < crossing[:, None]
        flags = words[edge[active] + 2]
        bits = np.broadcast_to(words[start, None, None], (cells.size, 8, 8)).copy()
        np.bitwise_xor.at(bits.reshape(-1, 8), band[active], np.where(crosses, flags[:, None], 0))
        values[cells] = np.select(
            (bits >> 4 != 0, bits & 8 != 0, bits & 4 != 0, bits & 2 != 0, bits & 1 != 0),
            (np.where(bits & 1, 3, 2), 3, 1, 3, 1),
            default=2,
        )

    # Page numbers run southward, but cell and band coordinates increase northward.
    return values.reshape(8, 8, 8, 8).transpose(0, 2, 1, 3).reshape(64, 64)[::-1]


def read_water_grid(path: Path) -> np.ndarray:
    """Return 8192 × 16384 uint8, NW origin, land 1, sea 2, inland water 3."""
    pages = _ROWS * _COLUMNS
    with path.open("rb") as source:
        if source.read(8) != b"WWOWAT01":
            raise ValueError("Expected WWOWAT01 water geometry")
        offsets = np.frombuffer(source.read((pages + 1) * 8), dtype="<u8")
        classes = source.read(pages)
        if (offsets.size != pages + 1 or len(classes) != pages
                or offsets[0] != source.tell() or offsets[-1] != source.seek(0, 2)
                or np.any(offsets[1:] < offsets[:-1])):
            raise ValueError("Invalid water pack index")
        source.seek(int(offsets[0]))
        grid = np.empty((_ROWS * 64, _COLUMNS * 64), dtype=np.uint8)
        tiles = grid.reshape(_ROWS, 64, _COLUMNS, 64)
        for number, kind in enumerate(classes):
            row, col = divmod(number, _COLUMNS)
            size = int(offsets[number + 1] - offsets[number])
            if kind in (1, 2, 3) and size == 0:
                tiles[row, :, col, :] = kind
            elif kind == 0:
                try:
                    tiles[row, :, col, :] = _sample_page(source.read(size))
                except ValueError as error:
                    raise ValueError(f"Invalid QWG page {col}/{row}: {error}") from error
            else:
                raise ValueError(f"Invalid QWG page class or size at {col}/{row}")
    return grid
