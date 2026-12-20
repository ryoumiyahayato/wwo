# L0 行政区自然属性

正式宿主从 [运行表](../data/resource-geography/district_natural_traits_1900.json) 首次加载时建立稀疏索引。[查询接口](../rust/strategic-host/src/resource_geography/district_natural_traits.rs) 经 `resource_geography` 导出。

- `district_natural_traits(AdminId) -> Option<&'static DistrictNaturalTraits>` 按 ID 直接借用，初始化后 O(1)，单次查询不分配、不复制行。
- `all_district_natural_traits()` 按 ID 升序借用同一批行。注册表保留的非现役 ID 查不到行。已收录但无观测的区仍有行。
- JSON 的 `null` 对应 `None`。来源无值、分母为零或不适用时留空。有效观测或模型结果为零时保留 `Some(0.0)`。各字段独立取样，比例不能相加当作土地总账。
- 本表不写存档，不改 `district_resources_1900.json`、`formal_macro`、单产或每日结算。各系统可共用此接口。

## 行政区覆盖

按 `regional-2026-11-14/world.json` 的现役集合与 `admin_id_registry.json` 核对，9,058 区均有唯一行。资源表 8,722 区均可查，其中 8,317 区至少一项旧量大于零。旧量指耕地、林地、牧场面积与海岸长度。

| coverage | 区数 | 取样依据 |
| --- | ---: | --- |
| resource | 7,713 | 旧量非全零，有独立陆地像元 |
| resource_point | 515 | 旧量非全零，无独立陆地像元。只有区界内陆地点估计，海岸比例为空 |
| resource_unresolved | 89 | 旧量非全零，未确认区内陆地点，属性全空 |
| zero_mapped | 282 | 旧量全零，有独立陆地，重新取样 |
| zero_overlap | 4 | 旧量全零，区界与其他资源区重叠，属性全空 |
| zero_unresolved | 119 | 旧量全零，无独立陆地且重叠证据不足，属性全空 |
| aggregate | 336 | 不在资源表内的上位区，属性全空 |

405 个全零区逐行标注。无独立陆地时，在区界内检查正式栅格，至少 4 个陆地中心且按面积至少 90% 已归其他非全零资源区才标重叠。符合条件的是巴登的 Freiburg、Karlsruhe、Konstanz、Mannheim（554–557）。小碎片、边缘或水域无法据此定性，119 个未决区不推断为荒地。独立陆地区中，520 的耕地比例为正，1250 的耕地为零且肥力缺测。

## 数据与统计

按 `world.wcm` 解出 16,384 × 8,192 行政像元，用正式 QWG 在像元中心判定陆地、海洋与内水。只汇总本 ID 的陆地中心。各层按经纬度映射至原生格网，各自剔除缺测后按纬度余弦加权取均值，气候带取面积最大类。对无独立像元且旧量非全零的区，依次检查旧坐标、区界内点和各轮廓 8 × 8 候选点。只采用首个在区内且经 QWG 确认的陆地点。单点结果不能用于面积结算。

8,722 个资源区中，8,497 区至少一项有值，7,064 区全 13 项有值。225 区全空，包括 4 个重叠区、119 个全零未决区、89 个未确认陆地点的非全零区、13 个有陆地点但各来源均无可用值的区。

