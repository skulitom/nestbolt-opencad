"""Our own reading of a drawing's curves, for the independent check. Shares no code with nest/, plugin/ or Nestbolt.

Every curve is a list of pieces; a piece answers "where are you at t, 0 to 1" from the exact formula of its DXF object.
Only the areas and distances (shapely) use chords, and those stay within CHORD of the true curve.
"""
import math
from types import SimpleNamespace

import numpy as np
from ezdxf import bbox, colors
from ezdxf.math import fit_points_to_cad_cv
from shapely.geometry import LineString, Point, Polygon
from shapely.prepared import prep

MM = {0: 1.0, 1: 25.4, 2: 304.8, 4: 1.0, 5: 10.0, 6: 1000.0}  # millimetres in one drawing unit, by $INSUNITS

# Tolerances, in millimetres (or degrees); the README says why these.
CHORD = 0.001   # farthest a chord may lie from its curve
JOIN = 0.01     # two ends this close are one corner
NEARLY = 1.0    # an outline open by less still counts as an outline when we ask what is a hole of what
TWIN = 1e-4     # a copy taken back must lie this close to its original
ANGLE = 1e-4    # degrees, for a text's rotation
ROOM = 0.01     # what a gap or a margin may fall short

CURVES = {'LINE', 'ARC', 'CIRCLE', 'ELLIPSE', 'LWPOLYLINE', 'POLYLINE', 'SPLINE'}
TEXTS = {'TEXT', 'MTEXT'}
NAMED_ONLY = {'DIMENSION', 'ARC_DIMENSION', 'LARGE_RADIAL_DIMENSION', 'LEADER', 'MULTILEADER', 'MLEADER'}  # never stop a nest


class Piece:
    """One smooth curve: at(ts) gives N x 3 world points. reach and sweep say how finely chords must be cut."""

    def __init__(self, at, reach=0.0, sweep=0.0, spans=0):
        self.at, self.reach, self.sweep, self.spans = at, reach, sweep, spans

    def flat(self, chord):
        if self.spans:
            n = 8 * self.spans
            while True:
                p = self.at(np.linspace(0, 1, 2 * n + 1))
                if n > 200000 or np.abs(p[1::2] - (p[:-1:2] + p[2::2]) / 2).max() < chord / 2:
                    return p
                n *= 2
        if not self.reach:
            return self.at(np.array([0.0, 1.0]))
        step = 2 * math.acos(max(0.0, 1 - min(chord / self.reach, 0.5)))
        return self.at(np.linspace(0, 1, max(2, math.ceil(abs(self.sweep) / step)) + 1))


def _line(p, q):
    p, q = np.array(p, float), np.array(q, float)
    return Piece(lambda t: p + np.outer(t, q - p))


def _oval(c, major, minor, a, sweep):
    c, u, v = (np.array(x, float) for x in (c, major, minor))
    return Piece(lambda t: c + np.outer(np.cos(a + sweep * t), u) + np.outer(np.sin(a + sweep * t), v), float(np.linalg.norm(u)), sweep)


def _bulge(p, q, b, z):
    dx, dy = q[0] - p[0], q[1] - p[1]
    if abs(b) < 1e-12 or math.hypot(dx, dy) < 1e-15:
        return _line((*p, z), (*q, z))
    k = (1 - b * b) / (4 * b)
    c = ((p[0] + q[0]) / 2 - dy * k, (p[1] + q[1]) / 2 + dx * k)
    r = math.hypot(p[0] - c[0], p[1] - c[1])
    return _oval((*c, z), (r, 0, 0), (0, r, 0), math.atan2(p[1] - c[1], p[0] - c[0]), 4 * math.atan(b))


