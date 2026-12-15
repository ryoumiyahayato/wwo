# WWO 1900 城市地标原包 · v1

16 城，每城 4 件，共 64 个独立 GLB，合计 35,905 个三角面。这里只归档离线交付物，不改变地图、启动清单或渲染代码，未做游戏内落位验收。

| 原包与校验文件 | 城市 | 单件三角面 | 合计 | `COLOR_0` |
| --- | --- | ---: | ---: | --- |
| [美洲 ZIP](./wwo-1900-supercities-americas-v1.zip) · [SHA-256](./wwo-1900-supercities-americas-v1.zip.sha256) | 旧金山、波士顿、布宜诺斯艾利斯、里约热内卢 | 417–624 | 8,523 | U8 VEC4 |
| [亚太 ZIP](./wwo-1900-supercities-indo-pacific-v1.zip) · [SHA-256](./wwo-1900-supercities-indo-pacific-v1.zip.sha256) | 孟买、加尔各答、大阪、悉尼 | 430–648 | 9,081 | FLOAT VEC3 |
| [海事 ZIP](./wwo-1900-supercities-maritime-v1.zip) · [SHA-256](./wwo-1900-supercities-maritime-v1.zip.sha256) | 香港、新加坡、开罗、墨西哥城 | 562–640 | 9,770 | U8 VEC4 |
| [欧洲 ZIP](./wwo-1900-supercities-europe-tier2-v1.zip) · [SHA-256](./wwo-1900-supercities-europe-tier2-v1.zip.sha256) | 马德里、阿姆斯特丹、华沙、布达佩斯 | 429–640 | 8,531 | U8 VEC4 |

## 查看与接入

1. 每包解压到独立目录。先看 `contact_sheet.png`（Blender 4.3.2 逐件导入渲染，各件独立取景，非等比例），再查 `manifest.json` 的坐标、包围盒及面数。包内含 `models/`、Python 源码、几何与石基闭合报告，复现步骤见各自的 README。
2. 坐标是建筑、历史旧址或街区代表点，并非测绘轮廓。豪拉旧浮桥中心按历史桥距推算；大阪不含后建天守，尖沙咀采用钟楼落成前的码头货栈。年代取舍和来源见各包说明。
3. 顶点色为线性 RGB；U8 VEC4 已归一化，A 固定为 255。亚太原包为 FLOAT VEC3，若旧读取器只接收 RGBA8，须先按包内说明使用 `src/legacy.py` 转换。各包清单字段不完全相同，运行时登记须另行适配。
