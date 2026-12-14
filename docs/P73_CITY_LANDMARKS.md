# 1900 年城市地标

基线 `397a7139`。四个 `wwo-1900-landmarks-*-v1.zip` 来自用户下载目录。[运行资产](../assets/models/1900/landmarks)仅含原始 GLB 和每包的 manifest.json。共 56 件、1,952,052 字节 GLB、51,820 个导出顶点、25,956 个三角形。

## 名录与位置

[正式名录](../data/historical_population_1900/cities_1900.jsonl.gz)有 624 条同时带坐标和人口的记录。55 件绑定 55 个独立 city_key。广州和香港都有记录。合包模型只放广州，香港 `reba:chandler:585` 保留普通街区。京都未命中，按用户确认单独放置，不创建城市、人口或市场。京都取基准尺寸，无正式等级。

原 9 个 T1 城市沿用城区锚点，其余从名录坐标起算。经纬度为正式 QWG 和 Z7 高程选址后的地标中心，单位为度。等级只控制视觉尺寸。

### 西欧

| 城市 | GLB 文件 | 名录原名 | city_key | 等级 | 经度 | 纬度 |
|---|---|---|---|---|---:|---:|
| 巴黎 | paris_landmark.glb | Paris | reba:chandler:1081 | T1 | 2.293070 | 48.845845 |
| 伦敦 | london_landmark.glb | London | reba:chandler:817 | T1 | -0.134191 | 51.511220 |
| 柏林 | berlin_landmark.glb | Berlin | reba:chandler:162 | T1 | 13.380905 | 52.530875 |
| 维也纳 | vienna_landmark.glb | Vienna | reba:chandler:1508 | T1 | 16.365600 | 48.206300 |
| 罗马 | rome_landmark.glb | Rome | reba:chandler:1202 | T3 | 12.485159 | 41.900054 |
| 马德里 | madrid_landmark.glb | Madrid | reba:chandler:847 | T2 | -3.699064 | 40.416775 |
| 阿姆斯特丹 | amsterdam_landmark.glb | Amsterdam | reba:chandler:57 | T2 | 4.889690 | 52.374030 |
| 布鲁塞尔 | brussels_landmark.glb | Brussel | reba:chandler:227 | T2 | 4.354478 | 50.850450 |
| 米兰 | milan_landmark.glb | Milan | reba:chandler:928 | T3 | 9.198786 | 45.465453 |
| 威尼斯 | venice_landmark.glb | Venice | reba:chandler:1501 | T4 | 12.316796 | 45.439289 |
| 汉堡 | hamburg_landmark.glb | Hamburg | reba:chandler:544 | T2 | 10.015340 | 53.575320 |
| 利物浦 | liverpool_landmark.glb | Liverpool | reba:chandler:813 | T2 | -2.985537 | 53.408372 |
| 马赛 | marseille_landmark.glb | Marseille | reba:chandler:886 | T3 | 5.381070 | 43.296950 |
| 里斯本 | lisbon_landmark.glb | Lisbon | reba:chandler:811 | T3 | -9.133330 | 38.716670 |

### 东欧、中东及非洲

| 城市 | GLB 文件 | 名录原名 | city_key | 等级 | 经度 | 纬度 |
|---|---|---|---|---|---:|---:|
| 圣彼得堡 | saint_petersburg.glb | Санкт-Петербург | reba:chandler:1219 | T1 | 30.317680 | 59.958363 |
| 莫斯科 | moscow.glb | Москва | reba:chandler:952 | T2 | 37.610621 | 55.760773 |
| 君士坦丁堡／伊斯坦布尔 | istanbul.glb | Istanbul | reba:chandler:623 | T1 | 28.961132 | 41.008598 |
| 布达佩斯 | budapest.glb | Budapest | reba:chandler:229 | T2 | 19.031923 | 47.498010 |
| 布拉格 | prague.glb | Prague | reba:chandler:1139 | T3 | 14.422220 | 50.082726 |
| 华沙 | warsaw.glb | Варшава | reba:chandler:1527 | T2 | 21.011780 | 52.229770 |
| 雅典 | athens.glb | Athens | reba:chandler:91 | T4 | 23.716220 | 37.979450 |
| 开罗 | cairo.glb | Cairo | reba:chandler:246 | T2 | 31.249670 | 30.062630 |
| 亚历山大港 | alexandria.glb | Alexandria | reba:chandler:33 | T3 | 29.918739 | 31.200092 |
| 耶路撒冷 | jerusalem.glb | Jerusalem | reba:chandler:647 | T5 | 35.216330 | 31.769040 |
| 巴格达 | baghdad.glb | Baghdad | reba:chandler:111 | T4 | 44.403033 | 33.340580 |
| 德黑兰 | tehran.glb | Tehran | reba:chandler:1401 | T4 | 51.421510 | 35.694390 |
| 阿尔及尔 | algiers.glb | Algiers | reba:chandler:34 | T4 | 3.038082 | 36.750701 |
| 开普敦 | cape_town.glb | Cape Town | reba:chandler:257 | T5 | 18.417109 | -33.923994 |