def _spline(ctrl, degree, knots, weights):
    c = np.array([tuple(p) for p in ctrl], float)
    w = np.array(weights if len(weights) else np.ones(len(c)), float)
    h = np.column_stack([c * w[:, None], w])
    k, p, n = np.array(knots, float), degree, len(c)
    a, b = k[p], k[n]

    def at(t):  # de Boor, all t at once
        x = a + (b - a) * np.asarray(t, float)
        s = np.clip(np.searchsorted(k, x, 'right') - 1, p, n - 1)
        while True:  # never stand on an empty span
            empty = (k[s] == k[s + 1]) & (s > p)
            if not empty.any():
                break
            s = np.where(empty, s - 1, s)
        d = [h[s - p + j] for j in range(p + 1)]
        for r in range(1, p + 1):
            for j in range(p, r - 1, -1):
                lo, hi = k[s - p + j], k[s + 1 + j - r]
                f = np.where(hi > lo, (x - lo) / np.where(hi > lo, hi - lo, 1), 0)[:, None]
                d[j] = (1 - f) * d[j - 1] + f * d[j]
        return d[p][:, :3] / d[p][:, 3:]
    return Piece(at, spans=max(1, len(set(k[p:n + 1])) - 1))


def poly_vertices(e):
    """[(x, y, start width, end width, bulge)], closed, height of a flat polyline."""
    if e.dxftype() == 'LWPOLYLINE':
        cw = e.dxf.get('const_width', 0)
        return [(x, y, s or cw, t or cw, b) for x, y, s, t, b in e.get_points('xyseb')], bool(e.closed), e.dxf.get('elevation', 0.0)
    v = [v for v in e.vertices if not v.dxf.flags & 16]  # 16: a frame point of a fitted curve, not on it
    s, t = e.dxf.get('default_start_width', 0), e.dxf.get('default_end_width', 0)
    return ([(q.dxf.location.x, q.dxf.location.y, q.dxf.get('start_width', s), q.dxf.get('end_width', t), q.dxf.get('bulge', 0)) for q in v],
            bool(e.is_closed), e.dxf.elevation.z if e.dxf.hasattr('elevation') else 0.0)


def pieces(e):
    """The object's curve in world coordinates, or None when it is no curve this check knows."""
    t, d = e.dxftype(), e.dxf
    if t == 'LINE':
        return [_line(d.start, d.end)]
    if t == 'ELLIPSE':
        u = np.array(tuple(d.major_axis))
        n = np.array(tuple(d.extrusion.normalize()))
        a, b = d.start_param, d.end_param
        sweep = (b - a) % math.tau
        return [_oval(d.center, u, np.cross(n, u) * d.ratio, a, sweep if 1e-9 < sweep < math.tau - 1e-9 else math.tau)]
    if t == 'SPLINE':
        if len(e.control_points):
            return [_spline(e.control_points, d.degree, e.knots, e.weights)]
        if len(e.fit_points) > 1:
            s = fit_points_to_cad_cv(list(e.fit_points))
            return [_spline(s.control_points, s.degree, s.knots(), s.weights())]
        return None
    if t in ('ARC', 'CIRCLE'):
        c, r = tuple(d.center), d.radius
        a, sweep = (0.0, 360.0) if t == 'CIRCLE' else (d.start_angle, (d.end_angle - d.start_angle) % 360 or 360.0)
        out = [_oval(c, (r, 0, 0), (0, r, 0), math.radians(a), math.radians(sweep))]
    elif t == 'POLYLINE' and not e.is_2d_polyline:
        if not e.is_3d_polyline:
            return None
        p = [tuple(v.dxf.location) for v in e.vertices]
        return [_line(a, b) for a, b in zip(p, p[1:] + (p[:1] if e.is_closed else []))]
    elif t in ('LWPOLYLINE', 'POLYLINE'):
        v, closed, z = poly_vertices(e)
        out = [_bulge(a[:2], b[:2], a[4], z) for a, b in zip(v, v[1:] + (v[:1] if closed else []))]
        out = [p for p in out if np.linalg.norm(np.diff(p.at(np.array([0, .5, 1])), axis=0), axis=1).sum() > 0]
    else:
        return None
    if tuple(d.extrusion) != (0, 0, 1):  # seen from below or tilted: its numbers are in its own axes
        m = np.array([tuple(e.ocs().to_wcs(v)) for v in ((1, 0, 0), (0, 1, 0), (0, 0, 1))])
        out = [Piece(lambda ts, f=p.at: f(ts) @ m, p.reach, p.sweep) for p in out]
    return out


