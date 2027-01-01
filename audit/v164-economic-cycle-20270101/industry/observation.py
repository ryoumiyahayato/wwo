"""Dispatch observations. A funding probe or a later inventory is not a production decision."""
from pathlib import Path
import argparse, csv, json
from collections import defaultdict, Counter


def jd(obj):
    return json.dumps(obj, sort_keys=True, ensure_ascii=False, separators=(',', ':'))


def dump(p, rows, fields):
    with p.open('w', newline='', encoding='utf-8') as f:
        w = csv.DictWriter(f, fields)
        w.writeheader()
        w.writerows(rows)


def dispatch(z):
    # Pending asset orders are gross. Workshop orders alone can have already
    # used the opening shelf. Net export bids already exclude available stock.
    rules = z['rules']
    corrected_pending = z['pending_assets'] + z['shift_shelf_credit']
    domestic = z['turnover'] + z['open']
    if z['net_restock']:
        export = z['export_bids']
        before_prior = max(domestic - export + corrected_pending - z['available'], 0.) + export
    else:
        before_prior = max(domestic + corrected_pending - z['available'], 0.)
    generic = max(before_prior - z['committed'], 0.)
    # Keep the runtime shortfall as authoritative. A circuit may have its own
    # paid buyers, and a dedicated field can bypass ordinary order sizing.
    minimum = max(1., z['lot_milli'] * .025)
    special = []
    if rules['namdang']:
        special.append('namdang')
    if rules['metered'] or rules['circuit'] is not None:
        special.append('dedicated_circuit')
    if rules['still']:
        special.append('mixed_still_lots')
    if rules['mandate']:
        special.append('supply_mandate')
    if z['good'] == 'machinery' and rules['machine_interest_milli'] > 0:
        special.append('machine_purchase')
    if z['good'] == 'kerosene' and rules['oil_refill'] > 0:
        special.append('oil_refill')
    if z['commission'] is None:
        cause = 'opening_exempt'
    elif rules['namdang'] or rules['metered'] or rules['circuit'] is not None:
        cause = 'dedicated_circuit_or_field'
    elif z['ordinary_batches'] > 0:
        cause = 'ordinary_order_funded'
    elif z['shortfall'] > 0:
        if rules['still']:
            cause = 'mixed_still_lot_gate'
        elif z['shortfall'] * 1000 < minimum:
            cause = 'below_indivisible_lot_threshold'
        else:
            cause = 'facility_specific_order_gate'
    elif z['raw_orders'] + z['shift_shelf_credit'] <= 0:
        cause = 'no_visible_funded_order'
    elif before_prior <= 0:
        cause = 'physical_shelf_covers_net_order'
    elif before_prior <= z['committed']:
        cause = 'prior_output_needed_for_coverage'
    else:
        cause = 'other_constraint'
    return dict(cause=cause, special_rules='+'.join(special), minimum_milli=minimum,
                before_prior=before_prior, recomputed_generic=generic, **{**z, 'rules': jd(rules)})


