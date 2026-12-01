# 第 7 轮候选：危机恢复后的行政动荡缓存

第 6 轮复跑的 Windows 完整测试在第 95 天发现精确回放差异：`/admin_state/0/state/unrest_bp` 的保存值为 7563，恢复值为 6563。日志已经保全；此处不是概率误差或容差问题。

恢复流程先加载本地市场并发布行政市场行，随后才恢复动态危机账簿。末尾的市场刷新发现时钟与报价未变，沿用此前不含危机的缓存。活跃饥荒的 1000 基点影响因此丢失。正常逐日危机结算已有缓存失效操作；原生读档路径缺少同一操作。

候选改动在恢复危机成功的两个分支中令派生的 administrative_markets 缓存失效，由恢复末尾正常刷新重建。未改保存的危机发生史、人口营养、价格、现金、库存或行政控制事实。

回归扩展现有五天危机命令测试：先发布含活跃饥荒的行政状态，检查真实 1000 基点影响，再要求连续两次原生恢复后的完整 admin_state 与原保存完全一致。军队长测原有第 45/95 天完整 snapshot 相等断言继续保留。

当前状态：独立静审通过，尚未在包含候选的提交上编译或执行；以下不可当作修复后实跑结果。

```json
{
  "evidence_commit": "706f652dee8d871eaf0516f6ccc2534bfe538ca5",
  "evidence_workflow_run": 46417806718,
  "evidence_job": 141844868364,
  "failure": {
    "test_file": "rust/strategic-host/src/formal_army/wave5_tests.rs",
    "day": 95,
    "json_pointer": "/admin_state/0/state/unrest_bp",
    "saved": 7563,
    "restored": 6563
  },
  "diagnosis": "Native restoration publishes administrative local-market rows before loading dynamic crises. The subsequent restore_dynamic_crises assignment did not invalidate those published rows. MarketBook::refresh reuses same-day unchanged quotes, so an active famine's 1000 bp unrest contribution was omitted until a later invalidation.",
  "change": {
    "file": "rust/strategic-host/src/formal_dynamic_crises/restore.rs",
    "blob": "51a4a7dedb29a84e2fd45b0b7d395902d1ce7161",
    "behavior": "Invalidate only the derived administrative_markets cache on both successful restore paths. Preserve saved crisis history, local nutrition and all cash/stock values."
  },
  "regression": {
    "file": "rust/strategic-host/src/formal_dynamic_crises/tests.rs",
    "blob": "0f33b055e4943ce7dcf04bf4c02031f7d09e8310",
    "behavior": "Extend the existing five-day command test: publish an active famine, assert its 1000 bp contribution, and require all serialized administrative state to remain exactly equal across two native reloads. Retain the existing army 45/95-day exact snapshot assertions."
  },
  "validation": {
    "status": "candidate_static_review_only",
    "compiled": false,
    "actual_run_required": true
  }
}
```
