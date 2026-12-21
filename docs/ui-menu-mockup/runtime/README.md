# Build 728 双主题实机截图

在 Windows 独立程序 `wwo-arc-skin2.exe` 中以 1280 × 720 拍摄。新配置默认 A。主菜单进入「主题管理」可切换到 B，重启后仍为 B。界面主题与地图画风分开保存。B 的主菜单使用[修补后的金箔火漆](../B-wax.png)。右上角黄铜钟表保留原样。

| 页面 | A · 炭黑版画机车 | B · 胡桃木暗红火漆 |
| --- | --- | --- |
| 主菜单 | [![A 主菜单](A-home.png)](A-home.png) | [![B 主菜单](B-home.png)](B-home.png) |
| 设置 | [![A 设置](A-settings.png)](A-settings.png) | [![B 设置](B-settings.png)](B-settings.png) |
| 主题管理 | [![A 主题管理](A-themes.png)](A-themes.png) | [![B 主题管理](B-themes.png)](B-themes.png) |
| 选国地球 | [![A 选国地球](A-world.png)](A-world.png) | [![B 选国地球](B-world.png)](B-world.png) |
| 国家目录 | [![A 国家目录](A-directory.png)](A-directory.png) | [![B 国家目录](B-directory.png)](B-directory.png) |
| 国家简介与出生地展开 | [![A 国家简介与出生地展开](A-birth.png)](A-birth.png) | [![B 国家简介与出生地展开](B-birth.png)](B-birth.png) |
| 政务簿 | [![A 政务簿](A-desk.png)](A-desk.png) | [![B 政务簿](B-desk.png)](B-desk.png) |
| 消息抽屉 | [![A 消息抽屉](A-messages.png)](A-messages.png) | [![B 消息抽屉](B-messages.png)](B-messages.png) |
| 状态牌、罗盘组与右下信息条 | [![A 状态牌、罗盘组与右下信息条](A-hud.png)](A-hud.png) | [![B 状态牌、罗盘组与右下信息条](B-hud.png)](B-hud.png) |
| 全屏油画加载页 | [![A 全屏油画加载页](A-loading.png)](A-loading.png) | [![B 全屏油画加载页](B-loading.png)](B-loading.png) |

## 原生启动框

普通 `--play` 启动时截取同一个 440 × 152 窗口。启动框和全屏页共用彩色机车与金沙漏。流沙 1.36 秒，翻转 180° 用时 0.72 秒。

![原生启动框流沙](splash.png)
![原生启动框翻转中](splash-turn.png)

## 缩放复测

[逐帧数据](../../map-ux-arc/zoom-skin.csv) 从每次首个输入开始。单位为毫秒，P95、P99 按最近秩计算。政治地图开启城市标签。每组连续滚轮每 50 ms 发一次输入，连续 33 次放大、33 次缩小，往返两轮共 132 次。比例尺由 21,800 米/像素到 31.83 米/像素再回到世界层。

| 场景与 CSV 名 | 帧数 | 平均 | P95 | P99 | 最大 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 前台暂停滚轮 `pause` | 403 | 17.177 | 19.313 | 20.912 | 22.499 |
| 前台运行滚轮 `run` | 407 | 17.147 | 19.365 | 20.878 | 22.927 |
| 前台德国选国 `front` | 60 | 17.208 | 18.471 | 20.825 | 20.825 |
| 前台法国选国 `franceFront` | 60 | 17.268 | 18.859 | 19.928 | 19.928 |
| 首次法国选国，窗口未聚焦 `country` | 60 | 27.435 | 19.839 | 442.383 | 442.383 |

两组滚轮共 810 帧，均低于 25 ms。进程独占显存按每秒一次采样，暂停和运行滚轮分别最高 249.98、265.97 MiB。停止输入后，前台暂停静置，进程 23 个 GPU 引擎连续 4 次采样均为 0%。

选国另测。前台德国和法国完整记录分别有 134、140 个帧间隔，峰值为 21.030、21.688 ms。表和 CSV 只取触发后前 60 帧。首次未聚焦的法国选国中，第 2 帧和第 38 帧分别耗时 210.381、442.383 ms。其中获取交换链图像等待 `acquire_ms` 分别为 209.169、440.489 ms，绘制工作 `active_stage_ms` 分别为 0.816、1.725 ms。未聚焦场景仍有长帧，前台复测未复现。

[逐文件清单与改动范围](../runtime-inventory.md) · [原始视觉预览](../README.md)
