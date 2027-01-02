"""What must hold around a nest, tried in the real program: python tools/serve.py checks"""
import itertools
import json
import math
import random
import re
import time

import ezdxf
import ezdxf.bbox
import ezdxf.math

import serve

PLATE = [(0, 0, 0), (200, 0, 0), (200, 100, 1), (0, 100, 0)]
READY = "Check the layers, then press Nest."
CHANGED = "The panel has changed. Press Nest."


def layer_key(name):
    """A layer's name as the program compares it: letter by letter, and no other letter becomes an ASCII one."""
    upper = lambda c: c.upper() if len(c.upper()) == 1 and (c.isascii() or not c.upper().isascii()) else c
    return "".join(map(upper, name))


def drawing(path):
    """Two parts: a plate with a half-round end, a hole and a mark, and a frame of loose lines with an oval hole."""
    doc = ezdxf.new("R2010")
    doc.header["$INSUNITS"] = 4
    for name, color in (("CUT", 1), ("MARK", 5), ("NOTES", 3)):
        doc.layers.add(name, color=color)
    model, cut = doc.modelspace(), {"layer": "CUT"}
    plate = model.add_lwpolyline(PLATE, format="xyb", close=True, dxfattribs=cut)
    hole = model.add_circle((100, 50), 12.5, dxfattribs=cut)
    model.add_text("P1", height=8, dxfattribs={"layer": "MARK"}).set_placement((20, 20))
    corners = [(300, 0), (400, 0), (400, 80), (300, 80)]
    for start, end in zip(corners, corners[1:] + corners[:1]):
        model.add_line(start, end, dxfattribs=cut)
    model.add_ellipse((350, 40), major_axis=(30, 10), ratio=0.4, dxfattribs=cut)
    note = model.add_text("Two plates", height=8, dxfattribs={"layer": "NOTES"}).set_placement((0, 300))
    doc.saveas(path)
    return [e.dxf.handle for e in model if e is not note], plate.dxf.handle, hole.dxf.handle


