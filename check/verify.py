"""The independent check of one nest.

python verify.py original.dxf saved.dxf trace.json order.json [--message TEXT or @file]

original.dxf  the drawing before; saved.dxf the drawing THEIR program saved after Place; trace.json what the plugin wrote beside it;
order.json    as drawings.py writes it ("expect" may be missing: then our own geometry alone says what is right). With "roles": "guess" the plugin's
              own first guess of the layers was used untouched: then a refusal with a reason is as good as the right nest, and where an outline of
              one layer goes round closed outlines of another, only a stop that names that layer will do.
A refusal: give "-" for a trace that was not written, and the plugin's words with --message. "-" for saved.dxf if nothing was saved.
Prints PASS or the faults, one a line. Exit code 0 PASS, 1 faults, 2 the check could not be made.
"""
import argparse
import json
import math
import re
import sys
from collections import Counter, defaultdict

import ezdxf
import numpy as np
from shapely.geometry import box
from shapely.strtree import STRtree

import geom
from geom import ANGLE, ROOM, TWIN


# ---- the one place that knows the plugin's key names ----

def first(d, *names, default=None):
    return next((d[n] for n in names if isinstance(d, dict) and d.get(n) is not None), default)


def handle(h):
    return ('%X' % h) if isinstance(h, int) else str(h).upper().removeprefix('0X').lstrip('0') if h else None


def read_trace(path):
    """{copies: [{part, number, sheet, turn, shift, members}], written: [(original, new, index of the copy or None)], missing: {part: n}, left_out: handles or None, refused: words or None}"""
    raw = {} if path == '-' else json.load(open(path, encoding='utf-8-sig'))
    copies, written, by_name = [], [], {}
    pairs = lambda items, k: [(handle(first(w, 'original', 'orig', 'from', 'source', 'of')), handle(first(w, 'new', 'to', 'written', 'copy_handle', 'handle')),
                               k if k is not None else first(w, 'copy', 'copy_index', 'placement')) if isinstance(w, dict) else (handle(w[0]), handle(w[1]), k) for w in items]
    for k, c in enumerate(first(raw, 'copies', 'placed', 'placements', default=[])):
        move = first(c, 'shift', 'move', 'offset', 'translation', default=(0, 0))
        move = (move['x'], move['y']) if isinstance(move, dict) else move
        copies.append({'part': first(c, 'part', 'part_index'), 'number': first(c, 'number', 'copy', 'n'), 'sheet': first(c, 'sheet', 'sheet_index'),
                       'turn': float(first(c, 'turn_deg', 'turn', 'rotation_deg', 'angle_deg', default=0)), 'shift': (float(move[0]), float(move[1])),
                       'members': [handle(h) for h in first(c, 'members', 'handles', 'originals', default=[])]})
        by_name[copies[-1]['part'], copies[-1]['number']] = k
        written += pairs(first(c, 'written', 'objects', default=[]), k)
    written += [(o, n, k if isinstance(k, int) and 0 <= k < len(copies) else None) for o, n, k in pairs(first(raw, 'written', 'objects', default=[]), None)]
    gone = first(raw, 'missing', 'not_placed', 'unplaced', default={})
    if isinstance(gone, list):
        gone = [m if isinstance(m, dict) else {'part': m} for m in gone]
        total = Counter()
        for m in gone:
            total[first(m, 'part', 'part_index')] += int(first(m, 'count', 'copies', 'missing', 'quantity', default=1))
        members = {first(m, 'part', 'part_index'): [handle(h) for h in first(m, 'members', 'handles', default=[])] for m in gone}
    else:
        total, members = Counter({(int(k) if k.isdigit() else k): int(v) for k, v in gone.items()}), {}
    left = first(raw, 'left_out', 'left', 'leftover', 'skipped')
    if left is not None:
        left = {handle(h) for l in left for h in (first(l, 'handles', default=[first(l, 'handle', 'original')]) if isinstance(l, dict) else [l])}
    refused = first(raw, 'refused', 'refusal', 'asked', 'stopped', 'error')
    return {'copies': copies, 'written': written, 'missing': total, 'missing_members': members, 'left_out': left, 'refused': json.dumps(refused) if refused else None}


