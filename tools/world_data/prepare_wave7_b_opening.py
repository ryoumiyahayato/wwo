"""Build the native administrative catalogue from the official regional base and checked-in geography."""
import argparse
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "rust/strategic-host/tools"))
from historical_admin_raster import AdministrativeLayer
from package_map_release import ADMIN_CATALOGUE_KEYS, VERSION


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path, help="Official regional world.json from restore_map_test_resources.py")
    parser.add_argument("--data", type=Path, default=ROOT / "data", help="Runtime data with historical_population_1900")
    args = parser.parse_args()
    path = args.data / "maps" / VERSION / "world.json"
    if path.exists():
        parser.error(f"{path} already exists; select a separate opening directory")
    world = json.loads(args.base.read_bytes())
    AdministrativeLayer(world, ROOT / "data/world_map", {}, None)
    # The backend consumes catalogue bindings without opening any render tiles.
    document = {k: world[k] for k in sorted(ADMIN_CATALOGUE_KEYS)}
    path.parent.mkdir(exist_ok=True, parents=True)
    path.write_text(json.dumps(document, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    print(f"{len(world['admin_state'])} districts, {len(world['administrative_places'])} places: {path}")


if __name__ == "__main__":
    main()
