"""Create a reading guide to the machine-readable baseline; amounts are never summed across SKUs."""
from pathlib import Path
import argparse,csv,json
from collections import Counter,defaultdict
from decimal import Decimal as D
def table(head,rows):
    return ['|'+'|'.join(head)+'|','|'+'|'.join('---' for _ in head)+'|']+['|'+'|'.join(map(str,r))+'|' for r in rows]
def main():
    p=argparse.ArgumentParser();p.add_argument('indir',type=Path);p.add_argument('report',type=Path);a=p.parse_args();rd=a.indir
    def rows(n):
        with (rd/n).open(newline='') as f:return list(csv.DictReader(f))
    sites=rows('plants.csv');s=json.loads((rd/'summary.json').read_text())
    SRC='ffbab151ee1a8bba598d98e2179426fe0956c435'
    t=['# WWO V164 正式工业首日、次日逐厂对账','',f'源提交：{SRC}。独立云端法国正式开局；只给实占岗位，不当成唯一居民数。','']
    t+=table(['当前指标','D1','D2'],[(key,s['1'][key],s['2'][key]) for key in ['plants','active','inactive','batches','on_shift_posts']])
    t+=['','## 同一原始厂号的四格变化','']+table(['状态','工厂数'],s['transitions'].items())
    for dim,label in [('recipe','行业/配方'),('center','市场中心')]:
        ctr=defaultdict(Counter)
        for x in sites:
            k=x['d2_'+dim] or '(无原始中心)';ctr[k][x['transition']]+=1
            ctr[k]['p1']+=int(x['d1_actual_posts'] or 0);ctr[k]['p2']+=int(x['d2_actual_posts'] or 0)
        t+=['',f'### 按{label}的净减少前十（完整见 groups.csv）','']
        t+=table([label,'两日开','开→停','停→开','两日停','开工净减','D1岗位','D2岗位'],[
            [k,v['on_to_on'],v['on_to_off'],v['off_to_on'],v['off_to_off'],v['on_to_off']-v['off_to_on'],v['p1'],v['p2']]
            for k,v in sorted(ctr.items(),key=lambda x:(x[1]['off_to_on']-x[1]['on_to_off'],x[0]))[:10]])
    reasons=defaultdict(Counter)
    for x in sites:
        reasons[x['d2_stop'] or '开工'][x['transition']]+=1
    t+=['','## 次日第一停因不是新增停工数','']
    t+=table(['D2记录','总计','上日开工','上日停工'],[(k,sum(v.values()),v['on_to_off']+v['on_to_on'],v['off_to_off']+v['off_to_on']) for k,v in sorted(reasons.items(),key=lambda x:-sum(x[1].values()))])
    q=Counter(); total=0
    for x in sites:
        if x['d2_stop']=='NoFundedDemand':
            total+=1;q.update(filter(None,x['d2_co_constraints'].split(';')))
    t+=['',f'NoFundedDemand={total}，同时可见的约束（互不排斥）：'+', '.join(f'{k} {v}' for k,v in q.most_common())+'。不是劳动力/资金/物流的全覆盖枚举。']
    cf=rows('funded-demand-by-cause.csv')
    t+=['','### 缺有资需求的实时报价解释','', '按整厂聚合该厂所有产出 SKU。列出的覆盖指原版排产所见，不证明原版发布委托绝无漏记。']
    t+=table(['来自','同厂产物原因组合','个数'],[(r['previous'],r['combination'],r['distinct_plants']) for r in cf if r['day']=='2'])
    prod=defaultdict(lambda:[0,0,0,0])
    for x in rows('goods.csv'):
        i=int(x['day_index'])-1
        v=prod[x['good']];v[i]+=int(x['actual_milli'] or 0);v[2+i]+=int(x['producers_actually_posting'] or 0)
    t+=['','### 实际成品（千分之一个目录单位；无跨SKU加总）','']
    t+=table(['SKU','D1登记厂产量','D2登记厂产量','D1实产厂','D2实产厂'],[(k,*v) for k,v in sorted(prod.items()) if v[0] or v[1]])
    t+=['','### 三家观察企业','']
    t+=table(['原厂号','首日批数','次日批数','首日实产SKU及数量','次日实产SKU及数量','次日停因'],[(x['firm'],x['d1_batches'],x['d2_batches'],x['d1_actual_outputs_milli'],x['d2_actual_outputs_milli'],x['d2_stop'] or '开工') for x in sites if x['firm'] in ['firm:salin_solvay','firm:paris_clichy_1890','firm:branobel']])
    t+=['','## 验收边界','','1. 首日普通厂无上日委托，不等于免费或强制开工，有实物、工资和权限限制。次日主动寻找可支付订单并扣库存覆盖，是明确的机制变化；单看两日不能定性为长期萎缩。','2. 当日停厂的实际生产岗位为零，不据此断言维修等附属活动无人工作。活动岗位不是按身份证去重的就业人口。','3. D1/D2净变及报价核对不证明任何特定修复的功劳；若有候选，必须用独立相同条件的真实前后运行，按同日同厂列差。','4. 关键源：formal_enterprise/market_production.rs:525–538,604–630,675–709,866–880,1074–1096,1347–1356,1559–1608；formal_enterprise/settlement.rs:502–520,1171–1198,1366–1367。','','原始输入 SHA-256 见 summary.json。']
    a.report.write_text('\n'.join(t)+'\n')
if __name__=='__main__':main()
