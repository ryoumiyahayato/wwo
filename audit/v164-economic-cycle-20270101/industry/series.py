"""Compare closed V164 days, counting one shift per plant and quantities per SKU.

Pass --resume DIR in chronological order. Each DIR opens on the previous
segment's saved midnight. Only the preceding segment settled that day.
Blank cells mean unavailable or inapplicable. Stage flows require every close.
"""
import argparse
import csv
import json
from collections import Counter, defaultdict
from decimal import Decimal as D
from pathlib import Path


FREIGHT = {
    'public_units': ('inbound', 'held', 'returning', 'no_eta', 'delivered_today'),
    'private_milli': ('awaiting_dispatch', 'inbound', 'held', 'awaiting_release', 'no_eta',
                      'interrupted', 'awaiting_installation', 'delivered_unsold'),
}
SITE_CASH = ('direct_wages_posted', 'spot_inputs_posted_centimes', 'production_receipts_centimes')
COMMISSION_FLOWS = ('commission_baseline', 'commission_gained', 'commission_first_seen',
                    'commission_first_gain', 'commission_lost')
REVIEW_EVENTS = {
    'retrofit_evaluated_site_days': ('evaluated', None),
    'retrofit_recommended_site_days': ('evaluated', 'recommended'),
    'retrofit_selection_site_days': ('procurement', 'selection'),
    'retrofit_checkout_attempt_site_days': ('procurement', 'checkout_attempt'),
    'retrofit_installation_started_site_days': ('conversion', 'installation_started'),
    'retrofit_completed_site_days': ('conversion', 'completed'),
}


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


def site_cash(plant):
    # Before the site receipts were added, direct_wages_posted covered the
    # entire payer wallet and could be repeated at several plants.
    return {key: plant.get(key) for key in SITE_CASH
            if key != 'direct_wages_posted' or 'production_receipts_centimes' in plant}


def plant_accounts(plant, results):
    operator, payer_firm = plant.get('operator') or (None, None)
    firm = plant.get('firm_account') or {}
    payer = plant.get('payer_account') or {}
    credit = plant.get('supplier_credit_due') or {}
    prepaid = plant.get('prepaid_materials_milli')
    # Wallet results are repeated for identification only. Sum the original
    # account map once per close, never the wallet columns of the plant rows.
    return dict(operator_org=operator, payer_firm=payer_firm,
                firm_account_id=firm.get('account_id'), payer_account_id=payer.get('account_id'),
                firm_cash_centimes=firm.get('cash'), firm_available_centimes=firm.get('available'),
                payer_cash_centimes=payer.get('cash'), payer_available_centimes=payer.get('available'),
                payer_operating_result_centimes=results.get(payer.get('account_id')),
                supplier_credit_account=credit.get('account'), supplier_credit_due_centimes=credit.get('centimes'),
                prepaid_materials_milli=jd(prepaid) if prepaid is not None else None, **site_cash(plant))


def accounts_close(snapshot, daily):
    plants = snapshot['plants']
    prepaid = [p['prepaid_materials_milli'] for p in plants if p.get('prepaid_materials_milli') is not None]
    balances = Counter()
    for stock in prepaid:
        balances.update(stock)
    daily['prepaid_materials_milli_by_sku'] = jd(balances) if prepaid else None
    due = [p['supplier_credit_due']['centimes'] for p in plants if p.get('supplier_credit_due') is not None]
    daily['supplier_credit_due_centimes'] = sum(due) if due else None
    if not snapshot['day']:
        return
    results = snapshot.get('operating_result_centimes_by_account')
    daily.update(operating_accounts=len(results) if results else None,
                 operating_result_centimes=sum(results.values()) if results else None,
                 operating_result_centimes_by_account=jd(results) if results else None,
                 operating_loss_accounts=sum(v < 0 for v in results.values()) if results else None,
                 operating_gain_accounts=sum(v > 0 for v in results.values()) if results else None)
    # Site entries are cash postings only, independent of the payroll claims.
    # A missing payer supplies no posting data. Keep the coverage alongside sums.
    cash = [site_cash(p) for p in plants if p.get('payer_account') is not None]
    daily['site_cash_observed'] = sum(all(r.get(k) is not None for k in SITE_CASH) for r in cash) or None
    for key in SITE_CASH:
        values = [r.get(key) for r in cash]
        daily[key] = sum(values) if values and None not in values else None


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
        if day and tape is not None and good in tape and price is None:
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


