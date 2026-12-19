# WWO 1900 · 超级都会多点地标集群包 · 第 2 批

俄意土帝都：圣彼得堡、莫斯科、罗马、君士坦丁堡。版本 v1，制作日期 2026-12-15。

## 内容

- `glb/`：16 个独立 GLB；每座城市 4 个。
- `manifest.json`：用户给定经纬度、GLB 实测包围盒、尺寸、面数、字节数、逐件 SHA-256、造型说明及历史来源。
- `preview_supercities_east_med.png`：深灰背景、正交投影、45° 俯视接触表。
- `validation_report.json`：独立 GLB 字节回读与基础封闭审计的完整结果。
- `source/`：完整 Python 几何生成、Blender 导出/导入/渲染、校验、接触表与打包源码。
- `blender_build.log`：本次 Blender 导出、导入与渲染日志。
- `CHECKSUMS.sha256`：包内文件 SHA-256（不自包含该清单）。压缩包本身的校验在外置同名 `.zip.sha256` 文件中。

## 实测规格

16/16 件通过独立回读。总计 **9,873 tris**，单件 **545–650 tris**。
每件严格为 **1 mesh / 1 primitive / 1 material**，TRIANGLES 模式，平坦面法线，标准 `COLOR_0` FLOAT RGB。
材质采用统一粗糙度 0.88、金属度 0、无自发光、OPAQUE。金色由顶点色表达，避免额外材质分割。
颜色在源码中以 sRGB 编写，导出前转换为线性 RGB；GLB `COLOR_0` 已是线性色，不应再做 sRGB 到线性的重复转换。

**零退化面，零图片、零贴图、零外部 URI、零动画、零蒙皮。**
所有文件为 glTF 2.0 二进制，自带全部几何与色彩，无需额外资源。

## 坐标与摆放

- Y-up，右手坐标系；主入口/组合正面朝 `+Z`。
- 每件按其整个几何包围盒在 XZ 平面居中，中心 `(0, 0)`；模型节点无平移、旋转或缩放。
- `Y=0` 为建筑基线；暗色石裙从 `Y=-0.35` 封闭到 `Y=0`。
- 共 138 个独立闭合基础，最大声明侧向外扩 0.12。星堡采用 0.08 法向外扩的斜接石裙，最尖角实际外伸约 0.2441，仍低于 0.25 限制。院落、柱廊中央、星堡内场、港池和地标间隙均没有整体铺地托盘。
- 廊柱下弧形细基础、铁路轨条、结构性码头和桥面属于建筑构件；渲染用深灰地面不在 GLB 内。
- 包围盒数值直接读取 GLB float32 POSITION，单位为风格化 WWO 模型单位。它们不是测绘米制尺寸；实际游戏缩放由调用方决定。
- 经纬度逐项保留用户给定值。每件是识别性地标组合，组合内部间距经过压缩；不要把内部楼体间距作为真实地理距离。

## 16 件清单

| 文件 | 城市 | 三角面 | 纬度 N | 经度 E |
| --- | --- | ---: | ---: | ---: |
| `spb_winter_palace.glb` | 圣彼得堡 | 545 | 59.9398 | 30.3146 |
| `spb_isaac_admiralty.glb` | 圣彼得堡 | 581 | 59.9355 | 30.3075 |
| `spb_peter_paul.glb` | 圣彼得堡 | 626 | 59.9500 | 30.3167 |
| `spb_putilov_port.glb` | 圣彼得堡 | 636 | 59.9200 | 30.2650 |
| `moscow_kremlin.glb` | 莫斯科 | 621 | 55.7520 | 37.6175 |
| `moscow_st_basil.glb` | 莫斯科 | 640 | 55.7525 | 37.6231 |
| `moscow_christ_saviour.glb` | 莫斯科 | 590 | 55.7446 | 37.6055 |
| `moscow_rail_hub.glb` | 莫斯科 | 618 | 55.7755 | 37.6550 |
| `rome_st_peters.glb` | 罗马 | 622 | 41.9022 | 12.4539 |
| `rome_colosseum_forum.glb` | 罗马 | 650 | 41.8902 | 12.4922 |
| `rome_vittoriano_pantheon.glb` | 罗马 | 592 | 41.8965 | 12.4800 |
| `rome_castel_sant_angelo.glb` | 罗马 | 628 | 41.9031 | 12.4663 |
| `istanbul_hagia_blue.glb` | 君士坦丁堡 | 632 | 41.0070 | 28.9780 |
| `istanbul_topkapi_walls.glb` | 君士坦丁堡 | 608 | 41.0115 | 28.9834 |
| `istanbul_galata_pera.glb` | 君士坦丁堡 | 642 | 41.0256 | 28.9742 |
| `istanbul_sirkeci_port.glb` | 君士坦丁堡 | 642 | 41.0152 | 28.9768 |

