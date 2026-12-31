# WWO 第二批科技与市场审计：R4/R5证据
固定运行基线 `1fb9b25582e199c4465a72a1f8d14010d72ba38a`；继第一批独立审计提交 `29ae3bbb0e4f0b699fb6bf33521dc898b09e7f7a`。本目录只读，未接线到游戏、不替代正式主线。R4实际产出归因、R5九阶段开局库存与七日基线，详见各自中文报告和独立签收。表格含实际批次、领料、价、供给和在途情况；勿把估算工资当真实支付或把库存当制造量。

## 文件及复算
- `manifest.json` 记录每项原包、成员、原字节 SHA256、归档 SHA256、字节数。超过500,000字节的大表单独 gzip 无损压缩（时间戳固定），解压后可用原工具和表格；逐字节重复成员见 `duplicate-exclusions.json`。
- 原脚本保留不改。历史布局路径要解压到新独立工作区并按 R4-reproduce.txt 恢复；独立复算脚本需要其要求的原始ZIP输入，九阶段 summary 需要原始阶段JSON，后者和原世界快照未入Git。不要把已生成表格冒充独立世界运行证据。需要完整重复模拟则用同一固定提交、已保全原资源、原观察器和已隔离档案。
- 原始输入及未提交的大型中间件留于私人已保全原件；此目录不含原生WWOB、玩家档、原始账本或会话、编译缓存及可执行文件。r5-ledger-posted.csv 是按日、交易种类和ID前缀聚合的测试账本统计，不是原始账本。
- 原独立复核的原包SHA256（便于核对私人归档，非远端链接）：
  * WWO-R4-原始数据独立复算.zip a5374b732d6075b8bfaa44d5e6002ef2b303f1e68e6788069a0027274089d006
  * WWO-B2-R4-actual-production.zip d36c9bb143bae81b21d9729a22c4eb56a723fe62dc4844c90c7f693d17534000
  * WWO-B2-R4-day1.zip 6d8686dc6d6c293eb1a72b2022fc2973e2a3aa6905faa34fc87dea3b86ebdfa2
  * WWO-B2-R4-day2.zip 751a0f24dbea92b034501d99dd3dab97f96d8f2b521f4108de1fabaae164c6d8
  * WWO-R5-库存前两日检查点-v3.zip eb705066da290332832abf3c48ee19382dee8417fa1d036ebe1476e46c6c9032
  * WWO-B2-R5-opening-full-raw.zip 74e013eea7d2a92437926b0d90443c5923cec1ef03ef3bcba3a6bd1054a3db26
  * WWO-R5-七日独立基线.zip a9057df97a816d98e5d127b237987ebd31c512fd65c11cee8321415ae1cb8819
  * WWO-B2-R5-seven-day-baseline.zip 6df3ee6c6533a510487f8cd35638312b9919c75fe03e0593a06205714f78b290
