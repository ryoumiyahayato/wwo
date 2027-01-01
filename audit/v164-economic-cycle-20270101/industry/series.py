"""Compare closed V164 days, counting one shift per plant and quantities per SKU."""
import argparse
import csv
import json
from collections import Counter, defaultdict
from decimal import Decimal as D
from pathlib import Path


def dump(path, rows, fields=None):
    with path.open('w', newline='', encoding='utf-8') as f:
        fields = fields or list(dict.fromkeys(field for row in rows for field in row))
        w = csv.DictWriter(f, fields)
        w.writeheader()
        w.writerows(rows)


def jd(obj):
    return json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(',', ':'))


def amount(values):
    return sum((D(str(v)) for v in values), D(0))


def turnover_fr(tape, ids):
    # Match market_dashboard::physical_goods and its ordered f64 summation.
    if tape is None:
        return None
    total = 0.
    for good in sorted(ids):
        if good not in tape:
            return None
        trade = tape[good]
        if trade is not None:
            if trade['turnover_centimes'] is None:
                return None
            total += trade['turnover_centimes'] / 100.
    return f'{total:.2f}'


def trade(snapshot, day):
    tape = snapshot['trade_tape']
    quantities = snapshot['consumption_by_class'] or {}
    for good, quote in snapshot['market_debug']['global'].items():
        meta = snapshot['goods'].get(good) or {}
        catalog = meta.get('catalog')
        price = (tape or {}).get(good)
        if tape is not None and good in tape and price is None:
            price = dict(volume=0, turnover_centimes=0)
        price = price or {}
        consumption = quantities.get(good)
        yield dict(day=day, good=good, category=catalog[1] if catalog else None,
                   unit=catalog[2] if catalog else None, tonnes_per_unit=meta.get('tonnes_per_unit'),
                   inventory=quote['inventory'], reference_price_centimes=quote['price_centimes'],
                   produced=quote['produced'] if day else None, volume=price.get('volume'),
                   turnover_centimes=price.get('turnover_centimes'), vwap_centimes=price.get('vwap'),
                   close_centimes=price.get('close'), funded=quote['funded_demand'] if day else None,
                   unfilled=quote['unfilled_funded'] if day else None,
                   household_use=amount(a[1] for a in consumption) if consumption else None,
                   household_demand=amount(a[0] for a in consumption) if consumption else None)