## 1900 年时点处理

冬宫使用用户指定的砖红色；克里姆林救世主塔使用帝俄双头鹰概括剪影，没有苏联红星。
莫斯科铁路枢纽采用 1900 年前站房与拱顶车棚的组合语言，不采用后来的大型改建或苏联高楼。

`rome_vittoriano_pantheon.glb` 保留用户指定文件名与锚点。万神殿采用浅穹顶和柱式门廊；维托里亚诺采用**在建体量与木架的概括表现**，并非对 1900 年具体施工进度的精确复原。
意大利官方 VIVE 资料记载纪念建筑在 1911 年举行落成仪式，1905 年仍未完成，因此没有使用完整现代形态及后来的顶端驷马车。

`istanbul_galata_pera.glb` 采用**双层八角木构消防瞭望冠**，不是今天的高锥顶。土耳其文化部门资料记载，1875 年风暴毁坏尖顶后加建木构瞭望层；现代尖顶在 1960 年代修复时恢复。
这些历史调整保留了用户要求的 1900 年框架；使馆区等普通配楼为时代风格概括，不对应逐栋测绘。

官方来源：

1. [VIVE：Vittoriano 1911 年落成](https://vive.cultura.gov.it/en/vittoriano/history/victor-emmanuel-iii-and-inauguration-1911)
2. [加拉太塔官方历史](https://galatakulesi.gov.tr/tarihce)
3. [土耳其文化部加拉太博物馆手册](https://muze.gov.tr/s3/MysFileLibrary/566f7fe8-c812-421d-9baa-86e7bb228337.pdf)

## 几何表达与预览

三角面预算优先保证地标轮廓、多个建筑之间的留空和层次。窗洞、部分重复拱券用不透明深色顶点色表面表达；凯旋门、圣天使桥等主要拱洞则使用真实几何开口。
重复小窗、微型十字和鹰翼等细件不增加贴图或材质。模型并不承诺整个建筑组合是单一水密壳体；用户要求的每个地裙均独立封闭并已审计。
接触表以相同视角逐件独立取景，因此图片之间不是统一物理比例。接触表直接渲染重新导入的成品 GLB。

## 复现

需要 Blender 4.3+ 和 Python 3.10+，Python 依赖为 NumPy 与 Pillow。测试环境为 Blender 4.3.2 / Cycles CPU。

```bash
python -m pip install -r source/requirements.txt
python source/build_pack.py --blender blender --output rebuilt
```

若 Blender 不在 PATH 中，将 `--blender` 后的值替换为本机 Blender 可执行文件的完整路径。
脚本按顺序建模、导出、重新导入、渲染，然后进行独立二进制验证、基础封闭审计和源码/导出几何对应检查，最后生成 manifest、接触表、ZIP 与整包 SHA-256。
默认每帧 680 × 680、64 samples、CPU 8 线程；可用 `--resolution`、`--samples` 调整预览，不影响几何设计预算。

已有完整 GLB、渲染图和 build_records.json 时，可以仅重跑审计与打包：

```bash
python source/build_pack.py --output rebuilt --skip-blender
python source/validate_glb.py glb --output validation_again.json
```

重新渲染的 PNG/ZIP 字节可能随 Blender、字体与平台版本变化；请使用各次运行生成的 SHA-256。原始交付包应与外置校验文件逐字节一致。