| 字段 | 有值区数 | 来源与含义 |
| --- | ---: | --- |
| soil_fertility_index | 7,867 | [FAO/IIASA HWSD SQ1](https://www.fao.org/soils-portal/soil-survey/soil-maps-and-databases/harmonized-world-soil-database-v12/soil-qualities-data/en/) 5′ 养分可得性，限 HYDE 1900 有陆地面积的格。1–4 级按等级区间中点映射为 0.9、0.7、0.5、0.2，其他等级留空。指数不代表实测单产或特定作物适宜性 |
| mean_elevation_m / mean_slope_deg | 8,377 / 7,988 | [GMT 1′ 地形](https://doi.org/10.1029/2019EA000658)，最近格点高程与东西、南北等距换算后的中心差分坡角。海岸及单点样本不采用疑似海底的负值，差分邻点有此情况也不计坡度。内陆保留负高程 |
| climate_zone | 8,180 | [CRU CL 2.0](https://crudata.uea.ac.uk/cru/data/hrg/tmc/) 1961–1990 月常值，按下文规则分五带 |
| annual_precipitation_mm | 8,180 | CRU 10′ 月降水量之和，单位毫米 |
| water_availability_index | 8,180 | 沿用 [地表气候](../rust/strategic-host/tools/build_surface_climate.py) 的湿润度公式 `P / (P + 22 × max(6, T + 10))`。不含径流、地下水或取水权 |
| desert_fraction | 8,180 | 气候荒漠（Köppen BW）比例。逐格统计干旱带内年雨量低于干旱阈值一半的陆地，不代表裸沙或岩石面积 |
| permafrost_fraction | 8,180 | [Gruber 2012 §3.1](https://tc.copernicus.org/articles/6/221/2012/) 年均温累计正态估计，−8°C 对应 90%，−2°C 对应 10%。表示多年冻土预期面积份额，不给出当日封冻情况 |
| natural_grassland_fraction | 7,616 | [SAGE 潜在植被](https://sage.nelson.wisc.edu/data-and-models/datasets/global-potential-vegetation-dataset/) 5′ 第 10 类草原和干草原扣除 HYDE 耕地、管理牧场、已转化放牧地。第 9 类稀树草原不计入 |
| forest_fraction | 8,371 | [LUH2 1900](https://doi.org/10.22033/ESGF/input4MIPs.10454) 原生林与次生林占原格比例。万分比还原，65535 缺测 |
| cropland_fraction / pasture_fraction | 各 8,244 | [HYDE 3.2.1](https://doi.org/10.17026/DANS-25G-GEZ3) 1900 耕地与管理牧场分别除以有效陆地公顷数。−1 缺测 |
| coastal_fraction | 7,995 | QWG 陆地中心的八邻域含海洋的面积占比，经度环绕，内水不计。该比例随行政栅格分辨率变化 |

气候分类参照 [Köppen–Geiger](https://doi.org/10.1038/sdata.2018.214) 大类。最暖月低于 10°C 为极地。其余格按年雨量 P（毫米）和年均温 T（°C）判断干旱，P 低于 `20T + 修正量` 为干旱带。北半球 4–9 月、南半球 10–3 月为夏半年，夏季降水占比至少 70% 加 280，冬季至少 70% 加 0，其余加 140。剩余格按最冷月温度分热带（≥18°C）、温带（>0°C 且 <18°C）和大陆性（≤0°C）。

Bandundu、Bago、Kalangala（2572、6021、8657）的年雨量在 1,552–3,362 毫米之间。SAGE 第 14 类在这三地的有效样本中占 95%–100%，与湿热气候冲突。全图统一按 BW 计算荒漠，三地为零，Aswan（3125）为 100%。没有逐区覆盖值。

土地利用取 1900 年重建值。地形、潜在植被、养分等级和气候常值用于描述自然条件，不能还原 1900 年单年天气和具体地块。格网分辨率限制了小岛、沿海区与微小区的精度。HYDE、LUH2、CRU 的署名与许可见[资源地理说明](../data/resource-geography/README.md)。

## 离线再生成

使用 Python 3.10+、NumPy、rasterio、Shapely 2 与 zstandard。输入目录放置 [sq1.asc](https://www.fao.org/fileadmin/user_upload/soils/docs/HWSD/Soil_Quality_data/sq1.asc)、[glpotveg_5min.asc.gz](https://sage-public-files.s3.amazonaws.com/global-potential-vegetation/glpotveg_5min.asc.gz) 和 CRU 原始目录中的 `grid_10min_pre.dat.gz`、`grid_10min_tmp.dat.gz`。地图目录需含同版 `world.wcm`。复用仓库中的 HYDE、LUH2 和本机地形源。生成器只写运行表。

```powershell
python tools/world_map/build_district_natural_traits.py `
  --world "$data/maps/regional-2026-11-14/world.json" `
  --water "$data/worldcrs84quad-15s-v2-hydrology/water-geometry.qwg" `
  --dem "$sources/natural-terrain/gmt-1m-nju.grd" `
  --sources "$sources/l0-district-natural-traits"
```
