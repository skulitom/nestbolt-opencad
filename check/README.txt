The independent check of the plugin's results. It shares no code with nest/, plugin/ or Nestbolt. Needs a Python with ezdxf 1.4 and shapely 2.
1. python selftest.py                 proves in 50 s that the check passes correct results and fails broken ones. Run it first, and after every change here.
2. python drawings.py [folder]        writes the test drawings (NAME.dxf) and two orders with the expected answer for each; default folder check/run/drawings.
   NAME.json: set the layers as it says. NAME.guess.json ("roles": "guess"): touch no layer; right is the same nest or a refusal with a reason, and where an outline
   of one layer goes round closed outlines of another only a stop that names such a layer ("layer:NAME" in the answer; written exactly, CUT and not Cut).
3. For each order let the plugin do what it says ("selected" are handles; lengths are in drawing units) and let THEIR program save the file. Then:
   python verify.py NAME.dxf saved.dxf trace.json NAME.json                    PASS, or one fault a line (exit code 0, 1; 2 = could not be checked)
   python verify.py NAME.dxf saved.dxf - NAME.json --message "its words"       when the plugin refused (@file reads the words from a file). saved.dxf may be "-".
4. For a drawing of your own write a NAME.json without "expect": our own geometry then says what is right. If the trace's keys change, change read_trace() in verify.py and nothing else.
5. A Cut outline inside a hole must be refused and named, also a part drawn in the hole of another. (The nest itself may put a part into a hole.)
   HOLE needs no answer: an outline that lies in another closed outline of the original (open by up to 1 mm counts, any layer but NEST_, selected or not) is never a part,
   unless the PERSON set the outer one's layer to Leave out. A frame that is merely not selected, or set to Mark, must stop the nest too, by its layer's name.
   A left-out layer may go round parts only as a frame does: each such outline the outermost of the drawing, none mirrored, no outline of that layer inside a part. Else the plugin must stop and name it.
   LOST: a nested part had an outline in it on a left-out layer, and the order does not list it under "may_stay".
6. Tolerances, in mm (geom.py): an object taken back lies within 0.0001 of its original (all is double precision; 0.0001 leaves room for a trace rounded to a few digits); a gap or margin may be 0.01 short
   (chords here are within 0.001 of the curve, the engine's single precision steps by 0.0002 at 3 m; 0.01 is a tenth of the smallest fault it must see); ends within 0.01 are joined; text rotation 0.0001 degrees.
7. It cannot see: undo, the panel's words (read them), text extents, block definitions and paper space, dimensions changed in place, line types and a spline's rational flag (notes only), or whether a better nest exists.
