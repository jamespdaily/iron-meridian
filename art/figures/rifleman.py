"""The Diesel Bloc's Line Shift rifleman: greatcoat, gas mask and an oversized helmet."""

from kit import *

SCALE = 1.0
TEXTURE = 1024

# Joints of the left side as he is built: standing, arms held a little out.
WAIST, NECK = (0.0, 0.0, 1.06), (0.01, 0.0, 1.46)
HIP, KNEE, ANKLE = (0.0, 0.105, 0.90), (0.015, 0.115, 0.49), (0.0, 0.12, 0.10)
SHOULDER, ELBOW, WRIST = (0.0, 0.215, 1.385), (0.05, 0.375, 1.155), (0.25, 0.42, 1.01)
#: Where the coat's front and back tails hinge, and the middle of their hems.
FRONT, FRONT_HEM = (0.155, 0.085, 0.93), (0.20, 0.105, 0.52)
BACK, BACK_HEM = (-0.155, 0.085, 0.93), (-0.225, 0.105, 0.52)
#: Where the rifle is built: well clear of him, so neither shades the other's paint.
RIFLE = (1.1, 0.0, 1.2)


def right(p):
    return (p[0], -p[1], p[2])


def paints():
    paint("coat", "#6a6c3d", team=1.0, rough=0.95, cloth=1.0, mud=0.7, ground=1.0, grime=1.0)
    paint("trousers", "#3b3a2c", rough=0.95, cloth=1.0, mud=0.8, ground=0.55)
    paint("helmet", "#5f6737", team=1.0, rough=0.6, wear=1.1, streaks=0.5, mud=0.3)
    paint("plate", "#5f6737", team=1.0, rough=0.6, wear=1.2, streaks=0.4, mud=0.3)
    paint("signal", "#e0a81e", rough=0.6, wear=1.0, mud=0.4)
    paint("leather", "#4a2f1d", rough=0.6, wear=0.0, mud=0.5, ground=0.6)
    paint("boots", "#2c2119", rough=0.65, mud=0.8, ground=0.22)
    paint("canvas", "#8b7a54", rough=0.95, cloth=1.0, mud=0.4)
    paint("roll", "#5d4a3a", rough=0.95, cloth=1.0, mud=0.3)
    paint("rubber", "#23221d", rough=0.55, mud=0.3)
    paint("iron", "#4a4643", rough=0.55, metal=1.0, mud=0.4, wear=0.6)
    paint("gun", "#3a3836", rough=0.45, metal=1.0, mud=0.1, wear=0.8)
    paint("steel", "#8a857b", rough=0.4, metal=1.0, mud=0.2)
    paint("wood", "#7c4b28", rough=0.55, mud=0.25, streaks=0.3)
    paint("lens", "#ffb650", glow=0.55)


