# WWO Rust Windows 游戏

`wwo-map-lab.exe` 是原生 Windows 游戏入口。双击进入首页。正式 Windows 构建由 GitHub CI 执行。本机验证使用固定工作树的 `tools/wwo-cargo.ps1`。程序读取 `%LOCALAPPDATA%\WWO-Rust-Candidate\runtime.json` 的绝对路径 `program_directory` 和 `data_directory`。没有配置时，解包后的程序可读取旁边的 `data/`。开发时用 `--data` 显式指定资源目录，原有 `--observe` 和 `--background` 继续可用。恢复步骤见 [构建与恢复](../../docs/BUILD_AND_RECOVERY.md#构建与恢复)。旧地图的独立对照使用 `--map-comparison --data <旧地图目录>`。界面字形更新使用归档项目和 Pillow，运行 `python tools/build_hud.py <R68 项目> <游戏数据目录>`。

## 组织议事

从国旗的「政务簿」或人物的「组织与工作」进入。身份、协商、议程、资产、合同与上下级权限见[组织制度与操作](组织制度与操作.md)。

## 地理与经济地图资源专题

在「地理地图」或「经济地图」打开「资源分布」，可快速选择煤、铁、石油、橡胶、棉花、高产耕地、森林、渔港或总览，也可沿用详细类别选择资源，再点地图地点或网格。颜色区分开采、已知和待核实状态。空白区没有已核实的矿点资料。土地网格的灰色表示来源估计为 0%，透明表示没有网格资料。

`wwo_map_lab::resource_geography` 提供地点目录、按视野或坐标筛选、已关联地点和统计区索引，以及历史土地网格的原始精度查询。`ResourceType::commodity_id` 返回已有商品目录 ID。黄金、白银继续作为独立资源。国家归属使用游戏当期疆界。地理记录随程序打包，按需读取，与地貌包、交易和存档分开。[数据和覆盖说明](../../data/resource-geography/README.md)

`src/host.rs` 持有原生宿主状态。`src/host/` 内的 `config`、`observe`、`map`、`menus` 和 `events` 分别处理命令行及资源路径、观察与调试、地图交互、首页与菜单、窗口事件及运行周期。

## 军事地图方格

从 `--play` 进入或加载正式世界。在「军事地图」缩放切换 50、25、5 和 1 公里格。点选显示当前档的格号。缩放后按同一落点更新所选格。`terrain-samples` 可查询落点所在 1 公里格、父格、邻格和供地图核对的 Z7 QPK 点高程。

游戏球面半径为 6,371,008.8 米。经度每 6° 分一带，南北纬 80° 以内启用。横向距离按中央经线的法向弧长计，两轴正交。在带内，纵向投影比例尺最大为 1/cos(3°)。完整方格的纵边在球面上最多比标称长度短 0.1371%，50 公里约合 68.5 米。带界处按各带范围裁格，格号包含带号。

在 50、25 或 5 公里格上按 `J`，从格内最近、由玩家所任职政府实控且有独立人口池的聚落征募 100 人。`K` 循环选择格内可指挥的军团。点选目标格后按 `M` 下达行军令。军团按日行军，遇到交战方军团或敌控关键格时转入正式陆战。补给状态按军团是否位于己方实控的征募地格判定。

军事地图显示最近一次陆战的编号、部署格和时间。读档时恢复行军令和交战进度。世界时钟按固定步长续战，使用交战格的程序生成地块、建筑状态和政区索引。旧档缺少军团字段时以空军团名册载入。

正式入口从 `data/maps/regional-2026-11-14/` 读取领土、旗纹和原有专题地图数据。用 `python tools/package_map_release.py <保留的 2026-11-14 区域地图数据目录> <游戏数据目录>` 发布这部分资源。正式入口会检查目录、旗纹资料和地图分片版本，版本不符或缺失时会报告错误。

重建全球行政栅格时，在同一打包命令附加 `--administrative-sources data/world_map --water-geometry <water-geometry.qwg>`。美国州与领地、澳大利亚六个殖民地采用开局日边界。巴西、墨西哥采用 1900 年普查边界，加拿大采用 1898 年省区。日本栃木、群马采用 1900 年末边界，其余府县采用 1920 年末边界。美洲历史矢量按 0.004° 简化，日本府县共享边界按 0.005° 简化，两者坐标均保留至 0.0001°。来源、日期、许可和近似性质见 [历史矢量目录](../../data/world_map/historical/global_admin2_1900.json)。

其余地区用 Natural Earth v5.1.2（2022）省州共享边界补足历史二级覆盖。现代省州按开局政体分割。清朝参照历史名录合并直隶、江苏、四川等省区。近似边界参与二级拾取和市场计算。市场沿用开局经济单元对应表及聚落绑定。QWG 水面写 0，近岸缺口在 25 公里内取参考边界最近的样点，已登记的上级约束跨界填充。[Natural Earth 数据](https://github.com/nvkelso/natural-earth-vector/tree/v5.1.2)

仓库的 `admin_id_registry.json` 保留已发布的 u16 编号。新增键顺序追加，退役键保留。可指定 `--admin-registry <上一版 world.json>` 合入额外的既有映射。

全球底页在政区交界保留 4×4 行政样点。政治显示和点选共用同一政区栅格，180° 经线环绕。海岸按现有水面几何裁切。正常新档载入资源中的初始政区状态。存档保存政区状态，旧档缺少政区状态时从初始表补齐。经济市场的在售商品和报价由游戏市场更新。

行政增量 ZIP 保留 `world.json` 和 WCM 政治块。制作时用 `python tools/package_map_release.py <正式区域地图目录> <候选 data 目录> --write-admin-delta <ZIP>`。安装前关闭游戏，运行 `python tools/package_map_release.py <已安装 data/maps/regional-2026-11-14> <已安装 data 目录> --install-admin-delta <ZIP>`。安装验证正式底座和原政治通道，再从底座重组完整 WCM。原目录留在 `data/maps/regional-2026-11-14-pre-administrative`。

四种地图模式共用候选资源 `data/worldcrs84quad-z4-v3/`。网格采用 WGS84 经纬度，原点为西经 180°、北纬 90°，X 向东，Y 向南。Z0 为 2×1，每升一级行列翻倍。每张分片的 256×256 个有效样点位于像元中心，四边附带 4 像素的相邻样点。经度在 180° 环绕，纬度在两极钳制。资源按 Z/X/Y 编号，分别保存 BC7 地表及有符号 16 位米制高程。地形、地表颜色、阴影和水系在全球母栅格计算，各级从母栅格降采样。[OGC WorldCRS84Quad](https://docs.ogc.org/is/17-083r4/17-083r4.html)

重建命令为 `python tools/build_natural_terrain.py <原始资料缓存> <Natural Earth 矢量目录> <输出目录>/worldcrs84quad-z4-v3`。复核现有资源用 `python tools/build_natural_terrain.py --verify <资源目录>`。逐级核验覆盖、坐标、编码、瓦片长度、同级共享样点、极区边缘和父子高程降采样误差。启动时按正式版本核对资源。运行时按视野加载，缺页从同库父级采样，相邻页共用边缘和角点的过渡权重。用 `--play --observe <观察请求路径>` 检查正式入口、帧间隔、瓦片加载和驻留状态。旧地图通过独立对照入口查看。

全球 Z0–Z7 已有 Rust 地貌。继续检查 Z5–Z7 材质、地貌和模型比例、平移及缩放接替。逐级记录覆盖、采样精度、跨级画面、分片回退和性能。资料不足的区域回退至已验证层级。验收前保留发布资源和历史对照。

只对约 1900 年人口达到 100,000 的城市建设系统性 3D 城市景观。城市目录记录历史名称、位置、人口年份、统计口径、来源和城市几何。缺失人口记为待核。按道路和地理边界放置可复用住宅、商业、公共、工业及铁路模型。按地区区分建筑高度、屋顶和布局，并衔接外围低密度用地。农田、耕地和乡村地表按覆盖资料施工，农村聚落继续使用二维表示，共享农庄模型可以按需放置。

候选高程沿用 GMT 的 SRTM15+ V2.1 全球 60 角秒网格。海底数据包含估算区，网格间距与测量精度分别记录。海岸、湖泊及冰川使用 Natural Earth 1:10m。HydroRIVERS v1.0 的河段和下游编号保存在 `river-topology.u32`，构建输入为 `HydroRIVERS_v10_shp.zip`。地表覆盖来自 ESA WorldCover 2021 v200。现代覆盖、水文和湖库作为参照，缺口见 `index.json`。[GMT](https://docs.generic-mapping-tools.org/6.2/datasets/remote-data.html) · [SRTM15+](https://doi.org/10.1029/2019EA000658) · [Natural Earth](https://www.naturalearthdata.com/about/terms-of-use/) · [HydroRIVERS](https://www.hydrosheds.org/products/hydrorivers) · [ESA WorldCover CC BY 4.0](https://doi.org/10.5281/zenodo.7254221)

`river-centrelines.qhl` 按 HydroRIVERS v1.0 河段编号绘制屏幕线符号。线符号没有水域面积或通航宽度。旧版地貌包可用 `tools/build_natural_terrain.py --hydrology-candidate <现有QPK库> <地貌来源> <Natural Earth目录> <输出目录>` 生成修正后的 `hydrology-color.qhw` 和 `river-centrelines.qhl`。修复按 Natural Earth 陆地和水域移除旧版河宽像素。WorldCover 用于恢复陆地色调。颜色补页复用原 QPK 页表和高程。

`tools/build_natural_terrain.py --river-ice-candidate <现有QHL> <WorldCover类别缓存> <Natural Earth目录> <输出QHL>` 用 Natural Earth 1:10m 冰川轮廓和 ESA WorldCover 2021 v200 第 70 类移除永久冰雪上的推算河线。只有整条线段位于冰川轮廓内，且沿线样点均为雪或冰时才剔除。沿用现有 `river-topology.u32` 和 QWG 水面。两个资料源均为现代参考。

`tools/build_natural_terrain.py --water-geometry <GSHHG全精度压缩包> <候选库>/water-geometry.qwg --measured-river-mask <GRWL_mask_V01.01.zip>` 生成独立 WGS84 页。岸线支持 GSHHG Shapefile 压缩包或 Basemap 的全精度数据 wheel。加入 Landsat 水域需 `pyproj` 和 `tifffile`。GSHHG 提供海岸、湖泊及嵌套岛屿。GRWL 的正值水面提供干流、潮汐水道和连通湖库，零值保留已有水域。已知河岸范围优先。`--documented-river-widths <GeoJSON>` 仅在无观测水面覆盖的河段按米制构造水面。输入中心线需包含 `half_width_metres`、`width_source` 和 `width_epoch`，归档时保留原始 GeoJSON。其余河段使用线符号。局部重算使用 `--water-pages-from <现有QWG>` 和一个或多个 `--water-page X Y`，其余页面从现有包复制。

`--confirmed-grounded-ice <GeoJSON>` 从 GRWL 水域叠加中扣除已确认接地的冰川轮廓。GSHHG 各层继续按原水陆嵌套计算。`--measured-land-islands <GeoJSON>` 将海岸测绘中位于原 GSHHG 第一层之外的岛屿部分加入陆地层。两个输入均使用 WGS84 FeatureCollection，每个 Polygon 或 MultiPolygon 要素包含 `properties.sources`。

本次修正使用 GLIMS 冰川 `G089717E35617N` 在 2002-07-10 和 2006-09-14 两期观测轮廓的交集，以及英国南极调查局地图组 Gerrish 2020 的 Lynn Ø 海岸记录 148。GLIMS 分析编号为 912784 和 252610。该候选沿用后文的岛西侧海陆校正。[GLIMS 冰川数据库](https://doi.org/10.7265/N5V98602) · [GLIMS 引用与使用条款](https://nsidc.org/data/nsidc-0272/versions/1) · [Gerrish 2020，开放政府许可 3.0](https://doi.org/10.5285/8cecde06-8474-4b58-a9cb-b820fa4c9429)

从[全球岸线阶段归档](https://github.com/ryoumiyahayato/wwo/releases/tag/global-shoreline-audit-20261120)恢复 `water-geometry.qwg`。准备 [Basemap 2.0.0 全精度数据 wheel](https://pypi.org/project/basemap-data-hires/2.0.0/)、[GRWL v01.01](https://doi.org/10.5281/zenodo.1297434)及 [GSHHG 2.3.7 Shapefile 压缩包](https://www.soest.hawaii.edu/pwessel/gshhg/)。在 `rust/strategic-host` 下用 PowerShell 重算 4 页。`$baseline`、`$sources`、`$candidate` 分别指向恢复的库、源压缩包目录和独立候选数据根下的 `worldcrs84quad-15s-v2-hydrology` 目录。

```powershell
python tools/build_natural_terrain.py --water-geometry `
  "$sources/basemap_data_hires-2.0.0-py3-none-any.whl" "$candidate/water-geometry.qwg" `
  --water-pages-from "$baseline/water-geometry.qwg" `
  --measured-river-mask "$sources/GRWL_mask_V01.01.zip" `
  --shoreline-ponds "$sources/gshhg-shp-2.3.7.zip" `
  --confirmed-grounded-ice ../../docs/terrain-z7-visual/glims-G089717E35617N-2002-2006-common.geojson `
  --measured-land-islands ../../docs/terrain-z7-visual/bas-gerrish-2020-lynn-island-record-148.geojson `
  --water-page 191 38 --water-page 113 7 --water-page 114 6 --water-page 114 7
```

候选数据根使用同一恢复批次的其余地图资源。用 `wwo-map-lab --play --background --data <候选数据根> --observe <请求路径>` 复核。取景中心为青藏冰川 `(89.74677, 35.61502)` 和 Lynn Ø `(-19.17091, 80.11888)`，两处使用 48 米/像素。

Lynn Ø 西侧校正使用 [BAS 格陵兰海岸测绘](https://doi.org/10.5285/8cecde06-8474-4b58-a9cb-b820fa4c9429) 的 WGS84 [调查覆盖与陆地多边形](../../docs/terrain-z7-visual/bas-gerrish-2020-lynn-shoreline.geojson)。按 OGL 3.0 使用，版权归 BAS。调查范围包含冻结机位确认的六处连续岸线差异，并在测绘坐标中向相邻一致区域延伸约 80 米。覆盖外沿用原 QWG。

从已有正式 QWG 生成候选。在 `rust/strategic-host` 下运行命令。输入为当前已安装的阶段 QWG，Lynn Ø 对照使用 1,386,732,480 字节版本。

```powershell
python tools/build_natural_terrain.py --shoreline-candidate `
  "$baseline/water-geometry.qwg" ../../docs/terrain-z7-visual/bas-gerrish-2020-lynn-shoreline.geojson `
  "$candidate/water-geometry.qwg"
```

调查陆地按覆盖多边形写入第一层岸线。调查海域清除原岛屿、湖泊和湖中岛的冲突标记。其余嵌套层及 GRWL 水面沿用原值。Lynn Ø 候选改动七页。48 米/像素固定机位为 `(-19.19, 80.119)`。

汝拉沙兰湖使用法国 IGN 的 [BD CARTO État-Major 湖面](../../data/world_map/historical/chalain-etat-major.geojson)。轮廓来自 19 世纪测绘，早于 1903–1906 年水电改造。湖面写入原有 QWG 的 7/132/30 页，其他各页直接复用。复查机位为 `(5.7937, 46.6695)`。[IGN 数据与许可](https://www.data.gouv.fr/datasets/bd-carto-r-etat-major) · [水电改造档案](https://inventaire-patrimoine.bourgognefranchecomte.fr/dossier/IA39000056)

从 [Lynn Ø QWG 归档](https://github.com/ryoumiyahayato/wwo/releases/tag/untagged-717723abaf684f23b331) 恢复 `water-geometry.qwg` 后，在 `rust/strategic-host` 运行以下命令。将生成的 QWG 放在正式数据目录的 `worldcrs84quad-15s-v2-hydrology` 下，沿用其余地貌配套资源。

```powershell
python tools/build_natural_terrain.py --surveyed-lake-candidate "$baseline/water-geometry.qwg" ../../data/world_map/historical/chalain-etat-major.geojson "$candidate/water-geometry.qwg"
```

候选使用 Basemap 2.0.0 随包的 GSHHG 2.3.6 全精度几何和 GRWL v01.01 的 30 米 Landsat 平均流量水域掩膜。岸线和卫星观测均为现代参照。1900 年精确河岸及航道宽度仍待对应历史资料。GRWL 掩膜是中间产品，细小水道和潮滩边界精度取决于资料。[GSHHG](https://www.ngdc.noaa.gov/mgg/shorelines/shorelines.html) · [Basemap 数据及 LGPL-3.0-or-later](https://pypi.org/project/basemap-data-hires/) · [Allen 与 Pavelsky 2018](https://doi.org/10.1126/science.aat0636) · [GRWL v01.01，CC BY 4.0](https://doi.org/10.5281/zenodo.1297434)

全局核查时为生成命令传入完整来源，再加 `--water-pages-from <现有QWG> --audit-water-pages <变更记录.jsonl>`。工具逐页计算当前水陆分类输入，保留等价的旧页。记录列出变化的小格和整格水陆类别变更。Basemap 2.0.0 的全精度包缺少湖中岛内池塘。使用该 wheel 时加 `--shoreline-ponds <GSHHG Shapefile 压缩包>` 补充官方第 4 层。主数据已有第 4 层时沿用主数据。

`tools/patrol_water_geometry.py index <岸线压缩包> <QWG> <巡视索引.json>` 将 GSHHG 岸段和 QWG 内陆水面编入 Z4–Z7 视图。复杂岸段使用更近的取景。若构建时补充了第 4 层，索引使用同一份 `--shoreline-ponds`。`tools/patrol_water_geometry.py capture <wwo-map-lab.exe> <巡视索引.json> <输出目录>` 从正式游戏逐个取景，可用 `--z` 和 `--limit` 分批运行，用 `--key` 补拍具体视图。记录包含相机、地貌实际层级、QWG 驻留和颜色探查。QWG 驻留记录按渲染器的视口安全边缘计算，区分缩放混合、远景 QPK 和待载或超出容量的页。`report <巡视索引.json> <输出目录> --report-file <记录.json>` 按层汇总实拍与缺失，并列出出现资源回退或疑似反色的取景。巡视状态还需依据海陆边缘、过渡画面和来源精度核查。

`batch-near <巡视索引.json> <Z7巡视索引.json>` 将同一纬带相邻的近景区段放入一个安全视野。每组保持原取景的最细米／像素，记录组内所有区段的编号。Z4–Z6 继续用原索引。

将同一索引分批运行时，汇总命令可重复传入 `--include <其他批次输出目录>`。有补拍时，保留确认了视野和地貌层级的画面。

`report --inspect-seams` 对已拍画面沿 QWG 网格查找连续的水陆反色。格线两侧在 QWG 中为同类、画面有持续色差时记录位置和像素范围。结果用于回看可疑接缝。低饱和度的水面、冰雪和未与格线对齐的异常仍需结合画面检查。

南极冰缘多边形为了闭合含有连接南极点的经线及极点边。这些线段留在水陆几何中，巡视索引仅纳入实际冰缘。

## 人生序章与人物存档

原生新局从国家选择进入五步序章，再确认人物。可选 18、20、25 岁。商号帮工和继续读书要求年满 20 岁且受过读写教育。人物档案保存履历、特质和可见健康状态，八项基础属性在后台计算。

选「在家帮工，未学读写」可复现不识字开局。进入世界后打开人物页，在 16:00 前安排课程或请本地识字课堂的教师代读。活动随正式游戏时间结算。代读只传达该课堂公告。完成课程可阅读本地语言，其他语言的地图和国家资料仍须有相应阅读能力。未标明语言的地图文字保持遮蔽。暂停、设置与存读档始终可用。

开局现金以 [既有生活规则](../../data/formal/player_livelihood_r1.json) 为基准。贫寒、普通和富裕分别获得 500、2500、10000 个模拟货币最小单位，记入正式 Ledger 的现有个人账户。识字教育分别来自邻里、本地学校或家庭教师。现金倍率、教育与家庭资源、[课程和工伤参数](../../data/character/opening_activities.json) 都是开发假设。家庭独立资产和可互动的亲缘关系待接入。

[特质数据](../../data/character/player_traits_v0_2.json) 来自修订稿。第一批 14 项可通过序章或正式学习取得，作用于学习、工作和健康等事件。善辩、亲善、多疑、审慎、果断、商历、任职、军旅为 `NOT_WIRED`，人物界面不提供。多疑、审慎、果断及军旅的公式和服役登记已在人物库实现。

继续兼容 `wwo_rust_formal_world_v1` 和 `formal_character_state_v1`。缺少序章字段的旧档保留原出生日期、健康、经历与账本，并沿用可阅读的界面。新档保存预约、识字进度、已结算来源和已代读公告。在病伤或衰老结算中死亡后，同步更新人物身份、人口归属和雇佣状态，存留已入账财产与正当欠薪。

Windows 游玩验证使用法国开局。选择不识字的 25 岁贫寒学徒，确认日期和公告被遮蔽。预约教师代读后，只有课堂公告可读。原生手动档在退出后恢复代读记录。完成三次识字课后，法语信息和日期恢复可读。全局地图验收为 `NOT_RUN`。

局部检查使用 `cargo test --locked --manifest-path rust/character-core/Cargo.toml --lib player::tests` 和 `cargo test --release --locked --manifest-path rust/strategic-host/Cargo.toml --lib player_prologue_tests`，从仓库根目录执行。

国家简介在正式 HUD 字图缺字时使用内嵌的思源宋体字形。修改简介后，从仓库根目录运行 `python rust/strategic-host/tools/extend_country_profile_glyphs.py <正式游戏数据目录>/hud-type.json`，再构建 EXE。字形许可证见 [Source Han Serif OFL](../../data/character/SourceHan-LICENSE.txt)。

## 正式人口与生计

### 正式世界运行

`NativeSession` 通过 `WorldBootstrap` 创建或恢复 `InitialWorld`。常规推进和战斗推动的世界时间都进入 `formal_step.rs`，使用同一个 `GameClock`。运输事件按分钟结算。跨日依次处理班次、工资、组织订单、口粮和人物变化。午夜到达的迁移计入新一天的统计需求，宏观市场关账后再登记午夜货运。

| 模块 | 所有状态 |
| --- | --- |
| `formal_bootstrap` | 正式世界装配。`opening` 初始化领域状态，`historical_places` 加载历史地点、辖区及线路 |
| `formal_population` | 人口池、具名归属、迁移、出生死亡事件和统计口径 |
| `formal_character`、`character-core` | 同一具名人口 ID 下的人物、健康、学习、经历和关系 |
| `formal_organization_registration`、`formal_organization_activity` | 共用组织身份和成员权限。企业经营与互助活动按各自规则结算 |
| `formal_macro`、`formal_enterprise`、`formal_wages`、`formal_ledger` | 市场、生产、库存和应付工资。成交及实付金额以正式账本为准 |
| `transport/operations.rs`、`formal_travel_live.rs`、`formal_freight.rs` | 共用路网、预约与运力。人物到站、货批到货、退款和销售按所属领域入账 |
| `world.rs`、`transport_scene.rs`、`NativeSession` | 地点与地理底图、正式运输事件的地图呈现、当前报价和界面选择 |

`formal_save.rs` 管理原生槽位。`formal_save_native.rs` 装配世界快照，按保存的人口版本还原开局底账和跨领域引用。报价和路线选中属于界面会话。已确认的预约、货批、支付和人物所在地随档恢复。

新写入的原生档为 `wwo_rust_formal_world_binary_v2`。文件头以 `WWOB` 和版本字节 `02` 开始，随后是可单独读取的槽位摘要和换行。正文使用无压缩的二进制编码，详见[存档格式与实测](perf65/compact/README.md)。读取保留旧版明文 `wwo_rust_formal_world_v1` 和旧版 `wwo_rust_formal_world_zstd_v1`。旧压缩文件上限 128 MiB，压缩窗口上限 8 MiB。正文上限 512 MiB，首行上限 1 KiB。写入先同步临时文件，再原子替换槽位。超限或写入失败保留已有槽位。

后续正式军队从人口服役归属接人，部署与补给归战略军事。政治组织沿用组织身份，政治权属由正式世界提供。教育和医疗机构归组织及服务活动，效果写入人物。亲缘和继承归家庭，统计归属与资金分别经人口和账本更新。现有开局和演习的覆盖范围见[宿主运行核实](../../docs/RUST_HOST_RUNTIME_REVIEW.md)。

### 开局生计

法国开局进入人物关系，展开「生计、工作与旅行」。可申请、确认和登记巴黎岗位。完成班次生成应付工资，到账使用正式账本。巴黎两家开局企业按已完成工时分配生产和销售，面包受有限粮食库存约束。购买现场报价会扣个人现金、增加商户现金并登记个人货批。结算时从货批取得口粮。缺粮影响健康和劳动。NPC 会使用现有现金购买可交付的主食。共同住户由双方同意建立。同住成员可以调剂已有余粮，个人保有各自账户。

巴黎工坊的书面招聘公告受实际法语识字能力限制。未识字的玩家可在人物页预约教师代读，结算后从口述公告申请同一岗位，签约后登记工作。代读与班次争用同一日的活动时段。旧档保留原有招聘消息。

宏观贸易、实物货运、人物出行和背景迁移使用同一全球路网。地点卡显示可用连接或资料缺口，旅行页按地点查价，国际市场的运输记录显示货值、运费、停运与交割。参见[全球交通覆盖与实测](../../docs/RUST_GLOBAL_TRANSPORT.md)及[原有交通操作](../../docs/RUST_TRANSPORT_PHASE_2.md)。

`--play` 新档读取运行清单选择的历史人口开局。当前版本为 v42。已拆分的统计区通过下级居住账户汇总，市场归属沿用开局统计根。部分属性只在原统计范围汇总，子地域缺少独立分配时显示未知。部分国家仍采用旧总数，已定位分区从该总数扣除。原生旧档按保存的版本读取冻结开局输入。[运行清单](../../data/historical_population_1900/runtime-manifest.json) · [全球覆盖与缺口](../../data/historical_population_1900/README.md)

进入正式世界后按 **F7**。左击城市或行政区，右击国家。概况、结构、需求和变动可用标签或 Tab 切换。输入统计 ID、`world` 或 `city:<key>` 后按回车也可查询。城市独立人口、覆盖它的统计账户和未分配的历史人口分别显示。需求表使用游戏商品及服务单位。缺少阶层交叉数据或家庭实际消费统计时，相应单元留空。变动图按底账时间和已记录的人口事件还原近期总量。史料和推算口径保留在数据和正式查询接口中。[需求口径](../../data/historical_population_1900/PHYSIOLOGICAL_NEEDS.md#家庭需求与职业参考)

`wwo-formal-state inspect-population-structure <world|region:Asia|unit-id>` 查询历史结构资料台账。`inspect-age-range <world|unit-id> <min> <max> [<native-save>]` 查询年龄范围和正式服役扣减。`inspect-market-livelihood <unit-id> [<native-save>]` 并列报告人口需要、宏观食品现货、模型供需和实扣库存。v5 起使用 v4 的经济校准基数计算开局库存和模拟产量。米和马铃薯的实扣库存另附条件热值。群体支付能力和实际摄入保持未知。`inspect-intake <native-save> <person-id>` 查询自动购粮的报价与成交、实际扣库和可换算的能量。`inspect-food-history [<case-id>]` 查询历史住户食品账本。岗位、企业配方、现有生计系统的每日 1 千克主食阈值、客运速度及名额属于模拟假设。[能量参数](../../data/historical_population_1900/PHYSIOLOGICAL_NEEDS.md)

### 市场真值与延迟行情

[行情接口](src/formal_bootstrap/market_quotes.rs)由 `InitialWorld` 提供。开局和成功日结后各发布一次，跨多天推进逐日发布。盘中读取按世界分钟判断到达时间，不重算报价。撮合、定价、现场核价、账本和 Debug 继续使用真实市场。

| 调用 | 用途 |
|---|---|
| `market_center_at(place)` | 把地点转为正式市场 ID。交易所使用其登记地点确定观察点。 |
| `market_quote_delay_minutes(observer, source)` | 查询两个市场间的传递分钟数。同节点为 0。 |
| `market_quote_snapshot(observer, source, good)` | 交易所按授权的观察节点查询指定来源，返回 `Option<&MarketQuoteSnapshot>`。调用方负责绑定观察点和组织权限。 |
| `player_market_quote(unit, good)` | F7 按市场所属经济单元和商品读取。沿用人物读写能力和所在地，外地取已登记的区域站。 |
| `administrative_market_quote(id, good)` | 政区按中心市场显示。采集时间为 `observed_minute`。 |

异地传递时间按球面距离除以 250 公里/小时，向上取整到小时，最少一小时。速度是开发假设。铁路跳数和电报覆盖尚未接入。只取采集时间不晚于「当前分钟 − 延迟」的最新一批。无坐标、无对应报价或尚未到达时返回 `None`。

`unit_centimes` 为每单位生丁价。`change_bp` 相对上次发布，100 基点为 1%。`volume` 是最近已结算交易日的实成交量。无成交为 0，缺少成交记录为 `None`。首报无涨跌幅。`out_of_stock()` 表示库存不足千分之一单位。`bid_funded` 表示发布时买方有资金收购一个单位。下单仍须重新核价。

原生 WWOB v2 使用可选字段 `market_quotes` 保存最近五批，按节点和原有商品目录索引。旧档缺字段时从读档时刻发布首批，不补造早期行情。

**本地实测（2026-12-14）**　正式英国开局，9,058 个政区、331 个市场，Rayon 8 线程。运行 `formal_map_settlement_30_days`，每 15 分钟推进一次。90 天逐日现金差额均为 0。第 15 天存读档后续跑 15 天，与连续运行到第 30 天的 WWOB 文件（25,634,757 字节）及完整世界快照（136,485,208 字节）分别逐字节相同。

在同一次推演的 90 个日结中，用既有阶段计时记录 `quote_snapshots`。平均 1.2741 ms，P95 为 1.6914 ms，最大 2.4583 ms（第 76 天）。含快照的日结平均 834.1602 ms，扣除快照阶段后为 832.8861 ms。此增量只计采集与历史轮换，不含界面绘制和存档写盘。伦敦观测纽约和东京的到达延迟分别为 23 和 39 小时。

### 正式地图交通

在运输页选择本人或可发运货批后，直接点击地图上的城市或港口更新报价。浏览地图时，地点卡上的「运往此处」打开运输页并带入目的地。搜索和分类目录也可选目的地。货批从实际存放地点发运。确认后按正式报价扣款并登记预约。

经济图的商品页支持在地图点选和搜索已知交易地点。报价、库存、产量、需求和收购资金状态取自已送达的中心市场快照。承运状态按当前交通服务判断。企业零售和可见订单读取正式企业记录。

英吉利海峡的勒阿弗尔—伦敦服务保留为海运联系。1900 年航时用 370 公里估算和 20 公里／小时的模拟速度，约 18 小时 30 分钟。附加 0–6 小时为一个半日潮的约半周期等待估计。潮流会换向，吃水和浅滩限制进出港。1890 年航区资料记载，吃水超过约 20 英尺的蒸汽船常需在低潮两侧等待。旧预约保留原时刻。[1890 年泰晤士河口航行资料](https://www.nature.com/articles/041539a0.pdf) · [英国海道测量局潮流图集](https://www.admiralty.co.uk/publications/miscellaneous-tidal-publications/admiralty-tidal-stream-atlases)

三条海运服务都以低对比度虚线表示承运关系。两端地点、报价与预约仍由正式路网决定。英吉利海峡的估计航迹经勒阿弗尔港入口、多佛海峡、北前陆外海、泰晤士河口至布莱克沃尔河段。航迹参考勒阿弗尔旧防波堤和泰晤士航道记载，以游戏水陆几何、现代河道和 SRTM15+ 水深筛查穿岸与浅滩。游戏按这条航迹插值船位和航向。1900 年潮位、吃水和泊位仍待海图核实。[勒阿弗尔市档案](https://archives.lehavre.fr/node/840) · [1890 年泰晤士河口航行记载](https://www.nature.com/articles/041539a0) · [泰晤士河口历史测深研究](https://discovery.ucl.ac.uk/id/eprint/10057777/1/burningham%26french08_historical-changes-thames-estuary-seabed_crownestate.pdf)

北大西洋和东地中海暂用水上关系线。北大西洋需补勒阿弗尔旧港口、纽约下湾至上湾入口和时期航运资料。东地中海需补马赛和亚历山大港进出港图，并核对撒丁岛外海及西西里海峡的时期航路。各段核对水陆边界和两端港口后再接入船模。

人口和资源分布采用同一正式地图上的可选专题图层设计。人口按人口底账的统计区域和日期汇总，有独立城市记录时才定位到城市。资源图层按已记录的产地、仓储或开采地绘制，分别标注产量、库存及地理参考的口径和日期。选择仍使用现有地点或统计地域 ID，共用相机和世界时钟。统计范围外显示资料缺失。

从本目录运行 `cargo test --locked --lib population_world_` 可重现动态人物、共同住户、服役夹具和存档场景。年度测量用 `cargo test --locked --lib population_world_year_measurement -- --ignored --nocapture`，分别测正式开局及加入合成群体后的存档与跨日推进。测试只在有足够未分类人口的市场配置规模群体。具体规模见输出的 `fixture_groups`。历史资料仍缺下级行政分布、劳动力、适役制度、家庭和社会身份资料。

Windows 法国开局从巴黎商店买 1 千克面包，现金从 2500 降到 2498。已完成岗位班次的 6 点工资随后到账。巴黎到里尔的途中手动存档在重启后继续计时，抵达后可把常住地迁到里尔。这个场景只验证人物玩法，全球地图验收未运行。

## 正式水文资源

正式入口优先读取 `data/worldcrs84quad-15s-v2-hydrology/`，否则读取可用的旧库。在水文目录内恢复下列文件。QHW 按各层 QPK 大小核对配套版本。完整恢复后用 `wwo-map-lab --play` 启动。显式 `--terrain-candidate <候选库>` 仍可指定对照版本。

- `0.qpk` 至 `5.qpk` 和 `river-topology.u32` 取自 [Rust Windows 阶段](https://github.com/ryoumiyahayato/wwo/releases/tag/rust-native-windows-20261115)。
- `6.qpk`、`index.json` 和 `landscape-cover-v2.qsc` 取自 [Z6/Z7 地表阶段](https://github.com/ryoumiyahayato/wwo/releases/tag/z6-z7-surface-20261119)。将 `z6-land-material-6.qpk` 命名为 `6.qpk`。
- `7.qpk` 使用 [Z7 地表归档](https://github.com/ryoumiyahayato/wwo/releases/tag/terrain-surface-20261115) 的 `z7-land-material-7.qpk`。
- 从 [全球海岸巡视归档](https://github.com/ryoumiyahayato/wwo/releases/tag/global-shoreline-audit-20261120) 下载 `water-geometry.qwg.zst` 和 `river-centrelines.qhl.zst`。分别解压为 `water-geometry.qwg` 和 `river-centrelines.qhl`。同一归档包含 Z4–Z7 巡视索引、实拍机位记录和汇总。
- `hydrology-color.qhw` 取自 [水域几何阶段](https://github.com/ryoumiyahayato/wwo/releases/tag/global-water-geometry-20261120)。
- `regional-land-cover.qsc` 取自[区域地表资源归档](https://github.com/ryoumiyahayato/wwo/releases/tag/untagged-95fd9feaf3a6fd8c8c85)的 `regional-land-cover-rural.qsc` 附件。保存为 `regional-land-cover.qsc` 并放入 QPK 所在目录，再重启游戏。原 `regional-land-cover.qsc` 附件仍可加载。缺少区域包时继续读取 `landscape-cover-v2.qsc` 和 QPK。

Z4 至 Z7 共享水陆位置。复杂几何按视野和移动方向预取。缺页和远景使用 QPK。地表、城市和景观共用水陆状态和接替权重。已有明确边界的历史调查图层优先。实测水域覆盖对应河段时抑制重复的中心线符号。水面轮廓与原河段拓扑可分别追溯。

全球水文沿用完整区段覆盖记录。每批检查 5–20 个随机及重点位置，记录实际地表分片、水域页和回退。共性问题从生成或渲染规则修复，并确认受影响的现有资源。海面已有按地理坐标和时间缓慢采样的共用材质。后续复查平铺、条纹和近岸接替。动态只作用于水面颜色，海岸与河岸几何保持固定。洋流提示须有对应资料。

[水域接替阶段的正式游戏画面与遗留缺陷](WATER_HANDOFF.md)

Z6 和 Z7 的地面材质独立于实例模型，部分共用材质延伸到 Z5。用地分片可用时按地类及坡面混合材质。未知地类用中性土壤，待载地类页使用 QPK 色调和共用材质。观察模式可用 `{"id":"ground","action":"landscape-models","value":"hide"}` 只隐藏景观实例，`show` 恢复。

© ESA WorldCover project 2021 / Contains modified Copernicus Sentinel data (2021) processed by ESA WorldCover consortium.

WorldCover 2021 v200 是现代地表覆盖，用于地貌配色。1900 年政治边界、经济和交通资料采用各自的历史来源。1900 年的地表覆盖尚未重建。

Z5–Z7 的预览使用同一网格和新的全球高程母栅格。原始输入为 GMT 的 SRTM15+ V2.5.5，15 角秒、像元中心配准，统一使用米。将下载文件保存为原始资料缓存中的 `gmt-15s-p-nju.grd`。较低层从同一母栅格降采样，独立的 Z4 预览可继续运行。地表采用 ESA WorldCover 缓存原有的每 3° 562 个样点。湖泊、海岸、冰川和河流沿用相同来源和统一规则。[GMT 高程文件](https://mirror.nju.edu.cn/gmtdata/earth_relief_15s_p.grd) · [SRTM15+ 方法](https://doi.org/10.1029/2019EA000658)

使用 `python tools/build_natural_terrain.py --through 5 <原始资料缓存> <Natural Earth 矢量目录> <输出目录>/worldcrs84quad-15s-v1` 生成到 Z5。通过构建核验并检查 Rust 实机后，以 `--through 6` 和 `--through 7` 续建。每级压成一个可定位瓦片的文件，构建核验解压后的共享高程、颜色、两极边界和父子高程。阶段间复用同一份临时母栅格，Z7 打包后清理临时栅格。运行候选时传入 `--play --data <原有游戏数据目录> --terrain-candidate <worldcrs84quad-15s-v1>`。Rust 只读取当前视野所需的地貌颜色，政治、经济和军事资源继续从原有数据目录加载。

使用 `python tools/build_natural_terrain.py --repack <worldcrs84quad-15s-v1> <worldcrs84quad-15s-v2>` 从完整 Z0–Z7 包生成压缩候选。重打包和复核 v2 需要 Python 的 `zstandard`。每级一个带索引的 `.qpk`，颜色和高程分别存成独立的 Zstandard 帧，压缩等级为 6。保留 BC7 原始块、Alpha 海陆覆盖和 4 像素边缘。16 位有符号米制高程以水平及垂直差分、ZigZag 及字节平面可逆存储。生成时逐瓦片对照原包，并复核全球共享边缘、两极、反经线、父子高程和原有河网。试运行时将 `--terrain-candidate` 指向 v2 目录。

大型生成在输出的父目录写入 `terrain-disk-usage.jsonl`。日志依次记录开工前、任务结束且清理前、清理后的剩余空间。Windows 同时记录 C、D 盘。正常结束、报错或取消时自动清理本次临时目录。分层续建所需的母栅格保留到最后一级成功。预计新增占用超过 10 GB 时先报告。强制终止时由启动端按本次日志定位临时目录，确认进程退出后清理并记录剩余空间。

LOD 使用视口中心的投影比例。将当前纬度的东西、南北采样轴换算为屏幕像素，以两轴均方根求目标层级。相邻等级以半个层级为切换中心，滞回范围为上下各 0.12 级。自动模式优先加载视口及其父级。剩余页用于预取视口外的地貌。视口本身超过固定页预算时使用可完整覆盖视口的较粗层。观察接口的 `viewport_detail_pages` 记录视口包围范围内到目标层的页数，`required_detail_pages` 含预取范围。目标瓦片就绪前显示父级，边缘跟随相邻瓦片就绪状态过渡。`terrain_decode_ms` 记录颜色帧解压，`tile_load_ms` 记录请求到工作线程结果送达的时间。

### Z6/Z7 地表、森林和山地

将 `landscape-cover-v2.qsc` 放在 `worldcrs84quad-15s-v2` 的 QPK 和 `index.json` 同目录。正式入口 `wwo-map-lab --play` 按视野载入 Z6、Z7 的覆盖和高程。复验可用 `--terrain-candidate <QPK库目录>`。按 `G` 进入地理模式，按 `V` 可切换垂直俯视和斜视。已有 `landscape-cover-v1.qsc` 继续支持 Z7 覆盖。覆盖包缺失时，兼容的显卡仍可使用 QPK 高程增强地势。[Z6/Z7 地表归档](https://github.com/ryoumiyahayato/wwo/releases/tag/z6-z7-surface-20261119) · [上一阶段记录](Z7_LANDSCAPE.md)

5 公里及以下，ESA WorldCover 提供现代耕地、草地和林地的覆盖比例。地表与景观实例共用重建覆盖。田群分界受 QPK 高程、坡度、水面及地类接触约束。较近尺度沿同一分界细化田块、田埂和树篱，位置使用固定世界坐标。海洋性农业带区分围合草场和耕地。西欧开阔农业带保留共享田头的分组条田。美国中西部以约 1.61 公里的测量区段为基准，相邻区段共用通道，近景沿通道细分田界和田头。东亚低地和坡地使用更细的田排。尼罗河和下波河平原沿用现有水系参照。

巴黎和伦敦已装入的历史道路给两侧田地各自的临路边界。历史城镇用地、园林及调查样区优先。农庄仅在资料同时支持耕地与零散聚落的缓坡上推定。田界、田间小路、树篱和农庄是地表美术重建。历史道路与推定路径分开，推定路径不进入交通网络。 [美国土地测量规格](https://www.blm.gov/sites/default/files/SpecificationsForDescriptionsOfLand.pdf) · [Natural Earth 河流](https://www.naturalearthdata.com/downloads/10m-physical-vectors/10m-rivers-lake-centerlines/) · [HydroRIVERS](https://www.hydrosheds.org/products/hydrorivers)

爱荷华使用历史乡镇地籍图复核区段与排水关系。样区西侧缺页。测量区段以下的田界、道路和农场位置属于景观推定。 [爱荷华历史乡镇地籍图](https://www.arcgis.com/home/item.html?id=b2c44c6980fd4b13b1ad06d414dcd9b4)

覆盖包由现有 ESA WorldCover 2021 v200 分类缓存生成。运行 `python tools/build_landscape_cover.py <worldcover缓存目录> <输出目录>/landscape-cover-v2.qsc`，需 NumPy、Pillow 和 zstandard。树冠和岩块按固定 WGS84 区块缓存，实例精度由投影大小控制。树种、林隙和地表纹理为视觉推定。山脊、坡面光照和实例接地使用 QPK 的高程。Z6 色调可用 `python tools/build_natural_terrain.py --z6-from-z7 <原Z6.qpk> <配色Z7.qpk> <输出Z6.qpk>` 重建，并保留原 Z6 高程和水域覆盖。[覆盖来源和许可](https://doi.org/10.5281/zenodo.7254221) · [正式游戏实测及资源恢复](Z6_Z7_SURFACE.md)

区域覆盖以现有分类缓存做面积积分。邻域交换和小林地轮廓重建保留各类面积，隔开水域、建成区及未知资料。Z6、Z7 和林地近一级样点来自同一网格。宿主读取独立 `regional-land-cover.qsc` 的索引，在地貌工作线程按视野读取各页。支持 `WWOREGC4` 及带近景页标记的 `WWOREGC5`。磁盘目录最多容纳整个 Z6、Z7 网格，区域覆盖 GPU 图集固定为 80 页。常规区域材质在小于 50 公里时接入，近景补充页在 10 至 5 公里间接入。景观实例使用同一覆盖。水域取 QWG 和 QPK，历史调查优先。林缘细分属于美术推定。[覆盖来源和许可](https://doi.org/10.5281/zenodo.7254221)

首批外部资源共 190 页。保留主线的 70 页原始压缩帧，新增阿巴拉契亚、大平原、亚马孙、巴西高原、撒哈拉、东非裂谷、马达加斯加、喜马拉雅、泰国中部、日本关东、澳大利亚东南部和新西兰南岛的 24 个 Z6 父页及 Z7 子页。后续以 `python tools/build_landscape_cover.py <WorldCover缓存目录> <新包路径> --regional-base <现有包路径> --regional-overviews --regional-parent X/Y` 增量生成，可重复指定 `--regional-parent`。巴伐利亚试区使用 `--regional-near-only --regional-parent 67/14 --regional-parent 68/14` 新增 10 页。生成需 SciPy，支持读取 `WWOREGC3`、`WWOREGC4` 和 `WWOREGC5` 基础包。生成器只重建指定父页及同尺度下受边缘变化影响的邻页。使用缓存中的 1125 × 1125 或 2250 × 2250 WorldCover 分类概览，其余使用普通缓存。

林地远景使用地表覆盖，中近景以共用锚点接替林丛与单体树。阔叶林和针叶林用不同近景轮廓，树干仅在近景绘制。样区内农田与林地交界用重建覆盖的梯度确定林带朝向。

林冠底色和实例疏密共用球面坐标中的冠层变化。历史地表分配建成地、作业区、绿地和林地，实测园林布局优先。道路邻接的农业用地可以产生灌木和树篱，道路和水面裁切模型。树种比例依据纬度、高程和冠层条件推定。树篱、树种和逐株位置均为景观推定。

### 近景地表候选

用 `wwo-map-lab --play --data <游戏数据目录> --terrain-candidate <QPK目录> --terrain-detail <terrain-detail-v1.qdt>` 从正常游戏入口加载独立候选。候选 QPK 目录或默认正式 QPK 目录中已有同名 QDT 时也可自动发现。自动包缺失或无法读取时沿用原地貌。显式指定的无效包会报错。

用 `python tools/build_terrain_detail.py --output <terrain-detail-v1.qdt> <样区清单.json> ...` 打包有 WGS84 范围和来源记录的样区。首版候选含波河平原、蒂萨河平原、法加拉什山和怀俄明短草原。正式地理地图在近景按视口交集一次加载一个样区。纹理随缩放和覆盖边缘渐隐。QPK 提供底色、海陆遮罩和河湖轮廓。首版候选补充陆地材质，并标注“现代地表参照”。

历史测绘候选可用 `python tools/build_terrain_survey.py <USGS-KMZ> --output <目录> --stem <地区ID> --source <来源URL>` 生成清单，再与原样区用同一打包命令生成独立 QDT。含历史调查数据的包使用新版文件头，Rust 游戏仍能读取已有材质包。用 `--terrain-detail` 指向新包试运行。地理地图只在有效调查覆盖内使用历史水面、林地和耕地，按距离与倍率渐隐。高程和游戏世界数据仍由原有资源提供。密西西比河 Pool 13 来自约 1890 年代、1:20,000 的测绘。25 米为栅格取样间距，湿草甸、沙洲和泥滩在当前候选中使用同一颜色。区域外仍显示现代参考。 [调查来源](https://umesc.usgs.gov/data_library/umesc_metadata/land_cover/umesc_1890s_mrc_lcu.html)

蒂萨河平原的正式游戏同机位画面为 20.15°E、46.71°N、25 米／像素。两图均用完整 Z7，右图启用近景候选。[1920×1080 覆盖边缘](../../docs/terrain-z7-visual/play-detail-tisza-1080p.png) · [候选资源和滚轮录像](https://github.com/ryoumiyahayato/wwo/releases/tag/terrain-surface-20261115)

| 全球底图 | 近景候选 |
| --- | --- |
| ![蒂萨河平原底图](../../docs/terrain-z7-visual/play-detail-tisza-before.png) | ![蒂萨河平原候选](../../docs/terrain-z7-visual/play-detail-tisza-after.png) |

法国、英国、德国、俄罗斯、清帝国和日本共用一份 1900 年历史资料和模拟规则。选择国家会选定玩家及其开局地点。50 个统计市场共用 Rust 正式时钟。Rust 执行跨日市场结算、统计货运、当地统计市场现货交易、个人库存和消费。巴黎的原开局岗位、劳动合同、工作和有限企业余额下的工资由 Rust 执行。

人物模块沿用正式人物 ID。工作和购买会更新经历。人物序章已接入伤病、诊疗、休息、识字、死亡和相关人口结算。健康与衰老参数属于开发假设。继承、完整学校体系、完整企业经营、行政组织、科技和战略军事仍待迁移。现状和施工顺序见 [Rust 正式游戏与迁移状态](../../docs/RUST_HOST_RUNTIME_REVIEW.md)。

原生游戏支持手动槽位、保存并退出及重启读档。每个档位保存在 `%LOCALAPPDATA%/WWO-Rust-Candidate/profiles/<配置名>/formal-world`，默认配置名为 `Default`，可用 `WWO_RUST_PROFILE` 指定。存档包含时间、人口、人物、市场、在途货物、账本、库存、合同、工资权益和军用方格内的交战。

军用方格陆战目前使用虚构测试编组。交战期间，战术模拟 1 秒等于世界时钟 1 秒，每步 50 毫秒。1×、2×、4× 分别每个调度周期执行 1、2、4 步。退出战场视图后，未结束的交战沿用相同规则，由 AI 控制。无进行中交战时，正式世界每 250 毫秒推进 15 个世界分钟乘当前倍速。交通、经济与人物沿用正式世界的分钟和日期结算边界。友军车辆可遮挡并截停弹丸，队友武器不造成伤害。

战场内使用 `P` 暂停或恢复，使用 `+` 和 `-` 切换速度。按 `F5` 暂停并打开正式保存槽位。读档从暂停开始，恢复世界时钟的亚分钟余量及交战的弹药、战损与位置。此前 Rust 存档从已有日期和交战步数继续。结束后可返回原格查看结果，或在另一方格发起演习，上一场结果仍随世界保存。

## 地表与海洋贴图来源

`python tools/build_surface_textures.py` 使用 Python 和 Pillow 生成 `src/land-material.png` 与 `src/ocean-material.png`。生成器只读内置随机种子和梯度参数。两张贴图均为 WWO 程序化素材，按 CC0-1.0 提供。土地贴图 RGBA 四通道分别保存林冠、草土、岩石和沉积物强度。海洋贴图的红色和 Alpha 通道分别保存远景海面和浮冰变化。新构建直接内嵌两张贴图。旧包里的 `ocean-detail-r68.png` 和 `ocean-ice-r68.png` 曾取自 R24 本地预览素材，分发授权缺少记录。新版构建和区域打包不读这两张旧图。

QPK 底色由高程、地类和矢量水域经项目调色与计算生成。现代近景 QDT 使用 ESA WorldCover 地类和 Copernicus DEM。密西西比历史 QDT 将 USGS 发布的 1890 年代调查多边形映射为地类和水域颜色。局部城市楼廓、道路与水面归属各自的数据许可。地标模型和 HUD 图集单独加载。原菜单画作的 CC0 署名见 [菜单素材来源](../../assets/menu/ATTRIBUTION.md)。

## R68 地标和城市 3D

正式地图用 `/` 搜索埃菲尔铁塔、巴黎北站、耶拿桥、威斯敏斯特钟楼、威斯敏斯特桥、Friedrichstraße 车站或吉萨金字塔。定位后可点击模型查看地标 ID 和经纬度。滚轮缩放，右键拖动改变方位，`V` 切换倾斜与俯视。四种地图模式共用地标位置和模型。查询使用地图资料，人物所在地继续由正式世界管理。

GLB 与原有摆放资料随 Rust 源码从 Git 恢复，并编入 EXE。近景按视野解码和上传，桥梁、车站沿用原 GLB 两档网格。读取原件的材质底色、顶点色和法线。桥梁沿用 R68 的显示坐标和桥面基准。

伦敦和巴黎先绘制历史城市地面分片，再随放大加入成组建筑和单体模型。同一 [R40 原创城市模块](../../assets/settlements/R40_SOURCE_AND_USAGE.md) 共享 GPU 网格，放置记录按视野加载。城市资料目录为 `data/city-models`，其中 `catalogue.json` 记录分片边界、数量、重建方法和署名。伦敦使用 1891–1896 年建筑外廓，屋顶和高度为重建估计。巴黎使用约 1900 年历史街区及街道重建资料约束单体放置，屋顶、高度及单栋位置为程序化重建。缺少分片时显示资源提示。

北京首期接入紫禁城的城垣、护城河、宫殿、庭院及御花园，并沿中轴接入景山御苑及五亭。局部几何使用米制坐标，由地标工作线程首次生成并缓存。历史尺寸与位置来源见[地点记录](../../data/local/beijing_forbidden_city_1900.json)。其他首都按[1900 年首都景观施工清单](CAPITAL_LANDSCAPE_1900.md)逐步建设。

程序生成城市的地块使用 `(city_id, i, j)` 定位。建筑在地块内再按临街侧（0–3）或设施组（`service`）与宅地序号定位。规划文件中每段 `building_runs` 给出首末宅地序号、WCB 文件及从零起算的首行。街段由 `street_id` 标识。相邻街段共享 `junctions` 中的节点，裁切后未到达原路口的街段不会继承该路口。

冻结名录使用 `tools/build_city_models.py <正式交通数据目录> <城市输出目录> --terrain <含 QWG 和 QPK 的地貌目录> --city-id <名录 ID> --revision <页版本>`。重复 `--city-id` 可生成多城，也可改用 `--batch 7`、`--batch 8` 或 `--batch 9` 选择整批。城市沿用名录的点位、人口观测和区域 Kit。规划文件记录已接通的民用交通和资料缺项。生成器在暂存目录完成所选城市，再加锁合并 `catalogue.json`。重跑可复用内容相同的分片。已有分片内容改变时须提高 `--revision`。

[`legacy-ordinary.json`](../../data/world_map/historical/city_landscape_1900/legacy-ordinary.json) 指定旧普通建筑及外置街道的归属。新城发布时，以实际街坊和全宽道路接替同城旧范围。普通建筑整栋保留或移除，跨越接替边界的旧街道保留外侧路段。独立地标和公园仍由原模型加载。`legacy_source` 记录必须保留的原始 WCB 和规划文件，后续扩大或缩小覆盖均从这些原件重算。

[`protected-places.json`](../../data/world_map/historical/city_landscape_1900/protected-places.json) 绑定原公园边界及独立地标占地。街坊、全宽道路和量化后的新建筑避开这些区域。同城旧普通建筑接替时也按这些边界清除重叠行，原始页继续保存在 `legacy_source`。规划中的 `protected_place_ids` 可追溯到公园来源或独立地标资料。公园边界沿用现有显示或建模资料，地标按现有模型占地避让。两类边界均保留其资料口径。

使用 `tools/build_city_models.py <输入资料目录> <独立输出目录> --terrain <正式地貌目录>` 生成分片。需要 GeoPandas、Shapely 2、NumPy、pyproj 和 zstandard。源码中的输入相对路径与资料包目录一致。通过 `--city london` 或 `--city paris` 可单独构建到暂存目录，再安装完整目录。授权与来源随目录保存。 [伦敦建筑资料](https://doi.org/10.5281/zenodo.19497435)，[巴黎历史重建资料](https://doi.org/10.34847/nkl.cbf5ecd0)

`tools/build_paris_fringe.py <输入资料目录> <city-models 目录> --terrain <正式地貌目录>` 从 Institut Paris Region 约 1900 年的 1∶50,000 建成区和道路离线生成巴黎外围景观。建筑位于建成区内，避开中央街区资料、水域、公园等开敞用地。相邻宅地共用部分临街关系，退距、方向和庭院后排按地块变化。较深的后排限于建成区内部。建筑从城市目录读取 WCB，外围道路由同一目录的 GeoJSON 街道规划绘制。道路宽度、逐栋建筑位置、高度和样式为景观重建。 [历史建成区](https://data.iledefrance.fr/explore/dataset/occupation-du-sol-en-5-postes-vers-1900-carte-de-france-type-1900-dile-de-franc1/) [历史道路](https://data.iledefrance.fr/explore/dataset/reseau-routier-vers-1900-carte-de-france-type-1900-dile-de-france1/)

## R68 地图与首页迁移

| 范围 | Rust 正式入口 |
| --- | --- |
| 世界地形、历史政区、经济图和军事图 | Rust 相机和专题图层。全球自然地面读取 Z0–Z7 QPK，近景读取 QSC。R68 旧底图仅作为兼容资源。 |
| 旧版区域地表和城市 | 既有 regional WCM 提供地形、城市和道路分片。伦敦另读取 `data/city-overlays` 的 1891–1896 年测绘建筑覆盖。伦敦扩展范围的历史道路需要独立来源。 |
| 地标和建筑群 | Rust 地标目录提供原有地标和局部街区。伦敦和巴黎接入城市建筑分片。约 1900 年人口达到十万的其他城市继续按同一标准建设。 |
| 菜单与画作 | 原有菜单、图集和字体继续使用。主题管理读 `data/menu-themes/catalogue.json`，一次载入一张作品并将模式和最近作品保存到现有界面配置。 |
| 迁移状态、旧主题说明及首页兼容提示 | 从玩家界面移除。R68 源码由 `archive/godot-r68-source-20261120` 归档保留。 |

伦敦瓦片由 `tools/build_london_city_ground.py` 从已有 GeoPackage 整理。巴黎及周边建成区与道路由 `tools/build_paris_city_ground.py` 从 Institut Paris Region 的约 1900 年、1∶50,000 资料整理。巴黎瓦片的建成区通道表示总体覆盖范围，道路笔画表示资料中的路线。数据版本、作者及许可见 [城市分片清单](../../data/city-overlays/catalogue.json)。画作来源与许可见 [主题清单](../../data/menu-themes/catalogue.json)。

`tools/build_surface_textures.py` 生成原创材质图集。地类和地物位置沿用现有数据。渲染按米制比例混合材质，并为每层生成 Mipmap。城市建筑的墙面和屋顶共享材质图集。建筑近景实例和合并网格从同一批 WGS84 放置记录生成。

`tools/build_city_water.py <已有地图资料目录> <输出文件>` 用巴黎 PTM 1900 和 OpenHistoricalMap 的伦敦道路重建现有道路索引。城市水陆使用 QWG。[OpenHistoricalMap 版权](https://www.openhistoricalmap.org/copyright)

局部场景的资源制作可调用 `tools/local_scene_data.py` 的 `read_city_scene(sources, buildings, (lon, lat), size_km)`。输入沿用道路原始资料目录和游戏 `data/city-models`。`size_km` 支持 5、25、50，输出 CRS84 的 GeoJSON FeatureCollection。建筑按中心选取，道路按几何交集选取。同一地物在各范围内保持原坐标和 ID。道路沿用 PTM 与 OHM 源记录 ID，建筑 ID 由城市、记录坐标及朝向确定。建筑记录指向现有 GLB 节点，路面、屋顶和墙面指向现有材质图集层。接口提供现有近景资料，全球高程及水域仍由 QPK 和 QWG 提供。

道路在四种地图模式中共用同一个基础渲染通道，专题交通线随后绘制。巴黎中心使用 PTM 街道。法兰西岛外围使用 IPR 约 1900 年的 1∶50,000 道路中心线，按交叉口的方向连续性推定道路等级。伦敦使用有年代记录的 OHM 道路，优先采用 1893–1896 年测绘和已整理的泰晤士河桥位。只有较晚底图线形的同期道路是位置参照。路面、部分路宽、人行道和 IPR 窄水道过河表现均为绘制推定。道路几何不提供给正式交通网络。

`build_city_water.py` 离线为旧城核心道路制作四级空间索引。各级沿用同一批中心线，按投影米数逐级接入干道、连接道路、街道和小径。矢量资料接替范围内退出旧道路着色，范围外保留已有栅格回退。`build_paris_city_ground.py --detailed-streets` 的分片用于旧版兼容和分层调试。`--blocks` 仍提供中景街区。原生观察接口可用 `road-layer` 选择 `composite`、`vector`、`fallback`、`ground` 和 `cover`。

政治地图「地点类别」按现有地点 ID 筛选，并可从地点卡片打开相应专题。 [编号地图标识图册](map-symbols.html)

`tools/build_city_parks.py <已有地图资料目录> src/city-parks.bin.zst` 生成杜乐丽园和圣詹姆斯公园的独立景观覆盖。杜乐丽园按主轴组织西侧开敞广场、林荫段和东侧花坛。圣詹姆斯公园沿 1827 年步道布置疏密不同的树列，保留湖面与小岛。地表林冠范围和近景模型取自同一份种植布局。现存边界与水面取自 OpenStreetMap，步道取自 OpenHistoricalMap。树位、花坛和历史边界细节属美术重建。单取圣詹姆斯公园湖关系的完整 XML，保存为资料目录的 `london_1890s/park-st-james-lake-reference.osm`。 [卢浮宫](https://www.louvre.fr/en/explore/the-palace/from-royal-garden-to-public-park) [英国皇家公园](https://www.royalparks.org.uk/visit/parks/st-jamess-park/history) [湖面关系 XML](https://api.openstreetmap.org/api/0.6/relation/276130/full) [OpenStreetMap 版权](https://www.openstreetmap.org/copyright) [OpenHistoricalMap 版权](https://www.openhistoricalmap.org/copyright)

`tools/build_historical_city_surface.py <已有地图资料目录> <正式 data 目录> src/historical-city-surface.bin.zst` 从现有历史资料生成两城地表覆盖并按面积聚合 mip。干地先分配给园林、屋顶、庭院、作业场、开放地、林地和道路，再给各用途选材。未分类面积默认沿用 QPK。巴黎北缘依据拉库尔讷沃市的档案，在历史地类和街区留出的部分空地推定菜地。菜地范围及条田边界均为美术推定。接近 5 公里档启用历史覆盖，10 公里档沿用原有表现。原有道路矢量和建筑模型接替近景细节。[六路口历史调查](https://lacourneuve.fr/sites/default/files/2019-02/140317-Etude%20historique%20du%20carrefour%20des%20Six%20Routes%5B1%5D.pdf)

巴黎资料采用 IPR 1900 年土地使用图及 Paris Time Machine 的街区、非建成地和道路。外围屋顶依据现有景观模型。庭院只在历史建成区内生成。IPR 图例列出第 0 类农业，但发布的矢量记录只含第 1 至 4 类。未分类区域保留资料缺口，现代覆盖仅提供美术参照。伦敦采用 1891 至 1896 年测绘建筑轮廓和已整理的同期道路。庭院和宅旁绿地根据历史建筑分布估算。已知公园保留其现有边界。萨里码头作业地根据 1895 年地图和附近测绘建筑布局估算。 [IPR 图例](https://www.institutparisregion.fr/fileadmin/DataStorage/IauEtVous/CartesEtDonnees/cartesetdonnees/opendata/MetaPDF/mos1900_ancien.pdf) [IPR 矢量资料](https://data.iledefrance.fr/explore/dataset/occupation-du-sol-en-5-postes-vers-1900-carte-de-france-type-1900-dile-de-franc1/) [Paris Time Machine](https://doi.org/10.34847/nkl.cbf5ecd0) [伦敦建筑轮廓](https://doi.org/10.5281/zenodo.19497435) [萨里码头测绘图](https://www.davidrumsey.com/luna/servlet/detail/RUMSEY~8~1~271015~90044134:London-Sheet-VII-89)

格陵兰和南极的接地冰川、浮冰架、季节性海冰与水域需要结合现有 QWG、QHW 和高程资料单独核对。本阶段继续使用现有极地分片。

## 全球地图验收

无窗口验收使用正式 Vulkan/wgpu 地图管线。运行 `wwo-map-lab --terrain-review --data <运行数据目录> --observe <临时目录/map.json>`。底图库沿用正式入口的默认选择规则。可通过 `--terrain-candidate <QPK库目录>` 指定候选库。`--terrain-level 0..7` 只打开并绘制指定层，缺页显示紫色。超过显存页预算时，响应中的 `exact_view_over_capacity` 标为真，可缩小取景范围。`--terrain-max-level 0..7` 限制自动 LOD 的最高层，并保留父级回退。严格观察单层替换时可另传 `--terrain-layer-candidate <候选.qpk>`，使用该库共享清单及河网资料，原 QPK 保留。

观察请求写入 `--observe` 指定的 JSON。每次使用新 `id`。`{"id":"pose-1","action":"focus","lon":11.25,"lat":46.4,"mpp":1000,"value":"north"}` 设置取景。`terrain-samples` 查询页表，`capture` 带 `label` 写入同目录 PNG，响应在 PNG 保存后写入。响应记录视口、投影、目标层、视图上限和九处像素中心的瓦片 ID 与混合权重。采样由 CPU 投影和实际提交的页表计算，贴近边界时可能与 GPU 投影有浮点差异。`selected_ready` 表示选中页全部上传，自动模式同时等待混合完成。`quit` 退出。该入口不打开游戏档案、不推进世界、不创建游戏窗口。

使用 `python tools/build_natural_terrain.py --verify <QPK库目录> --layer 6 --index-only` 遍历单层全球索引和瓦片记录边界。省略 `--index-only` 会解码该层及必要父页，检查同级边缘、高程、极区和父级误差。加 `--layer-candidate <候选.qpk>` 可在独立路径核对替换层。

每轮验收从亚洲、欧洲、非洲、北美洲、南美洲、大洋洲和南极洲各随机抽取至少一个 WorldCRS84Quad 区块，共至少七个。全洲采用同一个预先确定的抽样 Z。用版本固定的洲界和陆地数据建立候选池，纳入含该洲陆地的瓦片，包括沿海和岛屿。各洲候选按 Z/X/Y 排序后等概率、不放回抽取，优先排除上轮区块。候选不足时记录重复及原因。国家、城市、画面质量和地貌加载结果均不作为筛选条件。

截图前冻结名单。记录抽样种子、随机算法及实现版本、抽样 Z、洲界和陆地数据版本，以及每个区块的 WGS84 经纬度、分片 ID 和两档取景参数。相机中心使用瓦片中心。中心落在该洲陆地之外时，取瓦片内距中心最近的该洲陆地位置，距离相同按经度、纬度排序。每块至少检查区域和近景，记录相机中心、投影、视口尺寸、缩放倍率或米／像素，以及目标 Z。画面异常或资源缺失时保留原样本和失败记录。

每档截图前核对运行时实际用于绘制的资源版本、样本中心分片 ID，以及边缘涉及的瓦片层级。记录加载过程中的短暂父级与稳定后的降级，记录混合过渡涉及的层级及原因。现有 `--observe` 的 `target_level`、`view_max_level` 和各级驻留计数用于辅助判断。需要区分具体分片或混合层级时，按坐标核对运行时页表及渲染采样状态。无法确认实际分片时标记未验证。

每块检查地貌精度、山脉和河流连续性、海岸、地表颜色、瓦片接缝及缩放跨层切换。无对应地物和资料缺口分别记录。报告按洲列出原抽样名单、两档取景参数、实际分片和层级、回退原因、截图及检查结果。异常登记坐标、分片和原因。按全球统一规则修复后，在原样本上复验。

每轮另列 180° 经线、南北两极、同级瓦片边界和不同精度交界的固定专项检查。专项结果单列，七大洲随机样本仍须齐全。

### 全球数据层对照

在 `rust/strategic-host` 运行 `python tools/compare_map_geography.py <正式地貌库目录> <Natural Earth 矢量目录> <GSHHG 压缩包> <WorldCover 分类缓存> <NOAA 全球高程> <输出.json> --shoreline-ponds <GSHHG 第4层压缩包> --antarctic-coast <SCAR ADD EPSG:3031 压缩包>`。脚本逐页读取 QWG、QPK、QHW、QSC，并遍历 QHL 河段。报告按 Z0–Z7 记录适用的海陆、水体、地类和高程对照，列出较大的差异和对应分片。需要 NumPy、Pillow、rasterio、SciPy、Shapely 2 和 zstandard。

Natural Earth 1:10m 参照陆地、岛屿、湖泊、河线和冰川，GSHHG 参照 QPK/QHW 的水陆边界，SCAR ADD 区分南极接地陆地、浮冰架和冰舌。ESA WorldCover 2021 交叉检查 QWG 的常年水和冰雪，同时验证同源 QSC 的投影与分类。参考文件及采样尺度随输出保存。全球比对网格为 8192×4096，等经纬采样。NOAA 高程和河线距离只用于发现异常范围。河线与面状水域分别统计，河线距离无河宽含义。资料定义、年代及精度造成的差异应与正式游戏已复现的缺陷分别记录。

Z7 水文按复杂度加密。QWG 含边界的单元、Natural Earth 的岸线和河网、QHL 河段及 WorldCover 的常年水、湿地和红树林都可触发细查。单元每轴使用 8、16 或 32 个采样点，南北间距约 2.44、1.22 或 0.61 km。东西间距随纬度缩小。平稳区域沿用全球网格。`--adaptive-only` 只重跑此部分。`independent_screening` 记录 ESA 和不同来源的水面几何差异。`layer_conflicts` 记录同位置的 QWG、QPK、QHW、QHL 和 QSC 差异。键 `qsc_vs_same_source_worldcover` 专用于同源对照。单个 QHL 中点在陆地上可能是示意河线。重叠候选需从正式游戏复核。现用 ESA 缓存每 3° 只有 562 个点。潮时、冰川接地和历史河岸需额外资料。

### 正式游戏动态路线

在 `rust/strategic-host` 运行 `python tools/observe_global_motion.py <wwo-map-lab.exe> <运行数据目录> <已冻结的路线.json> <新输出目录>`。脚本启动 `--play --background --observe`，以独立档案进入正常游戏。进程为冷启动，系统文件缓存照常。输出保留正式渲染 PNG、游戏日志和 `frames.json`。`frames.json` 记录九个画面位置实际使用的分片和混合权重。`settled: false` 表示在等待上限内仍有资源尚未就绪。

`--profile-frames` 在计时段记录帧间隔、CPU 绘制、交换链等待、GPU 命令、地貌与近景地类读取和 QWG 上传。GPU 时间需要设备支持时间戳查询。正常前台使用被动计时，同时记录模拟推进和会话视图更新耗时。`--section troyes` 核对地图格号及选取。特鲁瓦路线需在冻结文件中提供 `troyes` 机位和 `troyes_cell` 方格。

`--section material` 从 `material` 读取 `[标签, 经度, 纬度, Z0中点米/像素, 近景米/像素]`。向内滚动检查加载和近景，向外滚动覆盖 Z5–Z6 与 Z6–Z7 的混合区间。帧状态记录实际使用的层级和混合权重。`--material-transitions-only` 重拍五种静态层级状态。性能计时段连续发出原生输入并省去取帧。

路线 JSON 中 `random_draws` 沿用冻结抽样名单。每项包含 `continent`、`lon`、`lat`、`regional_mpp` 和 `near_mpp`。`fixed` 为 `[标签, 经度, 纬度, 米/像素]` 列表，动态平移使用 `dateline-west`、`south-pole`、`z6-capacity` 和 `seine`。`nile` 和 `zoom` 分别为尼罗河和连续缩放的 `[经度, 纬度, 米/像素]` 相机元组。标签采用英文字母、数字和连字符。此次尼罗河用 `[30.98,30.87,25]`；连续缩放用 `[89.2,21.85,85]`。

默认运行七洲取景、固定专项、连续滚轮缩放、快速拖动与返回原镜头。可用 `--section views`、`--section edges`、`--section zoom` 或 `--section nile` 重跑专项。日期变更线记录跨线及返回时的中心页。滚轮到达常规最远镜头后再回缩。Z0 过远全景用正式观察接口单独取景，报告中注明其进入方式。尼罗河路线用 22 格出缩、24 帧横拖 110 像素、反向拖回、22 格回缩。每轮单列帧数和 P50、P95、最长帧。`timings.json` 保留帧间隔、地貌解码和读取耗时原值。

检查期间同时看三项水域状态。`water_geometry_view_wanted` 与 `water_geometry_view_resident` 是已准入页的需求与驻留，含 96 像素边界。`water_geometry_view_missing_outside_budget` 是当前视野覆盖、未准入且未驻留的 QWG 页，使用现有保守页投影边界。它随镜头更新，即使加载队列仍复用上次选择。将容量回退、尚在读取的已准入页和屏外预取分别记录。水域在 2,600 到 4,200 米/像素之间混合 QWG 与 QPK，达到 4,200 米/像素由 QPK 表达。页数表示容量和加载状态，视觉结果再按取帧判断。

## 本地构建目录

以下目录相对于 `D:/programs/WWO`。

| 用途 | 目录 |
| --- | --- |
| Rust 正式构建工作树 | `wwo-population-foundation-v32` |
| Cargo 构建缓存 | `.wwo-historical-population-v31-target`，由 `rust/strategic-host/tools/wwo-cargo.ps1` 管理 |
| 当前 Windows 运行目录 | 由 `runtime.json` 的 `program_directory` 指定 |
| 自然地理候选和回退 | 当前 Windows 运行目录下的 `natural-terrain-preview`，同机位交付截图在 `z7-review` |
| 地理输入和来源记录 | `offline-map-sources` |
| 单次临时观察输出 | `%TEMP%` 下的本次会话目录 |

### 正式版本与构建编号

游戏主版本只取 `rust/strategic-host/Cargo.toml` 的 `[package].version`。重大版本变更由用户决定。Cargo 使用三段版本。玩家看到前两段，正式编号至少三位。当前首个正式版本预留为 **WWO 1900 — 0.11 · Build 001**。后续依次为 Build 002、Build 003。组件版本、开局修订、协议和原生存档格式独立保留。

主程序构建时，`tools/game_version.rs` 将同一文字写入 Windows 文件属性和程序。标题栏、首页、地图、存档页的当前程序行与 `--version` 共用该文字。F10 和诊断保留短提交及完整提交。旧存档没有写入程序版本时，不用当前版本或经济开局号补写。

用户授权正式构建后，在 `main` 手动启动 `Main validation`（`workflow_dispatch`）。仅获准构建 0.11 Build 001 时，填 `official_release=true`、`archive_windows_game=false`、`expected_build=001`。构建前从 `wwo-build-sequence-<主版本>` 读取下一号，暂不登记。`expected_build` 仅核对序列，不能指定或重置编号。前置检查、二进制测试和交付目录准备成功后，登记时再按 Windows 文件属性核对版本。首次登记创建分支，后续只快进。每次写入后回读。旧 `wwo-build-sequence` 原样保留。

私有仓库先登记，再通过 Actions 保留交付目录 `WWO-1900-0.11-Build-001`。`build.json` 记录版本、通道、编号、完整和短提交、工作流运行号。仅在另获授权并手动勾选 `archive_windows_game` 时创建 GitHub Release 草稿并上传程序和回执。普通主线、PR 及仅选归档的构建使用 Validation。日常 `wwo-cargo.ps1 build` 使用 Development。`-IsolatedLocal` 使用 Preview，历史本地序列仅作内部记录。这些构建、测试和观察器均不登记正式号。

公开仓库还需将 `expected_main_sha` 填为获准的完整主线提交，`recipient_cert_der` 填为 RSA 公钥证书的 DER Base64。启动前用 OpenSSL 3 在仓库外的本机私有目录运行以下前三条命令。私钥仅留本机，保留到成功取回。

公开仓库先将加密程序和回执暂存到 Actions，上传成功后才登记。上传失败不占号。构件 `WWO-1900-0.11-Build-001-encrypted-<run_id>-<run_attempt>` 公开可见，保留一天。每次重跑单独命名，不覆盖旧件。暂存成功不代表登记或交付成功。

主控须确认当次工作流成功，并核对 `wwo-build-sequence-0.11` 分支头。首行须为 `WWO 0.11 Build 001`，`Source` 须与获准的主线提交一致，`Run` 须与当次 `<run_id>-<run_attempt>` 一致。遇冲突、回读失败或记录不符时停止交付，先查序列分支，禁止重复取号、复用已登记编号或跳号。

核对一致后，下载当次构件并解开外层，运行第四条命令。仅在命令成功后解压内层 ZIP，取出 `wwo-map-lab.exe` 和 `build.json`，再清理临时私钥。

```powershell
openssl req -x509 -newkey rsa:3072 -days 2 -subj /CN=WWO -keyout recipient.key -out recipient.pem
openssl x509 -in recipient.pem -outform DER -out recipient.der
[Convert]::ToBase64String([IO.File]::ReadAllBytes((Resolve-Path recipient.der).Path))
openssl cms -decrypt -binary -inform DER -in WWO-1900-0.11-Build-001.zip.cms -recip recipient.pem -inkey recipient.key -out WWO-1900-0.11-Build-001.zip
```

`Windows UI screenshots` 仍在匹配的主线提交上生成并核对九帧。公开仓库只有手动勾选 `publish_preview` 才上传截图及诊断并写回主线。

F10 还能查看资源路径和数据来源。F10 打开后，F11 可重新读取主题、城市分片和资源目录下 `debug-resources` 的 `globe.wgsl`、`landscape.wgsl`、`land-material.png` 及 `urban_landscape_r40.glb`。加载失败会报告对应资源并保留有效版本。

`wwo-cargo.ps1 build -ReleaseProfile --offline --bin wwo-map-lab` 使用共享缓存构建本机性能候选。候选不会触发正式程序更新。正式 Windows 构建仍由 GitHub CI 执行。

`wwo-cargo.ps1 build -Restart` 继续用于显式授权的本机开发版替换。该操作会更换已安装程序，构建后先请求旧程序正常退出。旧程序通过原退出对话框保存。新版渲染首个就绪画面后删除临时回退文件。更新期间写入的自动存档可由新版恢复。读取失败时，首页显示原因。

正式构建交付后，用独立档案确认启动、世界推进、地图切换和重启读档。保留当前发布、必要回退及对应数据，清理本次已退出的观察会话、重复打包和可再生构建输出。地貌构建的临时母栅格用于续建，只有当前预定层级生成并核验后才清理。移除已合并的临时工作树前，核对 `main`、远程引用、未提交和未跟踪文件，再用 `git worktree remove`。R68 和未合并的独立工作线保留原工程与资产。

## R68 对照

正式 Windows 宿主默认或使用 `--play` 启动 Rust 原生会话；`--resume` 继续原生槽位。`--r68` 已停用，不能从当前宿主启动 Godot。历史源码、旧资料和离线工具可按 [R68 源码恢复步骤](../../docs/BUILD_AND_RECOVERY.md#恢复-r68-源码) 恢复；不影响原生读档。重建 HUD 时，`tools/build_hud.py` 使用原版美术资源与仓库中的 `tools/hud-bridge-glyphs.txt`；该文本完整保留原两份桥脚本对 HUD 的字形贡献。

### 第 4 波：具体人物主动行动

`formal_bootstrap::character_actions` 提供 `quote_character_action`、`start_character_action`、`cancel_character_action`、`character_action_records`、`character_resources` 与 `publications`。玩家与具名 NPC 使用同一入口；行动占用正式分钟时间，和工作、个人预约、旅行互斥。六种 `CharacterTrait` 可通过有成本、有失败概率的训练解锁，修正耗时、费用、成功率和暴露消耗。参数是开发假设，非历史测量值。

组织入会/秘密渗透、组织活动、竞选和游说写入正式成员、领导者或政策倾向；`civic_leader`、`organization_control_bps`、`organization_policy_bps` 可供后端读取。公开旧式入会仍只授予原有会员身份，不自动赠送行动影响力。地下会员与公开名册分离。议会派系的领导权不等于政府公职，改制仍须经过既有 `formal_regime` 权限。

办报指定政区、目标思潮、合法/地下形式和每期 `paper_milli`（商品目录的一千分之一单位，纸张为公斤），每七天从当地正式库存购买纸张。缺钱、缺纸、编辑离开或风险过高时停刊一期并记录原因，不扣资源、不增加影响；下期重试。`district_ideology_bps` 返回动态五系份额，顺序为 conservative/liberal/nationalist/socialist/militarist，始终合计 10000。印量影响传播量，不能以低印量获得大印量的效果。

新工坊按标准工业配方的 1/100 批次/日加工，原料向上取整、产品向下取整；无免费库存或劳动力，仍受正式市场需求、材料、工时与工资结算约束。`offer_character_equity` 要求当前所有者明确同意指定投资人、资本和股份，`Invest` 完成后把预留资本划入企业。旧式合伙没有明确股比时拒绝推断股份，保留其原有权利。`enterprise_equity` 记录股份与经营者，`distribute_character_dividend` 仅能分配已实现留存收益，不能把投入资本当利润。

原生存档兼容 `wwo_rust_formal_world_v1`，新增 `character_actions`、`enterprises.workshops/equity` 均有 serde 缺省值。恢复时校验行动时序、冻结资本、费用收据、股份、报刊和思潮历史；旧存档无需补字段。

验收数据由 `character_actions_180_day_lifecycle_exports_real_metrics` 测试输出：设置 `WWO_WAVE4_EXPORT` 为绝对输出目录，然后运行该测试；`python tools/world_data/plot_wave4_a.py` 将 `local-artifacts/world-data-audit/wave4/wave4_a_metrics.json` 绘制为两张 PNG。巴黎贫寒工人和伦敦 NPC 使用真实开局资金与市场，包含随机失败、第 45/90 天读档续跑；图表展示后端推演，不代表前端实机验收。

## 第 9 波 9-B：政治动荡与市场能力专题

政治视图的“动荡与危机”和经济视图的“市场能力”由 `thematic_overlays` 只读聚合正式世界，`thematic_map` 管理图层偏好与投影。热力底色和警示/枢纽可分别开关；地理、军事、商品物价、既有国旗与占领着色继续使用原入口。专题复用现有政区状态缓冲，不增加水域纹理、私有水面、着色器绑定或模拟存档字段。

所有指数限制在 0—10000 基点。动荡分量的显示权重为：基础动荡 30%、活跃饥荒/大罢工/革命动荡 25%、战争疲惫 15%、粮食与温饱缺口 20%、激进思潮张力 10%。基础动荡与正式已叠加政策、战争和危机的公布动荡分别显示，避免把后者作为基础再次叠加。思潮张力读取现有民族主义与社会主义份额；权重是界面解释约定，不改变危机触发条件或思潮演化。

市场分量权重为：所属中心市场当日销售收入 25%、有成交的商品比例 10%、关键商品七日库存满足率 25%、实际铁路/港口接入 15%、活跃企业产能 15%、已出资且正常履约的信贷活力 10%。销售收入读取正式 `LocalMarket.sales`，是扣除佣金后的商户收入，不冒充成交总额。不同规模市场的金额与产能按本次真实中心市场集合归一化。开局没有已结算交易日，收入与交易活跃度不纳入分母；缺失观测不会补成零产能或虚构交易。悬停显示每项基点、权重、可观测权重以及所属市场汇总的口径。

政区市场底色只沿正式市场供应辖区映射，直接显示所属市场的真实汇总能力；同市场政区同值，不虚构区内独立成交或产出。有真实市场但缺少枢纽定位时保留能力读数，仅把辐射标为未覆盖；无市场绑定的政区才显示缺测底色。地理可观测时，展示辐射系数为 `3500 + 6500 / (1 + 距离公里 / (80 + 320 × 接入度 / 10000))`，仅用于辐射连线的显示强度和悬停，不乘入能力底色；缺失坐标不生成虚构枢纽或连线。辐射连线表示已有辖区关系，不声称是已执行货运。七日库存是缓冲能力；日结算后的缺口警报读取实际未满足需求与温饱缺口，流量供应充分但库存低的市场不会被当作严重缺货。开局库存风险单独标识。

归一采用 `综合值 = round(Σ(已观测分量 × 原权重) / Σ已观测原权重)`。活跃危机取最高压力：饥荒/革命 10000、大罢工 8500、银行恐慌 6500、工业垄断危机 4500；技术突破不作为危险信号。粮食温饱项为 `50%营养缺口 + 25%基本满足缺口 + 25%两日粮食储备缺口`，战争项取本地与政府疲惫的较大值。

市场金额与产能的规模函数是 `log(1 + 本值) / log(1 + 当日全体中心最大值)`。接入项为 `4000R/(R+100) + 4000P/(P+100) + 2000min(D,4)/4`，R/P 是实际开放铁路/水运可用容量，D 只计算这些连接；港城转接仅传递实际已接入的水运能力。沿用正式路由已经允许执行的连接和已有估计运力，不把原型来源标签误当作禁行。没有真实路由节点的汇总市场不纳入接入权重，不补成零铁路。企业项读取正式工业厂及已有启用小企业；后者用自身配方单位和现场价格估名义产能，避免误用大宗单位价格。开局取产能规模，日结后为 `60%产能规模 + 40%已观测工业实际日产出/对应产能`；仅有累计批次的小企业不伪造日流量，没有可观测逐日产能时仍取名义产能规模。悬停另列企业日利用率的产能覆盖率。信贷项为 `可用银行现金与正常履约本金之和的规模 × 正常履约本金/未结本金`，无贷款时履约质量取满值，资金量仍须真实存在。所有比例最终截断在零到一之间；这些显示尺度不写回任何模拟值。

快照缓存键包含模拟日、世界实例和显式脏代次。同一日的镜头移动、悬停及图层切换复用快照；跨日、换档及会改变指标的正式行动才重建。投影另按镜头与视窗缓存，全球/区域可见辐射线有数量上限，不在每帧重算全球政区。图例是与正式颜色完全一致的五级中文结构化数据，未知指标另有“资料未覆盖”色块。

### 专题验收复现

先恢复现有正式测试地图，再以正式政区源矢量构造只供无头读取的全球目录：

```powershell
python tools/restore_map_test_resources.py --data rust/data
python -m pip install matplotlib numpy shapely pyproj rasterio scipy ispc_texcomp pyshp Pillow zstandard
python tools/world_data/plot_wave9_b.py --prepare
$env:WWO_WAVE9_CATALOGUE = Join-Path $PWD 'local-artifacts/world-data-audit/wave9/inputs/world.json'
$env:WWO_WAVE9_EXPORT_DIR = Join-Path $PWD 'local-artifacts/world-data-audit/wave9'
cargo +stable test --locked --manifest-path rust/strategic-host/Cargo.toml --lib wave9_b_native_180_day_preview -- --ignored --nocapture
python tools/world_data/plot_wave9_b.py
cargo +stable test --locked --manifest-path rust/strategic-host/Cargo.toml
```

目录使用生产打包器的已登记源几何和地点归属规则，再沿用现有正式官署驻地登记，覆盖全部 8722 个资源政区，不把旧发布包的法国局部目录冒充全球目录。伦敦的几何落点属于米德尔塞克斯，现有官署名册则登记在相邻萨里郡；验收目录沿用该正式驻地，核对两区同属英国，并在 preparation/scenario 和图注中记录差异，几何与法理状态不变。元数据模式禁止生成栅格或替代水域掩码；预览保留源矢量已有年代和几何精度限制，正式游戏继续以 QWG 为唯一水陆边界。

准备脚本在 inputs/data 暂存正式运行所需的最小人口依赖和全球源目录，再通过原生 load_from 初始化；AI 邻接、企业和市场与普通启动经过同一条路径。

测试导出原生开局与连续推进 180 天后的全图色表。战争压力情景由德国—美国宣战、德国在汉堡、美国在纽约各征募 120 名步兵、第 125 天起柏林/东京/纽约正式供应政区被争夺组成；不增发现金、不改价格、产量或危机阈值。该情景用于观察系统响应，不是对 1900 年历史事件的重演。外交 AI 可以按原规则停战和谈，测试记录实际战争天数与疲惫峰值，不强制战争持续 180 天。德国使用已有独立汉堡人口池；柏林与科隆在现有普鲁士人口池中共用人口，正式规则不允许把跨区共用池当作唯一城市征兵池。危机名称、主因、发生/解除日期和战争疲惫来自原生记录，未发生的革命不补画。

产物位于 `local-artifacts/world-data-audit/wave9/`：`wave9_b_1900.json`、`wave9_b_day180.json`、`wave9_b_scenario.json` 及两张 `wave9_b_*_overlay_preview.png`。测试同时记录全图构建耗时、缓存命中率和只读前后状态比较；全图构建预算为调试断言配置 1500 毫秒、关闭调试断言配置 250 毫秒。Main validation 显式运行该较长情景，并保留全量 Rust 测试与 PNG/色表附件。源矢量 PNG 是专题数据和绘图验收，不等于完整 Windows 游戏窗口实测。

### 本次全图验收记录

验收目录共 9058 个政区，其中二级政区 8713 个，覆盖全部 8722 个资源登记 ID（其中 9 个不是二级政区）。已有正式市场绑定覆盖 5496 个政区，另外 3562 个保留“资料未覆盖”，不把缺失指标解释成低能力。可定位中心市场 150 个，真实供应辖区连线 4020 条。

本地调试配置实测：9058 个政区的开局色表构建 30.782 毫秒，第 180 天构建 49.816 毫秒；同日连续 600 次读取全部命中缓存，总计约 1 微秒（计时分辨率有限）。独立 8722 个资源政区的缓存基准首建 13.038 毫秒，随后连续 3600 次读取命中，含首建的整体命中率 99.9722%。这些耗时只计指标和色表构建，不含载入、JSON 导出、绘图；不是显卡帧率承诺。

180 次原生逐日推演用时 187.947 秒。原规则下战争持续 71 天，德国/美国疲惫峰值分别为 6230/1165 基点；第 180 天均已恢复为零。累计饥荒 1167 次、大罢工 3 次、革命动荡 0 次；第 180 天仍活跃 684 次饥荒和 3 次大罢工，共涉及 685 个政区。没有为验收补造革命事件。

开局六个指定枢纽的市场能力为：纽约 5645、伦敦 5534、柏林 4837、东京 4673、巴黎 4473、上海 1775 基点。这是现有模拟指标及其覆盖范围的计算结果；上海等地区的企业和信贷覆盖仍有限，不能把本图作为已通过历史统计校准的城市实力排名，也不为改变排序回写开局经济数据。开局尚无结算日，销售与活动权重留空。

两张 PNG 与情景记录随本次变更保存；完整色表以 `wave9_b_1900.json.gz` 和 `wave9_b_day180.json.gz` 无损压缩保存，解压后与测试导出的 JSON 逐字节一致。连续集成仍生成原始 JSON，并与 PNG 一起作为验收附件保留。

## 第 9 波 9-A：资源与在途货运覆盖层

地理资源使用 `resource_overlay` 的只读快照，经正式 `Camera` 投影后交给 `overlay::Mesh`；`resource_map` 在原资源抽屉内提供八类快捷筛选和总览。低饱和色块透明度最多 40/255，近距离显示城市模型时停止土地色块，保留原有地貌与城市模型渲染。静态目录按需加载，投影按相机、窗口、年代和筛选缓存，不依赖原型 `map_modes.json`。

经济地图的 `freight_overlay` 读取已存在且正在执行的预约货运腿。进度由该腿真实开始/结束分钟计算，沿登记铁路/海运折线按球面弧长插值，并保留方向。橙色菱形表示列车，铁锈色表示公路车队，青蓝船形表示货轮；货量分为 0—4、5—24、25—99、100 以上四档。只读接口提供中文商品名、起讫地点、整批预计到达日、聚合数量及当前航段封锁/绕行状态。封锁以正式海军访问状态为准；对具体货批按其出发地和外交关系判断，不把中立货轮误标为已被截停。可见受阻或绕行航段采用红色虚线。

| 图层/LOD | 相机米/像素 | 聚合网格 | 标记上限 | 标签上限 |
| --- | --- | --- | --- | --- |
| 资源远景 | ≥8000 | 54 px | 144 | 0 |
| 资源中景 | 1200—8000 | 32 px | 240 | 12 |
| 资源近景 | <1200 | 22 px | 360 | 24 |
| 货运远景 | ≥9000 | 56 px | 96 | 0 |
| 货运中景 | 900—9000 | 36 px | 192 | 0 |
| 货运近景 | <900 | 22 px | 384 | 0 |

资源单帧总顶点上限为 16,384，含标签预留；土地色块远/中/近景分别最多 640/1024/1280 个。标记另有 16 px 最小中心间距。货运单帧顶点上限为 24,576，其中警示线至多 8192 顶点、64 条可见航段，每条最多 256 个采样点。货运按屏幕网格、交通种类和八方向聚合，优先保留警示和高货量，合计数量与载量保留在命中快照中。所有预算均为图层几何上限，不等同于完整游戏的 GPU 帧率保证。

混合资源簇明确显示“混合资源”，命中快照逐类列出记录数；单类簇才显示资源名与数量。产能、面积和海岸长度只对应代表记录，不能将聚合计数解释为合计储量。

自然资源数量保留来源语义：矿点储量未知时为 `None`；政区生产上限不是地下储量。高产耕地筛选已有校准小麦产能基点大于 10000 的配置，或已登记谷物容量密度不少于 1000 毫单位/日/平方公里的记录，土地颜色仍使用原有历史覆盖率。渔港表示与同市场近岸资源相邻（300 公里内）的正式港口，产量/可用量保持未知，不把港口存在解释为已核实渔获。

几何同样保留来源精度：已有历史铁路走廊使用走廊折线；已有海运几何使用原航线。仅登记端点的服务关系继续标为 `ServiceRelation` / `RegisteredEndpoints`，不宣称是测绘轨道或经过水陆避让验证的航迹。`ResourceHit` 与货运 `Marker` 内的 `CargoInfo` 提供轻量只读命中数据，供第 10 波 HUD 挂接；本次不调整主 HUD 框架。

### 资源与货运验收复现

`Main validation` 恢复现有正式地图页后运行以下导出，再运行全量 Rust 测试与 Windows 正式构建：

```powershell
$env:WWO_WAVE9_EXPORT_DIR = Join-Path $PWD 'local-artifacts/world-data-audit/wave9'
$env:WWO_WAVE9_BASEMAP_DIR = Join-Path $PWD 'rust/data/maps/regional-2026-11-14'
cargo +stable test --locked --manifest-path rust/strategic-host/Cargo.toml --bin wwo-map-lab wave9_overlay_headless_export -- --nocapture
python tools/render_wave9_overlays.py local-artifacts/world-data-audit/wave9
```

无头测试推进 180 个原生结算日。第 168 天通过已有外交与海军命令让法国地中海舰队在苏伊士对英国实施封锁，用于检验图层对真实状态的读取；不注入货批、现金、燃料或修改模拟参数。日常 `cargo test` 未设置导出目录时只验证相同构建器及有限坐标/索引，不重复运行长情景。

`wave9_overlay_projection.json` 保存真实投影、颜色、三角形索引、只读命中数据与逐日统计；Python 仅合成已经投影的图元，生成 `wave9_a_geo_resources_overlay_preview.png` 和 `wave9_a_econ_in_transit_freight_preview.png`。底图为现有 ETOPO 包的参考地形；验收图验证图层与投影，不冒充 QWG 地形、精细城市模型或完整 Windows 游戏窗口截图。

### Wave 7-B1 原生长程基线

`wwo-formal-state baseline` 是独立无头子命令，默认推进 3,650 天、每 30 天保存一次 JSON 检查点。每天另存完整指标和账本对账，供报告精确定位首发日；异常保留最后成功日和失败字段。默认 `cargo test` 不运行长程基线。它创建完整原生世界中的普通个人开局，不执行主权玩家命令、不注资、不修改库存、AI 或任何玩法参数；陆战继续使用正式固定步长和领域结算。

远端工作流 **Wave 7 B1 native baseline** 使用 Release、整数溢出检查和可选 `baseline-profile` 阶段计时。它复用 Main validation 的正式地图恢复与源政区目录准备，不允许缺失目录时静默退为无政区世界。编译、资源准备、绘图时间与推演时间分开。无头输入的城市模型安装覆盖保存在 `runtime_coverage`，没有安装城市地块时不得把扩建缺失直接归为数值调平问题。

已准备运行目录后，可从仓库根目录复现（Linux 构建需加 `--features baseline-profile,winit/x11`，Windows 使用 `--features baseline-profile`）：

```bash
export WWO_DATA_DIR="$PWD/local-artifacts/world-data-audit/wave7/b1-inputs/inputs/data"
export WWO_BASELINE_PREPARATION="$PWD/local-artifacts/world-data-audit/wave7/b1-inputs/inputs/preparation.json"
export WWO_BASELINE_SOURCE_COMMIT="$(git rev-parse HEAD)"
export WWO_BASELINE_BUILD_PROFILE=release
export WWO_BASELINE_OVERFLOW_CHECKS=true
CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo build --release --locked \
  --manifest-path rust/strategic-host/Cargo.toml --bin wwo-formal-state \
  --features baseline-profile,winit/x11
rust/strategic-host/target/release/wwo-formal-state baseline \
  --days 3650 --sample-every 30 --time-budget-seconds 1200 --fallback-days 1095
python tools/world_data/plot_wave7_b1_baseline.py
```

本轮禁止在云端协作容器运行上述 Release 构建；构建与长程推演只在授权的 GitHub Actions 执行。`--output` 可指定 JSON；默认输出目录为 `local-artifacts/world-data-audit/wave7`，绘图脚本同目录生成 `wave7_b1_baseline_health_check.png` 和 `wave7_b1_baseline_report.md`。

在第 1,095 天检查累计墙时：若按实际速度估算 3,650 天将超过 1,200 秒，则保存三年结果并标为 `fallback_projected_budget`。否则继续，累计到 20 分钟时保留当前检查点。不到三年即耗尽预算或原生状态出错时明确失败；不跳过坏日、不强制结束战争。默认天数是用户指定的名义十年；Gregorian 时钟的实际终点为 **1909-12-30**。

JSON 内保存指标定义。总产出是含中间品的商品总产值，不是 GDP；物价是固定开局基准的组内等权价格相对数；企业开工率同时披露无法观察日生产的服务/零售企业；营养不足暴露人数与累计饥荒死亡分开。日结、AI、军务、行政刷新等十二个互不重叠的计时桶仅定位阶段，剩余原生耗时单列 `unattributed_native`；`output_seconds` 计已完成检查点写出，当前最终写出不在该文件快照内。