def main():
    p = argparse.ArgumentParser()
    p.add_argument('evidence', type=Path)
    p.add_argument('stderr', type=Path)
    p.add_argument('out', type=Path)
    p.add_argument('--last', type=int, default=2)
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    known, labor, payroll = {}, {}, {}
    per = defaultdict(dict)
    output, drows = [], []
    for day in range(1, a.last + 1):
        sample = json.loads((a.evidence / f'd{day}.json').read_text(encoding='utf-8-sig'))
        assert day == sample['day'] and sample['minute'] == day * 1440
        assert sample['cash_difference_centimes'] == sample['credit_difference_centimes'] == 0
        for x in sample['plants']:
            k = (day, x['firm'])
            assert k not in known
            known[k] = x
        for center, h in sample['households'].items():
            book = h.get('payroll')
            if book is None:
                continue
            for site, row in book['factories'].items():
                payroll[day, center, site] = dict(row)
            for row in book['private']:
                wages = payroll.setdefault((day, center, row['site']), {})
                wages['private_paid'] = wages.get('private_paid', 0) + row['paid']
    with a.stderr.open(encoding='utf-8-sig') as f:
        for s in f:
            s = s.strip()
            if not s.startswith(('CYCLE_DEMAND ', 'CYCLE_OUTPUT ')):
                continue
            kind, ticket = s.split(' ', 1)
            z = json.loads(ticket)
            day, r = divmod(z['minute'], 1440)
            if day > a.last:
                continue
            k = (day, z['firm'])
            assert not r and k in known
            plant, g = known[k], z['good']
            if kind == 'CYCLE_OUTPUT':
                assert z['quantity_milli'] > 0 and plant['actual_daily_batches'] == z['batches'] > 0
                assert g not in per[k], (k, g, 'duplicate plant SKU posting')
                per[k][g] = z['quantity_milli']
                assert z['actual_posts'] == plant['last_staffed']
                output.append(dict(day=day, firm=z['firm'], good=g, milli=z['quantity_milli']))
                wages = payroll.get((day, z['center'], z['site']), {})
                row = {name: v for name, v in z.items() if name not in ('good', 'quantity_milli')}
                row.update(day=day, **wages)
                assert labor.setdefault(k, row) == row, 'cannot count the same shift twice on joint products'
            else:
                stop = plant.get('stop') or {}
                q = stop.get('assessment')
                drows.append(dict(day=day, recipe=plant['recipe'], reason=stop.get('reason'),
                                  assessment=jd(q) if q else None, **dispatch(z)))
    for k, plant in known.items():
        if plant['actual_daily_batches'] is not None:
            assert (plant['actual_daily_batches'] > 0) == (k in labor), (k, 'missing physical output')
    with (a.out / 'roster.jsonl').open('w', encoding='utf-8') as f:
        for (d, i), x in known.items():
            print(jd(dict(day=d, firm=i, center=x['center'], recipe=x['recipe'],
                          goods=sorted(x['output_bill_milli']))), file=f)
    with (a.out / 'output.jsonl').open('w', encoding='utf-8') as f:
        for row in output:
            print(jd(row), file=f)
    dump(a.out / 'funded-demand-at-dispatch.csv', drows, [
        'day', 'minute', 'firm', 'site', 'center', 'recipe', 'reason', 'good', 'cause',
        'raw_orders', 'shift_shelf_credit', 'inventory', 'protected', 'available', 'committed', 'shortfall',
        'turnover', 'open', 'pending_assets', 'shelf', 'eligible', 'reserve', 'export_bids',
        'net_restock', 'exports', 'funded_exports', 'before_prior', 'recomputed_generic', 'generic_shortfall',
        'lot_milli', 'minimum_milli', 'ordinary_batches', 'commission', 'special_rules', 'rules', 'assessment'])
    dump(a.out / 'producing-labor.csv', labor.values(), [
        'day', 'minute', 'firm', 'site', 'center', 'batches', 'actual_posts', 'plant_hours',
        'named_hours', 'supplier_hours', 'supplier_wages', 'payroll_due_centimes', 'own_funded',
        'wage_premium_centimes', 'market_payroll_centimes', 'hours', 'due', 'paid', 'paid_arrears',
        'unpaid_today', 'private_paid'])
    reasons = defaultdict(set)
    for z in drows:
        if z['reason'] == 'NoFundedDemand' or z['commission'] == 0:
            reasons[z['day'], z['firm']].add(z['cause'])
    for k, x in known.items():
        if (x.get('stop') or {}).get('reason') == 'NoFundedDemand':
            assert k in reasons, (k, 'missing no-commission dispatch quote')
    aggregates = defaultdict(Counter)
    for (d, i), causes in reasons.items():
        prev = known.get((d-1, i))
        prefix = ('no_prev' if not prev or prev['actual_daily_batches'] is None
                  else 'from_on' if prev['actual_daily_batches'] else 'from_off')
        reason = (known[d, i].get('stop') or {}).get('reason')
        aggregates[d, prefix, reason or 'produced']['+'.join(sorted(causes))] += 1
    dump(a.out / 'funded-demand-by-cause.csv', [
        dict(day=d, previous=prev, reason=reason, combination=combo, distinct_plants=n)
        for (d, prev, reason), counts in sorted(aggregates.items()) for combo, n in counts.most_common()],
        ['day', 'previous', 'reason', 'combination', 'distinct_plants'])


if __name__ == '__main__':
    main()
