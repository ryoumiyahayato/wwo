# 构建方的审核输入（示意，不是已批准许可）

工具不会读取这些文件的任意通配路径，也不会把整个工作目录塞进 ZIP。
以下为 JSON 字段说明，不用示例代替审核。尺寸/路径 plan 不计算摘要及权利通过；请在正式权益审阅时加 --hash。

## rights.json

根字段：
- `groups`：键为本批 plan 的 group 标识（如 terrain、climate、city-models、menu-art、population、regional-map、materials、gaez、battle-model、release-binary、redistributables、ui-opening、city-overlays）。每项必须有 `decision`（只有实际获准才填写 `redistribution-approved`）、`sha256`（完整资产组摘要）、`source`（来源与可检索审查回执）、`license`（准确条款与用途范围）、`reviewer`（授权责任方或可核工单）与 `notices`（关联下述告知的文件名数组）。整组确定仅限相同内容与路径；不同权利来源的群组要在源材料审批记录中列明每项子集，不能用统一一句“网上公开”替代。
- `notices`：映射 `{"exact-notice-name.txt":"<64位小写SHA256>"}`。只允许专门 notices 目录内的单个 .txt/.md/.pdf 文件。不接受整个目录递归。为实际使用的地图、底层数据、EXE 内贴图/字库、第三方库与 DLL 附上必要完整条款、署名等。至少一项。工具只做结构及摘要验证，不提供法律许可。
- `embedded_content_and_crate_licenses_reviewed` 与 `geographic_source_restrictions_reviewed`：应当在逐一完成两项审查后才设 JSON 布尔值 true。
- 组摘要为路径字典序逐行 UTF-8 `sha256 + 两空格 + ZIP相对路径 + LF` 连接后的 SHA-256。源文件分发许可只在该具体字节和使用范围内生效。SHA 不等于著作权。

## gaez-policy.json

精确键集是内嵌目录 34 个作物代码与 r（雨养）、g（重力灌溉）的组合 `code-r` / `code-g`。只有确定随包带入并在 --gaez 有该确切文件时使用 `{"status":"include"}`。源产品确实未覆盖某一组合时使用 `{"status":"upstream-unavailable","source":"官方具体产品或已保存的逐项核对记录"}`；本地没找到、目前没买或没取得许可不能写成上游不提供。雨养为界面显示此作物的前提，不能全标 unavailable。可用图层也必须经单独 redistributable 许可复核。导入手段不等于发布许可。

每个有效图层须是单一、完整、无尾随数据的 zlib 流。解压后为 4,320 × 2,160 个单字节像元，值域 0 到 9。两类情景均须有可读图层。每幅灌溉图还须有同作物的雨养图。工具不会根据本机缺件、导入日志或 HTTP 状态自动填写 `upstream-unavailable`。该状态只记录审阅者给出的逐项依据。清单中的 `include` 仅决定收集范围，不授予分发权。

## 可选本机机制、禁止信息

独立包双击 EXE 时直接使用同级 data，跳过旧 runtime.json。人口资料查询沿用本次启动的数据目录。Play-WWO.cmd 同时设置 WWO_DATA_DIR 和 --data，固定使用 Release011 档案。用户偏好、诊断、同版存档写入 Windows 用户可写目录，禁止提前填充。已有开发机的绝对路径、session/run 记录、存档、私有内容不纳入。文件路径仅按已知实体/资产目录、受约束的目录成员及正式 PE 的直接/延迟依赖生成；不递归复制任意附加目录，不跟随 reparse、符号链接或危险路径段。文本、可执行文件与压缩人口引用有常见私人路径（包括各盘符、固定路径、重复斜杠与 JSON 转义）/凭据模式检测；不能替人工物权审阅、嵌入数据审阅或最终干净机动态取证。保留必需的同字节别名，逐项显示重复，兼顾路径语义。工具不捕获用户目录内容、系统字体或系统 DLL。严禁以未获权来源顶替缺项。

## 仅限本地内部开发测试

默认用途仍是对外分发的严格审阅。本地内测显式传入 `--audience internal-test`；其独立权益账的 `audience` 必须为 `internal-test`，逐组 `decision` 只能是 `project-internal-test-approved`。逐项来源、许可、审阅责任、告知与字节摘要要求不变。`embedded_content_internal_use_reviewed` 和 `geographic_sources_internal_use_reviewed` 应在限定范围实际复核后设为 true；`public_distribution_authorized` 必须为 false，`public_distribution_pending` 应列出外发未决事项。内测权益账不能用于默认分发模式，已有对外批准账也不能冒充内测账。ZIP 的清单和玩家须知均标记用途。游戏身份、文件完整性与路径和隐私检查全部保留；任何内部包均不得上传或对外分发。