def body():
    """Coat and trousers, each one skin over all the bones it covers."""
    joints = [
        ("pelvis", (0, 0, 0.92), WAIST, 0.15),
        ("chest", WAIST, NECK, 0.16),
    ]
    for side, at_ in (("l", lambda p: p), ("r", right)):
        joints += [
            (f"thigh.{side}", at_(HIP), at_(KNEE), 0.11),
            (f"shin.{side}", at_(KNEE), at_(ANKLE), 0.08),
            (f"arm.{side}", at_(SHOULDER), at_(ELBOW), 0.075),
            (f"fore.{side}", at_(ELBOW), at_(WRIST), 0.065),
        ]
    coat, legs = [], []
    for s in (1, -1):
        m = lambda x, y, z: (x, s * y, z)
        side = (lambda p: p) if s > 0 else right
        coat += [
            (m(0, 0.055, 0.98), 0.125, m(0.0, 0.075, 1.28), 0.140),
            (m(0.0, 0.09, 1.30), 0.125, m(-0.01, 0.14, 1.36), 0.10),
            (side(SHOULDER), 0.088, side(ELBOW), 0.070),
            (side(ELBOW), 0.070, side(WRIST), 0.062),
        ]
        legs += [
            (m(0.0, 0.085, 0.88), 0.10, side(KNEE), 0.076),
            (side(KNEE), 0.078, m(0.0, 0.12, 0.24), 0.064),
        ]
    coat += [((0, 0, 1.36), 0.11, NECK, 0.065)]
    pick = lambda *names: [j for j in joints if j[0].split(".")[0] in names]
    skin(coat, "coat", pick("pelvis", "chest", "thigh", "arm", "fore"), keep=0.22)

    def skirt(j):
        """One row of the skirts: open at the front, flaring and folding on the way down."""
        t = j / 9
        z, points = 1.02 - 0.50 * t, []
        for i in range(49):
            a = 0.10 + 0.10 * t + (2 * PI - 0.20 - 0.20 * t) * i / 48
            fold = 1 + t * (0.055 * math.sin(a * 7 + 0.6) + 0.03 * math.sin(a * 12 + 2.0))
            wide = 1 + 0.10 * t * math.sin(a) ** 2
            points.append((-0.01 - 0.02 * t + (0.158 + 0.062 * t) * fold * math.cos(a), (0.172 + 0.066 * t) * fold * wide * math.sin(a), z))
        return points

    tails = [("pelvis", (0, 0, 1.03), (0, 0, 0.98), 0.15)]
    for side, at_ in (("l", lambda p: p), ("r", right)):
        tails += [(f"front.{side}", at_(FRONT), at_(FRONT_HEM), 0.08), (f"back.{side}", at_(BACK), at_(BACK_HEM), 0.08)]
    cloth(skirt, 49, 10, "coat", tails)
    skin(legs, "trousers", pick("thigh", "shin"), keep=0.16)


def boot(side):
    with at(0, 0, -0.10):
        skin([((-0.03, 0, 0.055), 0.058, (0.115, 0.008, 0.050), 0.055), ((-0.02, 0, 0.06), 0.062, (0.0, 0, 0.24), 0.078)], "boots", [], keep=0.2)
        sole = [(-0.095, -0.045), (-0.02, -0.052), (0.08, -0.062), (0.145, -0.058), (0.185, -0.028), (0.19, 0.015), (0.165, 0.052), (0.10, 0.066), (0, 0.056), (-0.095, 0.048), (-0.112, 0.0)]
        plate(sole, 0.024, (0, 0, 0.020), "rubber", 0.007, "xy")
        box((0.085, 0.10, 0.02), (-0.06, 0, 0.004), "rubber", 0.005)
        # An iron toecap.
        lathe([(0.0, 0.062), (0.035, 0.055), (0.056, 0.03), (0.060, 0.0)], "iron", "x", (0.118, 0.006, 0.050), 14, caps=False)
        with small():
            for z in (0.11, 0.17, 0.22):
                lathe([(0.082, -0.01), (0.086, 0), (0.082, 0.01)], "leather", centre=(-0.008, 0, z), sides=12)


def glove(s):
    """At the wrist, with +z running on from the forearm: a fist round a grip across x."""
    lathe([(0.066, -0.085), (0.080, -0.02), (0.070, -0.012), (0.052, 0.01)], "leather", sides=14)
    box((0.055, 0.092, 0.085), (0.0, 0, 0.045), "leather", 0.018, taper=(0.9, 1.0))
    for i in range(4):
        y = -0.036 + 0.024 * i
        pipe([(-0.008, y, 0.075), (0.012, y, 0.108), (0.048, y, 0.105), (0.060, y, 0.072), (0.045, y, 0.052)], 0.0155, "leather", 6, 1)
    pipe([(0.01, s * -0.045, 0.025), (0.045, s * -0.058, 0.045), (0.062, s * -0.045, 0.078)], 0.017, "leather", 6, 1)