def custody_close(snapshot, daily, goods):
    day = snapshot['day']

    def sku(good):
        return goods.setdefault((day, good), dict(day=day, good=good))

    # A present book is a sparse census. Only lot counts have a common unit.
    # Public arrivals are a flow, all other global states are closing stocks.
    freight = snapshot.get('freight') or {}
    for book, states in FREIGHT.items():
        movements = freight.get(book)
        source, unit = book.split('_')
        for state in states:
            key = f'{source}_{state}'
            if movements is None or (state == 'delivered_today' and not day):
                daily[f'{key}_lots'] = None
                continue
            lots = 0
            for good, flows in movements.items():
                if state in flows:
                    movement = flows[state]
                    lots += movement['lots']
                    row = sku(good)
                    row[f'{key}_lots'] = movement['lots']
                    row[f'{key}_{unit}'] = movement['quantity']
            daily[f'{key}_lots'] = lots

    # Exportable stock is after market reserves and before route or buyer checks.
    shelves = [s['machinery'].get('exportable_milli') for s in (snapshot.get('material_shelves') or {}).values()
               if 'machinery' in s]
    exportable = sum(shelves) if shelves and None not in shelves else None
    daily['machinery_exportable_milli'] = exportable
    if shelves:
        sku('machinery')['exportable_milli'] = exportable

    # Equipment is also part of the private lot book. Do not add the books.
    equipment = defaultdict(list)
    for lot in snapshot['equipment']:
        equipment[lot['good']].append(lot)
    for good, lots in equipment.items():
        installed = [lot for lot in lots if lot['equipment'].get('installed_minute') is not None]
        row = sku(good)
        row.update(equipment_lots_in_book=len(lots), installed_equipment_lots_in_book=len(installed))
        if all(lot.get('quantity_milli') is not None for lot in lots):
            row['equipment_milli_in_book'] = sum(lot['quantity_milli'] for lot in lots)
        if day:
            fitted = [lot for lot in installed if today(day, lot['equipment']['installed_minute'])]
            row['equipment_lots_installed'] = len(fitted)
            if 'equipment_milli_in_book' in row:
                row['equipment_installed_milli'] = sum(lot['quantity_milli'] for lot in fitted)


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


def today(day, minute):
    return minute is not None and (day - 1) * 1440 < minute <= day * 1440


def commission_close(plants, daily, history):
    # Commission rights depend on the site and date as well as knowledge.
    # The first observed list for each operator/site is a baseline, even
    # after opening. Never turn a missing operator into an empty list.
    observed = verified = authorized = retained = 0
    baseline = gained = first_seen = lost = 0
    for p in plants:
        tech = p['technology']
        if 'verified_retrofit_operator' not in tech or 'authorized_commission_method_ids' not in tech:
            continue
        observed += 1
        operator = tech['verified_retrofit_operator']
        ids = tech['authorized_commission_method_ids']
        if operator is None or ids is None:
            continue
        verified += 1
        key = operator, p['firm']
        current = set(ids)
        authorized += len(current)
        previous, seen = history.get(key, (None, set()))
        if previous is None:
            baseline += len(current)
        else:
            retained += len(current & previous)
            gained += len(current - previous)
            lost += len(previous - current)
        # First sightings include baseline rights and exclude restorations.
        first_seen += len(current - seen)
        seen.update(current)
        history[key] = current, seen
    daily.update(verified_retrofit_sites=verified if observed else None,
                 authorized_commission_methods=authorized if verified else None,
                 commission_retained=retained if verified else None,
                 commission_baseline=baseline if verified else None,
                 commission_gained=gained if verified else None,
                 commission_first_seen=first_seen if verified else None,
                 commission_first_gain=first_seen - baseline if verified else None,
                 commission_lost=lost if verified else None)


