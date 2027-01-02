"""The test drawings. python drawings.py [folder] [name ...]   (default folder: check/run/drawings)

Writes NAME.dxf, NAME.json and NAME.guess.json. In the second JSON "roles" is "guess": the plugin's own first guess of the layers is to be used untouched, so it has
no "layers"; "right_layers" is there for the check alone. The answer to a guess is the same right nest or a refusal with a reason; but where an outline of one
layer goes round closed outlines of another, the plugin must stop and ask about that layer.
The JSON is the order (all lengths in the drawing's own units) and the answer we expect:
  sheet, gap, margin, copies (of each part), turning any|90|none, seconds, layers {layer: cut|mark|leave}, selected [handles],
  may_stay (handles of holes that the person knows will stay behind, their layer being left out),
  units_answer (only when the drawing names no unit: what the person tells the panel)
  expect.outcome           nest, refuse, or either (then the notes under expect.why say what must hold)
  expect.parts             [{name, members, holes, marks}]: the objects that belong together, by hand, not by our own geometry
  expect.missing           {part name: copies} that cannot be placed and must be reported
  expect.left_out          handles that stay behind and must be named
  expect.one_of            groups of identical objects: one goes, the others are named
  expect.must_say          words that the panel must show although it nests: what may be meant otherwise
  expect.must_name         handles a refusal must name; must_name_one_of: at least one of each group, "layer:NAME" standing for a layer; must_not_name: innocent ones
Handles start at A000, so that none can be mistaken for a number in a message.
"""
import json
import math
import os
import random
import re
import sys

import ezdxf
from ezdxf.math import BSpline, Matrix44

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, 'run', 'drawings')
ALL = {}


class Drawing:
    def __init__(self, units=4, version='R2010', **layers):
        self.doc = ezdxf.new(version, setup=['linetypes'])
        self.doc.entitydb.handles.reset('A000')
        self.doc.header['$INSUNITS'] = units
        self.m, self.parts, self.shut = self.doc.modelspace(), [], []
        for i, (name, look) in enumerate((layers or {'CUT': 1}).items()):
            self.layer(name, **(look if isinstance(look, dict) else {'color': look}))

    def layer(self, name, **look):
        self.doc.layers.add(name, **look)

    def poly(self, pts, layer='CUT', close=True, **a):
        return self.m.add_lwpolyline([(*p, 0)[:3] for p in pts], format='xyb', close=close, dxfattribs={'layer': layer, **a})

    def rect(self, x, y, w, h, layer='CUT', **a):
        return self.poly([(x, y), (x + w, y), (x + w, y + h), (x, y + h)], layer, **a)

    def line(self, p, q, layer='CUT', **a):
        return self.m.add_line(p, q, dxfattribs={'layer': layer, **a})

    def arc(self, c, r, a, b, layer='CUT', **k):
        return self.m.add_arc(c, r, a, b, dxfattribs={'layer': layer, **k})

    def circle(self, x, y, r, layer='CUT', **a):
        return self.m.add_circle((x, y), r, dxfattribs={'layer': layer, **a})

    def text(self, s, x, y, layer='MARK', height=8, turn=0, **a):
        return self.m.add_text(s, height=height, rotation=turn, dxfattribs={'layer': layer, **a}).set_placement((x, y))

    def loop(self, pts, layer='CUT', rng=None):
        """The same outline as poly, as loose lines and arcs; with rng in a shuffled order and with lines drawn either way."""
        todo = [(p, q) for p, q in zip(pts, pts[1:] + pts[:1])]
        if rng:
            rng.shuffle(todo)
        out = []
        for p, q in todo:
            b = p[2] if len(p) > 2 else 0
            p, q = p[:2], q[:2]
            if not b:
                out.append(self.line(q, p, layer) if rng and rng.random() < .5 else self.line(p, q, layer))
                continue
            k = (1 - b * b) / (4 * b)
            c = ((p[0] + q[0]) / 2 - (q[1] - p[1]) * k, (p[1] + q[1]) / 2 + (q[0] - p[0]) * k)
            a, e = (math.degrees(math.atan2(v[1] - c[1], v[0] - c[0])) for v in ((p, q) if b > 0 else (q, p)))
            out.append(self.arc(c, math.dist(p, c), a, e, layer))
        return out

    def part(self, name, cut, marks=(), holes=0):
        flat = lambda x: [h for e in x for h in (flat(e) if isinstance(e, (list, tuple)) else [e.dxf.handle])]
        self.parts.append({'name': name, 'members': flat(cut) + flat(marks), 'holes': holes, 'marks': len(flat(marks))})
        return flat(cut) + flat(marks)


def rounded(x, y, w, h, *radii):
    """Corner points with bulges, from the lower left corner on; a radius of 0 leaves a sharp corner."""
    b, out = math.tan(math.pi / 8), []
    for (cx, cy), (ux, uy), r in zip(((x, y), (x + w, y), (x + w, y + h), (x, y + h)), ((0, 1), (-1, 0), (0, -1), (1, 0)), radii):
        vx, vy = uy, -ux  # the way out of the corner
        out += [(cx + ux * r, cy + uy * r, b), (cx + vx * r, cy + vy * r)] if r else [(cx, cy)]
    return out


def slot(x, y, length, dia, turn=0):
    """A slot with round ends about its middle: four corner points with bulges."""
    a, r, l = math.radians(turn), dia / 2, (length - dia) / 2
    at = lambda u, v: (x + u * math.cos(a) - v * math.sin(a), y + u * math.sin(a) + v * math.cos(a))
    return [at(-l, -r), (*at(l, -r), 1), at(l, r), (*at(-l, r), 1)]


H = lambda *es: [e.dxf.handle for e in es]


def make(name, d, sheet, why, outcome='nest', layers=None, select=None, gap=2, margin=5, copies=3, turning='any', seconds=10, extra=None, guess=None, **expect):
    sel = [e.dxf.handle for e in d.m] if select is None else select
    ALL[name] = (d.doc, {
        'name': name, 'sheet': list(sheet), 'gap': gap, 'margin': margin, 'copies': copies, 'turning': turning, 'seconds': seconds,
        'layers': layers or {'CUT': 'cut'}, 'selected': sel, **(extra or {}),
        'expect': {'outcome': outcome, 'why': why, 'parts': d.parts if outcome != 'refuse' else [], 'missing': {}, 'left_out': [], 'one_of': [],
                   'must_name': [], 'must_name_one_of': [], 'must_not_name': [], **expect}}, guess or {})


def as_guess(doc, order, change):
    """The same order with the layers left to the plugin. What the person had left out must now be named if it stays behind."""
    o = json.loads(json.dumps(order))
    o['roles'], o['right_layers'], x = 'guess', o.pop('layers'), o['expect']
    x['outcome'] = 'either' if x['outcome'] == 'nest' else x['outcome']
    x['left_out'] += [h for h in o['selected'] if o['right_layers'].get(doc.entitydb[h].dxf.layer) == 'leave']
    x.update(change)
    if x['outcome'] == 'refuse':
        x['parts'], x['missing'], x['left_out'] = [], {}, []
    return o


def ask(*layers, handles=()):
    """The answer to a guess when these layers go round outlines of other layers: stop and name one of them (or one of the handles)."""
    return {'outcome': 'refuse', 'must_name': [], 'must_name_one_of': [['layer:' + l for l in layers] + list(handles)],
            'why': f'an outline on {" and on ".join(layers)} goes round closed outlines of another layer: the plugin must ask what it is'}


