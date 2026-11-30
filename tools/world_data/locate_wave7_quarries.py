import json, sys
from pathlib import Path
from shapely.geometry import Point
sys.path.insert(0,"rust/strategic-host/tools")
from historical_admin_raster import AdministrativeLayer
root=Path("data/world_map")
resource=json.loads((root/"historical/district_resources_1900.json").read_bytes())
districts={r[0]:r[1] for r in resource["districts"]}
world=json.loads(Path("rust/data/maps/regional-2026-11-14/world.json").read_bytes())
layer=AdministrativeLayer(world,root,{},None)
names={r["admin_id"]:r for r in world["admin"] if r.get("admin_id")}
for (site,lon,lat),polity in zip([["Coplay",-75.495,40.674],["Dornap",7.04,51.256],["Le Teil",4.687,44.52],["Daye / Tieshan",114.9,30.2],["Kuzuu",139.607,36.4],["Podolsk",37.55,55.44]],["united_states_1900","german_empire","country_fra","qing_empire","empire_of_japan","russian_empire"]):
    hits=sorted(layer.tree.query(Point(lon,lat),predicate="covered_by"),reverse=True)
    matches=[layer.part_tokens[i] for i in hits if districts.get(layer.part_tokens[i])==polity]
    assert matches,(site,[(layer.part_tokens[i],districts.get(layer.part_tokens[i])) for i in hits])
    district=matches[0]
    print("QUARRY",site,lon,lat,district,names[district]["id"],names[district]["name"],polity,flush=True)
