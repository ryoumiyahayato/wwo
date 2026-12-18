"""Replay frozen global map views through the normal game observer."""
import argparse
import math
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory
import time
import uuid

from capture_z7_pages import Observer, png_size, read, write


def wait_for_map(ask, *, foreground, timeout=20):
    """Wait for this pose, including the final submitted frame, or abort the route."""
    deadline = time.monotonic() + timeout
    last = None
    rates = []
    since = 0.
    while time.monotonic() < deadline:
        state = ask('status')['state']
        window = state['window']
        if foreground and (window['background'] or window['offscreen']
                           or not window['focused'] or not window['visible']):
            raise RuntimeError('Foreground map lost focus')
        p = state['presentation']
        t = state['terrain'] or {}
        if p['failed'] or (state.get('terrain_detail') or {}).get('failed_regions'):
            raise RuntimeError(f"Map load failed at {state['center']}")
        busy = [k for k in ('moving','jump','loading','transition','pending','fading','city_pending')
                if p[k]]
        busy.extend(k for k in ('loading','inflight_count','landscape_pending','pages_waiting_for_landscape',
                                'water_geometry_handoff_active','borders_pending','flag_pages_pending')
                    if t.get(k))
        if not t.get('selected_ready') or state['ready'] != state['wanted'] or state['inflight']:
            busy.append('tiles')
        if (state.get('terrain_detail') or {}).get('loading'):
            busy.append('detail')
        # QWG pages outside the budget are not queued. Their QPK parents
        # must be ready too. Keep the outside-budget count in the response.
        if state['mpp'] < 4200 and t.get('water_geometry_view_resident') != t.get('water_geometry_view_wanted'):
            busy.append('water')
        if any(t.get(f'z{z}_view_missing_pages',0) for z in range(1,t.get('draw_max_level',0)+1)):
            busy.append('ground')
        if state.get('session') and not t.get('cold_scene'):
            busy.append('cold_scene')
        now = time.monotonic()
        scene = t.get('cold_scene') or {}
        key = (state['center'],state['mpp'],state['mode'],state['viewport'],state['orientation'],
               state['pitch_degrees'],state['ready'],t.get('resident_by_level'),t.get('draw_max_level'),
               scene.get('total_instances'),scene.get('visible_instances'),scene.get('visible_city_wall_instances'))
        if busy or not last or key != last[0]:
            since = now
            rates.clear()
            last = None if busy else (key,p['frames'],now)
            continue
        _, count, at = last
        if p['frames'] == count:
            # A settled pause submits no frames. Do not wake the renderer to time it.
            if not p['dirty'] and not p['acquiring'] and now - at >= .18:
                break
        elif not foreground:
            if now - since >= .18 and not p['dirty']:
                break
        elif now - at >= .12:
            rates.append((now-at)/(p['frames']-count))
            rates = rates[-3:]
            last = key,p['frames'],now
            if len(rates)==3 and max(rates)-min(rates) <= max(.005,.25*min(rates)):
                break
    else:
        raise TimeoutError(f"Map did not settle at {state['center']} {state['mpp']} m/px: {busy}, {p}")
    # Validate the submitted coverage, including the eight edge samples.
    sample = ask('terrain-samples')
    points = sample['extra']['samples']
    if len(points)!=9:
        raise RuntimeError('Incomplete terrain samples')
    for point in points:
        page = point.get('terrain')
        if not page:  # Sky outside the globe.
            continue
        if page.get('missing_exact_page') or abs(sum(w for _,w in page['contributors'])-1.)>.001:
            raise RuntimeError(f'Incomplete ground coverage: {point}')
    return state


