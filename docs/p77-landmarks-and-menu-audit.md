# P77 地标原包与主菜单封面盘点

**16 城 64 件，全部可保留原网格。** GLB 共 2,652,108 字节（2.53 MiB），35,905 个三角面。单件 25.30–57.41 KB。无贴图，超出 500 KB 的模型为 0 件。原包清单仍需适配城市映射和字段。

## 原包与分级

来源为 [parts/77-supercities-64-asset-packs](https://github.com/ryoumiyahayato/wwo/tree/parts/77-supercities-64-asset-packs/docs/archive/wwo-1900-supercities-v1) 下的 `docs/archive/wwo-1900-supercities-v1/`。4 个 ZIP 文件名均为 `wwo-1900-supercities-<组名>-v1.zip`。只读获取后在系统临时目录解包。统计仅含各包的 `models/*.glb`。包内 `contact_sheet.png` 是预览图，未被 GLB 引用。

Build 679 既有的 `atlantic-v1`、`east-asia-v1`、`east-med-v1`、`west-europe-v1` 不计入本次。既有清单见 `rust/strategic-host/src/glb_cold_catalog.rs:200–271`。

1 KB 按 1,024 字节计。按未取整字节数分级，合计单独取整。

| 组名 | ZIP 字节 | GLB KB | 三角面 | 最大件 KB | 可沿用原网格 | 超标需减面 | 超大贴图 | 几何缓冲 KB¹ |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| americas | 3,859,275 | 513.47 | 8,523 | 38.91 | 16 | 0 | 0 | 495.40 |
| europe-tier2 | 3,892,960 | 517.29 | 8,531 | 40.00 | 16 | 0 | 0 | 499.12 |
| indo-pacific | 5,875,282 | 681.89 | 9,081 | 51.84 | 16 | 0 | 0 | 528.04 |
| maritime | 4,003,807 | 877.30 | 9,770 | 57.41 | 16 | 0 | 0 | 858.70 |
| 合计 | 17,631,324 | 2,589.95 | 35,905 | 57.41 | 64 | 0 | 0 | 2,381.27 |

¹ 按现有常驻加载器估算。79,391 个顶点，每顶点 28 字节。107,715 个 UInt16 索引，每件索引段向上补齐到 4 字节。全部同时上传，去重前共 2,438,416 字节（2.33 MiB）。加载器还会合并完全相同的顶点。此数只含几何缓冲，未计实例、驱动分配及加载临时内存。未实测显存。

- 体积最大的是墨西哥城 `mx_chapultepec.glb`，58,788 字节，640 面。面数最多的是悉尼 `campbells_stores.glb`，648 面。
- 逐件读取 GLB 2.0 的 JSON 块。各文件均为单节点、单网格、单个 TRIANGLES 图元。三角面数取索引访问器的 count ÷ 3。64 件的 images 和 textures 均为空。48 件使用归一化 RGBA8 顶点色，印太 16 件使用浮点 RGB。
- **接入条件**　现有 `SUPERCITIES` 只认原 16 城的 ID 前缀。新包需登记文件和城市键，用逐件映射处理印太包等不含城市前缀的 ID。原包用 `longitude`、`latitude`、`aabb`、`file_size_bytes`。现有归一化函数读取 `lon`、`lat`、`bbox`，并从其他字段重写字节数。需保留原包实际顶点数和文件大小，锚点按经度、纬度排列。仅复制 ZIP 或 GLB 不会自动加载。
- 依据见 `rust/strategic-host/src/glb_cold_loader.rs:23–85, 91–100, 166–190, 343–393, 449–466, 685–723`。未修改注册表，未运行游戏。

### 可低成本接入的 64 件

以下均无需因体积减面。表内文件位于各包的 `models/`。

#### americas

| 城市 | 地标 | 模型文件 | KB | 三角面 | 超大贴图 |
|---|---|---|---:|---:|---|
| 旧金山 | 渡轮大厦与码头 | `san_francisco_ferry.glb` | 35.23 | 604 | 无 |
| 旧金山 | 诺布山豪宅群 | `san_francisco_nob_hill.glb` | 28.49 | 460 | 无 |
| 旧金山 | 唐人街双檐牌坊街区 | `san_francisco_waverly.glb` | 38.31 | 614 | 无 |
| 旧金山 | 普雷西迪奥海防要塞 | `san_francisco_presidio.glb` | 35.42 | 606 | 无 |
| 波士顿 | 马萨诸塞金顶州议会大厦 | `boston_state_house.glb` | 31.12 | 526 | 无 |
| 波士顿 | 法尼尔厅与昆西市场 | `boston_quincy.glb` | 29.45 | 504 | 无 |
| 波士顿 | 查尔斯敦海军造船厂 | `boston_yard.glb` | 28.12 | 454 | 无 |
| 波士顿 | 南站拱顶铁路枢纽 | `boston_south_station.glb` | 33.97 | 605 | 无 |
| 布宜诺斯艾利斯 | 五月广场与玫瑰宫 | `buenos_aires_rosada.glb` | 30.41 | 518 | 无 |
| 布宜诺斯艾利斯 | 国会大厦 · 施工阶段 | `buenos_aires_congress.glb` | 33.95 | 542 | 无 |
| 布宜诺斯艾利斯 | 雷科莱塔拱廊与剧场意象 | `buenos_aires_recoleta.glb` | 28.48 | 478 | 无 |
| 布宜诺斯艾利斯 | 马德罗红砖港区与粮仓 | `buenos_aires_madero.glb` | 35.31 | 560 | 无 |
| 里约热内卢 | 坎德拉里亚教堂与广场 | `rio_de_janeiro_candelaria.glb` | 32.33 | 549 | 无 |
| 里约热内卢 | 帝国宫与海滨廊楼 | `rio_de_janeiro_paco.glb` | 25.30 | 417 | 无 |
| 里约热内卢 | 拉帕古渡槽 · 电车桥 | `rio_de_janeiro_lapa.glb` | 38.91 | 624 | 无 |
| 里约热内卢 | 瓜纳巴拉港码头与糖仓 | `rio_de_janeiro_guanabara.glb` | 28.67 | 462 | 无 |

#### europe-tier2

| 城市 | 地标 | 模型文件 | KB | 三角面 | 超大贴图 |
|---|---|---|---:|---:|---|
| 马德里 | 马德里王宫 | `madrid_madrid_palace.glb` | 34.99 | 588 | 无 |
| 马德里 | 太阳门与旧邮局钟楼 | `madrid_correo.glb` | 26.52 | 447 | 无 |
| 马德里 | 阿托查铁艺拱顶车站 | `madrid_atocha.glb` | 32.70 | 544 | 无 |
| 马德里 | 普拉多大道古典馆群 | `madrid_prado.glb` | 29.50 | 466 | 无 |
| 阿姆斯特丹 | 阿姆斯特丹中央车站 | `amsterdam_ams_centraal.glb` | 32.96 | 581 | 无 |
| 阿姆斯特丹 | 达姆广场王宫 | `amsterdam_ams_dam_palace.glb` | 32.18 | 541 | 无 |
| 阿姆斯特丹 | 运河山墙仓库群 | `amsterdam_ams_brouwersgracht.glb` | 39.81 | 634 | 无 |
| 阿姆斯特丹 | 北岸船厂与蒸汽吊机 | `amsterdam_ams_adm_werf.glb` | 31.04 | 510 | 无 |
| 华沙 | 皇家城堡与齐格蒙特柱 | `warsaw_waw_castle.glb` | 32.15 | 529 | 无 |
| 华沙 | 大剧院古典柱廊 | `warsaw_waw_teatr.glb` | 27.14 | 449 | 无 |
| 华沙 | 维斯瓦河凯尔贝兹铁桥 | `warsaw_waw_kierbedz.glb` | 33.11 | 528 | 无 |
| 华沙 | 沃拉红砖工业厂区 | `warsaw_waw_norblin.glb` | 25.70 | 429 | 无 |
| 布达佩斯 | 国会大厦 · 1900 主体 | `budapest_bud_parliament.glb` | 36.94 | 612 | 无 |
| 布达佩斯 | 布达城堡山宫殿 | `budapest_bud_palace.glb` | 34.19 | 577 | 无 |
| 布达佩斯 | 塞切尼链桥 | `budapest_bud_chain.glb` | 40.00 | 640 | 无 |
| 布达佩斯 | 纽加蒂铁艺车站 | `budapest_bud_nyugati.glb` | 28.36 | 456 | 无 |

#### indo-pacific

| 城市 | 地标 | 模型文件 | KB | 三角面 | 超大贴图 |
|---|---|---|---:|---:|---|
| 孟买 | 维多利亚终点站 | `victoria_terminus.glb` | 44.70 | 623 | 无 |
| 孟买 | 拉贾拜钟楼与大学群 | `rajabai_tower.glb` | 40.93 | 576 | 无 |
| 孟买 | 阿波罗码头与海防旧址 | `apollo_bunder.glb` | 45.07 | 586 | 无 |
| 孟买 | 棉纺红砖厂区与烟囱群 | `cotton_mills.glb` | 40.04 | 561 | 无 |
| 加尔各答 | 总督府与四翼廊楼 | `government_house.glb` | 44.52 | 586 | 无 |
| 加尔各答 | 威廉堡星形围廓 | `fort_william.glb` | 48.50 | 620 | 无 |
| 加尔各答 | 豪拉浮桥与岸仓 | `howrah_pontoon.glb` | 49.78 | 639 | 无 |
| 加尔各答 | 达尔豪西广场殖民石楼 | `writers_building.glb` | 39.49 | 544 | 无 |
| 大阪 | 大阪城石垣与护城河 | `osaka_castle.glb` | 48.97 | 628 | 无 |
| 大阪 | 中之岛红砖公会区旧址 | `nakanoshima.glb` | 32.47 | 430 | 无 |
| 大阪 | 淀川铁桥与纺纱厂 | `yodo_iron_bridge.glb` | 42.91 | 564 | 无 |
| 大阪 | 天保山港区与蒸汽码头 | `tempozan.glb` | 34.81 | 446 | 无 |
| 悉尼 | 维多利亚女王大厦 | `queen_victoria.glb` | 42.79 | 628 | 无 |
| 悉尼 | 悉尼市政厅与钟楼 | `town_hall.glb` | 38.99 | 522 | 无 |
| 悉尼 | 环形码头与石砌货仓 | `campbells_stores.glb` | 51.84 | 648 | 无 |
| 悉尼 | 科卡图岛船坞与吊机 | `fitzroy_dock.glb` | 36.08 | 480 | 无 |

#### maritime

| 城市 | 地标 | 模型文件 | KB | 三角面 | 超大贴图 |
|---|---|---|---:|---:|---|
| 香港 | 中环汇丰旧楼与海滨拱廊 | `hk_central_hsbc.glb` | 56.54 | 630 | 无 |
| 香港 | 红磡黄埔船坞与蒸汽吊机 | `hk_whampoa_dock.glb` | 50.56 | 562 | 无 |
| 香港 | 花园道缆车站与石阶 | `hk_peak_tram.glb` | 57.32 | 639 | 无 |
| 香港 | 尖沙咀旧渡口与码头货栈 | `hk_tst_wharf.glb` | 56.00 | 624 | 无 |
| 新加坡 | 旧市政厅与草场 | `sg_town_hall.glb` | 53.45 | 595 | 无 |
| 新加坡 | 莱佛士酒店与门廊 | `sg_raffles_hotel.glb` | 55.04 | 613 | 无 |
| 新加坡 | 新加坡河驳船码头与店屋 | `sg_boat_quay.glb` | 52.48 | 584 | 无 |
| 新加坡 | 丹戎巴葛船坞与煤栈 | `sg_tanjong_pagar.glb` | 52.14 | 580 | 无 |
| 开罗 | 萨拉丁城堡与穆罕默德·阿里清真寺 | `eg_citadel_ali.glb` | 55.81 | 622 | 无 |
| 开罗 | 苏丹哈桑清真寺与经学院 | `eg_sultan_hassan.glb` | 53.64 | 597 | 无 |
| 开罗 | 阿卜丁宫与宫前广场 | `eg_abdeen_palace.glb` | 54.87 | 611 | 无 |
| 开罗 | 盖齐拉旧铁桥与布拉克码头 | `eg_gezira_bridge.glb` | 56.54 | 630 | 无 |
| 墨西哥城 | 宪法广场与大都会主教座堂 | `mx_metropolitan_cathedral.glb` | 54.97 | 612 | 无 |
| 墨西哥城 | 国家宫与双庭长廊 | `mx_national_palace.glb` | 54.78 | 610 | 无 |
| 墨西哥城 | 查普尔特佩克城堡 | `mx_chapultepec.glb` | 57.41 | 640 | 无 |
| 墨西哥城 | 布埃纳维斯塔铁路枢纽与厂房 | `mx_buenavista.glb` | 55.74 | 621 | 无 |

### 体积超标需减面

0 件。

## 主菜单封面

本机 `D:\programs\WWO\Play WWO.lnk` 启动 `wwo-map-lab.exe --play`，未指定 `--data`。默认资源根目录为 EXE 旁的 `data`。

- 本机运行目录为 `D:\programs\WWO\wwo\local-artifacts\strategic-map-phase4\data`。下表路径均相对该目录。加载清单为 `menu-themes/catalogue.json`。
- 正式工作树为 `D:\programs\WWO\wwo-population-foundation-v32`。仓库的 `data/menu-themes/` 含同一清单及后四张 PNG。首图仅在本机运行目录的根层找到。Windows 打包复制主题目录，见 `.github/workflows/main-validation.yml:372`。
- 5 张 PNG 均为 RGBA8，共 16,205,749 字节（15.46 MiB）。启动优先选固定作品，否则随机选取并尽量避开上次作品。更换时按清单顺序轮换。一次只选一张。

| 清单 ID | 画作 | 运行加载路径 | 像素 | 文件 KB | 支持 BC 时的上传格式 | 最少裁切后的对齐尺寸 |
|---|---|---|---:|---:|---|---:|
| `paris-rain` | 巴黎街道·雨天 | `menu-painting.png` | 1288×1000 | 2,363.61 | BC7 | 已对齐 |
| `gare-saint-lazare` | 诺曼底列车抵达圣拉扎尔车站 | `menu-themes/gare-saint-lazare.png` | 1920×1440 | 7,061.58 | BC7 | 已对齐 |
| `herring-net` | 鲱鱼网 | `menu-themes/herring-net.png` | 1920×1177 | 4,228.73 | RGBA8 | 1920×1176 |
| `roman-harvest` | 罗马乡间的收获 | `menu-themes/roman-harvest.png` | 1263×488 | 1,050.32 | RGBA8 | 1260×488 |
| `shono-driving-rain` | 庄野·白雨 | `menu-themes/shono-driving-rain.png` | 900×601 | 1,121.69 | RGBA8 | 900×600 |

### 新增或替换操作清单

1. **准备图片**　用 8 位四通道 RGBA PNG。建议 4∶3，优先 1920×1440 或 1600×1200。去掉画框、黑边和透明边，主体居中。1920×1080 主页扣除左栏 480 像素后，画布为 1440×1080。其他窗口和加载页会居中裁切，避免把主体放在边缘。
2. **放置文件**　新增用 `data/menu-themes/<id>.png`，ID 唯一，只用小写英文字母、数字和短横线。替换保留 ID 和路径。首图 `paris-rain` 固定读取 `data/menu-painting.png`。本机预览要更新实际运行目录。
3. **同步清单**　在 `data/menu-themes/catalogue.json` 增加或更新记录。加载器读取 `id`、`title_zh`、`title`。沿用现有 `artist`、`date`、`source`、`license` 字段登记出处。首次新增只放 PNG 不会入列。
4. **检查显示**　宽、高分别为 4 的倍数，像素总数至少 262,144，且设备支持 BC 压缩时走 BC7。尺寸不齐会回退 RGBA8。按上表裁去边缘 1–3 像素即可。重启后用「主题管理 → 更换画作」查看主页和加载页，按需固定。

加载依据均相对 `rust/strategic-host/src/`。资源根见 `host/config.rs:32–49`，清单与选图见 `host.rs:333`、`host/events.rs:691–693`、`menu_theme.rs:30–109`。PNG 格式见 `host.rs:162–185`。主页与加载画布见 `lobby/home.rs:14–37`、`lobby.rs:558–575`。BC7 分支见 `render.rs:2062–2076`、`render/blocks.rs:147–173`。

本次只读检查原包、PNG 文件头、清单和源码。未运行 Cargo、包内脚本或游戏，未替换资源。