### 亚洲

| 城市 | GLB 文件 | 名录原名 | city_key | 等级 | 经度 | 纬度 |
|---|---|---|---|---|---:|---:|
| 北京 | beijing.glb | Beijing | reba:chandler:143 | T1 | 116.397200 | 39.916300 |
| 上海 | shanghai.glb | Shanghai | reba:chandler:1282 | T2 | 121.458060 | 31.222220 |
| 广州／香港 | guangzhou_hong_kong.glb | Guangzhou | reba:chandler:516 | T2 | 113.250000 | 23.120267 |
| 南京 | nanjing.glb | Nanjing | reba:chandler:984 | T3 | 118.766667 | 32.050000 |
| 武汉／汉口 | wuhan.glb | Wuhan | reba:chandler:1545 | T3 | 114.266670 | 30.583330 |
| 天津 | tianjin.glb | Tianjin | reba:chandler:1418 | T2 | 117.176670 | 39.142220 |
| 东京 | tokyo.glb | Tokyo | reba:chandler:1429 | T1 | 139.748486 | 35.675600 |
| 大阪 | osaka.glb | Osaka | reba:chandler:1049 | T2 | 135.507551 | 34.701004 |
| 京都 | kyoto.glb | 未命中 | 无 | 独立 | 135.764296 | 35.013399 |
| 汉城／首尔 | seoul.glb | Seoul | reba:chandler:1277 | T4 | 126.977830 | 37.568260 |
| 孟买 | mumbai.glb | Bombay and Cantonment | reba:chandler:958 | T2 | 72.882610 | 19.072830 |
| 加尔各答 | kolkata.glb | Calcutta and Fort | reba:chandler:249 | T2 | 88.363040 | 22.562630 |
| 德里 | delhi.glb | Delhi and Cantonment | reba:chandler:368 | T3 | 77.228970 | 28.653810 |
| 新加坡 | singapore.glb | Singapore | reba:chandler:1302 | T4 | 103.848271 | 1.292785 |

### 美洲及大洋洲

| 城市 | GLB 文件 | 名录原名 | city_key | 等级 | 经度 | 纬度 |
|---|---|---|---|---|---:|---:|
| 纽约 | new_york.glb | New York City (five boroughs) | reba:chandler:996 | T1 | -74.004568 | 40.715188 |
| 华盛顿 | washington.glb | Washington | reba:chandler:1528 | T3 | -77.023400 | 38.914144 |
| 芝加哥 | chicago.glb | Chicago | reba:chandler:297 | T2 | -87.648792 | 41.855344 |
| 旧金山 | san_francisco.glb | San Francisco | reba:chandler:1240 | T3 | -122.419416 | 37.774930 |
| 波士顿 | boston.glb | Boston | reba:chandler:202 | T2 | -71.059772 | 42.358431 |
| 费城 | philadelphia.glb | Philadelphia | reba:chandler:1108 | T2 | -75.166700 | 39.950000 |
| 蒙特利尔 | montreal.glb | Montreal | reba:chandler:947 | T3 | -73.580110 | 45.508840 |
| 墨西哥城 | mexico_city.glb | Mexico City | reba:chandler:921 | T3 | -99.123846 | 19.428470 |
| 哈瓦那 | havana.glb | Havana | reba:chandler:561 | T3 | -82.383040 | 23.133020 |
| 里约热内卢 | rio_de_janeiro.glb | Rio de Janeiro | reba:chandler:1194 | T2 | -43.207500 | -22.902780 |
| 布宜诺斯艾利斯 | buenos_aires.glb | Capital Federal | reba:chandler:231 | T2 | -58.381601 | -34.613150 |
| 利马 | lima.glb | Lima | reba:chandler:804 | T4 | -77.023038 | -12.038093 |
| 悉尼 | sydney.glb | Sydney | reba:chandler:1361 | T3 | 151.215689 | -33.865988 |
| 墨尔本 | melbourne.glb | Melbourne | reba:chandler:910 | T3 | 144.963320 | -37.814000 |

## 加载和布设

- 启动创建设备时解析四包，将每个材质分段的线性 `baseColorFactor × COLOR_0` 写入 RGBA8。缺省因子为白色，RGB 顶点色的透明度补 1。分段索引按顶点偏移合并。着色器在线性空间照明和插值，输出时转为 sRGB。镜头变化只更新实例矩阵。
- 以实际 XZ 包围盒对角线为准，等比缩放到 1,800 米，再按 T1 至 T5 乘 1.12、1.05、1、0.95、0.90。这是地图微缩比例。
- 逐圈寻找陆地。QWG 检查中心、四边和对角线。地图用屏幕空间地貌着色，局部地面零点对应锚点采样高程。模型 Y=0 落在该零点，四角低于缩放后的裙底时换址。
- 地标先占用外接圆半径的 1.15 倍并保留 2 米余量。街区另计自己的外接半径。9 个 T1 城区停用旧核心，巴黎、伦敦、北京、圣彼得堡和伊斯坦布尔的旧近景模型不再覆盖新地标。