class Checks:
    def __init__(self, options):
        self.path = options.run / "checks.dxf"
        self.selected, self.plate, self.hole = drawing(self.path)
        self.trace = (options.run / "checks-trace.json").resolve()
        self.program = serve.Program(options.program, options.dist, options.run, NESTBOLT_OPENCAD_TRACE=str(self.trace))
        self.failed = 0
        self.only = options.drawing

    def say(self, what, holds, seen=""):
        self.failed += not holds
        print(f"{'ok    ' if holds else 'FAILED'} {what}{'' if holds else f': {seen}'}", flush=True)

    def refused(self, what, words, action):
        before = self.program.objects()
        try:
            seen, refused = action(), False
        except serve.Refused as error:
            seen, refused = str(error), True
        self.say(what, refused and words in seen and self.program.objects() == before, seen)

    def ready(self, copies=2, seconds=10):
        """The drawing afresh, its parts selected and the panel filled in."""
        program = self.program
        program.open(self.path)
        program.must(program.act("select", handles=self.selected))
        program.command("NEST")
        for control, value in (("width", 700), ("height", 400), ("copies", copies)):
            program.number(control, value)
        program.choose("seconds", str(seconds))

    def nested(self, **settings):
        self.ready(**settings)
        self.program.button("run")
        return self.program.ended()

    def place(self):
        return self.program.button("place")

    def run(self):
        checks = (self.panel, self.units, self.placing, self.many, self.drawings, self.changes, self.stopping,
                  self.overtaken, self.shut_layers, self.debris, self.texts, self.names, self.next_drawing, self.blocks,
                  self.frame, self.places,
                  self.questions, self.leaving, self.sticky, self.memory, self.sequence, self.again, self.anchors)
        for check in checks:
            if not self.only or check.__name__ in self.only:
                check()
        return self.failed

    def panel(self):
        program = self.program
        program.open(self.path)
        self.refused("Place without a nest", "no nest of this drawing", self.place)
        self.refused("Stop without a search", "No search", lambda: program.button("stop"))
        self.refused("Nest without a selection", "Nothing is selected", lambda: program.button("run"))
        program.must(program.act("select", handles=[self.plate]))
        program.command("NEST")
        self.say("the panel lists the selection's layers", program.layers() == {"CUT": True, "MARK": False},
                 program.layers())
        program.must(program.act("select", handles=self.selected))
        self.say("and follows it", program.layers() == {"CUT": True, "MARK": True}, program.layers())
        self.say("with a word on what to do", program.status().startswith("Check the layers"), program.status())
        program.must(program.act("select", handles=[]))
        self.say("also to nothing", not program.layers() and program.status().startswith("Select the"), program.status())
        program.must(program.act("select", handles=self.selected))
        program.number("gap", "2,x")
        self.refused("a gap that is no number", "Give a number for: Gap", lambda: program.button("run"))
        program.number("gap", 2)
        program.number("margin", 500)
        self.refused("a margin larger than the sheet", "The margin leaves nothing", lambda: program.button("run"))
        program.number("margin", 5)

    def placing(self):
        program = self.program
        text = self.nested()
        self.say("four copies are nested", "4 of 4 copies on 1 sheet, checked." in text, text)
        before, layers = program.objects(), program.ask("layers")["count"]
        text = self.place()
        # Six objects belong to the parts but for the plate's text: nine in all, twice, and the sheet's edge.
        added = program.objects() - before
        self.say("Place draws them", added == 2 * len(self.selected) + 1, added)
        kept = sorted(program.state()["selection"])
        self.say("and keeps the selection", kept == sorted(self.selected), kept)
        self.say("and says where", text.startswith("Placed to the right of your drawing: 4 of 4"), text)
        camera = program.state()["camera"]
        # The parts end at 400 and the sheet of 700 begins after them.
        self.say("and shows it", "Zoom" not in text and 500 < camera["target"][0] < 650, (text, camera))
        self.refused("Place again", "in the drawing already", self.place)
        program.must(program.act("undo"))
        after = program.objects(), program.ask("layers")["count"]
        self.say("one UNDO takes all of it away", after == (before, layers), (after, before, layers))
        self.say("and the text with it", "Place draws it" in program.status(), program.status())
        program.must(program.act("redo"))
        self.say("REDO brings both back", program.status().startswith("Placed to"), program.status())
        program.must(program.act("undo"))
        self.say("and Place can draw it once more", self.place().startswith("Placed to"))
        program.must(program.act("select", handles=self.all()))
        program.command("NEST")
        listed = [name for name in program.layers() if name.upper().startswith("NEST_")]
        self.say("our own layers are never offered", not listed, listed)

    def units(self):
        """A drawing that names no unit: the numbers we propose follow the answer, those typed don't."""
        program = self.program
        doc = ezdxf.new("R2010", units=0)
        doc.header["$MEASUREMENT"] = 1
        doc.modelspace().add_circle((0, 0), 5)
        path = self.path.with_name("no-units.dxf")
        doc.saveas(path)
        program.open(path)
        program.must(program.act("select", handles=serve.handles(path)))
        program.command("NEST")
        look = lambda: (program.headings()[0], *(program.fields()[name]["value"] for name in ("width", "height", "gap")))
        self.say("millimetres are proposed", look() == ("Sheet, in mm", "1000", "500", "2"), look())
        program.number("width", 60)
        program.choose("unit", "inches")
        self.say("inches change our numbers only", look() == ("Sheet, in inches", "60", "24", "0.1"), look())
        program.button("run")
        text = program.ended()
        self.say("and nest in inches", "1 of 1 copy" in text and look()[1] == "60", (text, look()))

        def metres(doc):
            doc.header["$INSUNITS"] = 6
            return [self.outline(doc.modelspace(), size=(200, 100))]
        self.own("metres", ("CUT",), metres, width=1, height=0.5, gap=0.002, margin=0.005)
        text = self.nest()
        self.say("a part that is far too long for its unit is named", "sheet of 1 x 0.5 m" in text and
                 "200 m long" in text and "UNITS" in text, text)
        program.number("width", 300)
        text = program.status()
        self.say("and that goes when the sheet is another", text == CHANGED, text)
        # The variable by itself is announced to nobody; UNITS announces a change of the drawing, like LINE.
        for units, unit, action in ((4, "mm", lambda: program.command("LINE 0,900 50,900")),
                                    (1, "inches", lambda: program.must(program.act("select", handles=[line])))):
            line = [e["handle"] for e in program.must(program.ask("query", limit=10))["entities"]][0]
            program.command(f"INSUNITS {units}")
            action()
            text = program.headings()[0]
            self.say(f"the heading follows the drawing's unit to {unit}", text == f"Sheet, in {unit}", text)

    def many(self):
        """More objects than one request of their interface takes: still one step for UNDO."""
        program = self.program
        doc = ezdxf.new("R2010", units=4)
        model = doc.modelspace()
        model.add_lwpolyline([(0, 0), (260, 0), (260, 110), (0, 110)], close=True)
        for number in range(250):
            model.add_circle((10 + number % 25 * 10, 10 + number // 25 * 10), 3)
        path = self.path.with_name("sieve.dxf")
        doc.saveas(path)
        program.open(path)
        program.must(program.act("select", handles=[e.dxf.handle for e in model]))
        program.command("NEST")
        for control, value in (("width", 2000), ("height", 1000), ("copies", 20)):
            program.number(control, value)
        program.choose("seconds", "10")
        program.button("run")
        found = program.ended()
        before = program.objects()
        text = self.place()
        added = program.objects() - before
        self.say("a sieve with 250 holes is placed 20 times", added == 20 * 251 + 1, (added, found, text))
        program.must(program.act("undo"))
        self.say("and one UNDO takes it all away", program.objects() == before, program.objects() - before)

    def own(self, name, layers, draw, answer="cut", **numbers):
        """A drawing of its own, all selected, with the panel filled in. `draw` gives its objects. A layer that the panel
        asks about gets the role `answer`, or stays open."""
        doc = ezdxf.new("R2010", units=4)
        for layer in layers:
            doc.layers.add(layer)
        self.chosen = chosen = draw(doc)
        path = self.path.with_name(f"{name}.dxf")
        doc.saveas(path)
        program = self.program
        program.open(path)
        program.must(program.act("select", handles=[e.dxf.handle for e in chosen]))
        program.command("NEST")
        for control, value in {"width": 700, "height": 500, **numbers}.items():
            program.number(control, value)
        program.choose("seconds", "10")
        for name, field in program.fields().items():
            if answer and name.startswith("layer ") and field["value"]["text"] == "Choose...":
                program.choose(name, answer)

    def nest(self):
        """Presses Nest and gives back how it ended, also when it was refused at once."""
        try:
            self.program.button("run")
        except serve.Refused as refused:
            return str(refused)
        return self.program.ended()

    @staticmethod
    def outline(model, layer="CUT", at=(0, 0), size=(100, 60)):
        (x, y), (w, h) = at, size
        corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
        return model.add_lwpolyline(corners, close=True, dxfattribs={"layer": layer})

    @staticmethod
    def round_plate(model):
        """An outline of 700 points, which no single request holds, and seven holes."""
        turn = [i * math.tau / 700 for i in range(700)]
        ring = [(300 + 200 * math.cos(a), 300 + 200 * math.sin(a)) for a in turn]
        outline = model.add_lwpolyline(ring, close=True, dxfattribs={"layer": "CUT"})
        return [outline] + [model.add_circle((180 + 40 * k, 300), 10, dxfattribs={"layer": "HOLES"}) for k in range(7)]

    def shut_layers(self):
        """A layer of an earlier nest that is locked, off or frozen: nothing is written, not even a part of it."""
        program = self.program
        for way in ("lock", "off", "freeze"):
            def draw(doc):
                getattr(doc.layers.add("NEST_HOLES"), way)()
                return self.round_plate(doc.modelspace())
            self.own("shut", ("CUT", "HOLES"), draw)
            before = program.objects()
            text = self.nest()
            self.say(f"NEST_HOLES with {way} is named before the search", "Layer NEST_HOLES is" in text, text)
            self.say("and nothing is written", program.objects() == before)
        self.own("shut", ("CUT", "HOLES"), lambda doc: self.round_plate(doc.modelspace()))
        text = self.nest()
        self.say("without it the plate is nested", "1 of 1 copy" in text, text)
        before, layers = program.objects(), program.ask("layers")["count"]
        program.command("LAYER NEW NEST_HOLES")
        program.command("LAYER LOCK NEST_HOLES")
        locked = [layer["name"] for layer in program.ask("layers")["layers"] if layer["locked"]]
        self.refused("Place when it was locked during the search", "Layer NEST_HOLES is locked", self.place)
        self.say("which this checked", locked == ["NEST_HOLES"], locked)
        program.command("LAYER UNLOCK NEST_HOLES")
        text = self.place()
        self.say("unlocked it is placed whole", program.objects() == before + 9, (program.objects() - before, text))
        program.must(program.act("undo"))
        self.say("and one UNDO takes it away", program.objects() == before)

    def debris(self):
        """What the program refuses to make: an empty text is left out, a broken one named, before the search."""
        def draw(doc, value, **more):
            model = doc.modelspace()
            text = model.add_text(value, height=5, dxfattribs={"layer": "MARK", "insert": (300, 350), **more})
            return [*self.round_plate(model), text]
        layers = ("CUT", "HOLES", "MARK")
        self.own("debris", layers, lambda doc: draw(doc, ""), copies=2)
        text = self.nest()
        self.say("an empty text is left out and named", "Left out: 1 empty text" in text, text)
        before = self.program.objects()
        text = self.place()
        self.say("and the plate is placed whole", self.program.objects() - before in (2 * 8 + 1, 2 * 8 + 2), text)
        self.own("debris", layers, lambda doc: draw(doc, "P", style="NOSTYLE"))
        text = self.nest()
        self.say("a text without its style stops the nest", "damaged text" in text, text)

    def texts(self):
        """Texts whose letters lie on the wrong side of their anchor would be copied the right way round."""
        def draw(doc, flag, at, turn=0):
            model = doc.modelspace()
            look = {"layer": "MARK", "insert": at, "text_generation_flag": flag, "rotation": turn}
            return [self.outline(model, size=(300, 200)), model.add_text("P-1234", height=8, dxfattribs=look)]
        for what, flag, at, turn in (("a text", 0, (100, 100), 0), ("a turned text", 0, (100, 100), 30),
                                     ("backward text", 2, (100, 100), 0), ("backward text", 2, (100, 100), 30),
                                     ("upside-down text", 4, (100, 100), 90), ("backward text", 2, (100, 100), 200)):
            self.own("texts", ("CUT", "MARK"), lambda doc: draw(doc, flag, at, turn))
            text = self.nest()
            holds = "1 of 1 copy" in text if flag == 0 else f"can't be copied: {what}" in text
            self.say(f"{what} at {turn} degrees {'stops the nest' if flag else 'is nested'}", holds, text)

    def names(self):
        """Parts on a layer called Sheet don't end up on the layer of the sheets' edges."""
        def draw(doc):
            model = doc.modelspace()
            return [self.outline(model, "Sheet"), model.add_circle((50, 30), 10, dxfattribs={"layer": "Sheet"})]
        self.own("sheet", ("Sheet",), draw)
        self.nest()
        self.place()
        layers = sorted(e["layer"] for e in self.program.must(self.program.ask("query", limit=100))["entities"])
        self.say("parts on a layer Sheet keep a layer of their own", layers.count("NEST_SHEET") == 1, layers)

        def alike(doc):
            model = doc.modelspace()
            line = lambda layer, x: model.add_line((x + 20, 30), (x + 80, 30), dxfattribs={"layer": layer})
            self.plain = [self.outline(model, "SHEET", (0, 200)), self.outline(model, "Sheet_Layer", (200, 200))]
            return [self.outline(model, "SHEET"), line("Sheet_Layer", 0), self.outline(model, "xref|CUT", (200, 0)),
                    line("XREF_cut", 200)]
        four = ("SHEET", "Sheet_Layer", "xref|CUT", "XREF_cut")
        program = self.program

        def placed():
            """By the layer of the originals the layers of their copies."""
            self.nest()
            self.place()
            entities = program.must(program.ask("query", limit=100))["entities"]
            layers = {entity["handle"]: entity["layer"] for entity in entities}
            pairs = {(layers[o["original"]], layer_key(layers[o["new"]])) for o in json.loads(self.trace.read_text())["objects"]}
            return sorted(pairs)
        self.own("alike", four, alike)
        pairs = placed()
        self.say("layers with names alike go to layers of their own", len(pairs) == 4 == len({new for _, new in pairs}) and
                 ("Sheet_Layer", "NEST_SHEET_LAYER") in pairs, pairs)
        path = self.path.with_name("alike-placed.dxf")
        program.must(program.act("save", path=str(path.resolve()), overwrite=True))
        program.open(path)
        program.must(program.act("select", handles=[e.dxf.handle for e in self.chosen]))
        program.command("NEST")
        again = placed()
        self.say("and to the same ones after the file was opened again", again == pairs, again)

        for cut, mark in ("MASS", "Ma\u00df"), ("PART", "PART "):
            def engraved(doc):
                model = doc.modelspace()
                return [self.outline(model, cut), model.add_line((20, 30), (80, 30), dxfattribs={"layer": mark})]
            self.own("engraved", (cut, mark), engraved)
            pairs = placed()
            self.say(f"nor do {cut!r} and {mark!r}, which the program keeps apart", len({new for _, new in pairs}) == 2, pairs)

        self.own("alike", four, alike)
        for plate in self.plain:
            program.must(program.act("select", handles=[plate.dxf.handle]))
            program.command("NEST")
            pairs = placed()
        self.say("nor does one go to the layer of an earlier nest that is another's", pairs != [("Sheet_Layer", "NEST_SHEET_LAYER")],
                 pairs)

    def next_drawing(self):
        """What was left out in one drawing is not left out in the next."""
        def draw(doc):
            model = doc.modelspace()
            model.add_circle((50, 30), 10, dxfattribs={"layer": "HOLES"})
            return [self.outline(model)]
        program = self.program
        self.own("first", ("CUT", "HOLES"), draw)
        program.choose("layer HOLES", "leave")
        text = self.nest()
        self.say("a hole can be left out", "Left out: layer HOLES (1 object)" in text, text)
        doc = ezdxf.new("R2010", units=4)
        for layer in ("CUT", "HOLES"):
            doc.layers.add(layer)
        chosen = draw(doc)
        path = self.path.with_name("second.dxf")
        doc.saveas(path)
        program.open(path, tab=False)
        program.must(program.act("select", handles=[e.dxf.handle for e in chosen]))
        listed = program.layers()
        text = self.nest()
        self.say("but it stops the nest in the next drawing", "not selected" in text, (listed, text))

    def blocks(self):
        """4,000 blocks between two parts, each asked for its place."""
        def draw(doc):
            model = doc.modelspace()
            doc.blocks.new("B").add_circle((0, 0), 1)
            for i in range(4000):
                model.add_blockref("B", (200 + i % 100 * 30, 100 + i // 100 * 30), dxfattribs={"layer": "OTHER"})
            return [self.outline(model), self.outline(model, at=(5000, 3000))]
        self.own("blocks", ("CUT", "OTHER"), draw)
        text = self.nest()
        self.say("4,000 blocks between the parts are no hindrance", "2 of 2 copies" in text, text)
        # Their read grant holds 64 MiB, and each of these looks at the drawing takes a good part of that.
        for number in range(6):
            self.program.command("NEST")
        self.say("nor is looking again and again", self.program.layers() == {"CUT": True, "OTHER": False}, text)

    def frame(self):
        """A drawing's frame round plates with holes: nobody guesses, and the answer counts."""
        def draw(doc):
            model = doc.modelspace()
            chosen = [self.outline(model, "FRAME", (-50, -50), (1000, 700))]
            for k in range(4):
                chosen.append(self.outline(model, at=(200 * k, 100)))
                chosen.append(model.add_circle((200 * k + 30, 125), 10, dxfattribs={"layer": "CUT"}))
            return chosen
        self.own("frame", ("CUT", "FRAME"), draw, answer=None)
        text = self.nest()
        self.say("a frame's layer is asked about", text == "Choose what layer FRAME is.", text)
        self.program.choose("layer FRAME", "leave")
        text = self.nest()
        self.say("left out, the plates in it are nested, with a word about it", "4 of 4" in text and "FRAME" in text, text)
        self.program.choose("layer FRAME", "cut")
        text = self.nest()
        self.say("as a part it stops the nest", "FRAME" in text and " on 1 sheet" not in text, text)

    def places(self):
        """Holes that got lost: far from the origin, on a layer of ours, and a name in an opening."""
        program = self.program

        def far(doc):
            doc.header["$INSUNITS"] = 6
            model, (x, y) = doc.modelspace(), (3405913.061, 5980096.546)
            hole = model.add_circle((x + 0.05, y + 0.03), 0.01, dxfattribs={"layer": "CUT"})
            return [self.outline(model, at=(x, y), size=(0.1, 0.06)), hole]
        self.own("far", ("CUT",), far, width=1, height=0.5, gap=0.002, margin=0.005, copies=2)
        text = self.nest()
        self.say("a plate far from the origin", "2 of 2 copies" in text, text)
        before = program.objects()
        self.place()
        self.say("keeps its hole", program.objects() - before == 2 * 2 + 1, program.objects() - before)

        def ours(doc):
            model = doc.modelspace()
            model.add_circle((50, 30), 10, dxfattribs={"layer": "NEST_HOLES"})
            return [self.outline(model)]
        self.own("ours", ("CUT", "NEST_HOLES"), ours)
        self.say("a layer of ours with a hole in the part is listed", "NEST_HOLES" in program.layers(), program.layers())
        text = self.nest()
        self.say("and the hole stops the nest", "NEST_HOLES" in text and "copies" not in text, text)
        program.choose("layer NEST_HOLES", "leave")
        text = self.nest()
        self.say("until it is left out", "1 of 1 copy" in text, text)

        def opening(doc):
            model = doc.modelspace()
            name = model.add_text("FRAME 7", height=10, dxfattribs={"layer": "MARK", "insert": (110, 90)})
            return [self.outline(model, size=(285, 185)), self.outline(model, at=(20, 20), size=(250, 150)), name,
                    self.outline(model, at=(500, 0), size=(200, 120))]
        self.own("opening", ("CUT", "MARK"), opening, width=300, height=200)
        self.nest()
        self.place()
        path = self.path.with_name("opening-placed.dxf")
        program.must(program.act("save", path=str(path.resolve()), overwrite=True))
        model = ezdxf.readfile(path).modelspace()
        name = model.query('TEXT[layer=="NEST_MARK"]').first.dxf.insert
        plate = next(e for e in model.query('LWPOLYLINE[layer=="NEST_CUT"]') if e.is_closed and
                     abs(sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(e, [*e][1:] + [e[0]]))) / 2 < 30_000)
        inside = ezdxf.math.is_point_in_polygon_2d(ezdxf.math.Vec2(name), [ezdxf.math.Vec2(v[:2]) for v in plate])
        self.say("a name in an opening does not land on the plate nested there", inside < 0, (name, [*plate]))

    def questions(self):
        """Outlines inside outlines, no layer touched: what could be two things is asked, never nested as one of them."""
        cut, circle = lambda layer: {"layer": layer}, lambda m, x, y, r, l: m.add_circle((x, y), r, dxfattribs={"layer": l})

        def poly(model, points, layer):
            return model.add_lwpolyline(points, close=True, dxfattribs={"layer": layer})

        def bracket(m):
            poly(m, [(0, 0), (200, 0), (200, 60), (60, 60), (60, 160), (0, 160)], "0")
            [circle(m, x, y, r, "0") for x, y in ((30, 130), (170, 30)) for r in (5, 10)]

        def sunk_plate(m):
            poly(m, [(0, 0), (190, 0), (200, 10), (200, 100), (0, 100)], "PLATE")
            [(circle(m, x, 50, 5, "HOLES"), circle(m, x, 50, 10, "SINKS")) for x in (30, 170)]

        def flange(m):
            [circle(m, 0, 0, r, "0") for r in (50, 20, 10)]

        def sign(m):
            self.outline(m, "PLATE", size=(200, 100))
            for x in (20, 140):
                self.outline(m, "LETTERS", (x, 25), (36, 50))
                self.outline(m, "LETTERS", (x + 10, 33), (16, 12))
            [circle(m, x, y, 3, "HOLES") for x in (8, 192) for y in (8, 92)]

        def cover(m):
            self.outline(m, "0", size=(300, 200))
            self.outline(m, "GROOVE", (30, 30), (240, 140))
            m.add_text("COVER 3 mm, 2 off", height=8, dxfattribs={"layer": "0", "insert": (0, -30)})
            [circle(m, x, y, 4, "HOLES") for x in (12, 288) for y in (12, 188)]

        def framed(layer):
            def draw(m):
                self.outline(m, layer, size=(420, 297))
                [self.outline(m, "CUT", (20 + 95 * i, 60), (80, 100)) for i in range(4)]
            return draw

        def washers(m):
            self.outline(m, "FRAME", size=(420, 297))
            [(circle(m, 70 + 130 * i, 150, 50, "OUTER"), circle(m, 70 + 130 * i, 150, 40, "INNER")) for i in range(3)]

        def tray(gap):
            def draw(m):
                poly(m, [(30, 0), (230, 0), (230, 30), (260, 30), (260, 130), (230, 130), (230, 160), (30, 160),
                         (30, 130), (0, 130), (0, 30), (30, 30)], "CUT")
                circle(m, 100, 80, 10, "CUT")
                folds = [(30 + gap, 30 + gap), (230 - gap, 30 + gap), (230 - gap, 130 - gap), (30 + gap, 130 - gap)]
                for start, end in zip(folds, folds[1:] + folds[:1]):
                    m.add_line(start, end, dxfattribs=cut("FOLD"))
            return draw

        for what, draw in {
            "a bracket with countersunk holes": bracket, "a plate with its sinks on a layer": sunk_plate,
            "a flange with a counterbore": flange, "a sign with letters": sign, "a cover with a groove": cover,
            "plain plates in a frame on FRAME": framed("FRAME"), "plain plates in a frame on 0": framed("0"),
            "washers in a frame": washers, "a tray with its folds 1 mm inside": tray(1), "a tray": tray(0),
        }.items():
            def drawn(doc):
                draw(doc.modelspace())
                return list(doc.modelspace())
            self.own("question", ("PLATE", "HOLES", "SINKS", "LETTERS", "GROOVE", "CUT", "FRAME", "OUTER", "INNER", "FOLD"),
                     drawn, answer=None)
            text = self.nest()
            self.say(f"{what} is asked about", " copies on " not in text and " copy on " not in text, text)

        def chosen(doc):
            framed("FRAME")(doc.modelspace())
            return list(doc.modelspace())
        self.own("question", ("CUT", "FRAME"), chosen, answer=None)
        program = self.program
        field = program.fields()["layer FRAME"]
        self.say("the open layer says so", field["value"]["text"] == "Choose...", field)
        self.say("and under it why", program.notes() == ["Goes round 4 others."], program.notes())
        text = self.nest()
        self.say("Nest only asks for it", text == "Choose what layer FRAME is.", text)
        text = program.status()
        self.say("the panel says what it may be", "goes round 4 others. The drawing's frame: choose Leave out." in text, text)
        program.choose("layer FRAME", "leave")
        field = program.fields()["layer FRAME"]
        self.say("a chosen layer is no longer open", field["options"] == ["Cut", "Mark", "Leave out"], field)
        text = program.status()
        self.say("and the question is gone", text == READY and not program.notes(), text)
        text = self.nest()
        self.say("and the plates are nested", "4 of 4 copies" in text, text)
        for role in ("cut", "mark"):
            program.choose("layer FRAME", role)
            text = program.status()
            self.say(f"with FRAME set to {role} the old text goes", text.startswith(CHANGED) and "copies" not in text, text)
            self.nest()
        program.choose("layer FRAME", "leave")
        text = program.status()
        self.say("also after a refusal", text == CHANGED, text)

    def leaving(self):
        """A layer that is left out, as the panel offers, although it has more on it than the frame."""
        cut = lambda layer: {"layer": layer}

        def framed(plates, holes):
            def draw(doc):
                model = doc.modelspace()
                self.outline(model, "0", size=(420, 297))
                for i in range(4):
                    self.outline(model, plates, (20 + 95 * i, 60), (80, 100))
                    model.add_circle((40 + 95 * i, 90), 5, dxfattribs=cut(holes))
                return list(model)
            return draw

        def holed(model):
            [model.add_circle((30 + 45 * i, 50), 8, dxfattribs=cut("HOLES")) for i in range(4)]
            return list(model)

        def mirrored(doc):
            corners = [(-200, 0), (0, 0), (0, 100), (-200, 100)]
            doc.modelspace().add_lwpolyline(corners, close=True, dxfattribs={"layer": "PLATE", "extrusion": (0, 0, -1)})
            return holed(doc.modelspace())

        def block(doc):
            self.outline(doc.blocks.new("PL"), "PLATE", size=(200, 100))
            doc.modelspace().add_blockref("PL", (0, 0), dxfattribs=cut("PLATE"))
            return holed(doc.modelspace())

        for what, draw, layer in (
            ("the frame and the plates", framed("0", "HOLES"), "0"), ("the frame and the holes", framed("CUT", "0"), "0"),
            ("the frame and the holes, which are not selected",
             lambda doc: [e for e in framed("CUT", "0")(doc) if e.dxf.layer == "CUT"], "0"),
            ("a mirrored plate", mirrored, "PLATE"), ("a block round the holes", block, "PLATE"),
        ):
            self.own("leaving", ("CUT", "HOLES", "PLATE"), draw, answer=None)
            if what == "the frame and the holes":
                seen = self.program.status()
                self.say("the panel warns of a layer with more than the frame", "Only the drawing's frame and title: "
                         "choose Leave out." in seen, seen)
            for name, field in self.program.fields().items():
                if name == f"layer {layer}":
                    self.program.choose(name, "leave")
                elif name.startswith("layer ") and field["value"]["text"] == "Choose...":
                    self.program.choose(name, "cut")
            text = self.nest()
            if draw is block:
                # It may be the frame, so it is only told.
                self.say(f"{what} is told when it is left out",
                         text.count("inside an outline on layer PLATE that is left out") == 1, text)
            else:
                self.say(f"{what} on a layer that is left out: nothing is nested", " copies on " not in text, text)

    def sticky(self):
        """An answer is about the outlines that it was given for, not about whatever comes to their layer."""
        program, frame, plate, hole = self.program, [], [], []

        def draw(doc):
            model = doc.modelspace()
            ring = lambda x: model.add_circle((x, 50), 8, dxfattribs={"layer": "HOLES"})
            plates = [self.outline(model, "CUT", (20 + 95 * i, 60), (80, 100)) for i in range(4)]
            frame[:] = [self.outline(model, "0", size=(420, 297)), *plates]
            plate[:] = [self.outline(model, "0", (1000, 0), (200, 100)), *(ring(1030 + 45 * i) for i in range(4))]
            hole[:] = [ring(1500)]
            return frame

        select = lambda objects: program.must(program.act("select", handles=[e.dxf.handle for e in objects]))
        role = lambda: program.fields()["layer 0"]["value"]["text"]
        self.own("sticky", ("CUT", "HOLES"), draw, answer="leave")
        text = self.nest()
        self.say("the frame on 0 is left out", "4 of 4 copies" in text, text)
        select(plate)
        self.say("a plate on 0 is asked about", role() == "Choose...", role())
        text = self.nest()
        self.say("and not nested before", text == "Choose what layer 0 is.", text)
        select(frame)
        self.say("the frame has kept its answer", role() == "Leave out", role())
        select(plate)
        program.choose("layer 0", "cut")
        text = self.nest()
        self.say("cut, it is a plate with its holes", "1 part, 4 holes" in text, text)
        select(frame + plate)
        self.say("both together are asked about", role() == "Choose...", role())
        select(plate)
        self.say("the plate has kept its answer", role() == "Cut", role())

        select(frame + plate[:1] + hole)
        self.say("a plate without holes changes nothing", role() == "Leave out", role())
        move = [-400, 0]
        program.must(program.act("entities_transform", handles=[hole[0].dxf.handle], action="move", vector=move))
        text = self.nest()
        self.say("but it is asked about once it has one", text == "Choose what layer 0 is.", text)

    def memory(self):
        """A layer left out before it had holes on it: the answer does not cover them, whatever it was given for."""
        program = self.program
        select = lambda objects: program.must(program.act("select", handles=[e.dxf.handle for e in objects]))
        role = lambda: program.fields()["layer 0"]["value"]["text"]
        plates = []

        def holed(model, at):
            plates[:] = [self.outline(model, at=(x, at), size=(100, 60)) for x in (1000, 1120, 1240)]
            return [model.add_circle((x, at + 30), 10, dxfattribs={"layer": "0"}) for x in (1050, 1170, 1290)]

        def legend(doc):
            model = doc.modelspace()
            self.holes = holed(model, 0)
            self.box = [self.outline(model, "0", (0, 200), (150, 40))]
            return [self.outline(model), *self.box]
        self.own("legend", ("CUT",), legend, answer=None)
        program.choose("layer 0", "leave")
        text = self.nest()
        self.say("a legend's box is left out", "1 of 1 copy" in text, text)
        select(plates + self.holes)
        self.say("holes on its layer are asked about", role() == "Choose...", role())
        line = "Layer 0 was left out, but now 3 outlines on it lie inside your parts."
        self.say("with what has changed", line in program.notes(), program.notes())
        program.choose("layer 0", "cut")
        if program.fields()["layer CUT"]["value"]["text"] == "Choose...":
            program.choose("layer CUT", "cut")
        text = self.nest()
        self.say("cut, they are holes", "3 parts, 3 holes" in text, text)

        def frame(doc):
            model = doc.modelspace()
            self.outline(model, "0", (-20, -20), (300, 200))
            self.holes = holed(model, 0)
            self.part = self.outline(model)
            return [self.part]
        self.own("frame", ("CUT",), frame, answer=None)
        text = self.nest()
        self.say("a frame that is not selected stops", "copy on" not in text, text)
        program.choose("layer 0", "leave")
        text = self.nest()
        self.say("left out, it does not", "1 of 1 copy" in text, text)
        select(plates)
        text = self.nest()
        self.say("holes on its layer, not selected, are asked about", text == "Choose what layer 0 is.", text)
        text = program.status()
        self.say("with what has changed and what to do", line in text and "select them too" in text, text)
        select([self.part])
        text = self.nest()
        text = self.nest() if "New in the list" in text else text
        self.say("the frame has kept its answer", "1 of 1 copy" in text, text)

        # The answer is as old as the layout: what was drawn since is not covered.
        self.own("legend", ("CUT",), legend, answer=None)
        program.choose("layer 0", "leave")
        self.nest()
        program.command("-LAYER S 0 ")
        program.command("CIRCLE 50,30 5")
        self.refused("Place after a hole was drawn on a layer that is left out", "1 outline on it lies inside", self.place)

        # Handles are the same in every drawing that begins alike.
        path = self.path.with_name("twin.dxf")
        path.write_bytes(self.path.with_name("legend.dxf").read_bytes())
        program.open(path, tab=False)
        select(self.box)
        program.command("NEST")
        self.say("another drawing begins without answers", role() == "Cut", role())

    def sequence(self):
        """Selections and answers in any order: a layout without all that lies in a part, or without what a part lies
        in, says so before Place."""
        program, groups = self.program, {}

        def draw(doc):
            model = doc.modelspace()
            box = lambda layer, x, y, w, h: self.outline(model, layer, (x, y), (w, h))
            ring = lambda layer, x, y: model.add_circle((x, y), 8, dxfattribs={"layer": layer})
            groups.update({
                "frame": [box("0", 0, 0, 420, 297)],
                "plates in it": [box("CUT", x, 60, 80, 100) for x in (20, 115)],
                "their holes": [ring("HOLES", 60, 110), ring("0", 155, 110)],
                "legend": [box("0", 0, 400, 150, 40)],
                "plates": [box("CUT", x, 0, 100, 60) for x in (1000, 1120)],
                "holes on 0": [ring("0", 1050, 30), *(
                    model.add_arc((1170, 30), 8, start, start + 180, dxfattribs={"layer": "0"}) for start in (0, 180))],
                "plate on 0": [box("0", 1000, 200, 200, 100)],
                "holes in it": [ring("HOLES", x, 250) for x in (1050, 1150)],
            })
            return groups["plates"]
        self.own("sequence", ("CUT", "HOLES"), draw)
        boxes = {}
        for entity in itertools.chain(*groups.values()):
            box = ezdxf.bbox.extents([entity])
            boxes[entity.dxf.handle] = (box.extmin.x, box.extmin.y, box.extmax.x, box.extmax.y, entity.dxf.layer)
        inside = lambda a, b: b[0] < a[0] and b[1] < a[1] and a[2] < b[2] and a[3] < b[3]
        pairs = [(a, b) for a, b in itertools.permutations(boxes, 2) if inside(boxes[a][:4], boxes[b][:4])]
        dice, layouts, untold = random.Random(4), 0, []
        # Mostly what a person would do, or nearly every try would be refused.
        scenes = [("plates in it", "their holes", "frame"), ("plates", "holes on 0", "legend"), ("plate on 0", "holes in it")]
        likely = {"Cut": 6, "Leave out": 3, "Mark": 1, "Stop if on a part": 1}
        for step in range(40):
            some = [name for scene in dice.sample(scenes, dice.choice((1, 1, 2))) for name, share in
                    zip(scene, (0.9, 0.6, 0.3)) if dice.random() < share] or ["plates"]
            program.must(program.act("select", handles=[e.dxf.handle for name in some for e in groups[name]]))
            trail = [some]
            for attempt in range(6):
                for name, field in program.fields().items():
                    if not name.startswith("layer "):
                        continue
                    if dice.random() < (0.8 if field["value"]["text"] == "Choose..." else 0.1 + 0.05 * attempt):
                        options = [option for option in field["options"] if option in likely]
                        option = dice.choices(options, [likely[option] for option in options])[0]
                        program.choose(name, option)
                        trail.append(f"{name}: {option}")
                try:
                    program.button("run")
                except serve.Refused as refused:
                    trail.append(str(refused))
                    continue
                while re.search(r"^(Finding|Finishing|\d+ s left\. No)", text := program.status(), re.MULTILINE):
                    program.wait(100, 500)
                if " so far" in text:
                    text = program.button("stop")
                trail.append(text)
                if "Place draws it" in text:
                    break
            else:
                continue
            layouts += 1
            self.place()
            copies = json.loads(self.trace.read_text())["copies"]
            for members in (set(copy["members"]) for copy in copies):
                for pair in pairs:
                    inner, outer = (handle in members for handle in pair)
                    layer = boxes[pair[1] if inner else pair[0]][4]
                    said = rf"inside (an outline|outlines) on layer {layer} that|your parts (is|are) left out \(layer {layer}\)"
                    if inner != outer and not re.search(said, text):
                        untold.append((step, pair, trail))
            program.must(program.act("undo"))
        self.say(f"{layouts} layouts of 40 selections in any order miss nothing unsaid", layouts > 10 and not untold,
                 (layouts, untold[:2]))

    def again(self):
        """After Place the parts are still selected: another number, and Nest works."""
        program = self.program
        self.nested()
        self.place()
        program.number("copies", 3)
        text = program.status()
        self.say("with another number the panel still says that the layout was placed",
                 text.startswith("The last layout is placed") and text.endswith(CHANGED), text)
        text = self.nest()
        self.say("Nest works again right after Place", "6 of 6 copies" in text, text)
        # Pressed before the panel has caught up with another selection.
        program.must(program.act("select", handles=[self.plate, self.hole]))
        text = self.nest()
        self.say("and right after another selection it goes by that", "not selected: text" in text, text)

    def anchors(self):
        """A number that lies well inside its plate is not said to run out of it, however it is anchored."""
        for what, x, halign in (("centred", 60, 1), ("right-aligned", 115, 2)):
            def draw(doc):
                model = doc.modelspace()
                look = {"layer": "TEXT", "insert": (x, 25), "align_point": (x, 25), "halign": halign}
                return [self.outline(model, size=(120, 60)), model.add_text("P-1024-A", height=8, dxfattribs=look)]
            self.own("anchors", ("CUT", "TEXT"), draw)
            text = self.nest()
            self.say(f"a {what} number is nested without a warning", "1 of 1 copy" in text and "TEXT" not in text, text)

        def beside(doc):
            model = doc.modelspace()
            model.add_text("SEE NOTE 7", height=8, dxfattribs={"layer": "TEXT", "insert": (-30, 25)})
            return [self.outline(model, size=(120, 60))]
        self.own("beside", ("CUT", "TEXT"), beside)
        text = self.nest()
        self.say("a text that reaches into a part from beside it is mentioned", "layer TEXT" in text, text)

    def all(self):
        return [e["handle"] for e in self.program.must(self.program.ask("query", limit=10_000))["entities"]]

    def drawings(self):
        program = self.program
        self.nested()
        first = program.document
        program.document = None
        program.must(program.act("new"))
        program.document = program.state()["document_id"]
        self.say("another drawing is in front", program.document != first)
        self.say("the panel has turned to it", program.status().startswith("Select the"), program.status())
        self.refused("Place in another tab", "no nest of this drawing", self.place)
        # A nest of its own there leaves the first one alone.
        program.must(program.ask("open", path=str(self.path)))
        program.must(program.act("select", handles=self.selected))
        numbers = [program.fields()[name]["value"] for name in ("width", "height", "copies")]
        self.say("which starts with the sheet used last", numbers == ["700", "400", "1"], numbers)
        program.number("copies", 3)
        program.number("width", 900)
        program.button("run")
        text = program.ended()
        self.say("and gets a nest of its own", "6 of 6 copies" in text, text)
        program.must(program.act("activate", document_id=first))
        program.document = first
        numbers = [program.fields()[name]["value"] for name in ("width", "copies")]
        self.say("the first drawing's form and nest are kept", numbers == ["700", "2"] and
                 "4 of 4 copies" in program.status(), (numbers, program.status()))
        text = self.place()
        self.say("Place in its own tab again", text.startswith("Placed to the right of your drawing: 4 of 4"), text)
        self.ready()
        first = program.document
        program.button("run")
        program.document = None
        program.must(program.act("new"))
        program.document = program.state()["document_id"]
        program.command("NEST")
        began, texts = time.time(), set()
        while time.time() - began < 14:
            texts.add(program.status())
            program.wait(100, 500)
        self.say("a search says nothing over another drawing", texts == {"Select the objects of your parts, then press Nest."}, texts)
        program.must(program.act("activate", document_id=first))
        program.document = first
        program.wait(1500, 5000)
        text = program.status()
        self.say("and has its say when its own is back", "4 of 4 copies" in text, text)
        self.say("with a layout that can be placed", self.place().startswith("Placed to"))
        self.nested()
        tab = program.state()["document_id"]
        program.must(program.ask("new"))
        self.say("the old-style new keeps the tab", program.state()["document_id"] == tab and program.objects() == 0)
        self.refused("Place in another drawing in the same tab", "gone or changed", lambda: program.command("NEST_PLACE"))

    def changes(self):
        program = self.program
        self.nested()
        program.must(program.act("entities_delete", handles=[self.hole]))
        self.refused("Place after a hole was erased", self.hole, self.place)
        self.nested()
        program.must(program.act("entities_transform", handles=[self.plate], action="move", vector=[1, 0]))
        self.refused("Place after a part was moved", self.plate, self.place)
        self.nested()
        program.command("CIRCLE 160,50 5")
        self.refused("Place after a hole was drawn", "Then press Nest again.", self.place)
        program.must(program.act("undo"))
        text = program.status()
        self.say("UNDO of that takes the refusal away", "Place draws it" in text, text)
        self.nested()
        program.command("LINE 0,900 50,900")
        self.say("a line drawn elsewhere does not matter", self.place().startswith("Placed to"))

        def discs(doc):
            model = doc.modelspace()
            return [model.add_circle(at, 10, dxfattribs={"layer": "HOLES"}) for at in ((60, 60), (540, 60), (300, 250))]
        self.own("discs", ("HOLES",), discs, width=2000, height=1000)
        text = self.nest()
        self.say("three discs are nested", "3 of 3 copies" in text, text)
        for side in ("12,0 588,0", "600,12 600,288", "588,300 12,300", "0,288 0,12"):
            program.command(f"LINE {side}")
        self.refused("Place after the sides of a plate were drawn round them", "3 parts lie inside lines", self.place)
        # Whoever draws has nothing selected any more.
        program.must(program.act("select", handles=[disc.dxf.handle for disc in self.chosen]))
        program.command("NEST")
        text = self.nest()
        self.say("Nest tells it", "3 parts lie inside lines" in text and "3 of 3 copies" in text, text)
        program.command("LINE 0,900 50,900")
        self.say("and what it has told keeps nobody from placing", self.place().startswith("Placed to"))

    def stopping(self):
        program = self.program
        self.ready(seconds=30)
        program.button("run")
        self.refused("Place during the search", "Still searching", self.place)
        slowest, texts = 0, set()
        for number in range(8):
            began = time.time()
            program.command(f"LINE {number},900 {number},950")
            slowest = max(slowest, time.time() - began)
            texts.add(program.status())
            program.wait(0, 100)
            time.sleep(0.6)
        self.say("the person draws during the search", slowest < 1, slowest)
        self.say("the panel counts down", len(texts) >= 4, texts)
        self.say("and says when it may be stopped", any("press Stop now" in text for text in texts), texts)
        text = program.button("stop")
        self.say("Stop keeps the best layout", text.startswith("Stopped.") and "4 of 4 copies" in text, text)
        self.say("and it can be placed", self.place().startswith("Placed to the right of your drawing: 4 of 4"))

    def overtaken(self):
        """A run ends while a later one is on or has been stopped: its answer never shows."""
        program = self.program
        self.ready(copies=1)
        program.button("run")
        time.sleep(4)
        program.number("copies", 3)
        program.button("run")
        began, texts = time.time(), []
        while time.time() - began < 9:
            texts.append(program.status())
            program.wait(100, 500)
        late = [text for text in texts if "of 2" in text or "s left" not in text and "Finding" not in text]
        self.say("a run that was overtaken stays silent", not late, late)
        text = program.ended()
        self.say("the later one is shown", "6 of 6 copies" in text, text)
        self.ready(copies=1)
        program.button("run")
        time.sleep(4)
        program.button("stop")
        began, texts = time.time(), set()
        while time.time() - began < 14:
            texts.add(program.status())
            program.wait(100, 500)
        self.say("so does one that was stopped", len(texts) == 1 and texts.pop().startswith("Stopped."), texts)


def main(options):
    checks = Checks(options)
    try:
        failed = checks.run()
    finally:
        checks.program.close()
    print(f"{failed} failed" if failed else "all hold")
    return failed