def close(snapshot):
    day = snapshot['day']
    debug = snapshot['market_debug']
    plants = snapshot['plants']
    nodes = list(snapshot['households'].values())
    classes = [a for node in nodes for a in node['classes'] or []]
    pay = [node['payroll'] for node in nodes if node['payroll'] is not None]
    posted = [(k, v) for p in pay for k, v in p['by_kind'].items()
              if k in {'farm', 'mine', 'workshop', 'factory'}]
    direct = sum(r['paid'] for p in pay for r in p['private'])
    factory = [r for k, r in posted if k == 'factory']
    work = [r for _, r in posted]
    jobs = [node['staffed_jobs'] for node in nodes if node['staffed_jobs'] is not None]
    credit = snapshot['private_credit']
    advances = [l for l in credit['loans'].values() if l['issued_day'] == day]
    upgrades = [l for l in credit['retrofits'].values() if l['issued_day'] == day]
    equipment = snapshot['equipment']
    states = Counter(next(iter(s)) if isinstance(s, dict) else s for s in (lot['state'] for lot in equipment))
    tech = [p['technology'] for p in plants]
    contracts = [j for t in tech for j in t['retrofits'] or []]
    methods = {p['firm']: p['current_method'] for p in plants if p['current_method'] is not None}
    owners = {p['owner_org']: p['technology']['local_study'] for p in plants}
    cash = {a['account_id']: a for p in plants if (a := p['firm_account']) is not None}
    tape = snapshot['trade_tape']
    freight = [g for g in debug['global'] if snapshot['goods'].get(g, {}).get('tonnes_per_unit') is not None]
    daily = dict(
        sites=len(plants), cash_difference_centimes=snapshot['cash_difference_centimes'],
        credit_difference_centimes=snapshot['credit_difference_centimes'],
        ledger_cash=debug['cash']['ledger_cash'], enterprise_pool=debug['cash']['pools']['private_business'],
        registered_firm_accounts=len(cash), registered_firm_cash=sum(a['cash'] for a in cash.values()) if cash else None,
        registered_firm_available=sum(a['available'] for a in cash.values()) if cash else None,
        household_centers=len(nodes), centers_with_accounts=sum(h['classes'] is not None for h in nodes),
        class_cash=amount(a['cash'] for a in classes) if classes else None,
        staffed_job_centers=len(jobs), occupational_review_positions=sum(map(sum, jobs)) if jobs else None,
        bank_principal_issued_cumulative=debug['credit']['principal_issued'],
        bank_principal_repaid_cumulative=debug['credit']['principal_repaid'],
        loans_in_book=len(credit['loans']), retrofits_in_book=len(credit['retrofits']),
        machinery_lots_in_book=sum(l['good'] == 'machinery' for l in equipment),
        equipment_lots_in_book=len(equipment), equipment_states=jd(states),
        retrofit_contracts=len(contracts), installed_contracts=sum(j['remaining_days'] == 0 for j in contracts),
        installed_methods=len(methods), operable_methods=sum(t['operating_method'] is not None for t in tech),
        owners_with_study_evidence=sum(bool(e) for e in owners.values()),
        acquisition_receipts=len(snapshot['acquisitions']['receipts']))
    if day:
        daily.update(
            stopped=debug['industry']['stopped'], stop_reasons=jd(dict(debug['industry']['by_reason'])),
            payroll_centers=len(pay), class_income_close=amount(a['income'] for a in classes) if classes else None,
            class_spending=amount(a['spending'] for a in classes) if classes else None,
            class_carry_for_next_checkout=sum(a['closing_income'] for a in classes if a['closing_income'] is not None)
                if any(a['closing_income'] is not None for a in classes) else None,
            centers_with_checkout=sum(h['checkout_recorded'] for h in nodes),
            worked_hours=amount(h['worked_hours'] for h in nodes) if nodes else None,
            work_claim_hours=amount(r['hours'] for r in work) if pay else None,
            direct_factory_pay=direct if pay else None,
            factory_payable=direct + sum(r['due'] for r in factory) if pay else None,
            factory_paid=direct + sum(r['paid'] for r in factory) if pay else None,
            factory_paid_arrears=sum(r['paid_arrears'] for r in factory) if pay else None,
            factory_unpaid_today=sum(r['unpaid_today'] for r in factory) if pay else None,
            work_payable=direct + sum(r['due'] for r in work) if pay else None,
            work_paid=direct + sum(r['paid'] for r in work) if pay else None,
            work_paid_arrears=sum(r['paid_arrears'] for r in work) if pay else None,
            work_unpaid_today=sum(r['unpaid_today'] for r in work) if pay else None,
            unattributed_payments=sum(p['unattributed_payments'] for p in pay) if pay else None,
            commercial_loans_issued=len(advances), commercial_issued_centimes=sum(l['order']['principal'] for l in advances),
            retrofit_loans_issued=len(upgrades), retrofit_issued_centimes=sum(l['principal'] for l in upgrades),
            dashboard_turnover_fr=turnover_fr(tape, debug['global']),
            freight_turnover_fr=turnover_fr(tape, freight),
            accepted_production_sites=sum(t['production_close'] is not None for t in tech),
            paid_commercial_shifts=sum(p['paid_commercial_shift'] is True for p in plants),
            owners_with_new_study=sum(any(row[2] == day for row in e) for e in owners.values()))
    return daily, methods


