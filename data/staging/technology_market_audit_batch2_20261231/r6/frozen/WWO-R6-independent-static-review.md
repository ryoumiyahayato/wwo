# R6 独立静态审查（实验候选，不是正式合入）

固定AB SHA256 6bb7a615f926970bac59814604cab0940bd4180fc8a8dff7a2ae70cf6b5350a6，基线 1fb9b255。审查实际7文件补丁并交叉读固定主线保存与市场调用链。核心静态通过，可进独立编译/定向试验，未签正式主线接受。未修改任何代码、分支或用户电脑。

A：initialize_for_opening 只将 category=local_service 的新开局库存置零（电力原为0），不改变正常商品数量、价格、现金、订单、税。原 initialize 仍选 BatchX，完整旧代锚保留。正式 NativeSlotSummary 已序列化 EconomicOpening 且缺字段默认Legacy，delta unpack和完整快照恢复均按header选代锚；新代验收要用实际 native WWOB 往返，不得用新档删tag模拟旧档。MacroEconomy::restore 完整恢复原有market roster全部库存，旧目录新增市场继续旧机制。A仅修首开错误，旧档的历史假服务库存未重写；正常结算会清除，旧档已付业务不能删。A可独立于B评估。

B：保持完整processes目录，避免拓扑未覆盖触发新的资源fallback。anonymous_workshop_recipe只禁 oil_refinery、chemical_works、blast_furnace、steelworks 的匿名路径；不使用国家旗纳入额外产能。local::settle生成统一过滤列表供预测、替代、produce实际两遍、reserve_upstream_orders；opening_workshop_stocks 与 previous_harvest仅新代过滤；price_workshop_shortages同步用helper。旧档开局代锚仍按原公式重建，继续日结则受四项新门约束。保留工业登记厂真实生产/收益、老工资验证、合法进口和已有实物。没有新型补货或调价/资金注入。direct primary 使用 inputs empty 限制，四有料配方不能借这个路径当矿采；未证其他匿名工艺，因此不作一刀切。

剩余风险：
- 旧档原有input_orders 在新日结后才clear，恢复后的首次日结前可能仍影响旧预测订单，必须区分已付款在途及真实履约与未执行旧计划，不能删所有订单来假通过。需要已有原R4真实WWOB恢复并定向观察。该影响不是四工艺直接生产旁路。
- produce的WORKSHOPS资源投机表仍含pig_iron/steel，会设置requirements，即使已无可执行该产品的process。按当前目录无其他共产品路径，未见导致实际这两项生产或领料，但建议后续统一跳过不存在资格的计划以免未来变更引出幽灵需求；勿把可能性说成实测故障。
- 以R4实测基线，四货匿名产量占比极高，B可能导致供给断崖。真实历史工业设施和合法进口能力、下游成本、停产、工资、市场价格均需七日同基线实测，严重负面不能带入主线。A不必与B同进退。
- 定向测试应明确正常工坊正控、未安装四法的匿名负控、正式既有工厂仍履约、成品合法进口正常使用、真实旧档以及候选WWOB读档。不要把测试夹具人为价格/库存当正式世界，也不以减少供给造成自然停产判全部正常。完整目录/正式运行的实际结果尚待测试执行。

结论：静态审查允许执行隔离试验，不等于修复通过。暂缓正式主线，等待真实7日数据与读档证据。