def is_up(e):
    return not e.dxf.is_supported('extrusion') or math.dist(tuple(e.dxf.get('extrusion', (0, 0, 1))), (0, 0, 1)) < 1e-9


def text_points(e):
    """The points that fix a text: its anchor, and the second end of an aligned or fitted one. And whether its rotation counts."""
    d = e.dxf
    if e.dxftype() == 'MTEXT':
        return [tuple(d.insert)], True
    h, v = d.get('halign', 0), d.get('valign', 0)
    if h in (3, 5):
        return [tuple(d.insert), tuple(d.align_point)], False
    if h == 0 and v == 0 or not d.hasattr('align_point'):
        return [tuple(d.insert)], True
    return [tuple(d.align_point)], True


def text_turn(e):
    d = e.dxf
    if e.dxftype() == 'MTEXT' and d.hasattr('text_direction'):
        return math.degrees(math.atan2(d.text_direction.y, d.text_direction.x))
    return d.get('rotation', 0.0)


def text_words(e):
    """What must be the same in a copied text, whatever its place."""
    d = e.dxf
    if e.dxftype() == 'MTEXT':
        return {'text': e.text, 'height': d.char_height, 'attachment': d.attachment_point}
    return {'text': d.text, 'height': d.height, 'halign': d.get('halign', 0), 'valign': d.get('valign', 0),
            'width factor': d.get('width', 1.0), 'slant': d.get('oblique', 0.0), 'backward (2) or upside down (4)': d.get('text_generation_flag', 0) & 6}


def turned(p, deg, shift):
    """A point turned about the origin by deg, then moved by shift."""
    a, p = math.radians(deg), np.asarray(p, float)
    c, s = math.cos(a), math.sin(a)
    return np.column_stack([c * p[:, 0] - s * p[:, 1] + shift[0], s * p[:, 0] + c * p[:, 1] + shift[1], p[:, 2]])


def taken_back(p, deg, shift):
    """The inverse: moved back first, then turned back."""
    p = np.array(p, float)
    p[:, 0] -= shift[0]
    p[:, 1] -= shift[1]
    return turned(p, -deg, (0, 0))


T = np.linspace(0, 1, 33)


def farthest(pts, curve):
    """How far the farthest of these points lies from the curve (exact formula, refined around the nearest samples:
    several, because the two ends of a circle are one place)."""
    best = np.full(len(pts), np.inf)
    for piece in curve:
        n = max(64, 24 * piece.spans)
        g = np.linspace(0, 1, n + 1)
        k = 4
        mid = g[np.linalg.norm(pts[:, None] - piece.at(g)[None], axis=2).argsort(1)[:, :k]].ravel()
        near, half = np.repeat(pts, k, axis=0), 1 / n
        for _ in range(7):
            t = np.clip(mid[:, None] + half * np.linspace(-1, 1, 17), 0, 1)
            d = np.linalg.norm(piece.at(t.ravel()).reshape(len(near), 17, 3) - near[:, None], axis=2)
            mid, least = t[np.arange(len(near)), d.argmin(1)], d.min(1)
            best = np.minimum(best, least.reshape(-1, k).min(1))
            half /= 8
    return float(best.max())