def load(root, n):
    state, labor, inp, days, goods = {}, {}, {}, {}, {}
    output = defaultdict(Counter)
    loans = defaultdict(list)
    prov = root / 'run-provenance.json'
    if prov.exists():
        inp['provenance'] = json.loads(prov.read_text(encoding='utf-8-sig'))
    previous = None
    for d in range(0, n + 1):
        filename = root / f'd{d}.json'
        if d == 0 and not filename.exists():
            continue
        with filename.open(encoding='utf-8-sig') as f:
            x = json.load(f)
        assert x['day'] == d and x['minute'] == 1440*d
        assert x['cash_difference_centimes'] == x['credit_difference_centimes'] == 0
        inp[filename.name] = dict(day=d, minute=x['minute'])
        daily, methods = close(x)
        if previous is not None:
            daily['method_changes'] = sum(methods[i] != previous[i] for i in methods.keys() & previous.keys())
        previous = methods
        days[d] = daily
        for row in trade(x, d):
            goods[d, row['good']] = row
        if not d:
            continue
        for p in x['plants']:
            k = d, p['firm']
            assert k not in state
            batches = p['actual_daily_batches']
            reason = (p.get('stop') or {}).get('reason')
            if batches is not None:
                assert (batches > 0) == (not reason)
            state[k] = dict(batches=batches, posts=p['last_staffed'] if batches else None,
                            lifetime=p['lifetime_batches'], recipe=p['recipe'], center=p['center'],
                            reason=reason or ('produced' if batches else None))
    with (root / 'run.stderr').open(encoding='utf-8-sig') as f:
        for s in f:
            if s.startswith('CYCLE_LOAN '):
                loan = json.loads(s.split(' ', 1)[1])
                if loan['fresh']:
                    loans[(loan['minute'] + 1439) // 1440].append(loan)
                continue
            if not s.startswith('CYCLE_OUTPUT '):
                continue
            x = json.loads(s.split(' ', 1)[1])
            d, r = divmod(x['minute'], 1440)
            if d > n:
                continue
            k = d, x['firm']
            site = state[k]
            assert r == 0 and site['batches'] == x['batches'] and site['posts'] == x['actual_posts']
            g, qty = x['good'], x['quantity_milli']
            assert qty > 0 and g not in output[k]
            output[k][g] = qty
            hours = tuple(D(str(x[t])) for t in ('plant_hours', 'supplier_hours', 'payroll_due_centimes'))
            assert labor.setdefault(k, hours) == hours
    assert {k for k in state if state[k]['batches']} == set(output)
    for d, daily in days.items():
        if not d:
            continue
        orders = loans[d]
        errors = Counter(o['error'] for o in orders if o['error'] is not None)
        daily.update(site_loan_requests=len(orders), site_loan_rejections=sum(errors.values()),
                     site_loan_reasons=jd(errors), site_loan_amount_requested=sum(o['order']['principal'] for o in orders))
    return state, output, labor, inp, days, goods


def rows(typ, st, out, lab, days, goods):
    firmrows, summ, grows = [], [], []
    for i in sorted({i for _, i in st}):
        pattern = ''.join('+' if st.get((d, i), {}).get('batches') else '-'
                          if st.get((d, i), {}).get('batches') == 0 else '.' for d in days if d)
        x = next(st[d, i] for d in days if (d, i) in st)
        firmrows.append(dict(run=typ, firm=i, recipe=x['recipe'], center=x['center'], trajectory=pattern,
                             days_active=pattern.count('+'), returned_after_idle='-+' in pattern,
                             d1_later_idle=pattern.startswith('+') and len(pattern) > 1 and set(pattern[1:]) == {'-'}))
    for d, daily in days.items():
        if d:
            active = [i for (j, i), x in st.items() if j == d and x['batches']]
            stops = [x['reason'] for (j, _), x in st.items() if j == d and x['batches'] == 0]
            daily.update(active=len(active), unobserved=daily['sites'] - len(stops) - len(active),
                         batches=sum(st[d, i]['batches'] for i in active),
                         on_shift_posts=sum(st[d, i]['posts'] for i in active),
                         plant_hours=sum(lab[d, i][0] for i in active),
                         supplier_hours=sum(lab[d, i][1] for i in active),
                         shift_payroll_quoted=sum(lab[d, i][2] for i in active),
                         NoFundedDemand=stops.count('NoFundedDemand'))
        summ.append(dict(run=typ, day=d, **daily))
    for (d, i), x in st.items():
        if (d-1, i) in st and x['batches'] is not None:
            assert x['lifetime'] - st[d-1, i]['lifetime'] == x['batches']
        for good, qty in out.get((d, i), {}).items():
            row = goods.setdefault((d, good), dict(day=d, good=good))
            row['actual_milli'] = row.get('actual_milli', 0) + qty
            row['producers'] = row.get('producers', 0) + 1
    for _, row in sorted(goods.items()):
        grows.append(dict(run=typ, **row))
    return firmrows, summ, grows


def main():
    p = argparse.ArgumentParser()
    p.add_argument('baseline', type=Path)
    p.add_argument('out', type=Path)
    p.add_argument('--candidate', type=Path)
    p.add_argument('--days', type=int, default=7)
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    runs = [('baseline', a.baseline)] + ([('candidate', a.candidate)] if a.candidate else [])
    allrows = [[], [], []]
    sources, states = {}, {}
    for typ, root in runs:
        st, out, lab, inp, days, goods = load(root, a.days)
        sources[typ] = inp
        states[typ] = st, out
        for acc, part in zip(allrows, rows(typ, st, out, lab, days, goods)):
            acc.extend(part)
    for name, part in zip(['trajectory', 'daily', 'output_by_sku'], allrows):
        dump(a.out / f'{name}.csv', part)
    if a.candidate:
        before, bo = states['baseline']
        after, ao = states['candidate']
        delta = []
        for k in sorted(before.keys() | after.keys()):
            d, i = k
            b, c = before.get(k, {}), after.get(k, {})
            if b != c or bo.get(k) != ao.get(k):
                delta.append(dict(day=d, firm=i, before_reason=b.get('reason', 'outside'),
                                  after_reason=c.get('reason', 'outside'), before_batches=b.get('batches'),
                                  after_batches=c.get('batches'), before_posts=b.get('posts'), after_posts=c.get('posts'),
                                  before_outputs_milli=jd(bo[k]) if k in bo else None,
                                  after_outputs_milli=jd(ao[k]) if k in ao else None))
        dump(a.out / 'changed_sites.csv', delta,
             ['day', 'firm', 'before_reason', 'after_reason', 'before_batches', 'after_batches',
              'before_posts', 'after_posts', 'before_outputs_milli', 'after_outputs_milli'])
    (a.out / 'sources.json').write_text(json.dumps(sources, indent=2, ensure_ascii=False), encoding='utf-8')


if __name__ == '__main__':
    main()