def review_close(events, daily):
    # A residual pass can change the decision. Count each firm once per
    # event, and once across all evaluation outcomes for the day.
    reasons = defaultdict(dict)
    for (stage, reason), firms in events.items():
        reasons[stage][reason] = len(firms)
    daily['retrofit_review_reasons'] = jd(reasons) if events else None
    for field, (stage, reason) in REVIEW_EVENTS.items():
        selected = (firms for (s, r), firms in events.items()
                    if s == stage and (reason is None or reason == r))
        daily[field] = len(set().union(*selected)) if events else None


def research_close(book, day, daily, projects):
    if book is None:
        return
    active, started, completed, payments = set(), set(), set(), {}
    unverified = 0
    for owner, entry in book.items():
        grants = entry.get('appropriations') or {}
        finished = entry['completed']
        current = {entry[s]['technology']: (s, entry[s]) for s in ('active', 'retired') if entry.get(s)}
        for topic in sorted(grants.keys() | finished.keys() | current.keys()):
            status, progress = current.get(topic, ('completed', {}))
            grant = grants.get(topic, {})
            ticket = grant.get('payment')
            posted = grant.get('posted') or {}
            start = grant.get('start_day', progress.get('start_day'))
            # Agreement::leg appends :0 / :1 to the same joint payment batch.
            joint = bool(grant.get('joint'))
            project = ticket.rsplit(':', 1)[0] if joint else ticket
            identity = project or (owner, topic)
            if status == 'active':
                active.add(identity)
            if start == day:
                started.add(identity)
                if not posted:
                    unverified += 1
            if finished.get(topic) == day:
                completed.add(identity)
            if ticket and today(day, posted.get('minute')):
                payments[ticket] = posted['amount_centimes']
            key = owner, topic, ticket
            row = projects.setdefault(key, dict(owner=owner, topic=topic, project=project,
                payment=ticket, joint=joint if grant else None, payer=grant.get('payer'),
                market=grant.get('market'), first_seen_day=day, start_day=start))
            row.update(last_seen_day=day, last_status=status, completed_day=finished.get(topic))
            if posted:
                row.update(payment_minute=posted['minute'], paid_centimes=posted['amount_centimes'])
            if 'elapsed_days' in progress:
                row.update(last_progress_day=day, elapsed_days=progress['elapsed_days'],
                           required_days=progress['required_days'])
    daily['research_active'] = len(active)
    if day:
        daily.update(research_started=len(started), research_completed=len(completed),
                     research_start_legs_without_posting=unverified,
                     research_payments=None if unverified else len(payments),
                     research_paid_centimes=None if unverified else sum(payments.values()))


def capital_close(x, daily, previous, used):
    day, plants = x['day'], x['plants']
    firms = {p['firm'] for p in plants}
    installed, upgraded = set(), set()
    for p in plants:
        tech = p['technology']
        for job in tech['retrofits'] or []:
            if job['remaining_days'] == 0:
                key = p['firm'], job['started_minute']
                installed.add(key)
                if p['actual_daily_batches'] and tech.get('producing_method') == job['target_id']:
                    upgraded.add(key)
    lots = x['equipment']
    installed_lots = [lot for lot in lots if lot['equipment'].get('installed_minute') is not None]
    daily['installed_equipment_lots_in_book'] = len(installed_lots)
    if day:
        fitted = [lot for lot in installed_lots if today(day, lot['equipment']['installed_minute'])]
        daily.update(equipment_lots_installed=len(fitted),
                     equipment_orders_installed=len({lot['equipment']['hold'] for lot in fitted}),
                     retrofits_started=sum(today(day, j['started_minute']) for p in plants
                                           for j in p['technology']['retrofits'] or []))
        if previous is not None:
            daily.update(new_sites=len(firms - previous['firms']),
                         retrofits_installed=len(installed - previous['installed']),
                         new_equipment_lots=len({l['id'] for l in lots} - previous['lots']),
                         new_acquisition_receipts=len(set(x['acquisitions']['receipts']) - previous['receipts']))
        if all('producing_method' in p['technology'] for p in plants):
            daily.update(producing_method_sites=sum(bool(p['technology']['producing_method']) for p in plants),
                         producing_retrofit_sites=len({firm for firm, _ in upgraded}),
                         first_observed_retrofit_shifts=len(upgraded - used))
            used.update(upgraded)
        if all('workshop_founded_minute' in p for p in plants):
            daily['workshops_founded'] = sum(today(day, p['workshop_founded_minute']) for p in plants)
    if x.get('pending_kits') is not None:
        kits = [k for k in x['pending_kits'].values() if k is not None]
        daily.update(pending_kits=len(kits), ready_kits=sum(k['ready'] for k in kits),
                     unresolved_kit_owners=len(x['pending_kits']) - len(kits))
    if x.get('construction') is not None:
        records = x['construction'].values()
        phases = Counter(r['transitions'][-1]['phase'] for r in records)
        daily.update(construction_building=phases['building'], construction_suspended=phases['suspended'])
        if day:
            done = [r for r in records if any(t['phase'] == 'completed' and today(day, t['minute'])
                                              for t in r['transitions'])]
            daily.update(construction_started=sum(today(day, r['transitions'][0]['minute']) for r in records),
                         construction_completed=len(done),
                         new_factories_completed=sum(r['kind'] == 'new_factory' and r['firm'] in firms for r in done),
                         expansions_completed=sum(r['kind'] == 'expansion' for r in done))
    return dict(firms=firms, installed=installed, lots={l['id'] for l in lots},
                receipts=set(x['acquisitions']['receipts']))