def apart(a, b, back=None):
    """Largest distance between two curves; b is first taken back by back=(turn, shift).
    Point by point at the same places along both; if that differs, as two sets of points, so another start or sense is no fault."""
    undo = (lambda p: taken_back(p, *back)) if back else (lambda p: p)
    if len(a) == len(b):
        d = max(np.linalg.norm(p.at(T) - undo(q.at(T)), axis=1).max() for p, q in zip(a, b))
        if d < TWIN / 1000:
            return float(d)
    there = [Piece(lambda t, f=q.at: undo(f(t)), q.reach, q.sweep, q.spans) for q in b]
    pa, pb = (np.vstack([p.at(T) for p in c]) for c in (a, there))
    return max(farthest(pb, a), farthest(pa, there))


class Thing:
    """One object of a drawing with what the check needs of it."""

    def __init__(self, e):
        self.e, self.handle, self.type, self.layer = e, (e.dxf.handle or '').upper(), e.dxftype(), e.dxf.layer
        self.curve = pieces(e) if self.type in CURVES else None
        self.up = is_up(e)
        self.fit_only = self.type == 'SPLINE' and not len(e.control_points)
        self._flat = {}

    @property
    def usable(self):  # what v1 of the plugin promises to carry
        return self.up and not self.fit_only and (self.curve is not None or self.type in TEXTS)

    def flat(self, mm):
        if mm not in self._flat:
            p = [q.flat(CHORD / mm)[:, :2] for q in self.curve]
            self._flat[mm] = np.vstack([p[0], *[q[1:] for q in p[1:]]])
        return self._flat[mm]

    def points(self):
        """Points to ask "is it inside": along a curve, a text's anchor, a block's or hatch's contents."""
        if self.curve is not None:
            return np.vstack([p.at(T) for p in self.curve])[:, :2]
        if self.type in TEXTS:
            return np.array(text_points(self.e)[0])[:1, :2]
        if self.type == 'INSERT':
            p = [Thing(v).points() for v in self.e.virtual_entities()]
            p = [q for q in p if len(q)]
            return np.vstack(p) if p else np.array([tuple(self.e.dxf.insert)])[:, :2]
        if self.type == 'POINT':
            return np.array([tuple(self.e.dxf.location)])[:, :2]
        box = bbox.extents([self.e])
        if not box.has_data:
            return np.zeros((0, 2))
        a, b = box.extmin, box.extmax
        return np.array([(x, y) for x in np.linspace(a.x, b.x, 9) for y in np.linspace(a.y, b.y, 9)])


def things(doc):
    return {t.handle: t for t in map(Thing, doc.modelspace())}


def colour(e, doc):
    """The colour a person sees, as (r, g, b)."""
    d = e.dxf
    if d.hasattr('true_color'):
        return tuple(colors.int2rgb(d.true_color))
    return layer_colour(doc, d.layer) if d.get('color', 256) == 256 else tuple(colors.aci2rgb(d.color)) if 0 < d.color < 256 else ('ACI', d.color)


def layer_colour(doc, name):
    if name not in doc.layers:
        return tuple(colors.aci2rgb(7))
    l = doc.layers.get(name)
    return tuple(l.rgb) if l.rgb else tuple(colors.aci2rgb(abs(l.color)))


