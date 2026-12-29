"""Builds the plugin's release library and lays out what a release holds, as the program's Plugin Manager reads it:

    <id>-<system>-<processor>.<dll, so or dylib>, its .sha256, plugin.toml, LICENSE and
    THIRD-PARTY-NOTICES-<system>-<processor>.txt, as each system's library is linked with other packages

    python tools/package.py [--out target/dist] [--library built.dll]
"""
import argparse, hashlib, json, os, pathlib, platform, shutil, subprocess, sys, tomllib

ROOT = pathlib.Path(__file__).resolve().parents[1]
PACKAGE = "nestbolt-opencad"
SYSTEMS = {"Windows": ("windows", "nestbolt_opencad.dll"), "Linux": ("linux", "libnestbolt_opencad.so"),
           "Darwin": ("macos", "libnestbolt_opencad.dylib")}
PROCESSORS = {"amd64": "x86_64", "x86_64": "x86_64", "arm64": "aarch64", "aarch64": "aarch64"}
PREFACE = """Nestbolt for Open CAD Studio {version}: third-party notices

The plugin is free software under the GNU General Public License, version 3 (see LICENSE).
Its source, with the versions of everything below: https://github.com/skulitom/nestbolt-opencad

Linked in unchanged:
- Nestbolt's engine (MIT), from https://github.com/skulitom/Nestbolt; it adapts a penalty of Sparrow 0.3.0 (MIT).
- jagua-rs (MPL-2.0). Its source: https://github.com/JeroenGar/jagua-rs and https://crates.io/crates/jagua-rs
- Open CAD Studio's plugin API (GPL-3.0-only): https://github.com/HakanSeven12/OpenCADStudio
- opencaddocument (MPL-2.0). Its source: https://github.com/HakanSeven12/opencaddocument
- acadrust (MPL-2.0). Its source: https://github.com/hakanaktt/acadrust
- The Rust standard library (MIT OR Apache-2.0): https://github.com/rust-lang/rust
"""

# For the packages that hold no licence file.
MIT = """{package} holds no licence file. It names the licence {license}, and as its authors {authors}.

MIT License

Copyright (c) {authors}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""


def cargo(*arguments, **options):
    return subprocess.run(["cargo", *arguments], cwd=ROOT, check=True, **options)


def metadata(target):
    text = cargo("metadata", "--locked", "--format-version", "1", "--filter-platform", target,
                 stdout=subprocess.PIPE, encoding="utf-8").stdout
    return json.loads(text)


def linked(data):
    """The packages the library is linked with: no build tools and no tests."""
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    packages = {package["id"]: package for package in data["packages"]}
    todo = [next(i for i, package in packages.items() if package["name"] == PACKAGE)]
    seen = set()
    while todo:
        node = todo.pop()
        if node in seen:
            continue
        seen.add(node)
        todo += [d["pkg"] for d in nodes[node]["deps"] if any(kind["kind"] is None for kind in d["dep_kinds"])]
    chosen = (packages[i] for i in seen if not any("proc-macro" in t["kind"] for t in packages[i]["targets"]))
    return sorted(chosen, key=lambda package: (package["name"], package["version"]))


def notices(data, version):
    lines, texts = [PREFACE.format(version=version), "Package, version, licence, source:"], {}
    engine = ROOT / "vendor/nestbolt"
    extra = {"nestbolt-core": [engine / "LICENSE", engine / "crates/core/Sparrow_LICENSE"]}
    for package in linked(data):
        if package["name"].startswith("nestbolt-opencad"):
            continue
        if not package["license"]:
            sys.exit(f"{package['name']} names no licence")
        name = f"{package['name']} {package['version']}"
        source = package.get("repository") or f"https://crates.io/crates/{package['name']}"
        lines.append(f"- {name}, {package['license']}, {source}")
        folder = pathlib.Path(package["manifest_path"]).parent
        kinds = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")
        files = {f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(kinds)}
        for file in sorted(files) + extra.get(package["name"], []):
            text = "\n".join(line.rstrip() for line in file.read_text(encoding="utf-8").splitlines()).strip()
            texts.setdefault(text, []).append(f"{name}, {file.name}")
        if package["name"] in extra or package["name"] == "nestbolt-validator":
            continue
        if not files and "MIT" in package["license"]:
            authors = ", ".join(package["authors"]) or f"the {package['name']} developers"
            text = MIT.format(package=name, license=package["license"], authors=authors)
            texts[text] = [name]
        elif not files and package["license"] != "GPL-3.0-only":
            sys.exit(f"{name} holds no licence file: add its text here")
    for text, owners in texts.items():
        lines += ["", "=" * 100, *owners, "-" * 100, "", text]
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", type=pathlib.Path, default=ROOT / "target/dist")
    parser.add_argument("--library", type=pathlib.Path, help="a library built elsewhere, such as in a container")
    parser.add_argument("--jobs", default=os.environ.get("CARGO_BUILD_JOBS", str(os.cpu_count())))
    options = parser.parse_args()

    system, built = SYSTEMS[platform.system()]
    manifest = tomllib.loads((ROOT / "plugin.toml").read_text(encoding="utf-8"))
    platform_name = f"{system}-{PROCESSORS[platform.machine().lower()]}"
    name = f"{manifest['plugin']['id']}-{platform_name}{pathlib.Path(built).suffix}"
    target = subprocess.run(["rustc", "-vV"], cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8").stdout
    data = metadata(target.split("host: ")[1].split()[0])
    version = next(p["version"] for p in data["packages"] if p["name"] == PACKAGE)
    if manifest["plugin"]["version"] != version:
        sys.exit(f"plugin.toml says {manifest['plugin']['version']} and Cargo.toml {version}")

    library = options.library
    if not library:
        environment = dict(os.environ)
        if system == "windows":
            # The C runtime goes in, so that no Visual C++ package is needed.
            environment["RUSTFLAGS"] = "-C target-feature=+crt-static"
        cargo("build", "--release", "--locked", "-p", PACKAGE, "-j", options.jobs, env=environment)
        library = pathlib.Path(data["target_directory"]) / "release" / built
    content = library.read_bytes()
    if b"ocs_plugin_api_version" not in content:
        sys.exit(f"{library} is no plugin")
    if b"vcruntime140" in content.lower():
        sys.exit(f"{library} needs the Visual C++ runtime")

    shutil.rmtree(options.out, ignore_errors=True)
    options.out.mkdir(parents=True)
    (options.out / name).write_bytes(content)
    (options.out / f"{name}.sha256").write_text(f"{hashlib.sha256(content).hexdigest()}  {name}\n", newline="\n")
    for file in ("plugin.toml", "LICENSE"):
        shutil.copyfile(ROOT / file, options.out / file)
    (options.out / f"THIRD-PARTY-NOTICES-{platform_name}.txt").write_text(notices(data, version), encoding="utf-8", newline="\n")
    for file in sorted(options.out.iterdir()):
        print(f"{file.stat().st_size:>12,}  {file}")


if __name__ == "__main__":
    main()