def segments(root, resumes, n):
    first = 0
    for folder in [*resumes, None]:
        if folder is None:
            yield root, first, n
            return
        # The restored dN.json has no settlement, even if it contains saved stocks.
        boundary = min(int(f.stem[1:]) for f in folder.glob('d*.json') if f.stem[1:].isdigit())
        if boundary <= first:
            raise ValueError(f'expected a later restore day in {folder}')
        yield root, first, min(boundary, n)
        if boundary >= n:
            return
        first, root = boundary, folder


def read_log(root, first, last, output, labor):
    loans, timing = defaultdict(list), defaultdict(dict)
    reviews = defaultdict(lambda: defaultdict(set))
    with (root / 'run.stderr').open(encoding='utf-8-sig') as f:
        for s in f:
            if s.startswith(('CHECKPOINT ', 'LAST_HOUR ')):
                kind, day, seconds, *_ = s.split(maxsplit=3)
                if first < int(day) <= last:
                    key = 'last_hour_seconds' if kind == 'LAST_HOUR' else 'full_day_seconds'
                    timing[int(day)][key] = D(seconds)
            elif s.startswith('CYCLE_LOAN '):
                loan = json.loads(s.split(' ', 1)[1])
                d = (loan['minute'] + 1439) // 1440
                if first < d <= last and loan['fresh']:
                    loans[d].append(loan)
            elif s.startswith('CYCLE_RETROFIT_REVIEW '):
                event = json.loads(s.split(' ', 1)[1])
                d = event['day']
                if first < d <= last:
                    reviews[d][event['stage'], event['reason']].add(event['firm'])
            elif s.startswith('CYCLE_OUTPUT '):
                x = json.loads(s.split(' ', 1)[1])
                d, r = divmod(x['minute'], 1440)
                if not first < d <= last:
                    continue
                k = d, x['firm']
                g, qty = x['good'], x['quantity_milli']
                assert r == 0 and qty > 0 and g not in output[k]
                output[k][g] = qty
                hours = tuple(D(str(x[t])) for t in ('plant_hours', 'supplier_hours', 'payroll_due_centimes'))
                shift = (*hours, x['batches'], x['actual_posts'])
                existing = labor.setdefault(k, shift)
                assert existing == shift
    return loans, timing, reviews