def outlines(group, mm, join=JOIN):
    """Closed outlines from these curves: [(handles, ring of points)], and the chains that do not close: [(handles at the open ends, all handles)]."""
    rings, loose, join = [], [], join / mm
    for t in group:
        p = t.flat(mm)
        length = np.linalg.norm(np.diff(p, axis=0), axis=1).sum()
        if np.linalg.norm(p[0] - p[-1]) <= join and length > 4 * join:
            rings.append(((t.handle,), p))
        else:
            loose.append((t.handle, p))
    ends = [(p[i], n, i) for n, (_, p) in enumerate(loose) for i in (0, -1)]
    at = np.array([q for q, _, _ in ends]).reshape(-1, 2)
    corner, corners = {}, []
    for k, (q, n, i) in enumerate(ends):
        if (n, i) in corner:
            continue
        same = [j for j in np.nonzero(np.linalg.norm(at - q, axis=1) <= join)[0] if ends[j][1:] not in corner]
        for j in same:
            corner[ends[j][1:]] = len(corners)
        corners.append([ends[j][1:] for j in same])
    seen, open_ = set(), []
    for n0 in range(len(loose)):
        if n0 in seen:
            continue
        chain, todo = [], [n0]  # everything that hangs together
        seen.add(n0)
        while todo:
            n = todo.pop()
            chain.append(n)
            for i in (0, -1):
                for m, _ in corners[corner[n, i]]:
                    if m not in seen:
                        seen.add(m)
                        todo.append(m)
        odd = sorted({loose[m][0] for n in chain for i in (0, -1) if len(corners[corner[n, i]]) != 2 for m, _ in corners[corner[n, i]]})
        if odd:
            open_.append((odd, sorted(loose[n][0] for n in chain)))
            continue
        walk, n, i = [], n0, 0
        while True:
            p = loose[n][1]
            walk.append(p if i == 0 else p[::-1])
            n, i = next(x for x in corners[corner[n, -1 if i == 0 else 0]] if x != (n, -1 if i == 0 else 0))
            if n == n0:
                break
        rings.append((tuple(loose[n][0] for n in chain), np.vstack([walk[0], *[w[1:] for w in walk[1:]]])))
    return rings, open_


class Part:
    def __init__(self, handles, outer, holes):
        self.cut, self.outer, self.holes = set(handles), outer, holes
        self.solid = Polygon(outer.exterior.coords, [h.exterior.coords for h in holes])
        self.marks = set()

    @property
    def members(self):
        return self.cut | self.marks


def filled(ring):
    """The ring as an area. Rounding can leave a crossing far smaller than a chord's error at a smooth corner: that one is mended, a real one is not."""
    ring = np.vstack([ring[:1], ring[1:-1][np.linalg.norm(np.diff(ring[:-1], axis=0), axis=1) > 1e-9], ring[:1]])
    p = Polygon(ring)
    if not p.is_valid:
        q = p.buffer(0)
        if q.geom_type == 'Polygon' and not len(q.interiors) and abs(q.length - p.length) < 1e-6 * p.length and abs(q.area - p.area) < 1e-6 * p.area:
            return q
    return p


def parts_of(rings):
    """Outlines sorted by depth: a ring inside an even number of others is a part, inside an odd number a hole of the part around it.
    Returns the parts, the rings that cannot be judged, and the handles of the rings that lie in a hole."""
    faults, polys = [], []
    for handles, ring in rings:
        p = filled(ring)
        if not p.is_valid or p.area <= 0:
            faults.append((handles, 'its outline crosses itself'))
            continue
        polys.append((handles, p, prep(p), p.representative_point()))
    polys.sort(key=lambda x: -x[1].area)
    around = [[j for j in range(i) if polys[j][2].contains(polys[i][3])] for i in range(len(polys))]
    holes = {i: [] for i in range(len(polys)) if len(around[i]) % 2 == 0}
    for i, a in enumerate(around):
        if a and not polys[a[-1]][2].covers(polys[i][1]):
            faults.append((polys[i][0], 'its outline crosses the one around it'))
        if len(a) % 2:
            holes[a[-1]].append(i)
    out = [Part([h for k in (i, *hs) for h in polys[k][0]], polys[i][1], [polys[k][1] for k in hs]) for i, hs in holes.items()]
    return out, faults, {h for i, a in enumerate(around) if len(a) > 1 for h in polys[i][0]}


def twins(group, mm):
    """Objects lying exactly on top of each other: {handle: handle of the first}, from curves of one kind that are the same set of points."""
    first, near = {}, TWIN / mm
    p = [np.vstack([q.at(T) for q in t.curve]) for t in group]
    box = np.array([np.concatenate([q.min(0), q.max(0)]) for q in p]).reshape(-1, 6)
    for i, t in enumerate(group):
        same = np.nonzero(np.abs(box[:i] - box[i]).max(1) <= max(near, 1e-3 * (box[i, 3:] - box[i, :3]).max()))[0] if i else []
        o = next((group[j] for j in same if group[j].type[-8:] == t.type[-8:] and apart(group[j].curve, t.curve) <= near), t)
        first[t.handle] = first.get(o.handle, o.handle)
    return first