def named_in(words, handles, layers):
    """The handles, and the layers as "layer:NAME", that these words name. A layer counts when written exactly so (CUT, not Cut); one without a letter, like 0, only after the word layer."""
    out = {w.upper() for w in re.findall(r'\b[0-9A-Fa-f]+\b', words)} & set(handles)
    for l in layers:
        plain = r'(?<![\w.])' + re.escape(l) + r'(?!\w|\.\w)'
        if re.search(plain if re.search('[^\\W\\d_]', l) else r'(?i:layers?)\b[^.;:]*?' + plain, words):
            out.add('layer:' + l)
    return out


# ---- one object against another ----

def close(a, b, tol=1e-6):
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        return math.isclose(a, b, rel_tol=tol, abs_tol=tol)
    return a == b


def widths(e):
    if e.dxftype() not in ('LWPOLYLINE', 'POLYLINE') or e.dxftype() == 'POLYLINE' and not e.is_2d_polyline:
        return []
    return [(v[2], v[3]) for v in geom.poly_vertices(e)[0]] if any(v[2] or v[3] for v in geom.poly_vertices(e)[0]) else []


def differs(a, b, near, turn=0.0, shift=(0.0, 0.0)):
    """Why b, taken back by turn and shift, is not a; '' when it is. near is in drawing units."""
    kind = lambda t: t.type.replace('LWPOLY', 'POLY')
    if kind(a) != kind(b):
        return f'a {a.type} became a {b.type}'
    if a.curve is not None and b.curve:
        if a.up != b.up:
            return 'its normal has changed'
        d = geom.apart(a.curve, b.curve, (turn, shift))
        if d > near:
            return f'off its original by {d:.6g}'
        w, v = widths(a.e), widths(b.e)
        if len(w) != len(v) or not all(close(x, y) for p, q in zip(w, v) for x, y in zip(p, q)):
            return 'its line widths have changed'
        if a.type == 'SPLINE' and len(b.e.fit_points):  # a program may draw from these
            f, g = (np.array([tuple(p) for p in t.e.fit_points], float).reshape(-1, 3) for t in (a, b))
            if len(f) != len(g) or np.linalg.norm(f - geom.taken_back(g, turn, shift), axis=1).max() > near:
                return 'its fit points were not turned with it'
        return ''
    if a.type in geom.TEXTS:
        (p, counts), (q, _) = geom.text_points(a.e), geom.text_points(b.e)
        x, y = geom.text_words(a.e), geom.text_words(b.e)
        bad = [f'{k} {x[k]!r} became {y[k]!r}' for k in x if not close(x[k], y[k])]
        if bad:
            return ', '.join(bad)
        d = np.linalg.norm(np.array(p) - geom.taken_back(q, turn, shift), axis=1).max()
        if d > near:
            return f'its anchor is off by {d:.6g}'
        r = (geom.text_turn(b.e) - geom.text_turn(a.e) - turn + 180) % 360 - 180
        return f'its rotation is off by {r:.6g} degrees' if counts and abs(r) > ANGLE else ''
    if a.type in geom.NAMED_ONLY:
        return ''
    p, q = a.points(), b.points()
    return '' if len(p) == len(q) and (not len(p) or np.abs(p - q).max() <= 10 * near) else 'its shape has changed'


# ---- the check ----

class Report:
    def __init__(self):
        self.faults, self.notes, self.numbers = [], [], {}

    def fault(self, code, words):
        self.faults.append((code, words))


