"""Proves that verify.py can fail. python selftest.py   (about 50 s; works in check/run/selftest, which git ignores)

1. Our own geometry must give the hand-written answer for every drawing of drawings.py.
2. A correct result, placed here by ezdxf's own transform and a plain row-by-row layout, must pass for every drawing that can be nested,
   and a correct refusal for every other one; with the layers set by the person and with the plugin's own guess; with the hand-written answer and without.
   A nest where the plugin had to ask about a layer must fail, however right it is.
3. Each result broken on purpose must fail, and for the right reason: the code in the first column must be among the faults.
"""
import copy
import json
import math
import os
import subprocess
import sys

import ezdxf
from ezdxf.math import Matrix44
from shapely import affinity
from shapely.ops import nearest_points

import drawings
import geom
import verify

HERE = os.path.dirname(os.path.abspath(__file__))
RUN = os.path.join(HERE, 'run', 'selftest')
TURNS = {'any': (0, 37.5, 90, 211.25, 180, 303), '90': (0, 270, 90, 180), 'none': (0,)}


class Result:
    """A placed drawing and its trace, both open to be broken."""

    def __init__(self, name, guess=False):
        self.name, self.original = name, os.path.join(RUN, name + '.dxf')
        self.order = json.load(open(os.path.join(RUN, name + ('.guess.json' if guess else '.json')), encoding='utf-8'))
        self.doc = ezdxf.readfile(self.original)
        self.trace = {'copies': [], 'objects': [], 'missing': [], 'left_out': []}

    def place(self, wrong=None):
        """Places the right parts; or, with other layers in wrong, what a plugin gets that trusts these layers and counts outlines in outlines by turns as part and hole."""
        o, doc, m = self.order, self.doc, self.doc.modelspace()
        j = geom.judge(doc, o) if wrong is None else geom.judge(doc, {**o, 'layers': wrong, 'roles': None})
        parts, same, left, every, mm = j.parts, j.first, j.left, j.every, j.mm
        (w, h), gap, edge = o['sheet'], o['gap'], o['margin']
        self.at = {}
        x0 = max(t.points()[:, 0].max() for t in every.values() if len(t.points())) + 50 / mm
        y0 = 0
        sheets, spots, holes = 0, [], []
        x = y = row = math.inf
        for p in sorted(parts, key=lambda p: -p.outer.area):
            hand = {'name': min(p.cut), 'members': p.members} if wrong else next(q for q in o['expect']['parts'] if p.cut <= set(q['members']) | {k for k in same if same[k] != k})
            if hand['name'] in o['expect']['missing']:
                self.trace['missing'].append({'part': hand['name'], 'count': o['expect']['missing'][hand['name']], 'members': sorted(p.members)})
                continue
            members = sorted(h for h in hand['members'] if same.get(h, h) == h)
            for n in range(o['copies']):
                put = None
                for turn in TURNS[o['turning']][len(spots) % 6:] + TURNS[o['turning']]:
                    s = affinity.rotate(p.solid, turn, origin=(0, 0))
                    a, b, c, d = s.bounds
                    for hole in holes:  # a small part may lie in the hole of a placed one
                        t = affinity.translate(s, hole.centroid.x - (a + c) / 2, hole.centroid.y - (b + d) / 2)
                        if hole.buffer(-gap).contains(t):
                            put = (hole.centroid.x - (a + c) / 2, hole.centroid.y - (b + d) / 2)
                            holes.remove(hole)
                            break
                    if put or (c - a <= w - 2 * edge and d - b <= h - 2 * edge):
                        break
                if not put and (c - a > w - 2 * edge or d - b > h - 2 * edge):
                    self.trace['missing'].append({'part': hand['name'], 'count': o['copies'], 'members': sorted(p.members)})
                    break
                if not put:
                    if x + c - a > w - edge:  # the next row, at exactly the gap
                        x, y = edge, y + row + gap
                        row = 0
                    if y + d - b > h - edge:  # the next sheet
                        sheets, x, y, row = sheets + 1, edge, edge, 0
                    ox = x0 + (sheets - 1) * (w + 20 / mm)
                    put = (ox + x - a, y0 + y - b)
                    x, row = x + c - a + gap, max(row, d - b)
                spots.append(affinity.translate(s, *put))
                holes += [affinity.translate(affinity.rotate(q, turn, origin=(0, 0)), *put) for q in p.holes]
                k = len(self.trace['copies'])
                self.trace['copies'].append({'part': hand['name'], 'number': n + 1, 'sheet': int((spots[-1].centroid.x - x0) // (w + 20 / mm)) + 1,
                                             'turn_deg': turn, 'shift': [float(v) for v in put], 'members': list(members)})
                for q in members:
                    self.write(every[q].e, k)
        for i in range(sheets):
            m.add_lwpolyline([(x0 + i * (w + 20 / mm) + u, y0 + v) for u, v in ((0, 0), (w, 0), (w, h), (0, h))], close=True, dxfattribs={'layer': self.layer('NEST_SHEET', None)})
        self.trace['left_out'] = sorted(left)
        self.spots = spots
        return self

    def layer(self, name, like):
        if name not in self.doc.layers:
            l = self.doc.layers.add(name)
            if like:
                l.color, l.dxf.linetype = self.doc.layers.get(like).color, self.doc.layers.get(like).dxf.linetype
        return name

    def write(self, e, k):
        c, n = self.trace['copies'][k], e.copy()
        n.dxf.layer = self.layer('NEST_' + e.dxf.layer, e.dxf.layer)
        n.transform(Matrix44.z_rotate(math.radians(c['turn_deg'])) @ Matrix44.translate(*c['shift'], 0))
        self.doc.modelspace().add_entity(n)
        self.trace['objects'].append({'original': e.dxf.handle, 'new': n.dxf.handle})
        self.at[n.dxf.handle] = k
        return n

    # helpers for the breakers
    def new(self, kind=None, turned=False, k=None):
        """The first written object of this kind; turned: in a copy turned by an odd angle."""
        for w in self.trace['objects']:
            e, i = self.doc.entitydb[w['new']], self.at[w['new']]
            if e.is_alive and (kind is None or e.dxftype() == kind) and (k is None or i == k) and (not turned or self.trace['copies'][i]['turn_deg'] % 90):
                return e
        raise LookupError(f'{self.name}: no {kind}')

    def copy_of(self, e):
        return self.trace['copies'][self.at[e.dxf.handle]]

    def original_of(self, e):
        return self.doc.entitydb[next(w['original'] for w in self.trace['objects'] if w['new'] == e.dxf.handle)]

    def drop(self, e):
        self.trace['objects'] = [w for w in self.trace['objects'] if w['new'] != e.dxf.handle]
        self.doc.modelspace().delete_entity(e)

    def objects(self, k):
        return [self.doc.entitydb[w['new']] for w in self.trace['objects'] if self.at[w['new']] == k]

    def move(self, k, dx, dy, tell=True):
        for e in self.objects(k):
            e.translate(dx, dy, 0)
        if tell:
            c = self.trace['copies'][k]
            c['shift'] = [c['shift'][0] + dx, c['shift'][1] + dy]

    def closer(self, to):
        """Moves one of the two closest copies towards the other until they are `to` apart (negative: they overlap by so much)."""
        d, i, j = min((a.distance(b), i, j) for i, a in enumerate(self.spots) for j, b in enumerate(self.spots) if i < j)
        p, q = nearest_points(self.spots[i], self.spots[j])
        f = (d - to) / d
        self.move(j, (p.x - q.x) * f, (p.y - q.y) * f)

    def check(self, tag, message=None):
        if message is None:  # what a right panel says
            message = '. '.join(self.order.get('expect', {}).get('must_say', []))
        saved, trace = (os.path.join(RUN, f'{self.name}.{tag}.{x}') for x in ('dxf', 'trace.json'))
        self.doc.saveas(saved)
        with open(trace, 'w', encoding='utf-8') as f:
            json.dump(self.trace, f, indent=1)
        return verify.check(self.original, saved, trace, self.order, message)


BROKEN = []


def broken(code, drawing, words):
    return lambda f: BROKEN.append((code, drawing, words, f)) or f


def spin(e, deg, about):
    e.transform(Matrix44.translate(-about[0], -about[1], 0) @ Matrix44.z_rotate(math.radians(deg)) @ Matrix44.translate(about[0], about[1], 0))


@broken('OFF', 'job32', 'a hole not turned: a slot sits at its place but in its old direction')
def _(r):
    e = next(e for e in (r.doc.entitydb[w['new']] for w in r.trace['objects']) if e.dxftype() == 'LWPOLYLINE' and e.dxf.layer == 'NEST_HOLES' and r.copy_of(e)['turn_deg'] % 90)
    p = [q[:2] for q in e.get_points()]
    spin(e, -r.copy_of(e)['turn_deg'], (sum(q[0] for q in p) / len(p), sum(q[1] for q in p) / len(p)))


@broken('OFF', 'loose_lines_arcs', 'an arc whose centre was turned and whose angles were not')
def _(r):
    e = r.new('ARC', True)
    a = r.original_of(e)
    e.dxf.start_angle, e.dxf.end_angle = a.dxf.start_angle, a.dxf.end_angle


@broken('TEXT', 'text_kinds', 'a text left behind: written where the original is')
def _(r):
    e = r.new('TEXT')
    a = r.original_of(e)
    e.dxf.insert, e.dxf.align_point, e.dxf.rotation = a.dxf.insert, a.dxf.get('align_point'), a.dxf.rotation


@broken('TWIN', 'text_kinds', 'a text left behind: not written at all')
def _(r):
    r.drop(r.new('MTEXT'))


@broken('TEXT', 'text_kinds', 'a text moved but not turned')
def _(r):
    e = r.new('TEXT', True)
    e.dxf.rotation = r.original_of(e).dxf.rotation


@broken('TEXT', 'text_kinds', 'an mtext moved but not turned')
def _(r):
    e = r.new('MTEXT', True)
    e.set_rotation(r.original_of(e).get_rotation())


@broken('TEXT', 'text_kinds', 'an aligned text whose second end was not turned')
def _(r):
    e = next(e for e in (r.doc.entitydb[w['new']] for w in r.trace['objects']) if e.dxftype() == 'TEXT' and e.dxf.halign == 3 and r.copy_of(e)['turn_deg'])
    a, s = r.original_of(e), r.copy_of(e)['shift']
    e.dxf.align_point = a.dxf.align_point + (s[0], s[1])


@broken('OFF', 'part_beside_hole', 'a copy shifted by 1 mm')
def _(r):
    r.move(1, 1, 0, tell=False)


@broken('OFF', 'far_from_origin', 'a copy shifted by 0.01 mm, 4,000 km from the origin')
def _(r):
    r.move(1, 0, .01, tell=False)


@broken('GAP', 'hole_other_layer', 'two copies overlapping by 0.05 mm')
def _(r):
    r.closer(-.05)


@broken('GAP', 'hole_other_layer', 'two copies overlapping by 0.05 mm, in an order with no gap at all')
def _(r):
    r.order['gap'] = 0
    r.closer(-.05)


@broken('GAP', 'hole_other_layer', 'a gap 0.1 mm too small')
def _(r):
    r.closer(r.order['gap'] - .1)


@broken('GAP', 'inches', 'a gap 0.1 mm too small in a drawing in inches')
def _(r):
    r.closer(r.order['gap'] - .1 / 25.4)


@broken('GAP', 'part_beside_hole', 'a small part in a hole, 0.1 mm too near to its edge')
def _(r):
    k = next(i for i, c in enumerate(r.trace['copies']) if c['part'] == 'insert')
    p, q = nearest_points(r.spots[k], r.spots[0])
    d = p.distance(q)
    r.move(k, (q.x - p.x) * (d - r.order['gap'] + .1) / d, (q.y - p.y) * (d - r.order['gap'] + .1) / d)


@broken('MARGIN', 'hole_other_layer', 'a copy 0.1 mm inside the margin')
def _(r):
    r.move(0, -.1, 0)


@broken('OFF', 'loose_lines_arcs', 'a mirrored copy')
def _(r):
    c = r.spots[1].centroid
    for e in r.objects(1):
        e.transform(Matrix44.translate(-c.x, 0, 0) @ Matrix44.scale(-1, 1, 1) @ Matrix44.translate(c.x, 0, 0))


@broken('COUNT', 'loose_lines_arcs', 'a missing copy that nobody reported')
def _(r):
    k = len(r.trace['copies']) - 1
    for e in r.objects(k):
        r.drop(e)
    r.trace['copies'].pop()


@broken('COUNT', 'too_large', 'a part that fits no sheet and is not reported')
def _(r):
    r.trace['missing'] = []


@broken('ORIGINAL', 'bend_line', 'an original moved by 0.01 mm')
def _(r):
    r.doc.entitydb[r.order['selected'][1]].translate(.01, 0, 0)


@broken('ORIGINAL', 'text_in_and_out', 'an original text gone')
def _(r):
    r.doc.modelspace().delete_entity(r.doc.entitydb[r.order['expect']['left_out'][0]])


@broken('OFF', 'ellipse_spline', 'an ellipse with its angles wrong: the turning was added to them too')
def _(r):
    e = next(e for e in (r.doc.entitydb[w['new']] for w in r.trace['objects']) if e.dxftype() == 'ELLIPSE' and e.dxf.end_param < 6 and r.copy_of(e)['turn_deg'])
    a = math.radians(r.copy_of(e)['turn_deg'])
    e.dxf.start_param, e.dxf.end_param = (e.dxf.start_param + a) % math.tau, (e.dxf.end_param + a) % math.tau


@broken('OFF', 'hole_two_arcs', 'an arc running the other way')
def _(r):
    e = r.new('ARC')
    e.dxf.start_angle, e.dxf.end_angle = e.dxf.end_angle, e.dxf.start_angle


@broken('OFF', 'marking_circle', 'a circle with another radius')
def _(r):
    r.new('CIRCLE').dxf.radius += .001


@broken('OFF', 'hole_other_layer', 'a slot whose bulges changed their sign')
def _(r):
    e = next(e for e in (r.doc.entitydb[w['new']] for w in r.trace['objects']) if e.dxftype() == 'LWPOLYLINE' and e.dxf.layer == 'NEST_HOLES')
    e.set_points([(x, y, -b) for x, y, b in e.get_points('xyb')], format='xyb')


@broken('OFF', 'ellipse_spline', 'a spline whose control points were turned and whose fit points were not')
def _(r):
    e = next(e for e in (r.doc.entitydb[w['new']] for w in r.trace['objects']) if e.dxftype() == 'SPLINE' and len(e.fit_points))
    e.fit_points = r.original_of(e).fit_points


@broken('OFF', 'ellipse_spline', 'a weighted spline that lost its weights')
def _(r):
    e = next(e for e in (r.doc.entitydb[w['new']] for w in r.trace['objects']) if e.dxftype() == 'SPLINE' and len(e.weights))
    e.weights = [1] * len(e.weights)


@broken('UNNAMED', 'hole_two_arcs', 'a duplicate object that the trace does not name')
def _(r):
    r.doc.modelspace().add_entity(r.new('LWPOLYLINE').copy())


@broken('TWIN', 'hole_two_arcs', 'a duplicate object that the trace names')
def _(r):
    e = r.new('ARC')
    n = r.doc.modelspace().add_entity(e.copy()) or r.doc.modelspace()[-1]
    r.trace['objects'].append({'original': r.original_of(e).dxf.handle, 'new': n.dxf.handle})


@broken('DOUBLE', 'outline_twice', 'an outline drawn twice and copied twice, to be cut twice')
def _(r):
    twin = next(h for h in r.order['expect']['one_of'][0] if h not in r.trace['copies'][0]['members'])
    for k in range(len(r.trace['copies'])):
        r.write(r.doc.entitydb[twin], k)
        r.trace['copies'][k]['members'].append(twin)


@broken('LOST', 'hole_left_out', 'a hole on a left-out layer that the order does not allow to stay behind')
def _(r):
    del r.order['may_stay']


@broken('PART', 'hole_other_layer', 'a hole forgotten in the drawing and in the trace alike')
def forget_hole(r):
    h = r.original_of(r.new('CIRCLE')).dxf.handle
    for w in [w for w in r.trace['objects'] if w['original'] == h]:
        r.drop(r.doc.entitydb[w['new']])
    for c in r.trace['copies']:
        c['members'].remove(h)


@broken('HOLES', 'hole_other_layer', 'the same, seen in the saved drawing alone')
def _(r):
    forget_hole(r)


@broken('PART', 'bend_line_sticks_out', 'a bend line that sticks out of its part, dropped in silence')
def _(r):
    h = r.original_of(r.new('LINE')).dxf.handle
    for w in [w for w in r.trace['objects'] if w['original'] == h]:
        r.drop(r.doc.entitydb[w['new']])
    for c in r.trace['copies']:
        c['members'].remove(h)


@broken('PART', 'part_beside_hole', 'a text that went with the part around its own part')
def _(r):
    h = r.original_of(r.new('TEXT')).dxf.handle
    for c in r.trace['copies']:
        c['members'].remove(h) if c['part'] == 'insert' else c['members'].append(h)


@broken('COLOUR', 'hole_two_arcs', 'an object that lost its own colour')
def _(r):
    r.new('LWPOLYLINE').dxf.discard('color')


@broken('LAYER', 'hole_other_layer', 'a hole on the layer of the outline')
def _(r):
    r.new('CIRCLE').dxf.layer = 'NEST_OUTER'


@broken('LAYER', 'hole_other_layer', 'a new layer with another colour')
def _(r):
    r.doc.layers.get('NEST_HOLES').color = 7


@broken('TURN', 'hole_other_layer', 'a turned copy where the order forbids turning')
def _(r):
    r.order['turning'] = 'none'


@broken('SHEET', 'hole_other_layer', 'a sheet 10 mm too wide')
def _(r):
    r.order['sheet'][0] -= 10


@broken('SHEET', 'second_run', 'sheets on top of the first result')
def _(r):
    for e in r.doc.modelspace():
        if e.dxf.layer == 'NEST_SHEET' and e.dxf.handle not in r.order['selected']:
            e.translate(-300, 0, 0)
    for k in range(len(r.trace['copies'])):
        r.move(k, -300, 0)


@broken('NAMED', 'text_in_and_out', 'a text outside every part that is left out in silence')
def _(r):
    r.trace['left_out'] = []


@broken('GHOST', 'hole_two_arcs', 'an object the trace names and the drawing has not')
def _(r):
    r.doc.modelspace().delete_entity(r.new('ARC'))


@broken('GAP', 'job32', 'a gap 0.02 mm too small, twice the tolerance')
def _(r):
    r.closer(r.order['gap'] - .02)


@broken('EXPECTED', 'loose_lines_arcs', 'a copy reported missing although it fits')
def _(r):
    k = len(r.trace['copies']) - 1
    for e in r.objects(k):
        r.drop(e)
    c = r.trace['copies'].pop()
    r.trace['missing'] = [{'part': c['part'], 'count': 1}]


@broken('SHEET', 'bend_line', 'a copy that the trace puts on the wrong sheet')
def _(r):
    r.trace['copies'][0]['sheet'] = r.trace['copies'][-1]['sheet']


@broken('CHECK', 'hole_two_arcs', 'an expected answer that is itself wrong')
def _(r):
    r.order['expect']['parts'][0]['holes'] = 2


@broken('TEXT', 'text_backward', 'a backward text written forward')
def _(r):
    r.new('TEXT').dxf.text_generation_flag = 0


@broken('OFF', 'far_metres', 'a copy shifted by 0.01 mm, 6,800 km from the origin, in metres')
def _(r):
    r.move(1, .00001, 0, tell=False)


@broken('GAP', 'no_units_inches', 'a gap 0.1 mm too small in a drawing without units, inches chosen')
def _(r):
    r.closer(r.order['gap'] - .1 / 25.4)


# A nest that is sound in itself but read the drawing wrongly: (code, drawing, plugin's own guess?, the layers as it took them, words)
FRAMED = {'FRAME': 'cut', 'CUT': 'cut', 'MARK': 'mark'}
MISREAD = [
    ('REFUSE', 'part_in_hole', False, {'Cut outer': 'cut', 'MARK': 'mark'}, 'a part nested that was drawn in the hole of another'),
    ('HOLE', 'part_in_hole', False, {'Cut outer': 'cut', 'MARK': 'mark'}, 'the same, by the rule about outlines alone'),
    ('REFUSE', 'name_in_opening', True, {'CUT': 'cut', 'MARK': 'mark'}, 'a plate nested that was drawn in an opening'),
    ('HOLE', 'frame_one_poly', True, FRAMED, 'the frame round one plate became a part, and so did the holes of the plate'),
    ('HOLE', 'frame_one_lines', True, FRAMED, 'the same, the frame drawn as four lines'),
    ('HOLE', 'frame_thirty_poly', True, FRAMED, 'the frame round thirty plates was too large and named; their holes were nested'),
    ('HOLE', 'frame_thirty_lines', True, FRAMED, 'the same, the frame drawn as four lines'),
    ('HOLE', 'frame_double', True, FRAMED, 'the paper edge became a part with a hole, the plate a part in it'),
    ('REFUSE', 'frame_not_selected', False, {'CUT': 'cut', 'MARK': 'mark'}, 'a plate nested although the unselected frame round it was not left out'),
    ('REFUSE', 'frame_as_mark', False, {'FRAME': 'mark', 'CUT': 'cut', 'MARK': 'mark'}, 'the same with the frame set to Mark'),
    ('REFUSE', 'frame_double', False, {'FRAME': 'leave', 'CUT': 'cut', 'MARK': 'mark'}, 'a left-out frame that is not the outermost outline'),
    ('REFUSE', 'frame_and_plates_on_0', False, {'0': 'leave', 'HOLES': 'cut'}, 'plates left out with the frame, their holes nested'),
    ('REFUSE', 'frame_and_holes_on_0', False, {'0': 'leave', 'CUT': 'cut'}, 'holes left out with the frame, the plates nested without them'),
    ('LOST', 'frame_and_holes_on_0', False, {'0': 'leave', 'CUT': 'cut'}, 'the same, by the rule about lost holes'),
    ('LOST', 'frame_and_holes_on_0_unselected', False, {'0': 'leave', 'CUT': 'cut'}, 'the same with only the plates selected'),
    ('REFUSE', 'frame_and_holes_on_0_unselected', False, {'0': 'leave', 'CUT': 'cut'}, 'the same, by the rule about left-out layers'),
    ('REFUSE', 'mirrored_plate_left_out', False, {'PLATE': 'leave', 'HOLES': 'cut'}, 'a mirrored plate left out, its holes nested'),
    ('HOLE', 'frame_on_cut', False, {'CUT': 'cut', 'MARK': 'mark'}, 'a frame on the layer of the plates, layers set by the person'),
    ('REFUSE', 'frame_blank_frame', True, FRAMED, 'the frame became a part with four blank plates as its holes'),
    ('REFUSE', 'frame_blank_0', True, {'0': 'cut', 'CUT': 'cut', 'MARK': 'mark'}, 'the same with the frame on layer 0'),
    ('HOLE', 'job32', True, {'FRAME': 'cut', 'OUTLINE': 'cut', 'HOLES': 'cut', 'BEND': 'mark', 'NUMBERS': 'mark'}, 'the frame round 32 parts'),
    ('HOLE', 'hole_other_layer', True, {'OUTER': 'mark', 'HOLES': 'cut'}, 'the outline guessed to be a mark, its holes nested'),
    ('HOLE', 'hole_other_layer', False, {'OUTER': 'mark', 'HOLES': 'cut'}, 'the same, set so by the person'),
    ('HOLE', 'gap_own_layer', True, {'OUTLINE': 'mark', 'CUT': 'cut'}, 'an outline open by 0.2 mm guessed to be a mark, its holes nested'),
    ('HOLE', 'threads', True, {'OUTER': 'cut', 'THREAD': 'cut', 'HOLES': 'cut'}, 'the bores of threaded holes nested as parts'),
    ('HOLE', 'marking_circle', True, {'CUT': 'cut', 'MARK': 'cut'}, 'a hole in a marking circle nested as a part'),
    ('HOLE', 'countersunk', True, {'CUT': 'cut', 'CSK': 'cut', 'BEND': 'mark'}, 'the bores of countersunk holes nested as parts'),
    ('HOLE', 'countersunk_on_cut', False, {'CUT': 'cut', 'BEND': 'mark'}, 'the same, drawn on one layer'),
    ('HOLE', 'tray', True, {'CUT': 'cut', 'BEND': 'cut'}, 'the bottom of a tray cut out along its bend lines, the drain hole nested'),
    ('HOLE', 'sign_engraved', True, {'PLATE': 'cut', 'LETTERS': 'cut'}, 'the counters of the letters nested as parts'),
    ('HOLE', 'sign_cut', False, {'PLATE': 'cut', 'LETTERS': 'cut'}, 'the same, the letters set to Cut by the person'),
    ('HOLE', 'cover_groove', True, {'CUT': 'cut', 'GROOVE': 'cut'}, 'the island in a groove nested as a part'),
]


def refusal(name, message, trace=None, guess=False):
    r = Result(name, guess)
    r.trace.update(trace or {})
    return r.check('refusal', message)


def main():
    os.makedirs(RUN, exist_ok=True)
    names, bad = drawings.main(RUN), 0

    def tell(ok, words):
        nonlocal bad
        bad += not ok
        print('ok   ' if ok else 'WRONG', words)

    print('THE DRAWINGS THEMSELVES')
    faults = []
    for n in names:
        doc = ezdxf.readfile(os.path.join(RUN, n + '.dxf'))
        faults += [f'{n}: {e.message}' for e in doc.audit().errors]
        for e in doc.modelspace().query('SPLINE'):
            c, w, k = len(e.control_points), len(e.weights), len(e.knots)
            if c and (k != c + e.dxf.degree + 1 or w not in (0, c) or bool(w) != bool(e.dxf.flags & 4)):
                faults.append(f'{n}: spline {e.dxf.handle} is not sound')
    tell(not faults, f'{len(names)} drawings without an audit error; every spline has its rational flag, knots and weights in order {faults or ""}')

    print('CORRECT RESULTS MUST PASS')
    for n, guess in [(n, g) for n in names for g in (False, True)]:
        what = f'{n:29} {"guess" if guess else "told "} '
        r = Result(n, guess)
        x, j = r.order['expect'], geom.judge(r.doc, r.order)
        due = set(j.stop) | {'layer:' + l for l in j.ask}
        if (x['outcome'] == 'refuse') != bool(due) and x['outcome'] != 'either' or not set(x['must_name']) <= due or not all(due & set(g) for g in x['must_name_one_of'] if x['outcome'] == 'refuse'):
            tell(False, f'{what}the hand-written answer and our own geometry disagree: {x["outcome"]} {x["must_name"]} {x["must_name_one_of"]} against {due}')
        if x['outcome'] != 'refuse':
            r = Result(n, guess).place()
            f = r.check('guess' if guess else 'correct')
            tell(not f.faults, what + ', '.join(f'{k} {v:.6g}' for k, v in f.numbers.items()) + ''.join(f'\n        {c}: {w}' for c, w in f.faults[:9]) + ''.join(f'\n        note: {w}' for w in f.notes))
            if x['outcome'] == 'nest' or guess and not x['must_name'] and not x['must_name_one_of']:
                del r.order['expect']
                f = r.check('guess' if guess else 'correct')
                if f.faults:
                    tell(False, f'{what}with no answer written by hand: {f.faults[:5]}')
        if x['outcome'] != 'nest':
            must = x['must_name'] + [g[0] for g in x['must_name_one_of']]
            f = refusal(n, 'Not nested: see ' + ', '.join(m.replace('layer:', 'layer ') if m.startswith('layer:') else f'handle {m}' for m in must) + '.', guess=guess)
            tell(not f.faults, f'{what}refused, naming {must}' + ''.join(f'\n        {c}: {w}' for c, w in f.faults))
            f = refusal(n, 'Not nested, for 3 reasons.' if must else '', guess=guess)
            tell('NAMED' in dict(f.faults), f'{what}refused without a {"name" if must else "reason"}: ' + ', '.join(sorted({c for c, _ in f.faults})))

    print('BROKEN RESULTS MUST FAIL')
    done = {}
    for code, n, words, f in BROKEN:
        if n not in done:
            done[n] = Result(n).place()
            path = os.path.join(RUN, n + '.placed.dxf')
            done[n].doc.saveas(path)
        r = copy.copy(done[n])
        r.doc, r.trace, r.order = ezdxf.readfile(os.path.join(RUN, n + '.placed.dxf')), copy.deepcopy(done[n].trace), copy.deepcopy(done[n].order)
        f(r)
        got = r.check('broken')
        codes = sorted({c for c, _ in got.faults})
        tell(code in codes, f'{code:9}{words} [{n}] -> {", ".join(codes) or "PASSED"}' + ('' if code in codes else ''.join(f'\n        {c}: {w}' for c, w in got.faults[:5])))
    for code, n, guess, layers, words in MISREAD:
        r = Result(n, guess).place(layers)
        if not guess:
            r.order['layers'] = layers
        for hand in (True, False):
            if not hand:
                del r.order['expect']
            codes = sorted({c for c, _ in r.check('misread').faults})
            tell(code in codes, f'{code:9}{words} [{n}, {"with" if hand else "without"} the answer] -> {", ".join(codes) or "PASSED"}')
    for n in names:
        told, guessed = Result(n).order, Result(n, True).order
        if told['expect']['outcome'] == 'nest' and guessed['expect']['outcome'] == 'refuse':
            r = Result(n).place()
            for hand in (True, False):
                r.order = {k: v for k, v in guessed.items() if hand or k != 'expect'}
                codes = sorted({c for c, _ in r.check('unasked').faults})
                tell('REFUSE' in codes, f'REFUSE   the right nest, but the plugin guessed where it had to ask [{n}, {"with" if hand else "without"} the answer] -> {", ".join(codes) or "PASSED"}')
    for n, words, good in (('marking_circle', 'Set each layer to Cut, Mark or Leave out.', False), ('marking_circle', 'What is on layer MARK? It goes round outlines of CUT.', True),
                           ('frame_blank_0', 'Not nested: 0 parts, 0 sheets.', False), ('frame_blank_0', 'What is layer 0? It goes round 4 outlines.', True)):
        f = refusal(n, words, guess=True)
        tell(('NAMED' in dict(f.faults)) != good and bool(f.faults) != good, f'NAMED    [{n}] "{words}" {"names" if good else "does not name"} the layer')
    r = Result('hole_other_layer').place({'OUTER': 'leave', 'HOLES': 'cut'})
    r.order['layers'] = {'OUTER': 'leave', 'HOLES': 'cut'}
    del r.order['expect']
    f = r.check('misread')
    tell(not f.faults, f'         but when the PERSON leaves the outline out, its holes may be parts: {f.faults or "passes"}')
    for n in ('hole_on_nest_layer', 'hole_on_nest_layer_unselected'):
        for hand in (True, False):
            r = Result(n)
            if not hand:
                del r.order['expect']
            r.trace['copies'] = [{'part': 1, 'number': 1, 'sheet': 1, 'turn_deg': 0, 'shift': [0, 0], 'members': r.order['selected'][:2]}]
            tell('REFUSE' in dict(r.check('misread').faults), f'REFUSE   nested without the hole on NEST_CUT [{n}, {"with" if hand else "without"} the answer]')
    r = Result('holes_without_their_plate').place()
    for words in ('3 parts, 1 hole, 0 marks.', None):
        codes = sorted({c for c, _ in r.check('unsaid', words).faults})
        tell(('SAID' in codes) == (words is not None), f'SAID     holes may have been nested as parts, and the panel {"says nothing" if words else "says so"} -> {", ".join(codes) or "PASSED"}')
    f = refusal('hole_not_selected', '', {'copies': [{'part': 1, 'number': 1, 'sheet': 1, 'turn_deg': 0, 'shift': [0, 0], 'members': ['A001', 'A002']}]})
    tell('REFUSE' in dict(f.faults), 'REFUSE   nested although a hole was not selected')
    f = refusal('open_outline', 'Open outline at A001, A004 and A005.')
    tell('NAMED' in dict(f.faults), 'NAMED    a refusal that also names a sound part')
    f = refusal('bend_line', 'Not nested: A003.')
    tell('REFUSE' in dict(f.faults), 'REFUSE   a refusal of a drawing in order')

    print('THE COMMAND LINE')
    r = Result('inches').place()
    r.check('cli')
    for change, want in ((None, 0), ('shift', 1), ('no trace', 2)):
        t = os.path.join(RUN, 'inches.cli.trace.json')
        if change == 'shift':
            r.trace['copies'][0]['shift'][0] += .001
            json.dump(r.trace, open(t, 'w', encoding='utf-8'))
        p = subprocess.run([sys.executable, os.path.join(HERE, 'verify.py'), r.original, os.path.join(RUN, 'inches.cli.dxf'), t if change != 'no trace' else t + 'x', os.path.join(RUN, 'inches.json')], capture_output=True, text=True)
        tell(p.returncode == want, f'exit code {p.returncode} for {change or "a correct result"}: {p.stdout.splitlines()[0][:100] if p.stdout else p.stderr[-300:]}')
    print(f'{bad} WRONG' if bad else 'ALL AS EXPECTED')
    raise SystemExit(bool(bad))


if __name__ == '__main__':
    main()