def is_nest(layer):
    return layer.casefold().startswith('nest_')


class Outline:
    """A closed outline of the original drawing, and the smallest one it lies in."""

    def __init__(self, handles, area, layer):
        self.handles, self.area, self.layer, self.around = frozenset(handles), area, layer, None

    def outward(self):
        """The outlines it lies in, the nearest first."""
        o, out = self.around, []
        while o:
            out.append(o)
            o = o.around
        return out


def structure(every, mm, without=()):
    """The closed outlines of the original drawing and what lies in what: from its curves alone, whatever is selected and whatever its layer is for.
    without: layers that do not count (the person left them out). An outline that is open by up to NEARLY counts too."""
    group = [t for t in every.values() if t.curve and not is_nest(t.layer) and t.layer.casefold() not in without]
    first = twins(group, mm)
    group = [t for t in group if first[t.handle] == t.handle]
    rings, rest = [], group
    for join in (JOIN, NEARLY):  # each layer by itself, then what is left of all of them together
        for layer in sorted({t.layer for t in rest}) + [None]:
            got, _ = outlines([t for t in rest if layer in (None, t.layer)], mm, join)
            used = {h for hs, _ in got for h in hs}
            rings += got
            rest = [t for t in rest if t.handle not in used]
    out = [Outline(hs, p, every[hs[0]].layer) for hs, p in ((hs, filled(ring)) for hs, ring in rings) if p.is_valid and p.area > 0]
    out.sort(key=lambda o: -o.area.area)
    ready = [prep(o.area.buffer(JOIN / mm)) for o in out]
    for i, o in enumerate(out):
        o.around = next((out[j] for j in range(i - 1, -1, -1) if ready[j].covers(o.area)), None)
    return out, first


def to_ask(outlines_, selected):
    """The layers a guess may not settle: an outline of theirs goes round closed outlines of other layers (a plate, a frame, a countersink?), and one of the two is selected."""
    out = set()
    for o in outlines_:
        a = o.around
        while a:
            if a.layer != o.layer and (a.handles | o.handles) & selected:
                out.add(a.layer)
            a = a.around
    return out


def outer_of(outlines_, doubles, handles):
    """The outermost of the outlines that these objects make, or None. (structure() gives the largest first.)"""
    mine = {doubles.get(h, h) for h in handles}
    return next((o for o in outlines_ if o.handles <= mine), None)


def left_out_wrongly(whole, doubles, every, parts, gone):
    """Layers the person left out that yet may not be: an outline of theirs goes round a part, as a frame does, but one such is not the outermost of the
    drawing, or cannot be carried anyway (a mirrored plate, whose holes would be nested), or the layer has an outline inside a part too."""
    out = set()
    outers = [o for o in (outer_of(whole, doubles, p.cut) for p in parts) if o]
    for l in gone:
        rounds = {a for o in outers for a in o.outward() if a.layer.casefold() == l}
        inside = any(o.layer.casefold() == l and set(o.outward()) & set(outers) for o in whole)
        if rounds and (inside or any(a.around or not all(every[h].up for h in a.handles) for a in rounds)):
            out |= {a.layer for a in rounds}
    return out


