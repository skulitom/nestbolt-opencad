"""Runs the plugin in the real Open CAD Studio without a window (its --serve mode).

    python tools/serve.py nest drawing.dxf [--out placed.dxf] [--trace trace.json] [--sheet 1000 500] [--gap 2]
           [--margin 5] [--copies 1] [--turning any|quarter|none] [--seconds 10|30|60] [--layer CUT=cut] ...
    python tools/serve.py orders order.json ...   drawings with their orders, as check/drawings.py writes them
    python tools/serve.py checks [name ...]       what must be refused, undone, stopped and kept apart (needs ezdxf)

The program is named by --program or OPENCADSTUDIO, the plugin's folder (tools/package.py) by --dist. Everything the
program writes stays in run/.
"""
import argparse, hashlib, json, os, pathlib, queue, re, shutil, subprocess, sys, threading, time, tomllib

ROOT = pathlib.Path(__file__).resolve().parents[1]
PANEL = "nestbolt"


class Refused(Exception):
    pass


class Program:
    """The program in --serve mode: one JSON line a request, one an answer."""

    def __init__(self, program, dist, run, **environment):
        self.run = pathlib.Path(run).resolve()
        self.asked = 0
        self.document = None
        env = dict(os.environ, OCS_PLUGINS_DIR=str(self.install(pathlib.Path(dist))), **environment)
        for name in ("APPDATA", "LOCALAPPDATA", "TEMP", "TMP"):
            env[name] = str(self.run / "profile" / name)
            os.makedirs(env[name], exist_ok=True)
        self.errors = open(self.run / "stderr.log", "w", encoding="utf-8")
        self.process = subprocess.Popen([str(program), "--serve"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=self.errors, env=env, cwd=self.run, text=True, encoding="utf-8")
        self.lines = queue.Queue()
        threading.Thread(target=lambda: [self.lines.put(line) for line in self.process.stdout], daemon=True).start()
        self.lines.get(timeout=180)

    def install(self, dist):
        """The plugin as the Plugin Manager would leave it, approved by its line in plugin.lock.json."""
        folder = self.run / "plugins"
        shutil.rmtree(folder, ignore_errors=True)
        manifest = tomllib.loads((dist / "plugin.toml").read_text(encoding="utf-8"))["plugin"]
        library = next(file for file in dist.iterdir() if file.suffix in (".dll", ".so", ".dylib"))
        own = folder / manifest["id"]
        own.mkdir(parents=True)
        for file in (dist / "plugin.toml", library):
            shutil.copyfile(file, own / file.name)
        sha256 = hashlib.sha256(library.read_bytes()).hexdigest()
        entry = {"sha256": sha256, "library": library.name, "version": manifest["version"]}
        lock = {"version": 1, "plugins": {manifest["id"]: entry}}
        (folder / "plugin.lock.json").write_text(json.dumps(lock), encoding="utf-8")
        return folder

    def ask(self, op, wait=90, **fields):
        self.process.stdin.write(json.dumps({"op": op, **fields}) + "\n")
        self.process.stdin.flush()
        return json.loads(self.lines.get(timeout=wait))

    def act(self, op, wait=90, **fields):
        """A request of their protocol 1, which names the drawing and answers with the program's state."""
        self.asked += 1
        if self.document is not None:
            fields.setdefault("document_id", self.document)
        return self.ask(op, wait, protocol=1, request_id=f"r{self.asked}", **fields)

    def must(self, answer):
        if not answer.get("ok"):
            raise Refused(answer.get("error") or json.dumps(answer)[:400])
        return answer

    def state(self):
        answer = self.act("state")
        return answer.get("state") or answer.get("result") or answer

    def open(self, path, tab=True):
        """Opens a drawing in a tab of its own, or in place of the one in front."""
        # Not only for that: in 2026.53 the request "open" can bring an older drawing of the same tab back, when the tab
        # was edited before. It needs no plugin: open A, draw a line, open B, open B again, and A is there.
        self.document = None
        if tab:
            self.must(self.act("new"))
        told = self.must(self.ask("open", path=str(pathlib.Path(path).resolve())))["total"]
        self.document = self.state()["document_id"]
        self.wait(500)
        if self.objects() != told:
            raise Refused(f"the program shows another drawing than {path}")

    def wait(self, quiet=5000, timeout=60000):
        return self.must(self.ask("plugin_wait", 120, quiet_ms=quiet, timeout_ms=timeout))

    def command(self, line):
        return self.must(self.ask("run", cmd=line))

    def panel(self):
        # What the plugin does by itself, after a selection for example, is served in a pause.
        self.wait(150, 1500)
        return next(panel for panel in self.state()["plugin_panels"] if panel["id"] == PANEL)["fields"]

    def fields(self):
        """The panel's controls by id."""
        return {field["id"]: field for field in self.panel() if "id" in field}

    def headings(self):
        """The panel's headings, which the program reports as they are written in its own code."""
        return [field["kind"].split('"')[1] for field in self.panel() if field["kind"].startswith("StyledText")]

    def notes(self):
        """The lines between the panel's controls."""
        return [field["text"] for field in self.panel() if field["kind"] == "InfoText"]

    def status(self):
        return self.fields()["status"]["value"]

    def ended(self):
        """Waits until the search is over and gives back what the panel says then."""
        while re.search(r"^(Finding|Finishing|\d+ s left)", text := self.status(), re.MULTILINE):
            self.wait(100, 500)
        return text

    def number(self, control, value):
        self.must(self.act("panel_input", panel_id=PANEL, control_id=control, text=str(value)))

    def choose(self, control, option):
        """Picks an option by the beginning of its name."""
        options = self.fields()[control]["options"]
        index = next(i for i, name in enumerate(options) if name.lower().startswith(option.lower()))
        value = {"index": index, "text": options[index]}
        self.must(self.act("panel_action", panel_id=PANEL, control_id=control, action="change", value=value))

    def layers(self):
        """The panel's layers in their order, each with whether something on it is selected."""
        fields = self.fields().items()
        return {name[6:]: "Cut" in field["options"] for name, field in fields if name.startswith("layer ")}

    def button(self, control):
        """Presses a button of the panel and gives back what the panel says then."""
        answer = self.act("panel_button", panel_id=PANEL, control_id=control)
        if not answer.get("ok"):
            raise Refused(answer.get("error") or json.dumps(answer)[:400])
        return self.status()

    def objects(self):
        return self.must(self.ask("entities"))["total"]

    def close(self):
        try:
            self.process.stdin.close()
            self.process.wait(15)
        except Exception:
            self.process.kill()
            self.process.wait()
        self.errors.close()


def handles(path):
    import ezdxf
    return [e.dxf.handle for e in ezdxf.readfile(path).modelspace()]


def nest(program, options):
    """The whole way: open, select, NEST, fill in, Nest, wait, Place, save. Gives back the last line of the panel."""
    program.open(options.drawing)
    program.must(program.act("select", handles=options.select or handles(options.drawing)))
    program.command("NEST")
    fill(program, options)
    began = time.time()
    text = program.button("run")
    if "press Nest again" in text:
        text = program.button("run")
    print(f"NEST_RUN answered in {time.time() - began:.2f} s: {text}")
    program.wait()
    print(f"after {time.time() - began:.1f} s: {program.status()}")
    began = time.time()
    text = program.button("place")
    print(f"NEST_PLACE answered in {time.time() - began:.2f} s: {text}")
    program.must(program.act("save", path=str(pathlib.Path(options.out).resolve()), overwrite=True))
    return text


def fill(program, options):
    for control, value in (("width", options.sheet[0]), ("height", options.sheet[1]), ("gap", options.gap),
                           ("margin", options.margin), ("copies", options.copies)):
        if value is not None:
            program.number(control, value)
    program.choose("turning", {"any": "any", "quarter": "90", "none": "none"}[options.turning])
    program.choose("seconds", str(options.seconds))
    listed = program.layers()
    for layer in options.layer:
        name, role = layer.rsplit("=", 1)
        if name in listed:
            program.choose(f"layer {name}", role.replace("_", " "))
        else:
            print(f"the panel lists no layer {name}, but {', '.join(listed) or 'none at all'}")


def orders(program, options, trace):
    """Nests each order's drawing and has check/verify.py look at what the program saved."""
    faults = 0
    out = options.run / "orders"
    out.mkdir(exist_ok=True)
    for file in map(pathlib.Path, options.drawing):
        order = json.loads(file.read_text(encoding="utf-8"))
        name = file.stem
        # NAME.guess.json is another order for NAME.dxf: no layer is touched.
        drawing = file.with_name(f"{file.name.split('.')[0]}.dxf")
        saved, traced = out / f"{name}-placed.dxf", out / f"{name}-trace.json"
        for old in (saved, traced, trace):
            old.unlink(missing_ok=True)
        roles = {"cut": "cut", "mark": "mark", "leave": "leave out"}
        given = argparse.Namespace(**{
            **{key: order[key] for key in ("sheet", "gap", "margin", "copies", "seconds")},
            "turning": {"90": "quarter"}.get(order["turning"], order["turning"]),
            "layer": [f"{layer}={roles[role]}" for layer, role in order.get("layers", {}).items()]})
        try:
            program.open(drawing)
            program.must(program.act("select", handles=order["selected"]))
            program.command("NEST")
            if "units_answer" in order:
                program.choose("unit", {"mm": "milli", "in": "inch"}[order["units_answer"]])
            fill(program, given)
            program.button("run")
            text = program.ended()
            if "Place draws it" not in text:
                raise Refused(text)
            text = program.button("place")
            program.must(program.act("save", path=str(saved.resolve())))
            shutil.move(trace, traced)
        except Refused as refused:
            text = str(refused)
        (out / f"{name}.txt").write_text(text, encoding="utf-8")
        files = [str(f) if f.exists() else "-" for f in (saved, traced)]
        verify = [sys.executable, str(ROOT / "check/verify.py"), str(drawing), *files, str(file),
                  "--message", f"@{out / f'{name}.txt'}"]
        found = subprocess.run(verify, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding="utf-8")
        faults += found.returncode != 0
        print(f"{name}: {text.splitlines()[0]}\n    {found.stdout.strip()}", flush=True)
    return faults


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=("nest", "orders", "checks"))
    parser.add_argument("drawing", nargs="*")
    parser.add_argument("--program", default=os.environ.get("OPENCADSTUDIO"))
    parser.add_argument("--dist", type=pathlib.Path, default=ROOT / "target/dist")
    parser.add_argument("--run", type=pathlib.Path, default=ROOT / "run")
    parser.add_argument("--out", type=pathlib.Path)
    parser.add_argument("--trace", type=pathlib.Path)
    parser.add_argument("--select", nargs="*", help="handles; without it all of model space")
    parser.add_argument("--sheet", nargs=2, type=float, default=(None, None))
    parser.add_argument("--gap", type=float)
    parser.add_argument("--margin", type=float)
    parser.add_argument("--copies", type=int)
    parser.add_argument("--turning", choices=("any", "quarter", "none"), default="any")
    parser.add_argument("--seconds", type=int, choices=(10, 30, 60), default=10)
    parser.add_argument("--layer", action="append", default=[], metavar="NAME=cut|mark|leave_out|stop")
    options = parser.parse_args()
    if not options.program or not (options.drawing or options.what == "checks"):
        parser.error("name the program (--program or OPENCADSTUDIO) and a drawing")
    options.run = options.run.resolve()
    options.run.mkdir(parents=True, exist_ok=True)
    if options.what == "checks":
        import serve_checks
        sys.exit(serve_checks.main(options))
    options.drawing = options.drawing if options.what == "orders" else options.drawing[0]
    options.out = options.out or options.run / "placed.dxf"
    trace = (options.trace or options.run / "trace.json").resolve()
    trace.unlink(missing_ok=True)
    program = Program(options.program, options.dist, options.run, NESTBOLT_OPENCAD_TRACE=str(trace))
    try:
        if options.what == "orders":
            sys.exit(orders(program, options, trace))
        nest(program, options)
        print(f"{options.out}\n{trace}")
    except Refused as refused:
        sys.exit(f"refused: {refused}")
    finally:
        program.close()


if __name__ == "__main__":
    main()