def kit_on_belt():
    lathe([(0.158, -0.03), (0.176, -0.03), (0.176, 0.03), (0.158, 0.03), (0.158, -0.03)], "leather", centre=(-0.005, 0, 1.0), sides=20)
    box((0.02, 0.075, 0.07), (0.175, 0, 1.0), "steel", 0.008)
    for s in (1, -1):
        for i in range(2):
            a = s * (0.42 + 0.50 * i)
            x, y = 0.185 * math.cos(a), 0.185 * math.sin(a)
            with at(x, y, 0.985, rz=a):
                box((0.06, 0.082, 0.105), (0, 0, 0), "leather", 0.014)
                box((0.07, 0.088, 0.045), (0.002, 0, 0.038), "leather", 0.012)
                bolt((0.037, 0, 0.022), (1, 0, 0), 0.008, "steel")
    # A mask canister on one hip and a flask on the other.
    lathe([(0.05, 0), (0.056, 0.01), (0.056, 0.17), (0.05, 0.18)], "iron", centre=(-0.135, 0.155, 0.84), sides=14)
    lathe([(0.058, 0.13), (0.06, 0.135), (0.06, 0.15), (0.058, 0.155)], "iron", centre=(-0.135, 0.155, 0.84), sides=14)
    box((0.09, 0.13, 0.15), (-0.13, -0.165, 0.92), "canvas", 0.035)
    # An entrenching spade, which swings with the tail it lies on.
    with hang("back.r"):
        rod((-0.19, -0.07, 0.98), (-0.225, -0.08, 0.62), 0.016, "wood", 7)
        plate([(-0.06, 0), (0.06, 0), (0.065, -0.10), (0, -0.17), (-0.065, -0.10)], 0.012, (-0.225, -0.08, 0.63), "iron", 0.004, "yz")


def kit_on_chest():
    # A steel breastplate, shaped by three bends, on leather straps.
    sections = []
    for z, w, d in ((1.10, 0.105, 0.150), (1.18, 0.135, 0.182), (1.30, 0.145, 0.186), (1.385, 0.10, 0.150)):
        sections.append((z, [(d - 0.03, -w - 0.02), (d, -w * 0.62), (d + 0.022, 0.0), (d, w * 0.62), (d - 0.03, w + 0.02), (d - 0.06, w), (d - 0.06, -w)]))
    with at(0, 0, 0, 0, -PI / 2, 0):
        loft([(z, [(y, -x) for x, y in ps]) for z, ps in sections], "plate", 0.012)
    for s in (1, -1):
        pipe([(0.13, s * 0.11, 1.36), (0.05, s * 0.125, 1.475), (-0.08, s * 0.12, 1.45), (-0.165, s * 0.11, 1.33)], 0.022, "leather", 6, 2, 0.4)
        bolt((0.165, s * 0.10, 1.345), (1, 0, 0.3), 0.011, "steel")
        bolt((0.165, s * 0.105, 1.15), (1, 0, 0.0), 0.011, "steel")
    # The collar stands up round the mask.
    lathe([(0.125, -0.05), (0.118, 0.05), (0.104, 0.05), (0.104, -0.03)], "coat", centre=(0.0, 0, 1.46), sides=16, caps=False)
    # The pack, with a bedroll strapped over it.
    box((0.15, 0.32, 0.34), (-0.235, 0, 1.22), "canvas", 0.045, taper=(0.9, 0.94))
    box((0.165, 0.33, 0.10), (-0.24, 0, 1.36), "canvas", 0.035)
    box((0.06, 0.20, 0.13), (-0.325, 0, 1.16), "canvas", 0.025)
    lathe([(0.03, -0.22), (0.07, -0.215), (0.075, 0), (0.07, 0.215), (0.03, 0.22)], "roll", "y", (-0.235, 0, 1.475), 14)
    for s in (1, -1):
        lathe([(0.079, -0.014), (0.081, 0), (0.079, 0.014)], "leather", "y", (-0.235, s * 0.12, 1.475), 14)
        box((0.012, 0.028, 0.22), (-0.318, s * 0.12, 1.26), "leather", 0.004)
    with small():
        box((0.012, 0.04, 0.03), (-0.327, 0.12, 1.24), "steel", 0.004)
        box((0.012, 0.04, 0.03), (-0.327, -0.12, 1.24), "steel", 0.004)