def load(root, n, resumes, typ, plant_writer):
    state, labor, inp, days, goods = {}, {}, {}, {}, {}
    output, projects, used = defaultdict(Counter), {}, set()
    commission_history = {}
    previous, capital = None, None
    for folder, first, last in segments(root, resumes, n):
        segment = dict(directory=str(folder), opening_day=first, last_day=last)
        prov = folder / 'run-provenance.json'
        if prov.exists():
            segment['provenance'] = json.loads(prov.read_text(encoding='utf-8-sig'))
            if not first:
                inp['provenance'] = segment['provenance']
        inp.setdefault('segments', []).append(segment)
        loans, timing, reviews = read_log(folder, first, last, output, labor)
        start = first + 1 if first or not (folder / 'd0.json').exists() else 0
        for d in range(start, last + 1):
            filename = folder / f'd{d}.json'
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
            pop = x.get('population') or {}
            daily.update(population_total=pop.get('total'), births=pop.get('births'), deaths=pop.get('deaths'),
                         full_day_seconds=timing[d].get('full_day_seconds'),
                         last_hour_seconds=timing[d].get('last_hour_seconds'))
            research_close(x.get('research'), d, daily, projects)
            commission_close(x['plants'], daily, commission_history)
            review_close(reviews.pop(d, {}), daily)
            capital = capital_close(x, daily, capital, used)
            accounts_close(x, daily)
            for row in trade(x, d):
                goods[d, row['good']] = row
            custody_close(x, daily, goods)
            if not d:
                continue
            orders = loans[d]
            errors = Counter(o['error'] for o in orders if o['error'] is not None)
            daily.update(site_loan_requests=len(orders), site_loan_rejections=sum(errors.values()),
                         site_loan_reasons=jd(errors), site_loan_amount_requested=sum(o['order']['principal'] for o in orders))
            for p in x['plants']:
                k = d, p['firm']
                assert k not in state
                batches = p['actual_daily_batches']
                reason = (p.get('stop') or {}).get('reason')
                if batches is not None:
                    assert (batches > 0) == (not reason)
                posts = p['last_staffed'] if batches else None
                if batches:
                    assert labor[k][3:] == (batches, posts)
                state[k] = dict(batches=batches, posts=posts, lifetime=p['lifetime_batches'],
                                recipe=p['recipe'], center=p['center'], reason=reason or ('produced' if batches else None))
                tech = p['technology']
                plant_writer.writerow(dict(run=typ, day=d, firm=p['firm'], site=p['site'], owner_org=p['owner_org'],
                    operator=jd(p['operator']) if p['operator'] else None, **state[k],
                    current_method=p['current_method'], operating_method=tech['operating_method'],
                    producing_method=tech.get('producing_method'), removed=p.get('removed'), lines=p.get('lines'),
                    verified_retrofit_operator=tech.get('verified_retrofit_operator'),
                    authorized_commission_method_ids=jd(tech['authorized_commission_method_ids'])
                        if tech.get('authorized_commission_method_ids') is not None else None,
                    producing_requires=jd(tech['producing_requires']) if tech.get('producing_requires') is not None else None,
                    workshop_founded_minute=p.get('workshop_founded_minute'),
                    paid_commercial_shift=p['paid_commercial_shift'],
                    outputs_milli=jd(output[k]) if k in output else None,
                    **plant_accounts(p, x.get('operating_result_centimes_by_account') or {})))
            del x
    assert {k for k in state if state[k]['batches']} == set(output)
    return state, output, labor, inp, days, goods, projects


def rows(typ, st, out, lab, days, goods):
    firmrows, summ, grows = [], [], []
    active_by_day, stops_by_day = defaultdict(list), defaultdict(list)
    for (day, firm), site in st.items():
        if site['batches']:
            active_by_day[day].append(firm)
        elif site['batches'] == 0:
            stops_by_day[day].append(site['reason'])
    for i in sorted({i for _, i in st}):
        pattern = ''.join('+' if st.get((d, i), {}).get('batches') else '-'
                          if st.get((d, i), {}).get('batches') == 0 else '.' for d in days if d)
        x = next(st[d, i] for d in days if (d, i) in st)
        firmrows.append(dict(run=typ, firm=i, recipe=x['recipe'], center=x['center'], trajectory=pattern,
                             days_active=pattern.count('+'), returned_after_idle='-+' in pattern,
                             d1_later_idle=pattern.startswith('+') and len(pattern) > 1 and set(pattern[1:]) == {'-'}))
    for d, daily in days.items():
        if d:
            active, stops = active_by_day[d], stops_by_day[d]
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