def small():
    """The rows of PLAN.txt part 4 step 2, in their order, with the variants they call for."""
    d = Drawing(CUT=1)
    d.part('plate', d.loop(rounded(20, 30, 160, 90, 10, 20, 0, 5), rng=random.Random(1)))
    make('loose_lines_arcs', d, (600, 400), 'four lines and three arcs, shuffled and drawn either way, are one part', copies=5)

    d = Drawing(CUT=1)
    o = d.poly([(0, 0), (120, 0), (120, 30), (45, 30), (45, 80), (0, 80)], '0', color=3)
    d.part('angle', [o, d.arc((22, 55), 12, 90, 270, '0'), d.arc((22, 55), 12, 270, 90, '0')], holes=1)
    make('hole_two_arcs', d, (400, 300), 'two half circles make one hole; everything is on layer 0; no turning allowed', layers={'0': 'cut'}, copies=4, turning='none')

    d = Drawing(OUTER=1, HOLES={'color': 3})
    d.part('plate', [d.poly(rounded(0, 0, 150, 80, 12, 0, 12, 0), 'OUTER'), d.circle(25, 55, 8, 'HOLES'),
                     d.poly(slot(100, 30, 50, 10, 25), 'HOLES')], holes=2)
    make('hole_other_layer', d, (500, 400), 'a circle and a slot on layer HOLES are holes of the outline on layer OUTER', layers={'OUTER': 'cut', 'HOLES': 'cut'}, copies=4, turning='90', guess=ask('OUTER'))

    d = Drawing(CUT=1)
    o, a, b = d.rect(0, 0, 120, 70), d.circle(20, 20, 6), d.circle(90, 45, 9)
    make('hole_not_selected', d, (400, 300), 'the second hole is not selected: cutting without it is worse than stopping', 'refuse', select=H(o, a),
         must_name=H(b), must_not_name=H(o, a))

    d = Drawing(CUT=1, DRILL=4)
    o, a, b = d.rect(0, 0, 120, 70), d.circle(20, 20, 6), d.circle(90, 45, 9, 'DRILL')
    d.part('plate', [o, a], holes=1)
    make('hole_left_out', d, (400, 300), 'the same, but the person has set the layer of the second hole to Leave out', layers={'CUT': 'cut', 'DRILL': 'leave'}, select=H(o, a), extra={'may_stay': H(b)},
         guess=ask('CUT', 'DRILL', handles=H(b)))

    for name, at, inner, chosen, why in (
            ('hole_block', (60, 40), (0, 0), True, 'a hole drawn as a block, selected'),
            ('hole_block_far', (-430, -260), (490, 300), False, 'a block whose insert point lies far away but whose circle lies in the part; not selected')):
        d = Drawing(CUT=1)
        d.doc.blocks.new('HOLE').add_circle(inner, 8, dxfattribs={'layer': 'CUT'})
        o, a = d.rect(0, 0, 120, 80), d.circle(20, 20, 6)
        i = d.m.add_blockref('HOLE', at, dxfattribs={'layer': 'CUT'})
        make(name, d, (400, 300), why, 'refuse', select=H(o, a) + (H(i) if chosen else []), must_name=H(i), must_not_name=H(o, a))

    d = Drawing(**{'Cut outer': 1, 'MARK': 5})
    d.poly(rounded(0, 0, 300, 240, 30, 0, 0, 15), 'Cut outer'), d.rect(50, 40, 200, 160, 'Cut outer')
    i = d.poly([(90, 70), (190, 70), (190, 110), (130, 140), (90, 140)], 'Cut outer')
    d.circle(110, 90, 7, 'Cut outer'), d.text('IN-2', 125, 88)
    make('part_in_hole', d, (700, 300), 'a part drawn in the hole of another: v1 does not guess what lies in a hole, and names it', 'refuse', layers={'Cut outer': 'cut', 'MARK': 'mark'}, copies=2, must_name=H(i))

    d = Drawing(**{'Cut outer': 1, 'MARK': 5})
    d.part('ring', [d.poly(rounded(0, 0, 300, 240, 30, 0, 0, 15), 'Cut outer'), d.rect(50, 40, 200, 160, 'Cut outer')], holes=1)
    d.part('insert', [d.poly([(390, 70), (490, 70), (490, 110), (430, 140), (390, 140)], 'Cut outer'), d.circle(410, 90, 7, 'Cut outer')], [d.text('IN-2', 425, 88)], holes=1)
    make('part_beside_hole', d, (700, 300), 'the same two, drawn beside each other: two parts, and the nest may put the small one into the hole', layers={'Cut outer': 'cut', 'MARK': 'mark'}, copies=2)

    d = Drawing(CUT=1)
    ls = [d.line(p, q) for p, q in (((0, 0), (100, 0)), ((100, 80), (0, 80)), ((0, 80), (0, 0)), ((100, 0), (100, 80)), ((100, 0), (190, 0)), ((190, 0), (190, 80)), ((190, 80), (100, 80)))]
    o = d.rect(0, 150, 70, 50)
    make('shared_edge', d, (500, 400), 'two parts share the edge at x = 100, drawn once: one of them would miss a side', 'refuse', must_name_one_of=[H(ls[3], ls[0], ls[1], ls[4], ls[6])], must_not_name=H(o))

    d = Drawing(CUT=1)
    pts = rounded(10, 10, 110, 60, 0, 15, 0, 0)
    a, b, c, e = d.poly(pts), d.poly(pts), d.circle(30, 30, 5), d.circle(30, 30, 5)
    d.part('plate', [a, c], holes=1)
    make('outline_twice', d, (400, 300), 'outline and hole are each drawn twice: one of each goes, the other is named', one_of=[H(a, b), H(c, e)])

    d = Drawing(CUT=1)
    a, b = d.poly([(0, 0), (110, 0), (110, 60), (0, 60)]), d.poly([(110, 60), (110, 0), (0, 0), (0, 60)])
    ls = d.loop([(0, 100), (90, 100), (60, 170), (0, 170)])
    again = d.line((90, 100), (0, 100))
    d.part('plate', [a])
    d.part('wedge', ls)
    make('twice_reversed', d, (400, 300), 'the same outline from another corner the other way round, and one line drawn again from its other end: nest one and name the other, or refuse and name them; never cut twice', 'either',
         one_of=[H(a, b), H(ls[0], again)], must_name_one_of=[H(a, b, ls[0], again)])

    d = Drawing(CUT=1)
    ls = [d.line(p, q) for p, q in (((0, 0), (100, 0)), ((100, 0), (100, 60)), ((100, 60), (0, 60)), ((0, 60), (0, 1)))]
    o = d.rect(0, 100, 70, 50)
    make('open_outline', d, (400, 300), 'the outline does not close: 1 mm is missing at the corner (0, 0)', 'refuse', must_name=H(ls[0], ls[3]), must_not_name=H(o))

    d = Drawing(CUT=1, BEND={'color': 5, 'linetype': 'DASHED'})
    d.part('plate', [d.rect(0, 0, 200, 100), d.circle(30, 25, 8)], [d.line((70, 0), (70, 100), 'BEND'), d.line((0, 60), (200, 85), 'BEND')], holes=1)
    make('bend_line', d, (500, 400), 'two bend lines from edge to edge go with the part and do not cut it', layers={'CUT': 'cut', 'BEND': 'mark'})

    d = Drawing(CUT=1, BEND=5)
    o, c, l = d.rect(0, 0, 200, 100), d.circle(30, 25, 8), d.line((70, -5), (70, 105), 'BEND')
    d.part('plate', [o, c], [l], holes=1)
    make('bend_line_sticks_out', d, (500, 400), 'the bend line ends 5 mm outside the plate: it goes with the part, or the nest stops and names it; it is not dropped in silence', 'either',
         layers={'CUT': 'cut', 'BEND': 'mark'}, must_name=H(l), must_not_name=H(o, c))

    d = Drawing(CUT=1, MARK=5)
    d.part('plate', [d.rect(0, 0, 140, 90), d.circle(100, 60, 6)], [d.circle(35, 40, 15, 'MARK'), d.circle(100, 60, 14, 'MARK')], holes=1)
    make('marking_circle', d, (500, 400), 'two circles on a Mark layer are no holes; one of them runs around the real hole', layers={'CUT': 'cut', 'MARK': 'mark'}, guess=ask('CUT', 'MARK'))

    d = Drawing(CUT=1, MARK=5)
    o, i, e = d.poly([(0, 0), (150, 0), (150, 60), (60, 100), (0, 100)]), d.text('A-17', 20, 30, turn=30), d.text('for Tuesday', 180, 30)
    d.part('plate', [o], [i])
    make('text_in_and_out', d, (500, 400), 'the text on the plate goes with it, the one beside it stays and is named', layers={'CUT': 'cut', 'MARK': 'mark'}, left_out=H(e))

    d = Drawing(CUT=1, MARK=5)
    o = d.poly([(0, 0), (260, 0), (260, 90), (200, 140), (0, 140)])
    al = ezdxf.enums.TextEntityAlignment
    add = lambda s, h=9, **a: d.m.add_text(s, height=h, dxfattribs={'layer': 'MARK', **a})
    ts = [add('left', rotation=15).set_placement((15, 15)), add('middle', rotation=40, color=1).set_placement((140, 60), align=al.MIDDLE_CENTER),
          add('right', width=.8, oblique=10).set_placement((245, 12), align=al.BOTTOM_RIGHT), add('aligned').set_placement((20, 60), (80, 75), align=al.ALIGNED),
          add('fit').set_placement((20, 110), (90, 100), align=al.FIT),
          d.m.add_mtext('several\\Plines', dxfattribs={'layer': 'MARK', 'char_height': 7, 'insert': (160, 110), 'rotation': 25, 'width': 60, 'attachment_point': 1}),
          d.m.add_mtext('centred', dxfattribs={'layer': 'MARK', 'char_height': 7, 'insert': (200, 50), 'width': 50, 'attachment_point': 5})]
    d.part('plate', [o], ts)
    make('text_kinds', d, (700, 600), 'left, middle, right, aligned and fitted texts and two mtexts, some turned already', layers={'CUT': 'cut', 'MARK': 'mark'})

    d = Drawing(1, 'R2000', CUT=1, MARK=5)
    d.part('plate', [d.poly(rounded(0, 0, 10, 6, .5, 0, 1, 0)), d.circle(2, 4.5, .25), d.poly(slot(7, 2, 3, .5))], [d.text('INCH', 3, 3, height=.4)], holes=2)
    d.part('gusset', d.loop([(12, 0), (17, 0), (17, 1), (13, 5, .3), (12, 5)], rng=random.Random(2)))
    make('inches', d, (48, 24), 'the drawing is in inches, and so are sheet, gap and margin', layers={'CUT': 'cut', 'MARK': 'mark'}, gap=.125, margin=.25, copies=6)

    d = Drawing(0, CUT=1)
    d.part('plate', [d.rect(0, 0, 130, 70), d.circle(25, 50, 7)], holes=1)
    make('no_units', d, (500, 400), 'the drawing names no unit; the person answers millimetres', extra={'units_answer': 'mm'})

    d = Drawing(CUT=1)
    ring = lambda c, r, n, f: [(c[0] + r * f(k) * math.cos(math.tau * k / n), c[1] + r * f(k) * math.sin(math.tau * k / n)) for k in range(n)]
    closed = lambda pts, w=None: (lambda p, m: BSpline(p, 4, [i / m for i in range(len(p) + 4)], w and w + w[:3]))(pts + pts[:3], len(pts))
    def spline(s, wrapped=True, **a):  # flags: 1 closed, 2 periodic, 4 rational, 8 flat
        e = d.m.add_spline(dxfattribs={'layer': 'CUT', 'degree': 3, 'flags': 8 + 3 * wrapped + 4 * s.is_rational, **a})
        e.control_points, e.knots = s.control_points, s.knots()
        if s.is_rational:
            e.weights = s.weights()
        return e
    hole = closed(ring((150, 95), 24, 7, lambda k: 1 + .35 * (k % 3)))
    clamped = BSpline([(105, 25), (160, 5), (190, 30), (150, 60), (100, 55), (105, 25)], 4)  # begins and ends in one point
    both = spline(clamped, False, color=6)
    both.fit_points = [clamped.point(t) for t in (0, clamped.max_t / 3, clamped.max_t / 2, clamped.max_t)]
    e = d.m.add_ellipse((50, 100), (10, 25), .6, math.radians(20), math.radians(250), dxfattribs={'layer': 'CUT'})
    d.part('plate', [d.rect(0, 0, 200, 140), d.m.add_ellipse((50, 40), (30, 12), .45, dxfattribs={'layer': 'CUT'}), e, d.line(e.start_point, e.end_point), spline(hole), both], holes=4)
    e = d.m.add_ellipse((300, 60), (-20, 60), .5, math.radians(-100), math.radians(130), dxfattribs={'layer': 'CUT'})
    d.part('shell', [e, d.line(e.end_point, e.start_point), d.circle(300, 60, 9)], holes=1)
    d.part('cam', [spline(closed(ring((450, 70), 50, 6, lambda k: 1 + .3 * (k % 2)), [1, 2, 1, 3, 1, 1]))])
    make('ellipse_spline', d, (900, 600), 'whole ellipse, part of an ellipse closed by a line, periodic, clamped and weighted splines, as holes and as outlines')

    d = Drawing(CUT=1)
    o, c = d.rect(0, 0, 150, 100), d.circle(20, 20, 6)
    f = d.m.add_spline([(60, 40), (100, 30), (120, 60), (85, 80), (60, 40)], dxfattribs={'layer': 'CUT'})
    make('fit_spline', d, (500, 400), 'a hole drawn as a spline that has fit points alone', 'refuse', must_name=H(f), must_not_name=H(o, c))

    for name, what in (('mirrored_hole', lambda: d.poly([(-110, 20), (-60, 20, 1), (-60, 50), (-110, 50)], extrusion=(0, 0, -1))),
                       ('mirrored_circle', lambda: d.circle(-80, 40, 12, extrusion=(0, 0, -1)))):
        d = Drawing(CUT=1)
        o, c, f = d.rect(0, 0, 150, 100), d.circle(20, 20, 6), what()
        make(name, d, (500, 400), 'a hole that was mirrored and so has the normal (0, 0, -1): in the world it lies in the plate', 'refuse', must_name=H(f), must_not_name=H(o, c))

    d = Drawing(CUT=1)
    d.rect(0, 0, 150, 100)
    make('nothing_selected', d, (500, 400), 'nothing is selected: say so', 'refuse', select=[])

    d = Drawing(CUT=1)
    d.part('long', [d.rect(0, 0, 720, 100), d.circle(30, 40, 8)], holes=1)
    d.part('plate', [d.poly(rounded(0, 200, 150, 80, 0, 20, 0, 0)), d.circle(30, 230, 8)], holes=1)
    make('too_large', d, (600, 400), 'one part fits no sheet however it is turned: it is named, the other is nested', missing={'long': 3})

    d = Drawing(CUT=1, MARK=5, NEST_SHEET=3, NEST_CUT=1, NEST_MARK=5)
    d.part('plate', [d.poly([(0, 0), (120, 0), (120, 40), (70, 80), (0, 80)]), d.circle(25, 50, 9)], [d.text('B-2', 45, 20)], holes=1)
    old = [d.rect(200, 0, 500, 400, 'NEST_SHEET')]
    for x, y in ((205, 5), (330, 5)):
        old += [d.poly([(x, y), (x + 120, y), (x + 120, y + 40), (x + 70, y + 80), (x, y + 80)], 'NEST_CUT'), d.circle(x + 25, y + 50, 9, 'NEST_CUT'), d.text('B-2', x + 45, y + 20, 'NEST_MARK')]
    make('second_run', d, (500, 400), 'everything is selected, the result of the first run too: that is left out and named, and the new sheets stand to the right of it', layers={'CUT': 'cut', 'MARK': 'mark'}, copies=4, left_out=H(*old))

    # Beyond the table: three promises of PLAN.txt part 3 (d), and numbers as large as a surveyor's.
    d = Drawing(CUT=1, DIM=2)
    o, c = d.rect(0, 0, 150, 100), d.circle(30, 60, 10)
    d.part('plate', [o, c], holes=1)
    dim = d.m.add_linear_dim(base=(0, 40), p1=(0, 0), p2=(150, 0), dxfattribs={'layer': 'DIM'})
    dim.render()
    make('dimension_on_part', d, (500, 400), 'a dimension across the plate is named and does not stop the nest', layers={'CUT': 'cut', 'DIM': 'mark'}, left_out=[dim.dimension.dxf.handle])

    d = Drawing(CUT=1, MARK=5)
    o, h = d.rect(0, 0, 150, 100), d.m.add_hatch(dxfattribs={'layer': 'MARK'})
    h.paths.add_polyline_path([(30, 30), (60, 30), (60, 60), (30, 60)])
    make('hatch_in_part', d, (500, 400), 'a hatch on the plate, which v1 cannot carry', 'refuse', layers={'CUT': 'cut', 'MARK': 'mark'}, must_name=H(h), must_not_name=H(o))

    d = Drawing(CUT=1, MARK=5)
    x, y = 651234.5, 4207891.25
    d.part('plate', [d.loop(rounded(x, y, 160, 90, 10, 0, 25, 0), rng=random.Random(3)), d.circle(x + 40, y + 60, 9), d.m.add_ellipse((x + 110, y + 40), (20, 5), .5, dxfattribs={'layer': 'CUT'})],
           [d.text('far', x + 60, y + 20, turn=10)], holes=2)
    make('far_from_origin', d, (600, 400), 'the drawing lies 4,000 km from the origin, as survey drawings do', layers={'CUT': 'cut', 'MARK': 'mark'})