def shoulder_plate(s):
    """Two overlapping plates over the shoulder; the upper carries the shift's colour."""
    with at(0, s * 0.015, -0.012, rx=-s * 0.70):
        for i, (w, z) in enumerate(((0.21, 0.075), (0.19, 0.03))):
            points = [(-w / 2, 0), (-w * 0.32, 0.05), (w * 0.32, 0.05), (w / 2, 0), (w * 0.44, -0.012), (w * 0.27, 0.030), (-w * 0.27, 0.030), (-w * 0.44, -0.012)]
            plate(points, 0.12, (0, s * (0.02 + 0.075 * i), z - 0.01), "plate", 0.010)
        for x in (-0.06, 0.06):
            bolt((x, s * 0.05, 0.12), (0, 0, 1), 0.012, "steel")
        with small():
            box((0.045, 0.085, 0.006), (0, s * 0.02, 0.117), "signal", 0.002)


def head():
    """At the neck joint."""
    with at(0.0, 0, 0.13):
        lathe([(0.0, -0.125), (0.075, -0.12), (0.100, -0.05), (0.112, 0.03), (0.105, 0.10), (0.0, 0.12)], "rubber", centre=(0.0, 0, 0), sides=16)
        # Snout and filter.
        with at(0.085, 0, -0.045, ry=0.40):
            lathe([(0.058, -0.03), (0.064, 0.02), (0.050, 0.035), (0.050, 0.055)], "rubber", "x", sides=14)
            lathe([(0.060, 0.045), (0.064, 0.05), (0.064, 0.105), (0.056, 0.115), (0, 0.115)], "iron", "x", sides=16)
            with small():
                for i in range(6):
                    a = 2 * PI * i / 6
                    box((0.008, 0.012, 0.028), (0.117, 0.035 * math.cos(a), 0.035 * math.sin(a)), "rubber", 0.0, turn=(a, 0, 0))
        for s in (1, -1):
            with at(0.094, s * 0.050, 0.034, rz=s * 0.30):
                lathe([(0.044, -0.03), (0.046, 0.012), (0.040, 0.022), (0.033, 0.022), (0.033, 0.010)], "iron", "x", sides=16, caps=False)
                lathe([(0.034, 0.0), (0.034, 0.012), (0, 0.018)], "lens", "x", sides=14)
        pipe([(0.03, 0.105, -0.05), (-0.05, 0.112, 0.0), (-0.10, 0.06, 0.02)], 0.012, "leather", 5, 2)
        pipe([(0.03, -0.105, -0.05), (-0.05, -0.112, 0.0), (-0.10, -0.06, 0.02)], 0.012, "leather", 5, 2)
        helmet()


def helmet():
    with at(-0.022, 0, 0.092, ry=-0.03):
        outer = [(0.0, 0.205), (0.062, 0.196), (0.112, 0.162), (0.144, 0.105), (0.156, 0.045), (0.170, 0.018), (0.225, -0.022), (0.232, -0.036)]
        inner = [(0.222, -0.036), (0.160, 0.000), (0.140, 0.02), (0.0, 0.03)]
        shell = lathe(outer + inner, "helmet", sides=28)
        for v in shell.data.vertices:
            v.co.y *= 0.92
            # The brim dips over the neck.
            if v.co.z < 0.03 and v.co.x < 0:
                v.co.z += v.co.x * 0.22
        # A raised comb along the crown, and a badge plate.
        plate([(-0.13, 0.10), (-0.09, 0.185), (0.0, 0.232), (0.09, 0.185), (0.135, 0.10), (0.10, 0.10), (0, 0.17), (-0.10, 0.10)], 0.030, (0, 0, 0), "helmet", 0.008)
        plate([(-0.032, 0.0), (0.032, 0.0), (0.032, 0.05), (0, 0.07), (-0.032, 0.05)], 0.014, (0.150, 0, 0.055), "signal", 0.004, "yz", (0, -0.25, 0))
        for i in range(6):
            a = 2 * PI * (i + 0.5) / 6
            bolt((0.158 * math.cos(a), 0.146 * math.sin(a), 0.036), (math.cos(a), math.sin(a), 0.2), 0.010, "steel")