def run(args, scratch):
    snapshots = []
    timings = {}
    args.profile = 'WWO-GlobalMap-' + uuid.uuid4().hex[:12]
    args.terrain_candidate = None

    with Observer(args, scratch, play=True, foreground=args.foreground, log_path=args.output / 'game.log') as host:
        def status():
            return host.ask('status')['state']

        def capture(label, *, settled=None):
            if not settled:
                settled = settle()
            frame = host.ask('capture', label=label, value='terrain-samples')
            png = scratch / f'{label}.png'
            state = frame['state']
            if png_size(png) != tuple(state['viewport']):
                raise OSError(f'No completed frame for {label}')
            png.replace(args.output / png.name)
            snapshots.append(dict(label=label, settled=settled, frame=frame))
            write(args.output / 'frames.json', snapshots)
            terrain = state['terrain']
            print(label, round(state['mpp'],2), state['center'],
                  (terrain['target_level'], terrain['view_max_level'], terrain['draw_max_level']),
                  terrain.get('water_geometry_view_missing_outside_budget'), flush=True)
            return frame

        def settle():
            wait_for_map(host.ask, foreground=args.foreground)
            return True

        def focus(point):
            lon,lat,mpp = point
            camera = dict(lon=lon,lat=lat,mpp=mpp,value='north')
            focused = host.ask('focus',**camera)['state']
            if abs(focused['pitch_degrees']) > 1e-6:
                host.ask('key',value='v')
                host.ask('focus',**camera)
            return wait_for_map(host.ask, foreground=args.foreground)

        def stable(label, point):
            focus(point)
            return capture(label, settled=True)

        def wheel(count):
            x,y = (value/2 for value in extent)
            for _ in range(abs(count)):
                host.ask('wheel',x=x,y=y,steps=-1 if count>0 else 1)

        drag_frames = 0

        def pan(reverse=False, frames=18, offsets=(-430,430)):
            nonlocal drag_frames
            drag_frames += frames
            x,y = (value/2 for value in extent)
            positions = (x+offsets[0],x+offsets[1])
            start,end = reversed(positions) if reverse else positions
            host.ask('drag',x=start,y=y,to_x=end,to_y=y,frames=frames)

        def timed(label, route):
            nonlocal drag_frames
            drag_frames = 0
            if not args.foreground:
                route()
                settle()
                return
            settle()
            # Establish a preceding presentation before the first drag.
            # Idle measurement must never schedule continuous redraws.
            moving = label != 'nile-idle'
            host.ask('timing', value='profile' if moving else 'passive')
            try:
                if moving:
                    deadline = time.monotonic()+10
                    while status()['presentation']['timed_frames'] < 2:
                        if time.monotonic() >= deadline:
                            raise TimeoutError('No preceding frame for movement')
                route()
                settle()
            finally:
                frame = host.ask('timing')
            timing = frame['extra']
            drag = [f['interval_ms'] for f in timing['frames'] if f['drag_frame']]
            if len(drag) != drag_frames or None in drag:
                raise RuntimeError(f'{label}: expected {drag_frames} drag frames, got {len(drag)}')
            numbers = sorted(drag if drag_frames else timing['interval_ms'])
            if not args.profile_frames:
                timing.pop('frames')
            timings[label] = dict(
                frame_count=len(numbers),
                p50_ms=median(numbers) if numbers else None,
                p95_ms=numbers[min(len(numbers)-1,int(.95*len(numbers)))] if numbers else None,
                max_ms=max(numbers,default=None),
                intervals=timing,
            )
            write(args.output/'timings.json',timings)
            print(label,{key:value for key,value in timings[label].items() if key!='intervals'},flush=True)

        opened = time.monotonic()
        host.ask('status',timeout=65,refresh=True)
        if args.foreground:
            host.ask('window', value='foreground')
        capture('cold-lobby')
        host.ask('key',value='Enter')
        opening_deadline = time.monotonic()+10
        while not status()['lobby']['selection_ready']:
            if time.monotonic() >= opening_deadline:
                raise RuntimeError('The opening country list did not load')
        w, h = status()['viewport']
        # Exercise the same directory, birthplace picker and prologue as the player.
        host.ask('click', x=w/2, y=h/2)
        deadline = time.monotonic() + 8
        while (state := status())['lobby']['globe_center'] > .391:
            if time.monotonic() >= deadline:
                raise RuntimeError('Country directory did not open')
        focus((2.3522,48.8566,1500))
        host.ask('click', x=w*state['lobby']['globe_center'], y=h/2)
        deadline = time.monotonic() + 10
        while (state := status())['lobby']['opening_stage'] != 'Profile':
            if time.monotonic() >= deadline:
                raise RuntimeError('Could not select the opening country')
        settle()
        focus((2.3522,48.8566,1100))
        host.ask('click', x=w*state['lobby']['globe_center'], y=h/2)
        state = status()
        if not state['lobby']['birthplace'] and state['lobby']['birthplace_drawer']:
            # The observer runs at the frozen 1280 x 720 viewport.
            host.ask('click', x=w*930/1280, y=h*352/720)
        if not status()['lobby']['birthplace']:
            raise RuntimeError('Could not select a registered birthplace')
        host.ask('key',value='Enter')
        deadline = time.monotonic()+45
        next_chapter_input = time.monotonic()
        while not (state:=status())['session']:
            lobby = state['lobby']
            if lobby['page'] == 'Prologue' and not lobby['busy'] and time.monotonic() >= next_chapter_input:
                host.ask('key',value='Enter')
                next_chapter_input = time.monotonic()+1
            if time.monotonic() >= deadline:
                raise RuntimeError('Could not enter the normal game world')
        host.ask('key',value='g')
        extent = state['viewport']
        cold = capture('cold-geography')
        first_geography_seconds = time.monotonic()-opened
        cold_settled = capture('cold-geography-settled', settled=settle())
        write(args.output/'cold-start.json',dict(
            first_engine_frame_ms=cold['state']['first_frame_ms'],
            until_first_geography_capture_seconds=first_geography_seconds,
            engine_gpu=cold_settled['state']['gpu'], viewport=extent,
            capture_process='fresh game process and independent profile, OS cache untouched',
        ))

        if args.section == 'troyes':
            x, y = (value/2 for value in extent)
            radius = min(78, max(52, .056 * extent[0]))
            host.ask('click', x=x, y=extent[1]-10)
            host.ask('click', x=x, y=extent[1]-radius-202+114)
            stable('troyes-military-grid', args.routes['troyes'])
            host.ask('click', x=x, y=y)
            selected = status()['military_grid']['selected']
            if selected != args.routes['troyes_cell']:
                raise RuntimeError(f'Unexpected Troyes military grid selection: {selected}')

            cross_cell = args.routes.get('troyes_cross_cell')
            if cross_cell:
                focus(cross_cell)
                host.ask('click', x=x, y=y)
                other = status()['military_grid']['selected']
                if not other or other == selected:
                    raise RuntimeError(f'Cross-cell route did not select another military grid: {other}')
                selected = other
            write(args.output/'troyes.json', dict(selected=selected, grid=status()['military_grid']))
            return

        if args.section == 'material':
            x,y = (value/2 for value in extent)
            for label,lon,lat,zoom_scale,near in args.routes['material']:
                def zoom_to(mpp):
                    current = status()['mpp']
                    host.ask('wheel',x=x,y=y,steps=math.log(current/mpp,1.22))

                levels = [('z5',5.), ('z5-z6',5.565), ('z6',6.),
                          ('z6-z7',6.565), ('z7',7.12)]
                stages = [(name,zoom_scale/2**lod) for name,lod in levels]
                if args.material_transitions_only:
                    stable(f'{label}-z7',(lon,lat,stages[-1][1]))
                    for name,mpp in reversed(stages[:-1]):
                        zoom_to(mpp)
                        capture(f'{label}-{name}',settled=settle())
                    continue

                stable(f'{label}-z5',(lon,lat,stages[0][1]))
                close = args.routes.get('material_near_mpp')
                near_stages = [(f'{mpp:g}mpp',mpp) for mpp in sorted(close,reverse=True)] if close else [('near',near)]
                for name,mpp in stages[1:]+near_stages:
                    zoom_to(mpp)
                    capture(f'{label}-in-{name}',settled=settle())
                if close:
                    # Scroll through the user camera so per-location precision limits still apply.
                    host.ask('wheel',x=x,y=y,steps=30)
                    capture(f'{label}-max-zoom')

                def roundtrip():
                    pan(frames=20,offsets=(-180,180))
                    settle()
                    pan(True,frames=20,offsets=(-180,180))
                    settle()

                timed(f'{label}-near-pan',roundtrip)
                capture(f'{label}-pan-return',settled=settle())

                def retreat():
                    for _,mpp in reversed(stages):
                        zoom_to(mpp)
                        settle()

                timed(f'{label}-zoom-return',retreat)
                capture(f'{label}-zoom-return',settled=settle())

                # With the finer level already selected, the outward wheel route
                # visits both partially blended states inside the LOD hysteresis.
                stable(f'{label}-z7',(lon,lat,stages[-1][1]))
                for name,mpp in reversed(stages[:-1]):
                    if name == 'z5':
                        break
                    zoom_to(mpp)
                    capture(f'{label}-{name}',settled=settle())

                if label in ('troyes','nearshore') and not close:
                    focus((lon,lat,stages[0][1]))
                    settle()
                    # Record actual game frames on a second, densely stepped route.
                    for index in range(49):
                        progress = 1.-abs(index/24.-1.)
                        zoom_to(stages[0][1]*(near/stages[0][1])**progress)
                        capture(f'{label}-motion-{index:02}')
            return

        if args.section in ('all', 'edges'):
            edge = (179.88,-16.77,135)
            stable('dateline-before',edge)
            pan(True)
            capture('dateline-across')
            pan()
            capture('dateline-return')
            for label,lon,lat,mpp in (('normal-max-overview',89.2,21.85,29039.88),
                                     ('z0-observer-overview',89.2,21.85,88000)):
                stable(label,(lon,lat,mpp))
            if args.section == 'edges':
                return

        if args.section in ('all','views'):
            for item in args.routes['random_draws']:
                label = item['continent'].lower().replace(' ','-')
                for suffix,mpp in [('region',item['regional_mpp']),('near',item['near_mpp'])]:
                    stable(label+'-'+suffix,(item['lon'],item['lat'],mpp))
            for label,lon,lat,mpp in args.routes['fixed']:
                stable(label,(lon,lat,mpp))
            for label,lon,lat,mpp in args.routes['fixed']:
                if label in ('dateline-west','south-pole','z6-capacity','seine'):
                    if label == 'south-pole':
                        # Start on the landward side to cross the polar grid without a pole clamp.
                        lat = -89.4
                    focus((lon,lat,mpp))
                    settle()
                    pan()
                    capture(label+'-pan-end')
                    pan(True)
                    capture(label+'-pan-return')
            if args.section == 'views':
                return

        if args.section in ('all','nile'):
            nile = args.routes['nile']
            stable('nile-start',nile)
            drag_offsets = (0,-110) if args.nile_drag_frames == 24 else (-430,430)

            def nile_motion():
                wheel(22)
                settle()
                pan(frames=args.nile_drag_frames,offsets=drag_offsets)
                settle()
                pan(True,frames=args.nile_drag_frames,offsets=drag_offsets)
                settle()
                wheel(-22)
                settle()

            timed('nile-idle',lambda: time.sleep(1.1))
            for repeat in range(1,4):
                focus(nile)
                settle()
                timed(f'nile-roundtrip-{repeat}',nile_motion)
                capture(f'nile-roundtrip-{repeat}-return', settled=settle())
            stable('nile-400',(nile[0],nile[1],400))
            stable('nile-930',(nile[0],nile[1],930))
            stable('nile-1780',(nile[0],nile[1],1780))
            if args.section == 'nile':
                return

        lon,lat,start_mpp = args.routes['zoom']
        stable('zoom-out-z7',(lon,lat,start_mpp))
        previous_level = 7
        steps = 0
        previous_mpp = start_mpp
        for step in range(40):
            wheel(1)
            state = wait_for_map(host.ask, foreground=args.foreground)
            if abs(state['mpp']-previous_mpp)<1e-6:
                break
            previous_mpp = state['mpp']
            steps += 1
            level = state['terrain']['target_level']
            if level != previous_level:
                capture(f'zoom-out-z{level}')
                previous_level = level
            if level == 0:
                break
        capture('zoom-out-stable', settled=settle())
        # Correct for the final outward tick if it hit the normal maximum partway.
        target_steps = math.log(previous_mpp/start_mpp,1.22)
        x,y = (value/2 for value in extent)
        if target_steps%1>1e-6 and target_steps%1<1-1e-6:
            host.ask('wheel',x=x,y=y,steps=target_steps%1)
            steps = int(target_steps)
        for step in range(steps):
            wheel(-1)
            state = wait_for_map(host.ask, foreground=args.foreground)
            level = state['terrain']['target_level']
            if level != previous_level:
                capture(f'zoom-in-z{level}')
                previous_level = level
        capture('zoom-return', settled=settle())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--foreground', action='store_true', help='Observe the visible normal game window')
    for key in ('exe','data','frozen','output'):
        parser.add_argument(key, type=lambda value: Path(value).resolve())
    parser.add_argument('--section', choices=('all','views','nile','zoom','edges','troyes','material'), default='all')
    parser.add_argument('--nile-drag-frames', type=int, choices=(18,24), default=24)
    parser.add_argument('--profile-frames', action='store_true')
    parser.add_argument('--material-transitions-only', action='store_true')
    args = parser.parse_args()
    args.routes = read(args.frozen)
    args.output.mkdir(parents=True)
    with TemporaryDirectory(dir=args.output,prefix='capture-') as directory:
        run(args,Path(directory))


if __name__ == '__main__':
    main()