def judge(doc, order):
    """What a correct plugin must make of this drawing and order, worked out by our own geometry. Returns
    parts, first {handle: the first of its doubles}, stop {handle: why it must stop the nest}, ask (layers the plugin must stop to ask about),
    left {handle: why it stays behind}, every {handle: Thing}, mm, cut (the layers that are cut), outlines and doubles (see structure; whole and whole_doubles with the left-out layers too), told (the person has set the layers)."""
    unit = doc.header.get('$INSUNITS', 0)
    mm = {'in': 25.4, 'mm': 1.0}[order.get('units_answer', 'mm')] if not unit else MM[unit]
    every, stop, left = things(doc), {}, {}
    told = order.get('roles') != 'guess'
    chosen, seldom = [every[h.upper()] for h in order['selected'] if h.upper() in every], []
    if not chosen:
        stop[''] = 'nothing is selected'
    role = order.get('layers') or order.get('right_layers')
    role = {k.casefold(): v for k, v in role.items()} if role else None
    gone = {l for l, v in (role or {}).items() if v == 'leave' and told}
    seen, doubles = structure(every, mm, gone)
    if role is None:  # nobody says what the layers are: one with a closed outline is cut
        closed = {o.layer.casefold() for o in seen}
        role = {l: 'cut' if l in closed else 'mark' for l in {t.layer.casefold() for t in chosen}}
    cut, marks = [], []
    for t in chosen:
        v = role.get(t.layer.casefold(), 'leave')
        if is_nest(t.layer):
            left[t.handle] = 'on a NEST_ layer'
        elif v == 'leave':
            left[t.handle] = 'its layer is left out'
        elif not t.usable:
            seldom.append(t)
        else:
            (cut if v == 'cut' and t.curve is not None else marks).append(t)
    first = twins(cut, mm) | twins([t for t in marks if t.curve is not None], mm)
    for h, k in first.items():
        if h != k:
            left[h] = f'the same as {k}'
    rings, open_ = outlines([t for t in cut if first[t.handle] == t.handle], mm)
    for ends, _ in open_:
        stop.update({h: 'an outline is open or branches here' for h in ends})
    parts, bad, inner = parts_of(rings)
    for handles, why in bad:
        stop.update({h: why for h in handles})
    stop.update({h: 'a Cut outline inside a hole' for h in inner})
    parts.sort(key=lambda p: p.outer.area)
    grown = [prep(p.outer.buffer(JOIN / mm)) for p in parts]
    shrunk = [prep(p.outer.buffer(-JOIN / mm)) for p in parts]
    for t in marks:
        if first.get(t.handle, t.handle) != t.handle:
            continue
        line = LineString(t.points()) if len(t.points()) > 1 else Point(t.points()[0])
        home = next((p for p, g in zip(parts, grown) if g.covers(line)), None)
        if home:
            home.marks.add(t.handle)
        else:
            left[t.handle] = 'outside every part'
    going = {h for p in parts for h in p.members} | {h for h, k in first.items() if h != k} | {t.handle for t in cut}
    for t in every.values():  # nothing inside a part goes missing in silence, a NEST_ layer or not; only the person can leave a layer out
        if t.handle in going or t.layer.casefold() in gone:
            continue
        p = t.points()
        inside = any(s.contains(Point(q)) for s in shrunk for q in p)
        if inside and t.type in NAMED_ONLY:
            left[t.handle] = 'a dimension or leader'
        elif inside:
            stop[t.handle] = f'a {t.type} inside a part that would not go with it'
        elif t in seldom:
            left[t.handle] = f'a {t.type} that cannot be carried'
    ask = set() if told else to_ask(seen, {t.handle for t in chosen})
    for p in parts:  # guessed or not: only Leave out takes away an outline round a part, not that it is unselected or a mark
        outer = outer_of(seen, doubles, p.cut)
        if outer and outer.around and not p.cut & inner:
            ask.add(outer.around.layer)
    whole, whole_doubles = structure(every, mm)
    ask |= left_out_wrongly(whole, whole_doubles, every, parts, gone)
    return SimpleNamespace(parts=parts, first=first, stop=stop, ask=ask, left=left, every=every, mm=mm, outlines=seen, doubles=doubles, whole=whole, whole_doubles=whole_doubles, told=told,
                           cut={l for l, v in role.items() if v == 'cut'}, gone=gone)
