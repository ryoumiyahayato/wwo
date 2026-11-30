# Wave7-B：私人信贷、企业活跃与财政分母的只读诊断

**观察与源码分开：**实测为48d、run46397674062的730日终点；代码审查固定在11e908ecc4b40fd4dc5c3d42564ad58f1674859c。本文没有把旧实测写成11e结果，也没有宣称完成十年验收。

[实际运行来源](https://github.com/ryoumiyahayato/wwo/actions/runs/46397674062) · [完整诊断JSON及72厂原始终点](round4_48d_credit_industry_diagnosis.json)

## 实测私人信贷

- 两年共13家银行，终点银行现金与含已收利息的资本指标均115,514；准备现金1,300。存款在所有730个完成日均为0。
- 仅1份贷款合同；本金在day67–178共112天为正，最高1,337，终点为0。
- **没有本金时NPL未定义**，原CSV的0不能作为资产质量良好的证明；该阶段也没有证据表明出现不良贷款雪崩。

## 72厂的实际门槛快照

下列条件互有重叠，是day730的观测，不是逐日AI拒绝事件计数。

| 条件 | 企业数 |
|---|---:|
| 登记企业 | 72 |
| 当天实际生产 | 5 |
| 被经营策略停止 | 61 |
| 达到库存过剩信号 | 60 |
| 扩产缺口不为正 | 66 |
| 每批边际收益不为正 | 55 |
| 扩产投入或资源不可行 | 17 |
| 连一批复工投入也不可行 | 17 |
| 过去28日经营结果不为正 | 64 |
| 现金低于28日经营准备 | 60 |
| 本地没有足额一台机器可供付费购买 | 15 |

当天生产的5厂为Dalrymple Farm、Finch Pruyn Forest、Ogilvie、Standard Oil NJ、Zollverein Colliery。Zollverein是终点同时满足所观察静态扩产条件的唯一厂，但其可用现金1.674M，机器报价约1,172，足够通过留存收益扩产。不能把所有零贷款都解释成拒贷。

14家freight_network配方企业的终点均gap=0、glut=true且边际收益为负。正式路线收取的运费属于另一条既有运输账本路径；新增完成腿收入桥不会虚构该商品服务订单，也不会把款项任意归给这14家公司。

## 当前11e源码边界

未发现已审公式存在1000倍数量、年息与28日周期或每批人数的量纲混用。商品milli-units先除1000再乘正式minor-unit价格；经营准备为28天乘daily_capacity；年息按365日和basis points换算；实际生产和AI共享每批crew。

1. [industry.rs](https://github.com/ryoumiyahayato/wwo/blob/11e908ecc4b40fd4dc5c3d42564ad58f1674859c/rust/strategic-host/src/formal_ai/industry.rs) 的review_group只认购股本，不作存款。首次出资取available_cash/8与正经营结果/4的较小者，至少1,000；已存在银行会提前返回，不持续自动补股本。
2. 默认单一借款人上限为银行资本的20%，抵押贷款上限为设备账面值70%，存款准备20%、最低现金100。存款不是股本，不能因此提高单一借款人的资本上限。以终点机器报价1,172举例，单行全额贷款仅此资本限制就要求资本至少5,860；这是准入规则推算，不代表已经观察到哪家银行拒绝了该贷款。
3. 自动行业融资只提Expansion用途。正经营结果、真实扩产缺口、正边际收益、真实投入/资源、机器库存、无在贷合同等均为前置条件。WorkingCapital用途虽有正式API，但该AI路径没有选择它。不能预期缺流动资金的停工厂通过这条扩产路径自动获得救急贷款。
4. 真实现金足以覆盖经营准备与机器时，AI用留存收益而不是强制借款。活跃企业现金可高于机器价格多个数量级。
5. main195fc的真实建设经济准备、付款及完工投产已包含在11e。本报告不复用“建设完工没有投入生产”的旧诊断。

完成运输服务收入回流最可能改善本地家庭真实付费能力、生产者周转和后续商品补货需求，并间接改善经营利润与复工条件；它不会自动新增银行存款决策、周转贷款决策或本来不存在的商品服务订单。应等待新730日数据再判断效果。

## 现有存取款接口及最小未来设计（未实施）

[credit_world.rs](https://github.com/ryoumiyahayato/wwo/blob/11e908ecc4b40fd4dc5c3d42564ad58f1674859c/rust/strategic-host/src/formal_finance/credit_world.rs) 的credit_private_owner允许正式人物或登记firm；非Operating受管厂不得参与。匿名家庭统计现金不是该API中的合法存款人。deposit_in_bank通过真实账户转账，银行仅在Operating时接收新存款，存款增加负债而不计入资本。

[bankruptcy.rs](https://github.com/ryoumiyahayato/wwo/blob/11e908ecc4b40fd4dc5c3d42564ad58f1674859c/rust/strategic-host/src/formal_finance/bankruptcy.rs) 中request_withdrawal替换该户既有请求，不累加；withdrawal_capacity先保留他人的请求和剩余存款所需准备。settle_withdrawals再按实际现金及准备约束分配，不能将存款债权或请求当作已经到账的现金。现有service_private_credit会为借贷厂的到期债务先请求提款，但没有覆盖所有未借贷厂未来经营或设备支出的自动提款策略。

若新实跑恢复后仍需要完善自主现金管理，最小设计是：

1. 仅使用有实际账本的私有厂商、既有未借入留存收益，保留玩家管理权限；暂排除未结贷款、破产或尚未花出的借款投资款。不得将匿名家庭、国库、SOURCE或未付应收款转成存款。
2. 每28日审查一次；先保留真实28日经营准备、批准或在途设备支出以及到期债务/税/工资。仅对剩余可用现金与已实现净经营收入共同约束下的小比例作存款，并设单厂总存款敞口上限，避免逐轮挤干周转现金。比例应为明确的未来情景常量，本文没有选择或应用新数值。
3. 只选同经济辖区、非玩家管理、Operating银行。资金不足、已有提款请求或银行受限时不再存入；不跨国找替代银行。
4. 在新存款或可选投资之前优先评估经营/设备资金缺口。使用既有withdrawal_capacity和request_bank_withdrawal，保留更大的既有请求，通过原生每日一次清算；不得在AI内新增第二次同日即时结算。
5. 只有正式到账现金才可买机器或履约。提款未兑现则延后可选投资，不把存款权利当现金，不为填平自行存出的周转资金制造贷款需求。

接口目前没有给储户计存款利息，也没有存款保险保证。未来自主存款规则必须说明其现金管理情景目的，不能宣传不存在的利息或安全承诺。新增存款可能扩大已获资金的银行流动性，但不应放宽单名资本、抵押、盈利、实物和准备金门槛，也不应以贷款数量为目标。

## 53目标、61经济、55财政的不同分母

[政治目录](https://github.com/ryoumiyahayato/wwo/blob/11e908ecc4b40fd4dc5c3d42564ad58f1674859c/data/world_map/historical/political_units_1900.json) 中status=sovereign共有53个；relationship=independent_state或belligerent_state共有55个。额外两者是南非共和国与奥兰治自由邦，均status=contested。

[OpeningGovernments::load](https://github.com/ryoumiyahayato/wwo/blob/11e908ecc4b40fd4dc5c3d42564ad58f1674859c/rust/strategic-host/src/formal_organization_registration/territory.rs)登记两类政府，但仅independent_state进入初始领土控制by_polity映射；承认交战政府不自动授予领土控制。

61经济单位包含全部53目标，另有澳洲六殖民地aggregate、英属印度、新西兰、古巴占领区、加拿大、埃及以及两个布尔政府的经济单位。两个布尔经济单位不能误归入另外26个无经济市场的统计根。

48d的day28后始终是2/55零现金、0违约。导出只有合计没有逐政府现金，故只能确认数量，不能把两个零现金账户断言为上述两个布尔政府。现金0也不等于政府违约。