def check(original, saved, trace, order, message=''):
    r = Report()
    fault = r.fault
    order = json.load(open(order, encoding='utf-8')) if isinstance(order, str) else order
    trace = read_trace(trace) if isinstance(trace, str) else trace
    want = order.get('expect')
    before = ezdxf.readfile(original)
    after = ezdxf.readfile(saved) if saved != '-' else before
    truth = geom.judge(before, order)
    parts, same_as, stop, left, old, mm = truth.parts, truth.first, truth.stop, truth.left, truth.every, truth.mm
    near, room = TWIN / mm, ROOM / mm
    now = geom.things(after)
    canon = lambda hs: frozenset(same_as.get(h, h) for h in hs)

    # 1. Our own reading against the answer written by hand. "either" drawings name what must hold if the plugin nests.
    if want and want['outcome'] != 'refuse':
        byhand = {canon(p['members']): p for p in want['parts']}
        for p in parts:
            hit = next((m for m in byhand if canon(p.cut) <= m), None)
            if hit is None or len(p.holes) != byhand[hit]['holes'] or want['outcome'] == 'nest' and hit != canon(p.members):
                fault('CHECK', f'our own geometry and the hand-written answer disagree about the part of {sorted(p.members)}: the check is wrong, not the plugin')
            else:
                p.marks, p.name = set(hit) - p.cut, byhand.pop(hit)['name']
        if byhand:
            fault('CHECK', f'our own geometry misses the parts {[p["name"] for p in byhand.values()]}')
    for i, p in enumerate(parts):
        p.name = getattr(p, 'name', f'part of {min(p.cut)}')

    # 2. The originals.
    for h, a in old.items():
        b = now.get(h)
        if b is None:
            fault('ORIGINAL', f'{a.type} {h} has vanished')
            continue
        why = 'it changed its layer' if a.layer != b.layer else 'it changed its colour' if geom.colour(a.e, before) != geom.colour(b.e, after) else differs(a, b, near)
        if why:
            fault('ORIGINAL', f'{a.type} {h} was changed: {why}')
    for l in before.layers:
        m = after.layers.get(l.dxf.name) if l.dxf.name in after.layers else None
        if m is None or geom.layer_colour(before, l.dxf.name) != geom.layer_colour(after, l.dxf.name) or l.is_off() != m.is_off() or l.is_frozen() != m.is_frozen():
            fault('ORIGINAL', f'layer {l.dxf.name} was changed or removed')
    fresh = {h: t for h, t in now.items() if h not in old}

    # 3. Stopped, or nested?
    must_stop = want['outcome'] == 'refuse' if want else bool(stop or truth.ask)
    if not trace['copies']:
        words = f"{trace['refused'] or ''} {message}".strip()
        named = named_in(words, old, [l.dxf.name for l in before.layers])
        if fresh:
            fault('REFUSE', f'it stopped, yet wrote {len(fresh)} objects')
        if want and want['outcome'] == 'nest' or not want and not stop and not truth.ask and truth.told:
            fault('REFUSE', f'it did not nest, and should have: {words or "no reason given"}')
            return r
        if not words:
            fault('NAMED', 'it stopped without a reason')
        if want:
            for h in want['must_name']:
                if h not in named:
                    fault('NAMED', f'the refusal does not name {h}')
            if want['outcome'] == 'refuse' or not want['must_name']:
                for g in want['must_name_one_of']:
                    if not named & set(g):
                        fault('NAMED', f'the refusal names none of {g}')
            for h in want['must_not_name']:
                if h in named:
                    fault('NAMED', f'the refusal names {h}, which is in order')
        else:
            due = stop.keys() - {''} | {'layer:' + l for l in truth.ask}
            if due and not named & due:
                fault('NAMED', f'the refusal names none of {sorted(due)}')
        silent = {l for l in truth.ask if 'layer:' + l not in named}
        if silent:
            r.notes.append(f'it did not ask about the layers {sorted(silent)}, which go round outlines too')
        return r
    # 3b. Whatever the answer says: an outline that lies in another one is never a part of its own, unless the person left the outer one's layer out.
    for part, members in {c['part']: c['members'] for c in trace['copies']}.items():
        outer = geom.outer_of(truth.outlines, truth.doubles, members)
        if outer and outer.around:
            fault('HOLE', f'part {part} of the trace, {sorted(outer.handles)}, lies in the outline {sorted(outer.around.handles)} on layer {outer.around.layer} of the original')
        # 3c. A hole on a layer that was left out is a hole that nobody will cut, unless the order says that it may stay behind.
        outer = geom.outer_of(truth.whole, truth.whole_doubles, members)
        for o in truth.whole:
            if outer in o.outward() and o.layer.casefold() in truth.gone and not o.handles <= {truth.whole_doubles.get(h, h) for h in [*order.get('may_stay', []), *members]}:  # a double on another layer may go in its place
                fault('LOST', f'part {part} of the trace goes without {sorted(o.handles)}, an outline in it on the layer {o.layer} that was left out')
    if must_stop:
        fault('REFUSE', 'it nested, and should have stopped: ' + '; '.join([f'{h} {w}'.strip() for h, w in stop.items()] + [f'layer {l} goes round outlines and nobody was asked about it' for l in sorted(truth.ask)]))
        return r
    if saved == '-':
        raise ValueError('a trace with copies needs the saved drawing')

    # 4. Which part each copy is, and how many there are.
    copies, by_set = trace['copies'], {canon(p.members): p for p in parts}
    index, placed, numbers = {}, Counter(), Counter()
    for k, c in enumerate(copies):
        m = canon(c['members'])
        p = by_set.get(m)
        if p is None:
            p = max(parts, key=lambda q: len(m & canon(q.members)))
            lack, more = sorted(canon(p.members) - m), sorted(m - canon(p.members))
            fault('PART', f"copy {c['number']} of part {c['part']} is not a whole part: it lacks {lack}, it has too much {more} (against {p.name})")
        if len(set(c['members'])) != len(c['members']) or len(m) != len(c['members']):
            fault('PART', f"copy {c['number']} of part {c['part']} names an object or its double twice")
        if index.setdefault(c['part'], p) is not p:
            fault('PART', f"part {c['part']} of the trace means two different parts")
        c['is'] = p
        placed[p.name] += 1
        numbers[c['part'], c['number']] += 1
        q = c['turn'] % 360
        if order['turning'] == 'none' and min(q, 360 - q) > ANGLE or order['turning'] == '90' and min(q % 90, 90 - q % 90) > ANGLE:
            fault('TURN', f"copy {c['number']} of {p.name} is turned by {c['turn']} degrees, which the order does not allow")
    for (part, n), count in numbers.items():
        if count > 1:
            fault('COUNT', f'part {part} has {count} copies with the number {n}')
    missing = Counter()
    for k, n in trace['missing'].items():
        if not n:
            continue
        m = canon(trace['missing_members'].get(k, []))
        p = index.get(k) or by_set.get(m)
        if p is None:  # the trace gives no members: it can only be a part that was not placed at all
            gone = [q for q in parts if not placed[q.name] and not missing[q.name]]
            p = gone[0] if len(gone) == 1 else None
        if p is None:
            fault('COUNT', f'cannot tell which part the trace means by "{k}" among the missing ones')
        else:
            missing[p.name] += n
    for p in parts:
        if placed[p.name] + missing[p.name] != order['copies']:
            fault('COUNT', f"{p.name}: {order['copies']} copies asked, {placed[p.name]} placed, {missing[p.name]} reported missing")
        elif want and missing[p.name] != want['missing'].get(p.name, 0):
            fault('EXPECTED', f"{p.name}: {missing[p.name]} copies missing, {want['missing'].get(p.name, 0)} expected")
        elif missing[p.name]:
            r.notes.append(f'{p.name}: {missing[p.name]} copies are reported missing')

    # 5. Every written object lies on its original once taken back, and every member of a part has one twin in each copy.
    twins, seen, centre = defaultdict(list), Counter(), {}
    holders = defaultdict(list)
    for k, c in enumerate(copies):
        for h in canon(c['members']):
            holders[h].append(k)
    middle = lambda t: (np.vstack([p.at(geom.T[:-1]) for p in t.curve]) if t.curve is not None else np.array(geom.text_points(t.e)[0]) if t.type in geom.TEXTS else np.array([[0., 0., 0.]])).mean(0, keepdims=True)
    lines = Counter()
    for o, n, k in trace['written']:
        seen[n] += 1
        a, b = old.get(o), fresh.get(n)
        if b is None:
            fault('GHOST', f'the trace names {n}, which is not among the new objects of the saved drawing')
            continue
        if o is None:
            if b.layer.upper() != 'NEST_SHEET':
                fault('UNNAMED', f'{b.type} {n} has no original')
            continue
        if a is None or not holders[same_as.get(o, o)]:
            fault('GHOST', f'{b.type} {n} is said to come from {o}, which is in no copy')
            continue
        if k is None:
            if o not in centre:
                centre[o] = middle(a)
            m = middle(b)
            k = min(holders[same_as.get(o, o)], key=lambda k: np.linalg.norm(m - geom.turned(centre[o], copies[k]['turn'], copies[k]['shift'])))
        c = copies[k]
        if a.type == 'SPLINE' and (a.e.dxf.flags ^ b.e.dxf.flags) & 4:
            lines['rational flag'] += 1
        twins[k, same_as.get(o, o)].append(n)
        who = f"{b.type} {n} (original {o}, copy {c['number']} of {c['is'].name})"
        why = differs(a, b, near, c['turn'], c['shift'])
        if why:
            fault('TEXT' if a.type in geom.TEXTS else 'OFF', f'{who}: {why}')
        if b.layer.casefold() != f'NEST_{a.layer}'.casefold():
            fault('LAYER', f'{who} is on layer {b.layer}, not NEST_{a.layer}')
        if geom.colour(a.e, before) != geom.colour(b.e, after):
            fault('COLOUR', f'{who}: colour {geom.colour(a.e, before)} became {geom.colour(b.e, after)}')
        for key, plain in (('linetype', 'BYLAYER'), ('lineweight', -1), ('ltscale', 1.0)):
            if a.e.dxf.get(key, plain) != b.e.dxf.get(key, plain):
                lines[key] += 1
    for k, c in enumerate(copies):
        for h in canon(c['is'].members):
            if len(twins[k, h]) != 1:
                fault('TWIN', f"{old[h].type} {h} has {len(twins[k, h])} twins in copy {c['number']} of {c['is'].name}: {twins[k, h]}")
    for n, count in seen.items():
        if count > 1:
            fault('TWIN', f'the trace names {n} {count} times')
    for h, t in fresh.items():
        if h not in seen and t.layer.upper() != 'NEST_SHEET':
            fault('UNNAMED', f'{t.type} {h} on layer {t.layer} was written, and the trace does not name it')
    for l in {t.layer for t in old.values() if any(same_as.get(t.handle, t.handle) in canon(p.members) for p in parts if placed[p.name])}:
        n = 'NEST_' + l
        if n not in after.layers:
            fault('LAYER', f'layer {n} is missing')
        elif geom.layer_colour(after, n) != geom.layer_colour(before, l):
            fault('LAYER', f'layer {n} has another colour than {l}')
        elif l in before.layers and after.layers.get(n).dxf.linetype != before.layers.get(l).dxf.linetype:  # a layer without a name is in no table
            r.notes.append(f'layer {n} has the linetype {after.layers.get(n).dxf.linetype}, {l} has {before.layers.get(l).dxf.linetype}')
    r.notes += [f'{n} copied objects have another {key} than their originals' for key, n in lines.items()]

    # 6. From the saved drawing alone: sheets, then the parts on them.
    w, h = order['sheet']
    rings, open_ = geom.outlines([t for t in fresh.values() if t.layer.upper() == 'NEST_SHEET' and t.curve], mm)
    sheets = []
    for handles, ring in rings:
        (x0, y0), (x1, y1) = ring.min(0), ring.max(0)
        if abs(x1 - x0 - w) > room or abs(y1 - y0 - h) > room or abs(geom.filled(ring).area - w * h) > room * (w + h):
            fault('SHEET', f'{handles[0]} on NEST_SHEET is no rectangle of {w} x {h}')
        sheets.append(box(x0, y0, x1, y1))
    if open_ or any(t.layer.upper() == 'NEST_SHEET' and not t.curve for t in fresh.values()):
        fault('SHEET', 'something on NEST_SHEET is no closed rectangle')
    for i, a in enumerate(sheets):
        if any(a.intersection(b).area > room * (w + h) for b in sheets[:i]):
            fault('SHEET', f'sheet {i + 1} lies on another sheet')
    right = max((float(t.points()[:, 0].max()) for t in old.values() if len(t.points())), default=-math.inf)
    if sheets and min(s.bounds[0] for s in sheets) < right - room:
        fault('SHEET', f'a sheet begins at x = {min(s.bounds[0] for s in sheets):.6g}, but the drawing reaches to {right:.6g}')
    cut = {'nest_' + l for l in truth.cut}
    group = [t for t in fresh.values() if t.layer.casefold() in cut and t.curve]
    double = geom.twins(group, mm)
    for a, b in double.items():
        if a != b:
            fault('DOUBLE', f'{fresh[a].type} {a} lies on {b}: it would be cut twice')
    rings, open_ = geom.outlines([t for t in group if double[t.handle] == t.handle], mm)
    for ends, _ in open_:
        fault('OPEN', f'an outline in the result is open or branches at {ends}')
    found, bad, _ = geom.parts_of(rings)  # here a part may well lie in a hole of another
    for handles, why in bad:
        fault('OPEN', f'{handles[0]}: {why}')

    if len(found) != len(copies):
        fault('COUNT', f'the saved drawing holds {len(found)} parts, the trace {len(copies)} copies')
    todo, on = Counter(placed), defaultdict(list)
    alike = lambda a, b: len(a.holes) == len(b.holes) and abs(a.solid.area - b.solid.area) <= room * a.solid.length and abs(a.solid.length - b.solid.length) <= 4 * room + 1e-5 * a.solid.length
    for f in found:
        spot = f.outer.representative_point()
        at = f'the part at ({spot.x:.6g}, {spot.y:.6g})'
        hit = next((p for p in parts if todo[p.name] and alike(p, f)), None)
        if hit:
            todo[hit.name] -= 1
            at = f'{hit.name} at ({spot.x:.6g}, {spot.y:.6g})'
        else:
            near_one = min(parts, key=lambda p: abs(p.outer.area - f.outer.area))
            fault('HOLES' if len(near_one.holes) != len(f.holes) else 'SHAPE',
                  f'{at} has {len(f.holes)} holes and {f.solid.area:.6g} of area: no part of the drawing is left that looks so ({near_one.name}: {len(near_one.holes)} holes, {near_one.solid.area:.6g})')
        s = next((i for i, s in enumerate(sheets) if s.covers(spot)), None)
        if s is None:
            fault('SHEET', f'{at} lies on no sheet')
            continue
        on[s].append((at, f))
        a, b = f.outer.bounds, sheets[s].bounds
        edge = min(a[0] - b[0], a[1] - b[1], b[2] - a[2], b[3] - a[3])
        r.numbers['smallest margin'] = min(r.numbers.get('smallest margin', math.inf), edge)
        if edge < order['margin'] - room:
            fault('MARGIN', f"{at} is {edge:.6g} from the edge of its sheet, {order['margin']} asked")
    for name, n in todo.items():
        if n:
            fault('SHAPE', f'{n} copies of {name} cannot be found in the saved drawing')
    gap = order['gap']
    for s, fs in on.items():
        solid = [f.solid for _, f in fs]
        tight = [p.buffer(-room) for p in solid] if gap <= room else None
        tree = STRtree(solid)
        for i, p in enumerate(solid):
            for j in tree.query(p.buffer(gap + room).envelope if gap else p.envelope):
                if j <= i:
                    continue
                d = p.distance(solid[j])
                r.numbers['smallest gap'] = min(r.numbers.get('smallest gap', math.inf), d)
                if d < gap - room or tight and tight[i].intersects(tight[j]):
                    fault('GAP', f'{fs[i][0]} and {fs[j][0]} ' + (f'are {d:.6g} apart, {gap} asked' if d > 0 else f'overlap, on an area of {p.intersection(solid[j]).area:.4g}'))
    empty = [i + 1 for i in range(len(sheets)) if not on[i]]
    if empty:
        fault('SHEET', f'sheets {empty} hold no part')
    pairs = set()  # the trace's sheet numbers must mean these rectangles, one to one
    for c in copies:
        x, y = geom.turned([[*c['is'].outer.representative_point().coords[0], 0]], c['turn'], c['shift'])[0, :2]
        hit = next((i for i, s in enumerate(sheets) if s.bounds[0] <= x <= s.bounds[2] and s.bounds[1] <= y <= s.bounds[3]), None)
        pairs.add((c['sheet'], hit))
    if len({a for a, _ in pairs}) != len(pairs) or len({b for _, b in pairs}) != len(pairs):
        fault('SHEET', f'the sheet numbers of the trace do not fit the rectangles: {sorted(pairs, key=str)}')

    # 7. What stayed behind, and the rest of the expected answer.
    for words in want.get('must_say', []) if want else []:
        if words not in ' '.join(message.split()):
            fault('SAID', f'nobody is told: "{words}"')
    behind = set(want['left_out']) if want else {h for h, why in left.items() if 'layer is left out' not in why or not truth.told}
    behind |= {h for h, k in same_as.items() if h != k and k in {m for p in parts for m in canon(p.members)}}
    if behind and trace['left_out'] is None:
        r.notes.append(f'the trace does not say what was left behind; read in the panel that it names {sorted(behind)}')
    elif behind:
        for h in sorted(behind):
            group = {x for x in same_as if same_as[x] == same_as[h]} if same_as.get(h, h) != h else {h}  # of two doubles either may stay
            if not group & trace['left_out']:
                fault('NAMED', f'{old[h].type} {h} stayed behind ({left.get(h, "a double")}), and nobody is told')
    if want and want.get('sheets') and len(sheets) != want['sheets']:
        fault('EXPECTED', f"{len(sheets)} sheets used, {want['sheets']} expected")
    r.numbers |= {'parts': len(parts), 'copies': len(copies), 'objects': len(trace['written']), 'sheets': len(sheets)}
    return r


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for n in ('original', 'saved', 'trace', 'order'):
        a.add_argument(n)
    a.add_argument('--message', default='')
    a = a.parse_args()
    words = open(a.message[1:], encoding='utf-8').read() if a.message.startswith('@') else a.message
    try:
        r = check(a.original, a.saved, a.trace, a.order, words)
    except Exception as e:  # a check that broke is not a pass
        print(f'NOT CHECKED: {type(e).__name__}: {e}')
        raise SystemExit(2)
    print('FAIL' if r.faults else 'PASS', ', '.join(f'{k} {v:.6g}' for k, v in r.numbers.items()))
    for code, words in r.faults:
        print(f'  {code}: {words}')
    for n in r.notes:
        print(f'  note: {n}')
    raise SystemExit(bool(r.faults))


if __name__ == '__main__':
    main()