def reviewed():
    """What the window test and the code review of 29 Dec found missing."""
    def plate(d, x, y, w, h, *holes, number=None):
        c = [d.rect(x, y, w, h), *(d.circle(x + u, y + v, q) for u, v, q in holes)]
        d.part(number or 'plate', c, [d.text(number, x + 8, y + h - 12, height=6)] if number else [], holes=len(holes))

    def frame(d, x, y, w, h, lines, layer='FRAME'):
        """A frame with a title block in its lower right corner, as one outline each or as loose lines."""
        if lines:
            es = d.loop([(x, y), (x + w, y), (x + w, y + h), (x, y + h)], layer) + [d.line((x + w - 120, y), (x + w - 120, y + 40), layer), d.line((x + w - 120, y + 40), (x + w, y + 40), layer)]
        else:
            es = [d.rect(x, y, w, h, layer), d.rect(x + w - 120, y, 120, 40, layer)]
        return es + [d.line((x + w - 120, y + 20), (x + w, y + 20), layer), d.text('Workshop, 2 Jan 2027', x + w - 115, y + 26, layer), d.text('Scale 1:1', x + w - 115, y + 6, layer)]

    left = {'FRAME': 'leave', 'CUT': 'cut', 'MARK': 'mark'}
    for how in ('poly', 'lines'):
        d = Drawing(FRAME=8, CUT=1, MARK=5)
        plate(d, 0, 0, 160, 90, (25, 25, 8), (120, 50, 12), number='P-1')
        frame(d, -80, -100, 420, 297, how == 'lines')
        make(f'frame_one_{how}', d, (500, 400), 'a drawing frame with a title block round one plate with two holes: the frame is no part and the holes are none either', layers=left, guess=ask('FRAME'))

        d, r = Drawing(FRAME=8, CUT=1, MARK=5), random.Random(30)
        for i in range(30):
            w, h = r.randrange(60, 111, 5), r.randrange(40, 76, 5)
            plate(d, i % 6 * 130, i // 6 * 100, w, h, *[(12, 10, 4), (w - 12, 12, 5), (w / 2, h / 2, 6)][:1 + i % 3], number=f'N{i + 1}')
        frame(d, -40, -80, 860, 600, how == 'lines')
        make(f'frame_thirty_{how}', d, (800, 600), 'a drawing frame with a title block round thirty plates with one to three holes', layers=left, gap=3, copies=2, seconds=30, guess=ask('FRAME'))

    d = Drawing(FRAME=8, CUT=1, MARK=5)
    plate(d, 0, 0, 160, 90, (25, 25, 8), (120, 50, 12), number='P-1')
    d.rect(-90, -110, 440, 317, 'FRAME')
    frame(d, -80, -100, 420, 297, False)
    make('frame_double', d, (500, 400), 'the paper edge round the frame round one plate, both left out: the inner one is not the outermost of the drawing, so stop and name the layer', 'refuse', layers=left,
         must_name_one_of=[['layer:FRAME']])

    for name, chosen, why in (('frame_not_selected', False, 'the frame round the plate is not selected: that does not leave it out'),
                              ('frame_as_mark', True, 'the person has set the layer of the frame to Mark: that does not leave it out')):
        d = Drawing(FRAME=8, CUT=1, MARK=5)
        plate(d, 0, 0, 160, 90, (25, 25, 8), (120, 50, 12), number='P-1')
        mine = H(*d.m)
        frame(d, -80, -100, 420, 297, False)
        make(name, d, (500, 400), why + '; only Leave out does, so stop and name the layer', 'refuse', layers={'CUT': 'cut', 'MARK': 'mark', **({'FRAME': 'mark'} if chosen else {})},
             select=None if chosen else mine, must_name_one_of=[['layer:FRAME']])

    d = Drawing(CUT=1, MARK=5)
    for i in range(4):
        plate(d, i * 130, 0, 100 + 5 * i, 60, (15, 15, 5), (80, 30, 8), number=f'Q{i + 1}')
    d.rect(-30, -60, 580, 160), d.text('Four plates', 380, -50)
    make('frame_on_cut', d, (500, 400), 'a frame on the very layer of the plates, selected with them: their holes lie in what looks like holes of the frame', 'refuse',
         layers={'CUT': 'cut', 'MARK': 'mark'}, must_name_one_of=[H(*d.m.query('CIRCLE'))])

    for layer in ('FRAME', '0'):  # nothing but its layer tells it from a plate with four windows
        d = Drawing(CUT=1, MARK=5, **({'FRAME': 8} if layer == 'FRAME' else {}))
        for i in range(4):
            plate(d, i % 2 * 200, i // 2 * 120, 150 - 10 * i, 60 + 10 * i, number=f'B{i + 1}')
        d.rect(-30, -40, 420, 290, layer), d.text('Four blanks', 250, -30, layer)
        make(f'frame_blank_{layer.lower()}', d, (500, 400), f'a frame on layer {layer} round four plates without holes', layers={'CUT': 'cut', 'MARK': 'mark', layer: 'leave'}, guess=ask(layer))

    for name, plates, holes, only_plates, why in (
            ('frame_and_plates_on_0', '0', 'HOLES', False, 'frame and plates on layer 0, which is left out, the holes on a Cut layer: the holes must not be nested'),
            ('frame_and_holes_on_0', 'CUT', '0', False, 'frame and holes on layer 0, which is left out: the plates must not go without their holes'),
            ('frame_and_holes_on_0_unselected', 'CUT', '0', True, 'the same with only the plates selected')):
        d = Drawing(MARK=5, **{l: 1 for l in (plates, holes) if l != '0'})
        d.rect(-30, -60, 580, 160, '0')
        ps = [d.rect(i * 130, 0, 100 + 5 * i, 60, plates) for i in range(4)]
        hs = [d.circle(i * 130 + u, v, q, holes) for i in range(4) for u, v, q in ((15, 15, 5), (80, 30, 8))]
        make(name, d, (500, 400), why, 'refuse', layers={'0': 'leave', plates if plates != '0' else holes: 'cut'}, select=H(*ps) if only_plates else None, must_name_one_of=[['layer:0']],
             guess=ask('0') if plates == '0' else ask('0', 'CUT', handles=H(*hs)))

    d = Drawing(PLATE=7, HOLES=1)
    o = d.poly([(-160, 0), (0, 0), (0, 60), (-40, 90), (-160, 90)], 'PLATE', extrusion=(0, 0, -1))
    d.circle(30, 25, 8, 'HOLES'), d.circle(120, 50, 12, 'HOLES')
    make('mirrored_plate_left_out', d, (500, 400), 'the plate is mirrored, which v1 cannot carry, and its layer is left out: its holes must not be nested instead', 'refuse', layers={'PLATE': 'leave', 'HOLES': 'cut'},
         must_name_one_of=[['layer:PLATE', *H(o)]])

    bores = [(20, 20), (100, 20), (20, 70)]
    for name, layer in (('countersunk', 'CSK'), ('countersunk_on_cut', 'CUT')):
        d = Drawing(CUT=1, BEND=5, **({'CSK': 4} if layer == 'CSK' else {}))
        cut = [d.poly([(0, 0), (130, 0), (130, 40), (40, 40), (40, 95), (0, 95)])] + [d.circle(x, y, 3) for x, y in bores]
        sinks = [d.circle(x, y, 6, layer) for x, y in bores]
        d.part('bracket', cut, sinks + [d.line((60, 0), (60, 40), 'BEND')], holes=3)
        if layer == 'CSK':
            make(name, d, (400, 300), 'a bracket with three countersunk holes, the countersinks on a Mark layer', layers={'CUT': 'cut', 'CSK': 'mark', 'BEND': 'mark'}, guess=ask('CUT', 'CSK'))
        else:
            make(name, d, (400, 300), 'the same with the countersinks on the Cut layer: each bore lies in a hole', 'refuse', layers={'CUT': 'cut', 'BEND': 'mark'}, must_name_one_of=[H(*cut[1:])])

    d = Drawing(CUT=1, BEND=5)
    o = d.poly([(20, 0), (180, 0), (180, 20), (200, 20), (200, 120), (180, 120), (180, 145), (20, 145), (20, 120), (0, 120), (0, 20), (20, 20)])
    d.part('tray', [o, d.circle(60, 50, 10)], d.loop([(20, 20), (180, 20), (180, 120), (20, 120)], 'BEND'), holes=1)
    make('tray', d, (600, 400), 'a tray whose four bend lines meet and close round its bottom, with a drain hole in it: they are no outline to cut', layers={'CUT': 'cut', 'BEND': 'mark'}, guess=ask('CUT', 'BEND'))

    for name, role in (('sign_engraved', 'mark'), ('sign_cut', 'cut')):
        d = Drawing(PLATE=7, LETTERS=1)
        o = d.poly(rounded(0, 0, 260, 90, 10, 10, 0, 10), 'PLATE')
        letters = [d.poly([(20, 15), (32, 15), (37, 30), (53, 30), (58, 15), (70, 15), (50, 75), (40, 75)], 'LETTERS'), d.poly([(85, 15), (120, 15), (125, 30, .8), (120, 46, .8), (118, 75), (85, 75)], 'LETTERS'), d.circle(170, 45, 30, 'LETTERS'), d.rect(215, 15, 10, 60, 'LETTERS')]
        counters = [d.poly([(41, 42), (49, 42), (45, 58)], 'LETTERS'), d.rect(97, 25, 15, 14, 'LETTERS'), d.rect(97, 50, 13, 14, 'LETTERS'), d.circle(170, 45, 18, 'LETTERS')]
        d.part('sign', [o], letters + counters)
        if role == 'mark':
            make(name, d, (600, 400), 'a sign on a layer of its own with the letters A B O I, engraved: letters and counters go with it as marks', layers={'PLATE': 'cut', 'LETTERS': role}, guess=ask('PLATE'))
        else:
            make(name, d, (600, 400), 'the same with the letters cut through: the counters lie in holes and would fall out', 'refuse', layers={'PLATE': 'cut', 'LETTERS': role}, must_name_one_of=[H(*counters)], guess=ask('PLATE'))

    d = Drawing(CUT=1, GROOVE=3)
    d.part('cover', [d.poly(rounded(0, 0, 180, 120, 12, 12, 0, 12)), d.circle(70, 60, 15), *(d.circle(x, y, 4) for x, y in ((10, 60), (170, 60), (90, 9)))],
           [d.poly(rounded(20, 18, 140, 84, 20, 20, 20, 20), 'GROOVE'), d.poly(rounded(26, 24, 128, 72, 14, 14, 14, 14), 'GROOVE')], holes=4)
    make('cover_groove', d, (500, 400), 'a cover plate with a groove for a seal, drawn as two outlines round its bore: the groove is no cut', layers={'CUT': 'cut', 'GROOVE': 'mark'}, guess=ask('CUT', 'GROOVE'))

    for name, unit, k, sheet, gap, margin in (('far_metres', 6, .001, (1.5, 1), .002, .005), ('far_millimetres', 4, 1, (600, 400), 2, 5)):
        d, x, y = Drawing(unit, CUT=1, MARK=5), 3500000.25, 5800000.5
        d.part('plate', [d.poly([(x + u * k, y + v * k, *b) for u, v, *b in rounded(0, 0, 160, 90, 10, 0, 25, 0)]), d.circle(x + 40 * k, y + 60 * k, 9 * k), d.poly([(x + u * k, y + v * k, *b) for u, v, *b in slot(110, 35, 50, 10, 20)])],
               [d.text('GK 3', x + 20 * k, y + 25 * k, height=8 * k, turn=10)], holes=2)
        make(name, d, sheet, f'a plate of 160 x 90 mm at 3,500,000 / 5,800,000 {name[4:]}', layers={'CUT': 'cut', 'MARK': 'mark'}, gap=gap, margin=margin)

    d = Drawing(OUTER=1, THREAD=5, HOLES=3)
    at = [(20, 20), (140, 20), (20, 80), (120, 60)]
    d.part('plate', [d.rect(0, 0, 160, 100, 'OUTER'), [d.circle(x, y, 4, 'HOLES') for x, y in at]], [d.circle(x, y, 5, 'THREAD') for x, y in at], holes=4)
    make('threads', d, (500, 400), 'four threaded holes, a circle on a Mark layer round each: outlines of three layers, one round the other', layers={'OUTER': 'cut', 'THREAD': 'mark', 'HOLES': 'cut'}, guess=ask('OUTER', 'THREAD'))

    for name, chosen in (('hole_on_nest_layer', True), ('hole_on_nest_layer_unselected', False)):
        d = Drawing(CUT=1, NEST_CUT=1)
        o, a, b = d.rect(0, 0, 120, 70), d.circle(20, 20, 6), d.circle(90, 45, 9, 'NEST_CUT')
        make(name, d, (400, 300), f'a hole on a layer NEST_CUT, {"" if chosen else "not "}selected: such objects are never input, but this one lies in the plate', 'refuse', select=H(o, a) + (H(b) if chosen else []),
             must_name=H(b), must_not_name=H(o, a))

    d = Drawing(CUT=1, MARK=5)
    d.rect(0, 0, 400, 300), d.rect(30, 30, 340, 240), d.text('SURROUND 7', 60, 235)
    i = d.poly([(80, 60), (280, 60), (280, 130), (220, 180), (80, 180)])
    d.circle(110, 90, 10), d.text('IN-7', 150, 100)
    make('name_in_opening', d, (900, 400), 'a part shaped like a frame, its name written in its opening, and a plate drawn there: the plate lies in a hole', 'refuse', layers={'CUT': 'cut', 'MARK': 'mark'}, copies=2, must_name=H(i))

    d = Drawing(OUTLINE=7, CUT=1)
    ls = [d.line(p, q, 'OUTLINE') for p, q in (((0, 0), (150, 0)), ((150, 0), (150, 80)), ((150, 80), (0, 80)), ((0, 80), (0, .2)))]
    hs = [d.circle(30, 30, 9), d.circle(110, 50, 14)]
    ok = [d.rect(0, 120, 90, 60), d.circle(20, 140, 5)]
    make('gap_own_layer', d, (400, 300), 'an outline with a gap of 0.2 mm on a layer of its own, its holes on the layer of a sound plate: its holes must not become parts', 'refuse', layers={'OUTLINE': 'cut', 'CUT': 'cut'},
         must_name=H(ls[0], ls[3]), must_not_name=H(*ok), guess=ask('OUTLINE', handles=H(ls[0], ls[3])))

    d = Drawing(CUT=1, MARK=5)
    o = d.poly([(0, 0), (200, 0), (200, 80), (150, 120), (0, 120)])
    b, u, s = d.text('BACKWARD', 100, 90, text_generation_flag=2), d.text('UPSIDE DOWN', 20, 60, turn=20, text_generation_flag=4), d.text('SLANTED', 20, 20, oblique=15)
    d.part('plate', [o], [b, u, s])
    make('text_backward', d, (600, 400), 'a backward, an upside-down and a slanted text: they arrive as they were, or the nest stops and names one of the first two (a slanted one alone is in text_kinds, and nests)', 'either',
         layers={'CUT': 'cut', 'MARK': 'mark'}, must_name_one_of=[H(b, u)], must_not_name=H(o, s))

    d = Drawing(CUT=1, MARK=5)
    d.part('tag', [d.poly([(0, 0), (80, 0), (80, 20), (70, 30), (0, 30)]), d.circle(10, 10, 3)], [d.text('DWG-2026-1229-A-0004711', 20, 11)], holes=1)
    d.part('next', [d.rect(95, 0, 70, 50)])
    make('long_number', d, (400, 300), 'a part number whose text runs out of its part and over the next one: it belongs to the part that holds its beginning', layers={'CUT': 'cut', 'MARK': 'mark'})

    d = Drawing(0, CUT=1)
    d.part('plate', [d.poly(rounded(0, 0, 6, 4, .5, 0, 1, 0)), d.circle(1.5, 2.5, .3)], holes=1)
    make('no_units_inches', d, (48, 24), 'the drawing names no unit; the person answers inches', gap=.125, margin=.25, extra={'units_answer': 'in'})


def asking():
    """Pockets and outlines that don't close: what can be read in two ways is asked, and what can't is not."""
    def all_of(*groups):
        return {'outcome': 'refuse', 'must_name': [], 'must_name_one_of': [list(g) for g in groups], 'why': 'the plugin must ask what each of these layers is'}

    def sound(d, x, layer, holes):
        d.part('sound', [d.rect(x, 0, 90, 60, layer), d.circle(x + 20, 20, 5, holes)], holes=1)

    for name, holes, pockets, guess in (('pocket_named', 'HOLES', 'POCKET', ask('PLATE')), ('pocket_plain', 'L1', 'L2', all_of(['layer:PLATE'], ['layer:L1'], ['layer:L2']))):
        d = Drawing(PLATE=7, **{holes: 1, pockets: 4})
        o, hs = d.rect(0, 0, 200, 120, 'PLATE'), [d.circle(20, 20, 5, holes), d.circle(180, 100, 5, holes)]
        d.part('plate', [o, hs], [d.poly(rounded(60, 30, 90, 60, 8, 8, 8, 8), pockets)], holes=2)
        make(name, d, (600, 400), f'two holes on {holes} and a pocket on {pockets}, which only goes along as a mark', layers={'PLATE': 'cut', holes: 'cut', pockets: 'mark'}, guess=guess)

    corners = {'corners_missing': [((14, 0), (186, 0)), ((200, 14), (200, 106)), ((186, 120), (14, 120)), ((0, 106), (0, 14))],
               'side_missing': [((0, 0), (200, 0)), ((200, 0), (200, 120)), ((0, 120), (0, 0))]}
    for name, sides in corners.items():
        for end, role in (('', 'cut'), ('_as_mark', 'mark')):
            d = Drawing(PLATE=7, CUT=1)
            ls = [d.line(a, b, 'PLATE') for a, b in sides]
            d.circle(40, 40, 8), d.circle(150, 70, 14)
            sound(d, 260, 'CUT', 'CUT')
            make(name + end, d, (600, 400), f'an outline that does not close ({name.replace("_", " ")}), set to {role}: its two holes must not be nested as discs', 'refuse', layers={'PLATE': role, 'CUT': 'cut'},
                 must_name_one_of=[['layer:PLATE', *H(*ls)]], guess=ask('PLATE', handles=H(*ls)))

    d = Drawing(FRAME=8, CUT=1)
    for i in range(3):
        d.part(f'B{i + 1}', [d.rect(i * 130, 0, 100, 60 + 5 * i), d.circle(i * 130 + 30, 30, 6)], holes=1)
    a, b, x, y, g = -30, -50, 400, 110, 20
    [d.line(p, q, 'FRAME') for p, q in (((a + g, b), (x - g, b)), ((x, b + g), (x, y - g)), ((x - g, y), (a + g, y)), ((a, y - g), (a, b + g)))]
    make('frame_corners_missing', d, (500, 400), 'a frame of four lines that do not meet, round three plates, left out by the person', layers={'FRAME': 'leave', 'CUT': 'cut'}, guess=ask('FRAME'))

    d = Drawing(CUT=1, DIM=3, CENTER=5, TITLE=8)
    hs = [(40, 40, 10), (150, 70, 14)]
    centre = [d.line(p, q, 'CENTER') for x, y, r in hs for p, q in (((x - r - 4, y), (x + r + 4, y)), ((x, y - r - 4), (x, y + r + 4)))]
    d.part('plate', [d.rect(0, 0, 200, 120), [d.circle(*h) for h in hs]], centre, holes=2)
    dims = [d.line(p, q, 'DIM') for p, q in (((0, -3), (0, -22)), ((200, -3), (200, -22)), ((0, -18), (200, -18)), ((-3, 0), (-22, 0)), ((-3, 120), (-22, 120)), ((-18, 0), (-18, 120)))]
    title = [d.line(p, q, 'TITLE') for p, q in (((240, 0), (360, 0)), ((240, 0), (240, 40)), ((240, 20), (360, 20)))]
    make('dimensions_two_sides', d, (600, 400), 'exploded dimensions on two sides, centre lines through the holes and the lines of a title block beside the plate: nothing goes round it, so nothing is asked',
         layers={'CUT': 'cut', 'DIM': 'mark', 'CENTER': 'mark', 'TITLE': 'mark'}, left_out=H(*dims, *title), guess={'outcome': 'nest'})


def dimensioned():
    """Dimensions taken apart to lines, with and without a frame, and shapes on a second layer in a part whose holes are on its own."""
    def sheet(d, nx, ny, dims, frame):
        """Plates with a hole each, its distance from the left and from below drawn as plain lines."""
        for i in range(nx * ny):
            x, y = 150 * (i % nx), 110 * (i // nx)
            d.part(f'P{i + 1}', [d.rect(x, y, 120, 80), d.circle(x + 90, y + 60, 5 + i / 2)], holes=1)
            for p, q in (((x, y - 10), (x + 90, y - 10)), ((x, y - 11), (x, y - 2)), ((x + 90, y - 11), (x + 90, y - 2)), ((x - 10, y), (x - 10, y + 60)), ((x - 11, y), (x - 2, y)), ((x - 11, y + 60), (x - 2, y + 60))):
                d.line(p, q, dims)
        if frame:
            d.rect(-60, -60, 150 * nx + 100, 110 * ny + 100, 'FRAME')

    for name, nx, ny, dims, frame, role in (('framed_dimensions', 2, 2, 'DIM', True, 'mark'), ('framed_dimensions_left', 2, 2, 'DIM', True, 'leave'), ('framed_dimensions_plain', 3, 2, 'A1', True, 'leave'), ('dimensions_many', 4, 3, 'A1', False, 'leave')):
        d = Drawing(CUT=1, **{dims: 3}, **({'FRAME': 8} if frame else {}))
        sheet(d, nx, ny, dims, frame)
        lines = [e for e in d.m if e.dxf.layer == dims]
        make(name, d, (900, 600), f'{nx * ny} plates, their dimensions as lines on {dims}, set to {role}' + (', in a frame that is left out' if frame else '') + ': all of them are nested',
             layers={'CUT': 'cut', dims: role, **({'FRAME': 'leave'} if frame else {})}, copies=2, left_out=H(*lines) if role == 'mark' else [], guess=ask('FRAME', dims) if frame else None)

    d = Drawing(CUT=1, A1=3, FRAME=8)
    sheet(d, 2, 2, 'A1', False)
    for e in [e for e in d.m if e.dxf.layer == 'A1']:
        d.m.delete_entity(e)
    [d.line(p, q, 'A1') for p, q in (((0, -20), (270, -20)), ((290, 0), (290, 190)), ((0, 210), (270, 210)), ((-20, 0), (-20, 190)))]
    d.rect(-60, -60, 400, 320, 'FRAME')
    make('framed_overall', d, (900, 600), 'overall sizes on all four sides of a group, in a frame: both layers left out', layers={'CUT': 'cut', 'A1': 'leave', 'FRAME': 'leave'}, guess=ask('FRAME', 'A1'))

    for name, inner in (('pocket_beside_own_holes', 'A'), ('kiss_cut', 'KISS CUT')):
        d = Drawing(**{inner: 4, 'HOLES': 1})
        holes = '0' if inner == 'A' else 'HOLES'
        d.part('plate', [d.rect(0, 0, 400, 200, '0'), d.circle(20, 20, 5, holes), d.circle(380, 180, 5, holes)], [d.rect(100, 40, 200, 120, inner)], holes=2)
        d.part('small', [d.rect(450, 0, 80, 60, '0')])
        layers = {'0': 'cut', inner: 'mark', **({'HOLES': 'cut'} if holes == 'HOLES' else {})}
        make(name, d, (450, 400), f'a closed shape on {inner} that is not cut through: the small plate must not land inside it', layers=layers, copies=1,
             guess={'outcome': 'refuse', 'must_name': [], 'must_name_one_of': [['layer:0'], ['layer:' + inner]], 'why': f'the plugin must ask what {inner} is'})

    d = Drawing(CUT=1, POCKET=4)
    d.part('front', [d.rect(0, 0, 200, 150)])
    d.part('pocket A', [d.poly(rounded(240, 0, 90, 80, 10, 10, 0, 0), 'POCKET')])
    d.part('pocket B', [d.rect(240, 100, 90, 40, 'POCKET')])
    make('pocket_pieces', d, (600, 400), 'pieces of a bag, two of them called POCKET: they are parts and none stays behind', layers={'CUT': 'cut', 'POCKET': 'cut'}, guess={'outcome': 'nest'})


def named_like_dimensions():
    """Plates of lines on a layer whose name can mean dimensions, plates whose lines all but meet, and real dimensions with arrows."""
    def box(d, x, y, w, h, layer, gap=0.0):
        q = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
        step = lambda a, b: tuple((n > m) - (n < m) for m, n in zip(a, b))
        return [d.line(tuple(m + gap / 2 * s for m, s in zip(a, step(a, b))), tuple(n - gap / 2 * s for n, s in zip(b, step(a, b))), layer) for a, b in zip(q, q[1:] + q[:1])]

    for name, chosen in (('side_named_cote', True), ('side_named_cote_not_selected', False)):
        d = Drawing(**{'COTE GAUCHE': 1, 'TROUS': 3, 'DESSUS': 5})
        side = box(d, 0, 0, 600, 400, 'COTE GAUCHE')
        d.part('side', [side, [d.circle(x, y, 17.5, 'TROUS') for x in (60, 540) for y in (60, 340)]], holes=4)
        d.part('top', [d.rect(700, 0, 500, 300, 'DESSUS')])
        if chosen:
            make(name, d, (1300, 900), 'COTE GAUCHE is the left side of a cupboard, drawn as four lines: a plate with four holes, and no dimension', layers={'COTE GAUCHE': 'cut', 'TROUS': 'cut', 'DESSUS': 'cut'}, copies=1, guess=ask('COTE GAUCHE', handles=H(*side)))
        else:
            make(name, d, (1300, 900), 'the four lines of the plate are not selected: its holes must not be nested as discs', 'refuse', layers={'TROUS': 'cut', 'DESSUS': 'cut'}, copies=1,
                 select=[e.dxf.handle for e in d.m if e not in side], must_name_one_of=[['layer:COTE GAUCHE', *H(*side)]])

    d = Drawing(HOLES=1)
    lines = box(d, -40, -40, 700, 220, '0')
    for i in range(3):
        lines += box(d, 210 * i, 0, 180, 120, '0', gap=.02)
        d.circle(210 * i + 30, 30, 8, 'HOLES'), d.circle(210 * i + 150, 90, 8, 'HOLES')
    make('frame_and_plates_that_all_but_meet', d, (900, 600), 'the frame and three plates on layer 0, the ends of the plates 0.02 mm apart: leaving out layer 0 leaves the plates out too, so their holes must not be nested as discs', 'refuse',
         layers={'0': 'leave', 'HOLES': 'cut'}, must_name_one_of=[['layer:0', *H(*lines)]], guess=ask('0', handles=H(*lines)))

    d = Drawing(CUT=1, DIM=3)
    for i in range(4):
        x, y = 170 * (i % 2), 130 * (i // 2)
        d.part(f'P{i + 1}', [d.rect(x, y, 120, 80), d.circle(x + 90, y + 60, 5 + i)], holes=1)
        for a, b, u in (((x, y - 12), (x + 120, y - 12), (1, 0)), ((x - 12, y), (x - 12, y + 80), (0, 1))):
            v = (u[1], u[0])
            d.line(a, b, 'DIM')
            for tip, s in ((a, 1), (b, -1)):
                q = [tip] + [(tip[0] + 5 * s * u[0] + k * v[0], tip[1] + 5 * s * u[1] + k * v[1]) for k in (.9, -.9)]
                [d.line(m, n, 'DIM') for m, n in zip(q, q[1:] + q[:1])]
                d.line((tip[0] - 3 * v[0], tip[1] - 3 * v[1]), (tip[0] + 9 * v[0], tip[1] + 9 * v[1]), 'DIM')
    dims = [e for e in d.m if e.dxf.layer == 'DIM']
    make('dimension_arrows', d, (700, 500), 'dimensions taken apart, with arrows of three lines each: four plates, and the arrows are neither plates nor holes', layers={'CUT': 'cut', 'DIM': 'leave'}, copies=2)


def neighbours():
    """Some plates picked out of a drawing of many, and drawing sheets: what belongs to the others, or to the sheet, doesn't get in the way."""
    for name, own in (('picked_between_bends', False), ('picked_with_own_bends', True)):
        d = Drawing(CUT=1, BEND=5)
        for y in (0, 400):
            d.rect(0, y, 2000, 160), d.line((0, y + 40), (2000, y + 40), 'BEND'), d.line((0, y + 120), (2000, y + 120), 'BEND')
        picked = []
        for i in range(5):
            x = 700 + 130 * i
            picked += d.part(f'P{i + 1}', [d.rect(x, 230, 100, 100), d.circle(x + 50, 280, 6 + i)], [d.line((x, 250), (x + 100, 250), 'BEND')] if own else [], holes=1)
        make(name, d, (700, 400), 'five small plates picked between two long channels with bend lines: the channels are none of their business', layers={'CUT': 'cut', **({'BEND': 'mark'} if own else {})},
             select=picked, copies=2, guess={'outcome': 'nest'})

    d = Drawing(CUT=1, BEND=5)
    for i in range(9):
        x, y = 250 * (i % 3), 150 * (i // 3)
        tray = [d.rect(x, y, 200, 100), d.circle(x + 100, y + 50, 8)], [d.line((x + 20, y), (x + 20, y + 100), 'BEND'), d.line((x, y + 20), (x + 200, y + 20), 'BEND')]
        if i == 4:
            picked = d.part('tray', *tray, holes=1)
    make('picked_middle_of_nine', d, (600, 400), 'the middle one of nine trays with two bend lines each', layers={'CUT': 'cut', 'BEND': 'mark'}, select=picked, guess={'outcome': 'nest'})

    def sizes(d, x, y, w, h, layer):
        """Sizes below and at the left, taken apart to lines."""
        for p, q in (((x, y - 10), (x + w, y - 10)), ((x, y - 2), (x, y - 11)), ((x + w, y - 2), (x + w, y - 11)), ((x - 10, y), (x - 10, y + h)), ((x - 2, y), (x - 11, y)), ((x - 2, y + h), (x - 11, y + h))):
            d.line(p, q, layer)

    d = Drawing(CUT=1, A1=3)
    for i in range(9):
        x, y = 160 * (i % 3), 120 * (i // 3)
        plate = [d.rect(x, y, 120, 80), d.circle(x + 90, y + 60, 6)]
        sizes(d, x, y, 120, 80, 'A1')
        if i == 4:
            picked = d.part('plate', plate, holes=1)
    make('picked_among_dimensions', d, (500, 300), 'one of nine plates with their sizes as plain lines on A1, which are not selected', select=picked, guess={'outcome': 'nest'})

    for name, gap in (('picked_in_open_frame', 20), ('picked_in_frame', 0)):
        d = Drawing(CUT=1, FRAME=8)
        picked = []
        for i in range(3):
            picked += d.part(f'P{i + 1}', [d.rect(150 * i, 0, 100, 60), d.circle(150 * i + 30, 30, 5 + i)], holes=1)
        a, b, x, y = -100, -100, 600, 300
        sides = [d.line(p, q, 'FRAME') for p, q in (((a + gap, b), (x - gap, b)), ((x, b + gap), (x, y - gap)), ((x - gap, y), (a + gap, y)), ((a, y - gap), (a, b + gap)))]
        if gap:
            make(name, d, (500, 300), 'three plates in a frame of four lines with open corners; the frame is not selected', select=picked, guess={'outcome': 'nest'})
        else:
            make(name, d, (500, 300), 'the same with a frame that closes: it may be a plate, so the panel must offer its layer, and left out it is out of the way', layers={'CUT': 'cut', 'FRAME': 'leave'}, select=picked,
                 guess={'outcome': 'refuse', 'must_name': [], 'must_name_one_of': [['layer:FRAME', *H(*sides)]]})

    d = Drawing(PLATE=7, HOLES=1)
    for p, q in (((14, 0), (186, 0)), ((200, 14), (200, 106)), ((186, 120), (14, 120)), ((0, 106), (0, 14))):
        d.line(p, q, 'PLATE')
    picked = d.part('disc 1', [d.circle(40, 40, 8, 'HOLES')]) + d.part('disc 2', [d.circle(150, 70, 14, 'HOLES')]) + d.part('sound', [d.rect(260, 0, 90, 60, 'HOLES'), d.circle(280, 20, 5, 'HOLES')], holes=1)
    make('holes_without_their_plate', d, (600, 400), 'two circles are selected and the four lines round them are not: two discs, or the holes of a plate that was forgotten? It must be said before anything is placed', layers={'HOLES': 'cut'},
         select=picked, must_say=['2 parts lie inside lines on layer PLATE that are not selected'], guess={'outcome': 'nest'})

    def corners(d, w, h, gap):
        """A plate of four lines on PLATE whose corners are open."""
        return [d.line(p, q, 'PLATE') for p, q in (((gap, 0), (w - gap, 0)), ((w, gap), (w, h - gap)), ((w - gap, h), (gap, h)), ((0, h - gap), (0, gap)))]

    def plate(gap):
        d = Drawing(PLATE=7, HOLES=1, OTHER=3)
        picked = H(*corners(d, 600, 300, gap))
        for i, c in enumerate(((60, 60), (540, 60), (300, 250))):
            picked += d.part(f'disc {i + 1}', [d.circle(*c, 10, 'HOLES')])
        return d, picked

    d, picked = plate(12)
    d.circle(0, 0, 45, 'OTHER')
    make('detail_over_a_corner', d, (400, 300), 'a plate of four lines whose corners are open by 12, and its holes. The circle of a detail, not selected, lies over one corner. Asked about; and left out by mistake, it is told before anything is placed',
         layers={'PLATE': 'leave', 'HOLES': 'cut'}, select=picked, must_say=['3 parts lie inside lines on layer PLATE that are left out'],
         guess={'outcome': 'either', 'must_name': [], 'must_name_one_of': [['layer:PLATE']], 'must_say': ['lie inside lines on layer PLATE']})

    d, picked = plate(12)
    d.rect(-570, 0, 600, 300, 'OTHER'), d.rect(570, 0, 600, 300, 'OTHER')
    make('plates_over_two_sides', d, (400, 300), 'the same plate in a row of plates that lap over each other: both short sides lie in the plates beside it, which are not selected',
         layers={'PLATE': 'leave', 'HOLES': 'cut'}, select=picked, must_say=['3 parts lie inside lines on layer PLATE that are left out'],
         guess={'outcome': 'either', 'must_name': [], 'must_name_one_of': [['layer:PLATE']], 'must_say': ['lie inside lines on layer PLATE']})

    d, picked = plate(.6)
    d.line((0, -.5), (0, -17), 'OTHER'), d.line((600, -.5), (600, -17), 'OTHER'), d.line((0, -15), (600, -15), 'OTHER')
    make('dimension_at_a_corner', d, (400, 300), 'the same with corners open by 0.6, and a dimension that is not selected begins at two of them: as marks the sides would leave three discs', 'refuse', layers={'PLATE': 'mark', 'HOLES': 'cut'}, select=picked,
         must_name_one_of=[['layer:PLATE']], guess=ask('PLATE'))

    d = Drawing(PLATE=7, CUT=1)
    corners(d, 600, 300, 12)
    picked = [h for i, x in enumerate((100, 350)) for h in d.part(f'figure {i + 1}', [d.rect(x, 60, 100, 180), d.rect(x + 25, 80, 50, 50), d.rect(x + 25, 170, 50, 50)], holes=2)]
    make('figures_without_their_plate', d, (600, 400), 'the house number 88 is selected and the plate that it is cut from is not: each 8 has two holes of its own, and may still be one', layers={'CUT': 'cut'}, select=picked,
         must_say=['2 parts lie inside lines on layer PLATE that are not selected'], guess={'outcome': 'nest'})

    for name, border in (('sheet_with_strips', 'BORDER'), ('sheet_with_border_apart', 'FRAME')):
        d = Drawing(CUT=1, BORDER=8, **({} if border == 'BORDER' else {border: 8}))
        for i in range(6):
            x, y = 90 + 130 * (i % 3), 110 + 120 * (i // 3)
            d.part(f'P{i + 1}', [d.rect(x, y, 100, 60), d.circle(x + 30, y + 30, 5 + i)], holes=1)
        d.rect(0, 0, 574, 400, border)
        for p, q in (((0, 40), (574, 40)), ((0, 20), (574, 20)), ((200, 0), (200, 40)), ((400, 0), (400, 40)), ((0, 385), (574, 385)), ((0, 370), (574, 370))):
            d.line(p, q, 'BORDER')
        make(name, d, (500, 400), f'a drawing sheet with its border on {border}, a title strip and a revision strip, left out as the panel advises', layers={'CUT': 'cut', 'BORDER': 'leave', border: 'leave'}, copies=2, guess=ask(border))

    d = Drawing(CUT=1, HOLES=5, A1=3)
    for i in range(3):
        x = 280 * i
        holes = [(x + 40, 30), (x + 150, 90)]
        d.part(f'B{i + 1}', [d.rect(x, 0, 200, 120), [d.circle(*c, 8 + i / 2, 'HOLES') for c in holes]], holes=2)
        stroke = lambda u, v: d.line((u - 1.5, v - 1.5), (u + 1.5, v + 1.5), 'A1')  # as EXPLODE leaves it at each end
        for (px, py), at in [(holes[0], 10), (holes[1], 18), ((x + 200, 0), 26)]:
            d.line((x, -at), (px, -at), 'A1'), d.line((x, -.625), (x, -at - 1.25), 'A1'), d.line((px, py - .625), (px, -at - 1.25), 'A1'), stroke(x, -at), stroke(px, -at)
        for (px, py), at in [(holes[0], 10), (holes[1], 18), ((x, 120), 26)]:
            d.line((x - at, 0), (x - at, py), 'A1'), d.line((x - .625, 0), (x - at - 1.25, 0), 'A1'), d.line((px - .625, py), (x - at - 1.25, py), 'A1'), stroke(x - at, 0), stroke(x - at, py)
    make('dimensions_from_hole_middles', d, (700, 400), 'three brackets with their sizes and hole distances taken apart to lines on A1, measured from the middles of the holes: left out as the panel advises', layers={'CUT': 'cut', 'HOLES': 'cut', 'A1': 'leave'}, copies=2,
         guess=ask('CUT'))

    d = Drawing(CUT=1, NOTHING=3)
    d.part('plate', [d.rect(0, 0, 400, 300), d.circle(100, 100, 20, 'NOTHING'), d.circle(300, 200, 20, 'NOTHING')], holes=2)
    make('layer_without_a_name', d, (500, 400), 'two holes whose layer has an empty name, as some exporters write it', layers={'CUT': 'cut', '': 'cut'}, guess=ask('CUT'), extra={'nameless': 'NOTHING'})


def job32():
    """32 different parts as a workshop's drawing has them: frame, notes, part numbers, bend lines, holes and slots on layers of their own."""
    r = random.Random(259)
    d = Drawing(OUTLINE=7, HOLES=1, BEND={'color': 5, 'linetype': 'DASHED'}, NUMBERS={'color': 3}, FRAME=8)
    F = lambda a, b, step=5: r.randrange(a, b + 1, step)
    cut, num, bend = 'OUTLINE', 'NUMBERS', 'BEND'

    def plate():
        w, h = F(160, 360), F(100, 220)
        hs = [d.circle(x, y, 5.5, 'HOLES') for x, y in ((20, 20), (w - 20, 20), (20, h - 20))]
        return [d.poly(rounded(0, 0, w, h, F(5, 20), 0, F(10, 40), F(0, 10)), cut), hs, d.poly(slot(w * .55, h / 2, w * .3, 14, F(-20, 20)), 'HOLES')], [], 4, (30, h * .4)

    def bracket():
        w, h, n = F(120, 260), F(90, 160), F(15, 30)
        o = d.poly([(0, 0), (w, 0), (w, h - n), (w - n, h - n), (w - n, h), (n, h), (n, h - n), (0, h - n)], cut)
        return [o, d.circle(w * .25, h * .3, 6, 'HOLES'), d.circle(w * .7, h * .3, 8, 'HOLES')], [d.line((0, h * .6), (w, h * .6), bend)] + ([d.line((w * .5, 0), (w * .5, h * .6), bend)] if w > 180 else []), 2, (15, h * .1)

    def flange():
        q, n = F(45, 110), r.choice((4, 5, 6, 8))
        hs = [d.circle(q * .75 * math.cos(math.tau * k / n), q * .75 * math.sin(math.tau * k / n), 5, 'HOLES') for k in range(n)]
        key = d.loop([(q * .4, -6), (q * .4 + 8, -6), (q * .4 + 8, 6), (q * .4, 6, 2 / 3), (-q * .4, 0, .9)][:4], 'HOLES') if n == 5 else [d.circle(0, 0, q * .4, 'HOLES')]
        return [d.circle(0, 0, q, cut), hs, key], [d.circle(0, 0, q * .75, bend)], n + 1, (-q * .3, q * .5)

    def gusset():
        w, h, c = F(110, 240), F(90, 200), F(10, 25)
        return [d.loop([(c, 0), (w, 0), (w, 20), (20, h, .15 if c > 15 else 0), (0, h), (0, c)], cut, r), d.circle(35, 35, 9, 'HOLES')], [], 1, (55, 12)

    def bar():
        w, h = F(260, 460), F(35, 60)
        return [d.loop(rounded(0, 0, w, h, h / 2, 0, h / 2, 0), cut, r), d.loop(slot(w * .3, h / 2, 60, 11), 'HOLES', r), d.poly(slot(w * .7, h / 2, 40, 9, 90 if h > 50 else 0), 'HOLES')], [], 2, (w * .45, h * .3)

    def channel():
        w, h, t = F(140, 220), F(120, 200), F(25, 45)
        return [d.poly([(0, 0), (w, 0), (w, h), (w - t, h), (w - t, t, -.4), (t, t + 10), (t, h * .8), (0, h * .8)], cut), d.circle(w - t / 2, h - 20, 6, 'HOLES')], [], 1, (20, 8)

    def cover():
        w, h = F(70, 120), F(40, 65)
        return [d.m.add_ellipse((0, 0), (w, 0), h / w, dxfattribs={'layer': cut}), d.m.add_ellipse((w * .3, 0), (0, h * .5), .6, dxfattribs={'layer': 'HOLES'})], [], 1, (-w * .7, -4)

    def cam():
        n, q = r.choice((6, 7)), F(50, 80)
        p = [(q * f * math.cos(math.tau * k / n), q * f * math.sin(math.tau * k / n)) for k, f in ((k, r.uniform(.8, 1.35)) for k in range(n))]
        e = d.m.add_spline(dxfattribs={'layer': cut, 'degree': 3, 'flags': 11})
        e.control_points, e.knots = p + p[:3], [i / n for i in range(n + 7)]
        return [e, d.circle(0, 0, 14, 'HOLES')], [], 1, (-30, 22)

    kinds = [plate] * 8 + [bracket] * 6 + [flange] * 4 + [gusset] * 4 + [bar] * 4 + [channel] * 2 + [cover] * 2 + [cam] * 2
    r.shuffle(kinds)
    flat = lambda x: [e for v in x for e in (flat(v) if isinstance(v, (list, tuple)) else [v])]
    for i, kind in enumerate(kinds):
        c, marks, holes, at = kind()
        marks = marks + [d.text(f'P-{i + 1:02}', *at, num, height=7)]
        turn = r.choice((0, 0, 0, 90, 180, 30, 72.5))
        for e in flat([c, marks]):
            e.transform(Matrix44.z_rotate(math.radians(turn)) @ Matrix44.translate(300 + i % 8 * 620, 300 + i // 8 * 620, 0))
        d.part(f'P-{i + 1:02}', c, marks, holes)
    left = [d.rect(-300, -300, 5300, 2900, 'FRAME'), d.text('Order 259: 2 of each, S235 3 mm', -280, -280, 'FRAME', 20), d.text('Nest with 3 mm gap', -280, -240, num, 20)]
    make('job32', d, (1500, 1000), '32 different parts, frame and title left out by their layer, one note on the layer of the part numbers but beside every part',
         layers={cut: 'cut', 'HOLES': 'cut', bend: 'mark', num: 'mark', 'FRAME': 'leave'}, gap=3, margin=8, copies=2, seconds=30, left_out=H(left[2]), guess=ask('FRAME', cut, bend))


def workshop():
    """One part of 2000 x 1400 and two dozen of about 40 on one large sheet."""
    d = Drawing(CUT=1, MARK=5)
    big = [d.poly([(0, 0), (2000, 0), (2000, 900), (1700, 1400), (0, 1400)]), d.poly(rounded(200, 200, 600, 700, 40, 40, 40, 40)), d.poly(slot(1300, 1100, 500, 120, 10)), d.circle(1500, 450, 180)]
    big += [d.circle(x, y, 11) for x in (60, 1000, 1940) for y in (60, 830)]
    d.part('frame', big, [d.text('FRAME 1', 900, 100, height=40)], holes=9)
    for i in range(24):
        x, y, k = 2200 + i % 6 * 80, i // 6 * 80, i % 4
        a, b = 36 + i % 7, 34 + i % 5
        if k == 0:
            c = [d.rect(x, y, a, b), d.circle(x + 10, y + 12, 4)]
        elif k == 1:
            c = [d.circle(x + 20, y + 20, a / 2), d.circle(x + 20 + i / 4, y + 20, 6)]
        elif k == 2:
            c = [d.loop([(x, y), (x + a, y), (x + a, y + 12), (x + 12, y + b), (x, y + b)], rng=random.Random(i)), d.circle(x + 9, y + 9, 3)]
        else:
            c = [d.poly(rounded(x, y, a, b, 5, 0, 12, 0)), d.poly(slot(x + 18, y + 14, 18, 5, 15))]
        d.part(f'S{i + 1}', c, [d.text(str(i + 1), x + 16, y + 21, height=4)], holes=1)
    make('workshop', d, (3000, 1500), 'one very large and 24 very small parts: all fit on one sheet, some may lie in the cutouts of the large one', layers={'CUT': 'cut', 'MARK': 'mark'}, gap=5, margin=10, copies=1, seconds=30, sheets=1)


def main(folder=OUT, names=()):
    ALL.clear()
    small()
    reviewed()
    asking()
    dimensioned()
    named_like_dimensions()
    neighbours()
    job32()
    workshop()
    os.makedirs(folder, exist_ok=True)
    for name, (doc, order, change) in ALL.items():
        if names and name not in names:
            continue
        path = os.path.join(folder, name + '.dxf')
        doc.saveas(path)
        if 'nameless' in order:  # ezdxf writes no empty name
            with open(path, encoding='utf-8', newline='') as f:
                head, rest = f.read().split('ENTITIES', 1)
            with open(path, 'w', encoding='utf-8', newline='') as f:
                f.write(head + 'ENTITIES' + re.sub(rf"(?m)^{order['nameless']}(?=\r?$)", '', rest))
        for end, o in (('.json', order), ('.guess.json', as_guess(doc, order, change))):
            with open(os.path.join(folder, name + end), 'w', encoding='utf-8', newline='\n') as f:
                json.dump(o, f, indent=1)
    return list(ALL)


if __name__ == '__main__':
    folder = sys.argv[1] if len(sys.argv) > 1 else OUT
    for n in main(folder, sys.argv[2:]):
        e = ALL[n][1]['expect']
        print(f"{n:29} {e['outcome']:7} parts {len(e['parts']):2}  {e['why']}")
    print(len(ALL), 'drawings in', folder)
