# P78 全球桥梁离线数据

## 范围

输入是 366bd655 的 2,932 条 P77 地理边和本机 WWOWAT01 水域。输出是按道路等级推定的过水位置。P77 的 ferry 记录没有建桥年份。QWG 和 Natural Earth 含现代水文。此表不能证明 1900 年已经通桥，不改变渡运、寻路或运力。

模型在 assets/models/1900/bridges-v1。ZIP、对应 .sha256 和 3380 × 3000 接触表保存在本机。四个 GLB 合计 1,448 个三角面。验证数据见同目录 validation_report.json。

|等级|模型 ID|三角面|独立位置|
|---|---|---:|---:|
|0|bridge_timber_truss|260|3,153|
|1|bridge_stone_arch|360|5,054|
|2|bridge_iron_truss|400|1,234|
|3|bridge_viaduct_rail|428|775|

## 生成规则

1. P77 将湿段切为 ferry 和 sea。跳过全部 258 段 sea。27,011 段 ferry 中，球面全长小于 79 米的段不可能达到椭球跨度下限。其余按 QWG 分页、子格、岸线交点和水平边端点纬度切分，连续水区跨折点合并。
2. 沿用 build_natural_terrain.py 的 water_class 分类顺序。排除 QWG 海面、Natural Earth 湖泊相交段以及缺乏河流依据的内水。10,208 处命中 QWG 河流层。另 8 处命中 QWG 内水和 Natural Earth 河道中心线。归类为海面的窄湾、潮汐河道和海峡也会被排除。
3. 两岸直线按 WGS84 椭球反算，保留 80 至 1,800 米。两端沿桥轴各外推 1 米须为陆地。折线路段另核对直线是否穿岛。序列化回读时，岸点舍入容差为 1 毫米。
4. 64 处保护中心取自 f1011350 的 docs/P73_SUPERCITIES.md 首表实机坐标。塔桥、布鲁克林大桥和包含外白渡桥的虹口码头各留 900 米，其他地标各留 350 米。桥轴再向外留跨度的 19% 加 5 米。半径为离线设计值。按整条线段避让，未执行游戏内碰撞测试。
5. 两岸经纬度舍入到八位小数并忽略方向后去重。同位时取最高等级，再以 edge_id 和 leg 排序。另保留 2,360 个共用绑定。两次生成的 gzip 逐字节相同。

## 表字段

data/world_map/corridors_1900/bridges_1900.jsonl.gz 每行一个位置。lon、lat 为两岸测地线中点。banks_lon_lat 按主边行进顺序存两组经纬度。bearing_deg 从起岸真北顺时针量至对岸。span_meters 是两岸距离。模型沿 +Z，纵向缩放为 span_meters / 12。bridge_id 对应 GLB 文件名去掉扩展名。grade_1900 来自 corridor_grade_1900。edge_id 与 leg 联合定位原段。shared_edges 保存其余绑定。water_source 记录判水依据。

## 城市和历史限制

bridges_1900.report.json 按 16 座超级都会各自四个地标坐标的均值及另 8 座沿河城市的参考点，取 12 公里半径。另列东河、哈莱姆河、苏州河口和大涅瓦河窗口。输入统计按至少 79 米的水段首尾中点，输出按去重后的桥位中点。窗口可能相交，不可求和。

|区域|位置数|说明|
|---|---:|---|
|伦敦|5|本机 Historic England 保存桥梁摘录仅 7 项，不能覆盖全城|
|巴黎|16|市中心另核对 Paris Time Machine 1900 道路|
|纽约|0|东河上游 3 段均属 QWG 海面，哈莱姆河窗口没有合格原段|
|圣彼得堡|4|大涅瓦河专项窗口没有合格原段|
|莫斯科|11|按市区窗口计|
|布达佩斯|6|按市区窗口计|
|上海|0|苏州河口及市区窗口没有合格原段|