def stages(typ, days, goods):
    flows = (
        'births deaths last_hour_seconds full_day_seconds research_started research_payments '
        'research_paid_centimes research_start_legs_without_posting research_completed '
        'method_changes first_observed_retrofit_shifts '
        'new_sites workshops_founded construction_started construction_completed new_factories_completed '
        'expansions_completed new_equipment_lots equipment_lots_installed equipment_orders_installed '
        'retrofits_started retrofits_installed new_acquisition_receipts batches factory_paid work_paid'
    ).split() + ['operating_result_centimes', *SITE_CASH, *COMMISSION_FLOWS, *REVIEW_EVENTS]
    stocks = (
        'population_total sites active stopped unobserved research_active construction_building '
        'construction_suspended pending_kits ready_kits equipment_lots_in_book installed_equipment_lots_in_book '
        'installed_contracts installed_methods operable_methods producing_method_sites producing_retrofit_sites '
        'verified_retrofit_sites authorized_commission_methods commission_retained '
        'operating_accounts operating_loss_accounts operating_gain_accounts site_cash_observed '
        'supplier_credit_due_centimes prepaid_materials_milli_by_sku machinery_exportable_milli'
    ).split()
    for book, states in FREIGHT.items():
        for state in states:
            keys = flows if state == 'delivered_today' else stocks
            keys.append(f'{book.split("_")[0]}_{state}_lots')
    through = max(days, default=0)
    first = 1
    for end in sorted({120, 180, 365, through}):
        if not 0 < end <= through:
            continue
        row = dict(run=typ, first_day=first, last_day=end)
        for key in flows:
            values = [days[d].get(key) for d in range(first, end + 1)]
            row[key] = sum(values) if None not in values else None
        row.update({f'{key}_at_close': days[end].get(key) for key in stocks})
        quantities = Counter()
        for (d, sku), item in goods.items():
            if first <= d <= end and 'actual_milli' in item:
                quantities[sku] += item['actual_milli']
        row['outputs_milli_by_sku'] = jd(quantities)
        yield row
        first = end + 1


def main():
    p = argparse.ArgumentParser()
    p.add_argument('baseline', type=Path)
    p.add_argument('out', type=Path)
    p.add_argument('--candidate', type=Path)
    p.add_argument('--resume', action='append', type=Path, default=[], help='next baseline directory, repeat in order')
    p.add_argument('--candidate-resume', action='append', type=Path, default=[], help='next candidate directory')
    p.add_argument('--days', type=int, default=7)
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    runs = [('baseline', a.baseline, a.resume)]
    if a.candidate:
        runs.append(('candidate', a.candidate, a.candidate_resume))
    elif a.candidate_resume:
        p.error('--candidate-resume requires --candidate')
    allrows = [[], [], []]
    sources, states = {}, {}
    stage_rows, research_rows = [], []
    with (a.out / 'plants_daily.csv').open('w', newline='', encoding='utf-8') as f:
        writer = csv.DictWriter(f, [
            'run', 'day', 'firm', 'site', 'owner_org', 'operator', 'recipe', 'center', 'removed', 'lines',
            'workshop_founded_minute', 'current_method', 'operating_method', 'producing_method',
            'paid_commercial_shift', 'reason', 'posts', 'batches', 'lifetime', 'outputs_milli',
            'operator_org', 'payer_firm', 'firm_account_id', 'payer_account_id',
            'firm_cash_centimes', 'firm_available_centimes', 'payer_cash_centimes',
            'payer_available_centimes', 'payer_operating_result_centimes', *SITE_CASH,
            'supplier_credit_account', 'supplier_credit_due_centimes', 'prepaid_materials_milli',
            'verified_retrofit_operator', 'authorized_commission_method_ids', 'producing_requires'])
        writer.writeheader()
        for typ, root, resumes in runs:
            st, out, lab, inp, days, goods, projects = load(root, a.days, resumes, typ, writer)
            sources[typ] = inp
            states[typ] = st, out
            for acc, part in zip(allrows, rows(typ, st, out, lab, days, goods)):
                acc.extend(part)
            stage_rows.extend(stages(typ, days, goods))
            research_rows.extend(dict(run=typ, **row) for row in projects.values())
    dump(a.out / 'stages.csv', stage_rows)
    dump(a.out / 'research_projects.csv', research_rows, [
        'run', 'owner', 'topic', 'project', 'joint', 'payment', 'payer', 'market', 'payment_minute',
        'paid_centimes', 'start_day', 'completed_day', 'first_seen_day', 'last_seen_day', 'last_status',
        'last_progress_day', 'elapsed_days', 'required_days'])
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