def rifle():
    """Muzzle along +x, its grip at the bone."""
    plate([(-0.44, -0.12), (-0.445, 0.02), (-0.10, 0.045), (0.02, 0.05), (0.02, -0.035), (-0.07, -0.05), (-0.13, -0.115), (-0.17, -0.10), (-0.24, -0.075)], 0.058, (0, 0, 0), "wood", 0.014)
    plate([(0.0, -0.035), (0.0, 0.045), (0.50, 0.040), (0.52, 0.02), (0.50, -0.012), (0.10, -0.035)], 0.056, (0, 0, 0), "wood", 0.013)
    box((0.022, 0.062, 0.145), (-0.448, 0, -0.05), "iron", 0.006)
    # Receiver, bolt and a fat box magazine.
    box((0.27, 0.052, 0.070), (0.045, 0, 0.062), "gun", 0.010)
    rod((-0.12, 0, 0.082), (0.06, 0, 0.082), 0.021, "steel", 10)
    with small():
        rod((-0.03, 0.01, 0.082), (-0.045, -0.075, 0.06), 0.009, "steel", 7)
        lathe([(0, -0.016), (0.014, -0.008), (0.014, 0.008), (0, 0.016)], "steel", centre=(-0.046, -0.08, 0.058), sides=8)
        pipe([(-0.06, 0, -0.035), (-0.05, 0, -0.085), (0.02, 0, -0.085), (0.03, 0, -0.03)], 0.007, "gun", 5, 2)
    box((0.085, 0.046, 0.15), (0.085, 0, -0.085), "gun", 0.010, turn=(0, 0.12, 0))
    lathe([(0.026, 0.16), (0.023, 0.22), (0.021, 0.93), (0.033, 0.935), (0.036, 0.96), (0.036, 1.045), (0.030, 1.055), (0.014, 1.055), (0.014, 0.99), (0, 0.99)], "gun", "x", (0, 0, 0.066), 12)
    for x in (0.27, 0.47):
        box((0.030, 0.068, 0.095), (x, 0, 0.025), "iron", 0.008)
    # Bayonet and sights.
    plate([(0.90, 0.0), (1.30, 0.010), (1.36, 0.022), (1.30, 0.032), (0.90, 0.032)], 0.013, (0, 0, 0), "steel", 0.004)
    box((0.05, 0.02, 0.05), (0.93, 0, 0.024), "iron", 0.005)
    with small():
        box((0.012, 0.010, 0.040), (0.90, 0, 0.105), "gun", 0.002)
        box((0.05, 0.030, 0.022), (0.24, 0, 0.100), "gun", 0.004)
    pipe([(-0.36, 0.034, -0.06), (-0.18, 0.05, -0.17), (0.18, 0.05, -0.155), (0.46, 0.034, -0.02)], 0.011, "leather", 5, 3, 0.5)
    point("grip", -0.085, 0, -0.03)
    point("fore", 0.36, 0, -0.01)
    point("butt", -0.45, 0, -0.03)
    point("muzzle", 1.06, 0, 0.066)


def build():
    paints()
    with at(0, 0, 0.94), bone("pelvis"):
        pass
    for name, side in (("l", lambda p: p), ("r", right)):
        for tail, hinge in (("front", FRONT), ("back", BACK)):
            with at(*side(hinge)), bone(f"{tail}.{name}", "pelvis"):
                pass
    with hang("pelvis"):
        kit_on_belt()
    with at(*WAIST), bone("chest", "pelvis"):
        with at(*(-c for c in WAIST)):
            kit_on_chest()
    with at(*NECK), bone("head", "chest"):
        head()
    for name, s, side in (("l", 1, lambda p: p), ("r", -1, right)):
        with at(*side(SHOULDER)), bone(f"arm.{name}", "chest"):
            shoulder_plate(s)
        with at(*side(ELBOW)), bone(f"fore.{name}", f"arm.{name}"):
            pass
        with at(*side(WRIST)), bone(f"hand.{name}", f"fore.{name}"):
            pass
        with hang(f"hand.{name}"), along(side(WRIST), tuple(2 * w - e for w, e in zip(side(WRIST), side(ELBOW)))):
            glove(s)
        with at(*side(HIP)), bone(f"thigh.{name}", "pelvis"):
            pass
        with at(*side(KNEE)), bone(f"shin.{name}", f"thigh.{name}"):
            pass
        with at(*side(ANKLE)), bone(f"foot.{name}", f"shin.{name}"):
            boot(s)
    with at(*RIFLE), bone("gun"):
        rifle()
    body()
