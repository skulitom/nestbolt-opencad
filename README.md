# Nestbolt for Open CAD Studio

Select the parts in your drawing, press **Nest**, and get them laid out on sheets for laser, plasma, waterjet or CNC cutting, without leaving [Open CAD Studio](https://github.com/HakanSeven12/OpenCADStudio). The engine is [Nestbolt](https://github.com/skulitom/Nestbolt), which runs on your computer. The plugin makes no network connection.

**Version 0.1.0 is not released yet.** This page describes what is on the main branch.

![The panel beside five selected plates. It says: 5 parts, 15 holes, 5 marks, and 20 of 20 copies on 2 sheets so far.](docs/panel.png)

## How it works

1. Select the objects of your parts: outlines, holes, bend lines, part numbers.
2. Type `NEST`, or press **Nest parts** on the Nestbolt tab.
3. Fill in the sheet's width and height, the gap between parts and the margin at the edge, in the drawing's own units. The plugin proposes what each layer is: **Cut**, **Mark** or **Leave out**. Where a drawing can be read in two ways, it asks you to choose.
4. Press **Nest**. The panel says what it understood, for example "32 parts, 118 holes, 40 marks". Read that line. You can go on drawing while it searches for 10, 30 or 60 seconds.
5. Press **Place**. The sheets appear to the right of your drawing. Your originals are not touched, and one undo takes the whole layout away.

![A large plate and two dozen small parts, and beside them the sheet with all 25 placed. The small parts lie in the large plate's opening.](docs/placed.png)

Each copy is made from your own objects, so an arc stays an arc. The copies are on layers named `NEST_` and the original layer, the sheets on `NEST_SHEET`.

## What it refuses

A part cut without its hole costs a sheet, so the plugin stops and names the objects when something is not clear:

- something lies inside a part and is not going with it, such as a hole you did not select, a block or a hatch;
- an outline is open, has its corners missing, or has a line that runs out and back;
- an outline goes round shapes on another layer: a frame or a plate with holes? You choose;
- something to cut lies inside a hole. A countersink or an engraving goes on a layer of its own, set to **Mark**. A separate part has to be moved out;
- two parts share an edge that is drawn once;
- the originals changed between **Nest** and **Place**, or another drawing is in front.

**One case it can't see:** a frame and plain plates, all on one layer, look exactly like one big plate with holes. They are nested as one part, and only the line that says what it understood shows it ("1 part, 4 holes"). Put frames on a layer of their own. In the same way, if you choose **Leave out** for a layer that holds nothing but a plate's outline, its holes are nested as parts. The line then says "4 parts lie inside an outline on layer PLATE that is left out".

**Outlines with missing corners** are noticed if their lines are all on one layer and go most of the way round. If they are split over two layers, or a whole side is missing with its corners, the plugin may take the lines for marks and the plate's holes for parts. The number of parts in that line shows it.

**If you pick some parts out of a drawing of many,** the bend lines and dimensions of the others don't stop the nest, nor does a frame with open corners. If a picked part may be a hole, because it has none of its own or a single large one, and lies inside lines that you did not select, the panel says so before you place anything: "2 parts lie inside lines on layer PLATE that are not selected". A closed outline round your parts that you did not select does stop the nest. Its layer is in the list under **Layers not selected**, where you can leave it out.

**Dimensions drawn as plain lines** can look like such an outline, and the plugin then asks. Choose **Leave out**. On layers with names such as DIM or COTE it takes open lines for dimensions without asking. If something that may be a hole lies inside such lines, the panel says so before you place anything. If a plate is drawn there, put it on another layer.

Closed engravings and pockets look like cut-outs too. Put them on a layer of their own and check that it says **Mark**. The plugin knows names such as POCKET, RECESS or ENGRAVE. If a part holds shapes on two or more layers, its own among them, the plugin asks about each of the others whose name says nothing. If they are all on one layer, it takes them for holes unless the name says otherwise.

If an object may stay behind, set its layer to **Leave out**. Every layout is checked before you can place it, and the last line counts the copies placed and names what was left out.

## What it can't do yet

- **Blocks:** explode them first.
- **Splines given only by fit points, mirrored or tilted objects, 3D polylines:** they stop the nest when they lie inside a part.
- **Slanted text** is copied upright, and paragraph text loses a line spacing of its own. The program does not tell a plugin about either.
- **Backward or upside-down text** stops the nest. If such a text is anchored in its middle, the plugin can't tell, and the copy reads forwards.
- **Long text** that runs out of its part gives a warning, not a stop.
- **Parts drawn inside another part's hole** are refused. The search itself may still put a small part into a large hole.
- **Dimensions and leaders** stay behind; the plugin names them.
- **If the time runs out** before every copy has a place, there is no partial layout. Allow more time or fewer copies.
- **Stop** keeps the best layout so far. The engine still finishes its time in the background.
- Mirrored copies, sheets of several sizes, sheets with defects and common-line cutting are in [Nestbolt itself](https://skulitom.github.io/Nestbolt/), not here.

Check the outlines in your cutting software before you cut.

## Which versions

Made for Open CAD Studio v2026.53. Older versions refuse it. It is meant to keep working in later ones, but no later one is out yet to try it in. Tried on Windows only. The Linux and macOS files are built with the same workflow, but nobody has loaded them yet.

## Build and test

Rust 1.98.1, and Python 3.11 or later with `ezdxf` and `shapely` for the scripts.

```sh
cargo test --release -p nestbolt-opencad-nest
python tools/package.py
python check/drawings.py
python tools/serve.py orders check/run/drawings/*.json --program <path to Open CAD Studio>
python tools/serve.py checks --program <path to Open CAD Studio>
```

`nest/` finds the parts and calls the engine; it knows nothing of Open CAD Studio. `plugin/` is the panel, the reading and the writing. `check/` judges a saved drawing with none of the plugin's code.

## Licence

GPL-3.0-only, because Open CAD Studio's plugin library is. Nestbolt itself is MIT; its engine is copied into `vendor/nestbolt` unchanged. The other parts and their licences are in the `THIRD-PARTY-NOTICES` file for each system beside each release.

This is an independent project, not made or endorsed by the authors of Open CAD Studio.
