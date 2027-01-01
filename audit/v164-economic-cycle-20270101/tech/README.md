# 科技长式售货票最小正式源码组件验收

基线 ffbab151ee1a8bba598d98e2179426fe0956c435，候选 a4c371d1d33707ce3369d949fb3aae5351b59475。两版使用同一真实原账本组件和相同工班夹具。原 V164 世界观察器两次 SIGKILL，无 D0 或 D1/D2/7 的自然运行数据。

实际结果：两版分别编译4.368秒和4.191秒。原版在唯一预期错误 long disputed=false 上断言失败（101）；候选八组全部通过（0）。10生丁合法同厂同日长票＋一批、2真实分派岗位的控制班由 None 改为 Some((1,1))，未生成新工资或改动现金。短票依旧通过；两格式同在账只认1批；不认错址、争议及无票，无实际批/缺岗/错误岗、过期日亦不认。合法长票仍不能提供企业学徒或工程培养直薪资格；真实 private-wage 正额票才通过该门。所有控制场景账本均200=200且学习不移钱。

## 真实源和适配界线
prepare.py 从两个固定提交逐函数原文提取并使用完整正式账本及其子模块。实际执行的正式函数含 last_production_close、shift_present、shift_receipts（仅候选）、商业工资、settled_industry_posts、settled_trade_posts、训练组合、实际经营人与原票构造逻辑。夹具仅适配必要的 host 数据结构、日期和普通单班工厂工艺/特殊厂属性，不运行世界、不给实际玩家添加工厂或资金。测试的工班记数是受控输入，账款由正式 PlantInvoice::pay 和 fund_factory_shift 完成。本次未在实际完整主机中编译或运行自带测试，另外三处使用同一票据枚举的学习/接触/制造排队消费者仅静态核查，未实跑其完整业务链。不能以此证明经济恢复或停工骤降根因。

## 复验
WWO_REPO=<含两提交的仓库> PYTHONPATH=<tree_sitter 与 tree_sitter_rust 环境> python3 prepare.py
WWO_REFERENCE_BUILD_LOG=<同一Rust工具链的原编译日志，含该观察器rustc完整命令及依赖档案路径> RUSTC=<相同工具链rustc> python3 run.py

在独立轻量环境执行。复用原编译的依赖档案，不需另行下载或运行Cargo。actual-run.log 为本轮真实记录，路径作占位处理。源码完整的运行包另存Library；远端只需本说明、prepare.py、run.py 和 main.rs 工班夹具（置于 rust/strategic-host/src/main.rs）。