巴黎以 2.34°E、48.86°N 为中心，6.2 公里内有 3 个推定位置。与本地 Paris Time Machine 的 120 段 typvoie=pont 线要素比较，最近距离约 142、195 和 282 米。未把桥位移出绑定路线，也未将这些位置认定为历史桥址。参考资料为 [Paris Time Machine 1900](https://doi.org/10.34847/nkl.cbf5ecd0)，ODbL 1.0。伦敦资料为 london_1890s/historic-england-surviving-bridges.geojson。

## P77 运行时接入

渲染线以 Build 556 为底。桥梁资源取自 fb3a7b87 和 65c43648。冷加载时只解析一次点位。每个去重点放一件模型。共享绑定只供线路查找。模型沿 +Z 按跨度伸缩，横向比例上限随标尺从 48 渐变到 138，不超过跨度比例。高度比例上限 19。5 km 档加宽机车轮廓，半车长保持在折返余量 600 米以内。车辆按同一模型的 deck_y 抬升，沿岸陆段过渡。离线保护圈用原始点位。运行时定向测试另用实际放置的 64 处地标包围盒核对。

车船显示取自 c819dc6f，移入 24bb271c 的货运读取部分。开局保留 123 列蒸汽列车和通过水面检查的民用船只。没有货运订单时，它们表示地图班次，不代表在途货物。已发运货量调节显示数量与速度。线路关闭或仅有扣留货物时停止显示。未接入 P75 军事态势和兵牌。

铁路使用 P77 已截到站头的折线。只连接同一边、同一过水段、两岸分别相差不足 2 米的桥位。无桥或不匹配时取最长连续区间往返。内河和海船使用 QWG 检查过的通航窗口。位置、尾迹和 2 km 烟羽共用宿主暂停时钟，不触发重绘。以上为渲染规则，不改运输调度或存档。

政治图在 80 像素标尺首次达到 50 km 时显示国旗和国界。内部行政线更细，随缩小渐隐。经济、军事图沿用原有图层。地表噪点固定在地球坐标上。运河岸线限于 QWG 有水的苏伊士和京杭大运河江苏段的直线区间，不新增水域。苏伊士修整四段，江苏修整两段。基尔和科林斯缺少连续水面，未改动。

## Build 562 局部实测

RTX 3050 Laptop GPU，Vulkan，前台 1920 × 1080。暂停模拟，每城拖动并缩放 160 帧。伦敦、巴黎、北京、纽约、布宜诺斯艾利斯依次为 53.92、55.50、56.50、56.54、56.63 FPS。800 帧平均 55.80 FPS，最低连续 30 帧均值 50.13 FPS，最长 38.96 ms，超过 50 ms 的帧为 0。Windows 进程专用显存采样峰值 381.23 MiB。停止交互后 4 秒重绘 0 帧，最后 24 个进程 3D 引擎采样均为 0%。

开局 123 列车、192 艘船。浦那至赖久尔线在 76.47336°E、17.14491°N 经过 1,377 米铁桁架桥。运行 13.71 秒后车体投影中心从 (641, 360) 移至 (628, 354)。再次暂停 4 秒，交通时钟保持 13.810552 秒，位置不变，重绘 0 帧。2 km 档该机车提交 3 个烟羽面片。

六张 1280 × 720 游戏原图留在本机 p78-crossings。每图中心、四边、四角共九点，目标层均无回退。北京、巴黎、布宜诺斯艾利斯、过桥视图分别命中 Z7 的 210/35、129/29、86/88、182/51。利物浦至曼彻斯特命中 Z7 的 125–126/25–26。比荷卢政治图命中 Z6 的 63/13、63/14、65/13、65/14、67/14、68/13。

## 离线复建

使用 P77 的 Python 3.12 环境及 Shapely、pyproj。本机 QWG 位于 WWO 下 wwo/local-artifacts/strategic-map-phase4/data/worldcrs84quad-15s-v2-hydrology。外部资源不重复入库。

~~~powershell
$env:PYTHONPATH = 'D:/programs/WWO/offline-map-sources/python-libs'
$python = "$HOME/.cache/codex-runtimes/codex-primary-runtime/dependencies/python/python.exe"
$qwg = 'D:/programs/WWO/wwo/local-artifacts/strategic-map-phase4/data/worldcrs84quad-15s-v2-hydrology/water-geometry.qwg'
& $python -B -X utf8 tools/world_map/build_world_bridges.py --water $qwg --sources D:/programs/WWO/offline-map-sources
~~~
