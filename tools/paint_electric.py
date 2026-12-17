#!/usr/bin/env python3
"""The Electric age's machines (docs/plans/electric-age.md, part C), in the machine look of ADR 0477: painted boxes at 32 px a metre with
tools/paint_machines.py's casing, hatch frame, metal and lamps. Every electric machine shows copper windings, a cable gland, an insulator, a
gauge or a lamp, and each its own shape. A machine's front is -z, as the steel boiler's interface; an axle's machine is drawn along x and
turned a quarter, as the dynamo. Every file goes on data/drafts.txt.

    python -I tools/paint_electric.py          (writes the twelve models; `check` only checks them)
"""
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_machines as pm  # noqa: E402
from paint_machines import CASING_TONES, Parts, about, aged, axle, casing, coupling, dial, disc, faces, hatch, hatches, metal, pc, tone, windings, wood, working  # noqa: E402

DATA = pm.DATA
WIRE = "it has work and power by wire"


def plain(ramp, t):
    return lambda face, x, y, w, h: tone(ramp, t + {"top": 0.8, "bottom": -1.2}.get(face, 0.0))


def dark(face, x, y, w, h):
    return pc.R("coal lump", 0.7)


def grille(face, x, y, w, h):
    """Vent slots in pixels of two: dark slot, lit lip."""
    if min(x, w - 1 - x) < 1 or min(y, h - 1 - y) < 1:
        return CASING_TONES["l"]
    return CASING_TONES["d"] if (y // 2) % 2 == 0 else CASING_TONES["l"]


def glow(ramp, t):
    """A lit lamp's glass: one bright pixel in its corner."""
    return lambda face, x, y, w, h: pc.R(ramp, t + (1.5 if x == 0 and y == 0 else 0))


def glass(face, x, y, w, h):
    """Clear glass: its edges and a streak of light drawn, the rest open."""
    if face in ("top", "bottom"):
        return pc.R("glint", 6.5) if x in (0, w - 1) or y in (0, h - 1) else None
    return pc.R("glint", 7) if x == 2 and 1 < y < h - 3 else pc.R("tin", 6.5) if x in (0, w - 1) or y in (0, h - 1) else None


def porcelain(face, x, y, w, h):
    return pc.R("fat", 6.4 if face == "top" or y == 0 else 5.2)


def round_(m, axis, at, thick, across, paint, mid, share):
    """An octagon of `across` px about `axis` from `at` along it, `thick` px, through `mid` (the other two in x, y, z order): as
    `paint_machines.disc`, any axis."""
    wide = round(across * math.tan(math.pi / 8))
    k_ax = "xyz".index(axis)
    for k in range(4):
        pos, size, turn = [0.0] * 3, [0] * 3, [0.0] * 3
        o = [a for a in range(3) if a != k_ax]
        pos[k_ax], size[k_ax], turn[k_ax] = at + 0.06 * k, thick, 45 * k
        pos[o[0]], size[o[0]] = mid[0] - (across if axis != "x" else wide) / 2, across if axis != "x" else wide
        pos[o[1]], size[o[1]] = mid[1] - (wide if axis != "x" else across) / 2, wide if axis != "x" else across
        m.box(tuple(pos), tuple(size), paint, tuple(turn), share=share)


def lamp(m, x, y, z, ramp, t, key):
    """A lamp in a dark bezel on a -z face at depth z."""
    m.box((x, y, z), (4, 4, 1), lambda face, px, py, w, h: CASING_TONES["d"], share="lamp bezel")
    m.box((x + 0.5, y + 0.5, z - 0.6), (3, 3, 1), glow(ramp, t), share=key)


def gland(m, x, y, z, key="gland"):
    """A cable gland on a -z face at depth z: a bronze nut and the black cable's end in it."""
    m.box((x, y, z - 2), (5, 5, 2), metal(key, ramp="bronze"), share="gland nut")
    m.box((x + 1.5, y + 1.5, z - 3.4), (2, 2, 2), dark, share="gland cable")


def insulator(m, x, y, z, key):
    """A porcelain insulator standing on a top at height y, a copper stud on it."""
    m.box((x, y, z), (4, 2, 4), porcelain, share="insulator skirt")
    m.box((x + 0.5, y + 1.8, z + 0.5), (3, 2, 3), porcelain, share="insulator neck")
    m.box((x + 1, y + 3.6, z + 1), (2, 2, 2), metal(key, ramp="native copper"), share="insulator stud")


def gauge(m, x, y, z):
    """A round gauge on a -z face at depth z."""
    m.box((x, y, z - 1), (7, 7, 1), metal("gauge", ramp="bronze"), sides={"-z": dial, "+z": dial}, share="gauge")


# ---------------------------------------------------------------------------------------------------------------------------------------


def electric_motor(name="electric motor", turn=(0, -90, 0)):
    """A squat ribbed motor on its feet, the shaft along x: a cast body with cooling fins, a fan cowl at its back, copper windings
    showing at the drive end, a terminal box with a gland and two insulators on top; the steel shaft stub out of one face (its +z)."""
    m = Parts(name, w=256, turn=list(turn))
    iron = lambda key, base=None: metal(("motor", key), ramp="wrought iron", base=base)
    mid = (15, 16)
    m.box((2, 0, 6), (22, 2, 20), iron("bed"))
    for k, x in enumerate([5, 16]):
        m.box((x, 1.9, 8.5), (5, 6, 15), iron("foot"), share="motor foot")
    disc(m, 4, 18, 18, iron("body", 3.4), mid, "motor body")
    for k in range(6):
        disc(m, 5.5 + 3 * k, 1, 21, iron("fin", 4.4), mid, "motor fin")
    disc(m, 1.6, 2, 15, grille, mid, "motor cowl")
    disc(m, 2.8, 1, 17, iron("cowl rim", 4.6), mid, "motor cowl rim")
    disc(m, 22, 2, 15, windings("motor coil", True), mid, "motor coil")
    disc(m, 23.8, 2, 9, metal("motor bearing", ramp="bronze"), mid, "motor bearing")
    # the maker's plate on its side, the terminal box on top
    m.box((9, 13, 6.4), (9, 5, 1), metal("motor plate", ramp="bronze"))
    m.box((8, 23.6, 10), (10, 6, 12), iron("terminal box", 4.6))
    gland(m, 10.5, 24, 10)
    for k, z in enumerate([12, 17]):
        insulator(m, 9.5 + 4 * k, 29.5, z - 0.5, ("terminal", k))
    m.part("shaft", [4, mid[0] / 4, mid[1] / 4])
    m.box((18, 13.5, 14.5), (14, 3, 3), metal("motor shaft", ramp="steel"))
    m.box((18.02, 13.5, 14.5), (14, 3, 3), metal("motor shaft", ramp="steel"), (45, 0, 0))
    m.box((26, 16.3, 15), (5, 1, 2), metal("motor key", ramp="bronze"))
    m.part("link+z", [4, mid[0] / 4, mid[1] / 4], parent="shaft")
    m.box((31, 12.5, 13.5), (1, 5, 5), metal("motor coupling", ramp="wrought iron"))
    return m.write("copper", "a ribbed motor with copper windings at its drive end, a terminal box with two insulators, the shaft out of one face",
                   more=working(about("x", "shaft"), 4.0, 'sound = "dynamo.hum"\n').replace("its shaft does", WIRE))


def electric_motor_upright():
    """The electric motor stood on its cowl, its shaft up (ADR 0488): the same drawing turned a quarter about z."""
    return electric_motor("electric motor upright", (0, 0, 90))


def sorter():
    """The conveyor's belt (`paint_machines.conveyor`) under an iron gate: a steel flap hung from the gate's beam, angled across the belt to
    send the chosen item off its side down a short tray, and an electric eye on the gate's post with its lamp and gland."""
    m = Parts("sorter", w=256, turn=[0, -90, 0])
    belt = lambda face, x, y, w, h: pc.R("hide leather", 2.6 + 0.8 * pc.rnd("belt", face, x // 2, y // 2) - (0.8 if min(y, h - 1 - y) == 0 else 0))
    iron = lambda key, base=None: metal(("sorter", key), ramp="wrought iron", base=base)
    m.box((0, 28, 4), (32, 3, 24), belt)
    m.box((0, 21, 4.2), (32, 2, 23), belt)
    for k, z in enumerate([1, 28]):
        m.box((0, 22, z), (32, 10, 3), aged, share="sorter rail")
        for n, x in enumerate([3, 25]):
            m.box((x, 0, z + 0.3), (4, 22, 2), iron("leg"), share="sorter leg")
            m.box((x - 0.5, -0.1, z - 0.2), (5, 2, 3), iron("foot"), share="sorter foot")
    m.box((13, 8, 4), (6, 3, 24), wood("sorter stretcher"))
    for k, x in enumerate([4, 28]):
        m.box((x - 2.5, 23.5, 4.3), (5, 5, 23), wood(("roller", k)), share="sorter roller")
    for k in range(4):
        m.box((8 * k + 1, 30.6, 4.5), (2, 1, 23), wood(("slat", k)), share="sorter slat")
    # the gate: two posts and a beam over the belt
    for k, z in enumerate([0.4, 28.6]):
        m.box((14, 31, z), (4, 9, 3), iron("post"), share="sorter post")
    m.box((13, 39.6, 0), (6, 3, 32), iron("beam", 4.6))
    # the flap, hung from the beam and angled across the belt
    m.part("flap", [4, 9.8, 4])
    m.box((15.5, 32, 6), (1, 7, 20), plain("steel", 5.0), (0, 35, 0))
    m.box((15, 38.4, 15), (2, 1, 2), metal("hinge", ramp="bronze"))
    m.part("eye", [0, 0, 0])
    # the side tray it goes off by, off the -z rail
    m.box((9, 26.5, -7.4), (14, 1, 8), plain("wrought iron", 3.8), (-25, 0, 0))
    m.box((9, 26.5, -7.2), (1, 4, 8), plain("wrought iron", 4.2), (-25, 0, 0))
    m.box((22, 26.5, -7.2), (1, 4, 8), plain("wrought iron", 4.2), (-25, 0, 0))
    # the electric eye: a box on the +z post looking up the belt, its lens, a lamp on it and a gland under it
    m.box((10, 33.5, 27), (4, 5, 4), iron("eye box", 4.6))
    m.box((9.4, 35, 28), (1, 2, 2), glow("ember", 5.4))
    m.box((10.5, 38.4, 28), (3, 1, 2), glow("glaze green", 5.4))
    m.box((10.5, 31.6, 28), (3, 2, 2), metal("eye gland", ramp="bronze"))
    return m.write("log", "the conveyor's belt under an iron gate, a steel flap across it, an electric eye on the post")


def steam_turbine():
    """A steel boiler piece (ADR 0452) like the generator: in the hatch frame on every face a steel ring of bronze nozzles round a dark bore,
    and in it a rotor of six long blades spinning fast."""
    m = Parts("steam turbine", w=256)

    def mouth(face, x, y, w, h):
        dx, dy = x - (w - 1) / 2, y - (h - 1) / 2
        r = math.hypot(dx, dy)
        if min(w, h) < 4 or r > 11.2:
            return CASING_TONES["s"]
        if r < 8.4:
            return pc.R("coal lump", 0.6 + 0.6 * (r > 7))
        a = math.degrees(math.atan2(dy, dx)) % 30
        return pc.R("bronze", 5.4) if a < 8 and 9 < r < 10.6 else tone("steel", 5.6 if r > 10.4 else 4.0)
    hatches(m)
    faces(m, "mouth", 1.5, 22, lambda key: mouth, 0.5)
    keys = []
    for axis in "xyz":
        m.part(f"rotor {axis}", [4, 4, 4])
        for k in range(6):
            turn = tuple(30 * k if a == axis else 0 for a in "xyz")
            for at, size in pm.ends_of(axis, (1.6 + 0.03 * k, 8.5, 15), (1, 15, 2)):
                m.box(at, size, lambda face, x, y, w, h: tone("steel", 6.2 if (y if h < w else x) == 0 else 4.6), turn, share=f"blade {axis}")
        for at, size in pm.ends_of(axis, (2, 13, 13), (1, 6, 6)):
            m.box(at, size, metal("turbine hub", ramp="bronze"), share=f"turbine hub {axis}")
        keys += about(axis, f"rotor {axis}", 1.0)
    return m.write("hematite", "a riveted steel block, a ring of bronze nozzles and a six bladed steel rotor in the frame on each face",
                   more=working(keys, 1.0, 'sound = "dynamo.hum"\n').replace("its shaft does", "steam goes through it"))


def mining_drill():
    """An iron frame on skids, a wound motor lying along it, a gear case at its front and the drill head out of it: a stepped steel cone
    with hard teeth, turning; a lamp, a gauge and a gland on the back."""
    m = Parts("mining drill", w=256, turn=[0, 180, 0])  # its head drawn toward -z, turned to +z: a placed model faces the look along +z
    iron = lambda key, base=None: metal(("drill", key), ramp="wrought iron", base=base)
    for k, x in enumerate([2, 26]):
        m.box((x, 0, 1), (4, 3, 30), iron("skid"), share="drill skid")
        for n, z in enumerate([3, 25]):
            m.box((x + 0.5, 2.9, z), (3, 24, 3), iron("post"), share="drill post")
        m.box((x - 0.5, 26.8, 1.5), (5, 3, 29), iron("rail", 4.6), share="drill rail")
    for n, z in enumerate([3.4, 25.4]):
        m.box((6, 26.9, z), (20, 2, 2), iron("cross"), share="drill cross")
    # the motor, along z
    round_(m, "z", 10, 17, 16, iron("motor", 3.4), (16, 13), "drill motor")
    for k in range(4):
        round_(m, "z", 12 + 4 * k, 1, 19, windings("drill coil", True), (16, 13), "drill coil")
    m.box((6, 2.9, 11), (20, 3, 14), iron("motor bed"))
    # the gear case at the front, its hatch
    m.box((5, 4, 2), (22, 20, 8), iron("gear case", 4.2))
    m.box((7, 6, 1.1), (18, 16, 1), hatch)
    # the back: a gauge, a lamp and the gland
    m.box((9, 10, 27.2), (14, 12, 2), iron("back plate", 4.4))
    m.box((10, 13, 29.1), (7, 7, 1), metal("drill gauge", ramp="bronze"), sides={"-z": dial, "+z": dial})
    m.box((18.5, 17, 29.1), (3, 3, 1), glow("glaze green", 5.5))
    m.box((18, 11.5, 29.1), (4, 4, 2), metal("drill gland", ramp="bronze"))
    # the head: a stepped cone of steel, teeth round it
    mid = (16, 14)
    m.part("head", [4, mid[1] / 4, 0.25])
    round_(m, "z", -1, 3, 14, metal("drill flange", ramp="steel"), mid, "drill flange")
    round_(m, "z", -4, 3, 12, plain("steel", 4.4), mid, "drill step 1")
    round_(m, "z", -7, 3, 9, plain("steel", 4.8), mid, "drill step 2")
    round_(m, "z", -10, 3, 5, plain("steel", 5.2), mid, "drill step 3")
    m.box((14.5, 12.5, -12.5), (3, 3, 3), metal("drill tip", ramp="gold nugget"))
    for k in range(6):
        a = math.radians(60 * k)
        r = (5.4, 3.8)[k % 2]
        z = (-3.6, -6.6)[k % 2]
        m.box((mid[0] + r * math.cos(a) - 1, mid[1] + r * math.sin(a) - 1, z), (2, 2, 2), metal(("drill tooth", k), ramp="gold nugget"), (0, 0, 60 * k), share="drill tooth")
    return m.write("hematite", "an iron frame with a wound motor along it, a gear case and a stepped steel drill head out of its front",
                   more=working(about("z", "head", 1.0), 1.0, 'sound = "dynamo.hum"\n').replace("its shaft does", WIRE))


def electric_furnace():
    """A squat steel furnace, no chimney: in the hatch on its front a window over three heating coils glowing in a brick chamber, a dial
    and two lamps beside it; on top two insulators with a copper bus between them, and the gland on its side."""
    m = Parts("electric furnace", w=256)
    iron = lambda key, base=None: metal(("e furnace", key), ramp="wrought iron", base=base)
    m.box((1, 0, 1), (30, 3, 30), iron("plinth", 3.2))
    m.box((2, 2.9, 2), (28, 25, 28), casing)
    m.box((1.5, 27.6, 1.5), (29, 2, 29), iron("lid", 4.6))
    m.box((3, 5, 1.1), (26, 21, 1), hatch)
    # the window: a brick chamber and three coils glowing in it, glass over them
    m.box((6, 9, 0.6), (14, 13, 1), pm.bricks("e furnace chamber"))

    def coil(face, x, y, w, h):
        return pc.R("ember", 6.6 if x % 2 == 0 and 0 < y < h - 1 else 4.6)
    for k in range(3):
        m.box((6.8, 11 + 3.6 * k, 0.1), (12, 2, 1), coil, share="e furnace coil")
    m.box((5.5, 8.5, -0.5), (15, 14, 1), glass)
    for k, (x, y, w, hh) in enumerate([(5, 8, 16, 1), (5, 22, 16, 1), (5, 9, 1, 13), (20, 9, 1, 13)]):
        m.box((x, y, -0.2), (w, hh, 1), metal(("window frame", k), ramp="bronze"))
    gauge(m, 21.5, 16, 0.6)
    lamp(m, 21.5, 9, 0.6, "ember", 5.6, "e furnace hot")
    lamp(m, 25.5, 9, 0.6, "glaze green", 5.4, "e furnace on")
    # power: two insulators on the lid and the copper bus over them, the gland on the side
    for k, x in enumerate([8, 20]):
        insulator(m, x, 29.5, 13, ("e furnace", k))
    m.box((8.6, 35, 13.5), (14, 1, 3), metal("e furnace bus", ramp="native copper"))
    m.box((30, 10, 12), (2, 5, 5), metal("e furnace gland", ramp="bronze"))
    m.box((31.6, 11.5, 13.5), (2, 2, 2), dark)
    more = """
[[point]]
name = "window"
part = "body"
at = [3.2, 1.9, -0.2]

[[state]]
name = "lit"
light = { point = "window", colour = "lamp", strength = 0.8 }
sound = "dynamo.hum"

[[state]]
name = "working"
light = { point = "window", colour = "lamp", strength = 1.0 }
sound = "dynamo.hum"
"""
    return m.write("hematite", "a riveted steel furnace, three coils glowing behind its window, insulators and a copper bus on top", more=more)


def lead_acid_battery():
    """Six cells in two rows on a wooden tray: each a black case with a glass window over its lead plates and two lead posts, red and
    black, strapped cell to cell; the main terminals at one end, a charge gauge on the tray's front."""
    m = Parts("lead-acid battery", w=256)

    def case(face, x, y, w, h):
        if face == "top":
            return pc.R("coal lump", 2.0 if min(x, w - 1 - x, y, h - 1 - y) == 0 else 1.2)
        return pc.R("coal lump", 1.8 if y == 0 else 0.9)

    def plates(face, x, y, w, h):
        if min(x, w - 1 - x, y, h - 1 - y) == 0:
            return pc.R("glint", 6.4)
        return pc.R("lead pebble", 3.6 if x % 2 else 2.2) if y > 2 else pc.R("water", 4.6)
    m.box((1, 0, 1), (30, 4, 30), wood("battery tray", 6))
    m.box((1.5, 3.9, 0.5), (29, 3, 1), wood("battery lip"))
    for row, z in enumerate([3, 17]):
        for k, x in enumerate([2.5, 12, 21.5]):
            m.box((x, 3.9, z), (8, 16, 12), case, share="battery cell")
            face = z - 0.6 if row == 0 else z + 11.6
            m.box((x + 1.5, 7, face), (5, 10, 1), plates, share="battery window")
            m.box((x + 1, 19.8, z + 4), (2, 3, 2), glow("ember", 3.8), share="battery post plus")
            m.box((x + 5, 19.8, z + 6), (2, 3, 2), metal("battery post", ramp="lead pebble"), share="battery post minus")
    # lead straps, cell to cell along each row and across at the end
    for row, z in enumerate([3, 17]):
        for k, x in enumerate([5, 14.5]):
            m.box((x + 0.5, 22.5, z + 4.6), (9, 1, 1), metal("battery strap", ramp="lead pebble"), share="battery strap")
    m.box((26.9, 22.5, 10), (1, 1, 13), metal("battery strap across", ramp="lead pebble"))
    # the main terminals: two bronze lugs, their cables to a gland on the -x end
    for k, z in enumerate([7, 21]):
        m.box((0.4, 14, z), (2, 4, 4), metal("battery lug", ramp="bronze"), share="battery lug")
    m.box((-0.8, 14.5, 7.5), (1, 3, 3), dark)
    m.box((-0.8, 14.5, 21.5), (1, 3, 3), dark)
    gauge(m, 12.5, 0.4, 0.6)
    return m.write("coal", "six black cells with glass windows over their lead plates, red and black posts strapped with lead, on a wooden tray",
                   more='\n[[state]]\nname = "working"\nsound = "dynamo.hum"\n')


def ore_washer():
    """A slatted steel drum lying along x on a stand over a trough of water, a copper water inlet coming down into its end, a wound
    motor turning it through a belt; a gland and a lamp on the motor's box."""
    m = Parts("ore washer", w=256)
    iron = lambda key, base=None: metal(("washer", key), ramp="wrought iron", base=base)
    mid = (19, 16)
    # the trough, water in it
    m.box((1, 0, 3), (30, 8, 26), iron("trough", 3.6), sides={"top": lambda face, x, y, w, h: None})
    m.box((2, 5.6, 4), (28, 1, 24), lambda face, x, y, w, h: pc.R("water", 4.2 + 1.4 * (pc.rnd("washer water", x // 3, y // 2) > 0.8)))
    m.box((2, 0.4, 4), (28, 1, 24), dark)
    for k, x in enumerate([2.5, 26.5]):
        m.box((x, 7.9, 9), (3, 6, 14), iron("cradle"), share="washer cradle")
    m.part("drum", [4, mid[0] / 4, mid[1] / 4])

    def slats(face, x, y, w, h):
        return tone("steel", 3.0 if (x // 2) % 3 == 2 else 5.0) if face != "bottom" else tone("steel", 2.6)
    disc(m, 4, 24, 18, slats, mid, "washer drum")
    for k, x in enumerate([3, 15, 27]):
        disc(m, x, 2, 20, iron(("band", k), 4.6), mid, "washer band")
    m.part("frame", [0, 0, 0])
    # the water inlet: a copper pipe from above into the drum's end, a valve wheel on it
    m.box((0.5, 17.3, 14.5), (3, 3, 3), metal("washer inlet elbow", ramp="copper nugget"))
    m.box((0.5, 20.3, 14.5), (3, 16, 3), metal("washer inlet", ramp="copper nugget"))
    m.box((-0.6, 30, 13.4), (5, 1, 5), metal("washer valve", ramp="bronze"))
    m.box((0, 35.8, 14), (4, 2, 4), metal("washer inlet flange", ramp="bronze"))
    # the motor at the far end, on its box, with a gland and a lamp
    m.box((27.5, 7.9, 22), (4, 10, 9), casing)
    round_(m, "x", 27, 5, 8, windings("washer motor coil"), (21.5, 26.5), "washer motor")
    lamp(m, 28, 11, 21.4, "glaze green", 5.4, "washer lamp")
    m.box((31.4, 9, 24.5), (2, 4, 4), metal("washer gland", ramp="bronze"))
    return m.write("hematite", "a slatted steel drum over a trough of water, a copper inlet into its end, a wound motor at the far end",
                   more=working(about("x", "drum", 2.0), 2.0, 'sound = "dynamo.hum"\n').replace("its shaft does", WIRE))


def centrifuge():
    """A round steel housing on a square riveted base: a bolted lid with a sight glass through which the bowl spins, a lamp, a speed gauge and a
    gland on the base's front, and the motor's windings showing under the housing."""
    m = Parts("centrifuge", w=256)
    iron = lambda key, base=None: metal(("centrifuge", key), ramp="wrought iron", base=base)
    mid = (16, 16)
    m.box((1, 0, 1), (30, 3, 30), iron("plinth", 3.2))
    m.box((3, 2.9, 3), (26, 11, 26), casing)
    m.box((5, 4, 2.1), (22, 9, 1), hatch)
    gauge(m, 7, 5, 2.0)
    lamp(m, 16, 6.5, 2.0, "glaze green", 5.4, "centrifuge on")
    lamp(m, 20.5, 6.5, 2.0, "ember", 4.8, "centrifuge warn")
    gland(m, 24.5, 6, 2.0)
    # the windings between base and housing
    round_(m, "y", 13.8, 3, 18, windings("centrifuge coil"), mid, "centrifuge coil")
    # the housing: a big octagon, its belly band and its lid
    round_(m, "y", 16.6, 12, 28, iron("housing", 4.0), mid, "centrifuge housing")
    round_(m, "y", 20.4, 3, 31, iron("belly", 4.8), mid, "centrifuge belly")
    round_(m, "y", 28.4, 2, 26, iron("lid", 4.6), mid, "centrifuge lid")
    for k in range(8):
        a = math.radians(45 * k + 22.5)
        m.box((16 + 11.4 * math.cos(a) - 1, 30.2, 16 + 11.4 * math.sin(a) - 1), (2, 1, 2), metal("centrifuge bolt", ramp="bronze"), share="centrifuge bolt")
    # the sight glass on top, the bowl spinning under it
    round_(m, "y", 30.2, 1, 14, metal("sight ring", ramp="bronze"), mid, "centrifuge sight ring")
    m.box((10, 31.4, 10), (12, 0, 12), lambda face, x, y, w, h: pc.R("glint", 7) if x == y or x == y + 1 else None)
    m.part("bowl", [4, 4, 4])
    round_(m, "y", 29.6, 1, 11, lambda face, x, y, w, h: tone("steel", 5.6 if (x // 2 + y // 2) % 2 else 3.2), mid, "centrifuge bowl")
    m.box((14.5, 30.4, 14.5), (3, 1, 3), metal("centrifuge spindle", ramp="bronze"))
    return m.write("hematite", "a round steel housing on a riveted base, a bowl spinning under a sight glass in its lid, lamps, gauge and gland",
                   more=working(about("y", "bowl", 0.5), 0.5, 'sound = "dynamo.hum"\n').replace("its shaft does", WIRE))


def arc_furnace():
    """A refractory pot bound in steel on a plinth, a brick roof on it, three graphite electrodes down through the roof, each in a copper
    clamp on an arm from a steel mast behind, a copper bus to every clamp; the pot's spout to the front, the glow of the arc under the roof."""
    m = Parts("arc furnace", w=256)
    iron = lambda key, base=None: metal(("arc", key), ramp="wrought iron", base=base)
    mid = (16, 14)
    m.box((1, 0, 0), (30, 3, 30), iron("plinth", 3.2))
    round_(m, "y", 2.9, 16, 28, pm.bricks("arc pot"), mid, "arc pot")
    for k, y in enumerate([4, 14]):
        round_(m, "y", y, 2, 31, iron(("band", k), 4.6), mid, "arc band")
    # the roof, its glowing seam, and the spout
    round_(m, "y", 19.2, 2, 24, lambda face, x, y, w, h: pc.R("ember", 6.0), mid, "arc seam")
    round_(m, "y", 20.4, 4, 26, pm.bricks("arc roof"), mid, "arc roof")
    m.box((13, 13, -4), (6, 3, 6), pm.bricks("arc spout"), (-12, 0, 0))
    m.box((14, 15.5, -3.5), (4, 1, 4), lambda face, x, y, w, h: pc.R("ember", 6.4), (-12, 0, 0))
    # the mast behind and the electrodes
    m.box((26, 2.9, 25), (4, 46, 4), iron("mast", 4.2))
    m.box((25.5, 48.6, 24.5), (5, 2, 5), iron("mast cap", 4.6))
    for k, (x, z) in enumerate([(10, 9), (20, 9), (15, 18.4)]):
        m.box((x - 1.5, 17, z - 1.5), (3, 30, 3), lambda face, px, py, w, h: pc.R("coal lump", 1.2 + (0.8 if px == 0 else 0) + (2.0 if face == "top" else 0)), share="arc electrode")
        m.box((x - 2.5, 30 + 4 * k, z - 2.5), (5, 4, 5), metal(("arc clamp", k), ramp="native copper"), share="arc clamp")
        # the arm from the mast to the clamp
        dx, dz = 28 - x, 27 - z
        long = math.hypot(dx, dz)
        m.box(((x + 28) / 2 - long / 2, 31 + 4 * k, (z + 27) / 2 - 1), (round(long), 2, 2), iron(("arm", k), 4.4), (0, -math.degrees(math.atan2(dz, dx)), 0))
        m.box(((x + 28) / 2 - long / 2, 33.4 + 4 * k, (z + 27) / 2 - 0.5), (round(long), 1, 1), metal(("arc bus", k), ramp="copper nugget"), (0, -math.degrees(math.atan2(dz, dx)), 0))
    insulator(m, 25.6, 50.4, 25, ("arc mast", 0))
    more = """
[[point]]
name = "arc"
part = "body"
at = [4, 5.5, 3.5]

[[point]]
name = "top"
part = "body"
at = [4, 6.2, 3.5]

[[state]]
name = "lit"
light = { point = "arc", colour = "lamp", strength = 1.0 }
sound = "furnace.burn"

[[state]]
name = "working"
effects = [{ effect = "sparks", point = "top" }]
light = { point = "arc", colour = "lamp", strength = 1.4 }
sound = "furnace.burn"
"""
    return m.write("copper", "a brick pot bound in steel, three graphite electrodes down through its roof in copper clamps on arms from a mast", more=more)


def crystal_puller():
    """Two blocks tall: a riveted base cabinet with a dial, lamps and a gland in its hatch; on it a steel chamber with a round viewport glowing
    from the melt; over it a narrow tube, the steel pull rod turning slowly in it, and the winch head with its little wound motor on top."""
    m = Parts("crystal puller", w=256)
    iron = lambda key, base=None: metal(("puller", key), ramp="wrought iron", base=base)
    mid = (16, 16)
    m.box((1, 0, 1), (30, 3, 30), iron("plinth", 3.2))
    m.box((2, 2.9, 2), (28, 13, 28), casing)
    m.box((4, 4, 1.1), (24, 10, 1), hatch)
    gauge(m, 6, 5.5, 1.1)
    lamp(m, 14.5, 7, 0.6, "glaze green", 5.4, "puller on")
    lamp(m, 19, 7, 0.6, "ember", 4.8, "puller hot")
    gland(m, 23, 6.5, 1.1)
    # the chamber
    round_(m, "y", 15.8, 18, 24, iron("chamber", 4.2), mid, "puller chamber")
    round_(m, "y", 15.6, 2, 26, iron("chamber foot", 4.6), mid, "puller chamber foot")
    round_(m, "y", 32.4, 2, 26, iron("chamber lid", 4.6), mid, "puller chamber lid")
    m.box((11, 19, 3.6), (10, 10, 1), metal("viewport ring", ramp="bronze"))

    def melt(face, x, y, w, h):
        r = math.hypot(x - (w - 1) / 2, y - (h - 1) / 2)
        return pc.R("ember", 7 if r < 2 else 6 if r < 3.5 else 4.6)
    m.box((12.5, 20.5, 3.0), (7, 7, 1), melt)
    # the neck, the tube and the head
    round_(m, "y", 34.2, 4, 12, iron("neck", 4.4), mid, "puller neck")
    round_(m, "y", 38, 18, 7, plain("steel", 5.0), mid, "puller tube")
    for k, y in enumerate([42, 49]):
        round_(m, "y", y, 1, 9, metal(("tube band", k), ramp="bronze"), mid, "puller band")
    m.box((9, 55.8, 9), (14, 6, 14), iron("head", 4.6))
    round_(m, "x", 22.8, 3, 6, windings("puller motor"), (59, 16), "puller motor")
    lamp(m, 14, 57, 8.4, "glaze green", 5.4, "puller head lamp")
    m.part("rod", [4, 4, 4])
    m.box((15, 54, 15), (2, 14, 2), plain("steel", 5.6))
    m.box((14.5, 61.6, 14.5), (3, 2, 3), metal("rod drum", ramp="copper nugget"))
    return m.write("hematite", "a riveted cabinet, a steel chamber with a glowing viewport, a tall tube with the pull rod and a winch head",
                   more=working(about("y", "rod", 8.0), 8.0, 'sound = "dynamo.hum"\nlight = { point = "melt", colour = "lamp", strength = 0.6 }\n').replace("its shaft does", WIRE)
                   + '\n[[point]]\nname = "melt"\npart = "body"\nat = [4, 6, 0.6]\n')


def chip_fab():
    """A clean box: pale enamelled panels, a glass front over a bright clean chamber where an arm stands over a wafer under a violet lamp,
    filter vents on its top, a lamp, a gland and a gauge on its sill."""
    m = Parts("chip fab", w=256)
    pale = lambda key: metal(("fab", key), ramp="tin", base=5.6)
    m.box((1, 0, 1), (30, 3, 30), metal("fab plinth", ramp="steel", base=3.6))
    m.box((2, 2.9, 2), (28, 8, 28), pale("sill"))
    m.box((2, 10.9, 10), (28, 18, 20), pale("back"))
    for k, x in enumerate([2, 28]):
        m.box((x, 10.9, 2), (2, 18, 8), pale(("cheek", k)), share="fab cheek")
    m.box((1.5, 28.6, 1.5), (29, 3, 29), pale("roof"))
    for k, x in enumerate([5, 17]):
        m.box((x, 31.4, 8), (10, 1, 16), grille, share="fab filter")
    # the chamber behind the glass: a bright floor, a wafer, an arm and its violet lamp
    m.box((4, 10.6, 3.6), (24, 1, 7), lambda face, x, y, w, h: pc.R("tin", 7))
    m.box((4, 11.3, 9.9), (24, 17, 0), lambda face, x, y, w, h: pc.R("tin", 6.4 if (x // 4 + y // 4) % 2 else 6.0))
    round_(m, "y", 11.5, 1, 6, lambda face, x, y, w, h: pc.R("indigo", 5.0 + (x + y) % 2), (16, 6.5), "fab wafer")
    m.box((14.5, 11.6, 8.4), (3, 12, 1), metal("fab arm", ramp="steel"))
    m.box((12, 22, 3.8), (8, 2, 6), metal("fab arm head", ramp="steel"))
    m.box((13, 21.4, 4.8), (6, 1, 4), lambda face, x, y, w, h: pc.R("indigo", 6.8))
    # the glass front
    m.box((4, 10.8, 1.7), (24, 18, 1), glass)
    # the sill: a lamp, a gauge, the gland
    m.box((4, 4, 1.4), (24, 6, 1), hatch)
    lamp(m, 6, 5, 1.0, "glaze green", 5.4, "fab on")
    lamp(m, 10.5, 5, 1.0, "indigo", 5.6, "fab lamp")
    gauge(m, 15.5, 3.5, 1.0)
    gland(m, 23, 4.5, 1.0)
    more = """
[[point]]
name = "chamber"
part = "body"
at = [4, 4, 1.5]

[[state]]
name = "working"
light = { point = "chamber", colour = "lamp", strength = 0.4 }
sound = "dynamo.hum"
"""
    return m.write("tin", "a pale clean box, a glass front over a bright chamber with a wafer under a violet lamp, filter vents on top", more=more)


def compute_box():
    """The Electric age's end: a dark steel cabinet on a plinth, corner posts and a cap. In the hatch on its front a bronze-framed window over
    a green board with a black chip on gold pins, a row of four indicator lamps under it, a vent grille at its foot and a maker's plate at
    its top; vents down both sides, and a copper cable port on its +x side and on its back."""
    m = Parts("compute box", w=256)
    dark_steel = lambda key, base=3.6: metal(("compute", key), ramp="steel", base=base)
    m.box((1, 0, 1), (30, 2, 30), dark_steel("plinth", 2.6))
    m.box((2, 2, 2), (28, 28, 28), dark_steel("cabinet", 3.4))
    m.box((1, 29.6, 1), (30, 2, 30), dark_steel("cap", 4.4))
    for k, (x, z) in enumerate([(1.4, 1.4), (28.6, 1.4), (1.4, 28.6), (28.6, 28.6)]):
        m.box((x, 2.2, z), (2, 28, 2), metal("compute post", ramp="bronze", base=3.6), share="compute post")
    m.box((4, 4, 1.2), (24, 24, 1), hatch)
    # the window: bronze frame, a green board with copper traces, the chip on it
    m.box((6, 14, 0.8), (20, 12, 1), metal("compute window", ramp="bronze", base=4.4))

    def board(face, x, y, w, h):
        if y % 4 == 1 and 0 < x < w - 1:
            return pc.R("gold nugget", 3.6)
        return pc.R("glaze green", 2.0 + 0.5 * ((x // 2 + y // 2) % 2))
    m.box((7, 15, 0.4), (18, 10, 1), board)
    m.box((11, 17.5, -0.4), (10, 5, 1), lambda face, x, y, w, h: pc.R("coal lump", 2.2 if y == 0 or face == "top" else 0.9) if (x, y) != (1, 1) else pc.R("tin", 6.4))

    def pins(face, x, y, w, h):
        return pc.R("gold nugget", 5.8) if x % 2 == 0 else pc.R("glaze green", 1.6)
    for k, y in enumerate([16.5, 22.5]):
        m.box((11.5, y, -0.1), (9, 1, 1), pins, share="compute pins")
    # the lamps
    for k, (ramp, t) in enumerate([("glaze green", 5.6), ("glaze green", 5.6), ("gold nugget", 5.8), ("ember", 2.6)]):
        lamp(m, 6.5 + 5 * k, 8.5, 0.8, ramp, t, ("compute lamp", ramp, t))
    m.box((27.4, 8.6, 0.3), (1, 4, 1), metal("compute switch", ramp="bronze"), (0, 0, -20))
    m.box((6, 4.8, 0.8), (20, 3, 1), grille)
    m.box((10, 25.6, 0.9), (12, 2, 1), metal("compute plate", ramp="gold nugget", base=4.6))
    # vents on both sides and on the back, the cable ports
    for k, x in enumerate([0.8, 30.2]):
        m.box((x, 6, 6), (1, 18, 20), grille, share="compute side vent")
    m.box((6, 6, 30.2), (20, 8, 1), grille)
    m.box((8, 31.4, 8), (16, 1, 16), grille)
    for k, (at, size, core, csize) in enumerate([((30.6, 25, 12), (2, 4, 8), (31.9, 26, 13.5), (1, 2, 5)), ((12, 17, 30.6), (8, 8, 2), (13.5, 18.5, 31.9), (5, 5, 1))]):
        m.box(at, size, metal(("compute port", k), ramp="copper nugget", base=4.6))
        m.box(core, csize, lambda face, x, y, w, h: pc.R("coal lump", 0.6) if (x + y) % 2 else pc.R("gold nugget", 5.0))
    more = """
[[point]]
name = "panel"
part = "body"
at = [4, 3, -0.5]

[[state]]
name = "working"
light = { point = "panel", colour = "lamp", strength = 0.3 }
sound = "dynamo.hum"
"""
    return m.write("copper", "a dark steel cabinet with a chip on a green board behind its window, four lamps, vents and copper cable ports", more=more)


def chemical_reactor():
    """A powered chemistry vessel taller than its block: a riveted base with a gauge, lamps and a gland in its hatch; on it a white enamelled
    vessel in a copper heater cuff, steel bands and two copper pipe stubs, a bolted bronze lid, and on the lid an upright wound motor whose
    stirrer shaft and pulley turn."""
    m = Parts("chemical reactor", w=256)
    iron = lambda key, base=None: metal(("reactor", key), ramp="wrought iron", base=base)
    enamel = lambda face, x, y, w, h: pc.R("fat", 6.6 if (x // 2) % 4 == 0 else 6.0) if face != "bottom" else pc.R("fat", 4.4)
    mid = (16, 16)
    m.box((1, 0, 1), (30, 3, 30), iron("plinth", 3.2))
    m.box((2, 2.9, 2), (28, 9, 28), casing)
    m.box((4, 4, 1.1), (24, 6, 1), hatch)
    gauge(m, 5, 3.6, 0.6)
    lamp(m, 13, 5, 0.6, "glaze green", 5.4, "reactor on")
    lamp(m, 17.5, 5, 0.6, "ember", 4.8, "reactor hot")
    gland(m, 22.5, 4.5, 1.1)
    # the vessel: white enamel, a copper heater cuff low on it, steel bands, a bolted lid
    round_(m, "y", 11.8, 24, 20, enamel, mid, "reactor vessel")
    round_(m, "y", 13, 8, 23, windings("reactor cuff"), mid, "reactor cuff")
    for k, y in enumerate([12.2, 21.6, 33.2]):
        round_(m, "y", y, 1, 22, iron(("band", k), 4.6), mid, "reactor band")
    round_(m, "y", 35.6, 2, 23, metal("reactor lid", ramp="bronze"), mid, "reactor lid")
    round_(m, "y", 37.4, 2, 15, metal("reactor dome", ramp="bronze", base=4.6), mid, "reactor dome")
    for k in range(8):
        a = math.radians(45 * k + 22.5)
        m.box((16 + 9.6 * math.cos(a) - 1, 37.4, 16 + 9.6 * math.sin(a) - 1), (2, 1, 2), metal("reactor bolt", ramp="steel"), share="reactor bolt")
    # two pipe stubs with flanges, a sight glass between them on the front
    for k, (at, size, fat, fsize) in enumerate([((26, 28, 14.5), (5, 3, 3), (30.6, 27, 13.5), (1, 5, 5)), ((1, 28, 14.5), (5, 3, 3), (0.4, 27, 13.5), (1, 5, 5))]):
        m.box(at, size, metal(("reactor pipe", k), ramp="copper nugget"))
        m.box(fat, fsize, metal(("reactor flange", k), ramp="bronze"), share="reactor flange")
    m.box((13, 24, 5.2), (6, 6, 1), metal("reactor sight ring", ramp="bronze"))
    m.box((14, 25, 4.8), (4, 4, 1), lambda face, x, y, w, h: pc.R("water", 5.0) if y > 1 else pc.R("glint", 7))
    # the stirrer's motor on the lid, upright, its gland and insulator
    round_(m, "y", 39.2, 7, 9, windings("reactor motor"), mid, "reactor motor")
    round_(m, "y", 46, 2, 11, iron("reactor motor cap", 4.6), mid, "reactor motor cap")
    insulator(m, 20, 37.6, 20, ("reactor", 0))
    m.part("stirrer", [4, 4, 4])
    m.box((15, 47.8, 15), (2, 4, 2), metal("reactor shaft", ramp="steel"))
    round_(m, "y", 50.4, 2, 8, lambda face, x, y, w, h: tone("steel", 5.8 if (x // 2) % 2 else 3.4), mid, "reactor pulley")
    more = """
[[point]]
name = "cuff"
part = "body"
at = [4, 4.2, 1.2]

[[state]]
name = "lit"
light = { point = "cuff", colour = "lamp", strength = 0.4 }
"""
    return m.write("copper", "a white enamelled vessel in a copper heater cuff on a riveted base, a bolted bronze lid with an upright stirrer motor",
                   more=working(about("y", "stirrer", 1.0), 1.0, 'sound = "dynamo.hum"\nlight = { point = "cuff", colour = "lamp", strength = 0.6 }\n').replace("its shaft does", WIRE) + more)


MAKERS = [electric_motor, electric_motor_upright, sorter, steam_turbine, mining_drill, electric_furnace, lead_acid_battery, ore_washer, centrifuge, arc_furnace,
          crystal_puller, chip_fab, compute_box, chemical_reactor]


def check(names):
    """The engine's rules for these models (crates/engine/src/models.rs): at most 192 boxes, no two unturned boxes of a part painting one
    face (`no_two_boxes_share_a_face`)."""
    import tomllib
    bad = []
    for name in names:
        m = tomllib.loads((DATA / "models" / f"{name}.toml").read_text(encoding="utf-8"))
        n = sum(len(p.get("boxes", [])) for p in m["part"])
        if n > 192:
            bad.append(f"{name}: {n} boxes")
        for p in m["part"]:
            boxes = [b for b in p.get("boxes", []) if not any(b.get("turn", [0, 0, 0]))]
            for i, a in enumerate(boxes):
                for b in boxes[i + 1:]:
                    a0, b0 = a["at"], b["at"]
                    a1 = [a0[k] + a["size"][k] for k in range(3)]
                    b1 = [b0[k] + b["size"][k] for k in range(3)]
                    for ax in range(3):
                        u, v = (ax + 1) % 3, (ax + 2) % 3
                        over = min(min(a1[u], b1[u]) - max(a0[u], b0[u]), min(a1[v], b1[v]) - max(a0[v], b0[v]))
                        if over > 0 and (a0[ax] == b0[ax] or a1[ax] == b1[ax]):
                            bad.append(f"{name}: {p['name']} {a0} and {b0} axis {ax}")
    return bad


if __name__ == "__main__":
    names = [f.__name__.replace("_", " ").replace("lead acid", "lead-acid") for f in MAKERS]
    if sys.argv[1:] != ["check"]:
        files = sum((f() for f in MAKERS), [])
        drafts = DATA / "drafts.txt"
        have = drafts.read_text(encoding="utf-8").splitlines()
        drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
        print(f"{len(files)} files")
    bad = check(names)
    print("\n".join(bad) or "check ok")
    sys.exit(1 if bad else 0)
