"""Rust とは別に書いた、地震力に対する必要壁量の検算。

Rust の出力は読まない。式は docs/sources.md の資料から直接書き起こした。
重さは床面積あたりに直さず、部位ごとの面積に掛けて合計する。
"""

from math import ceil, sqrt

ROOF, SOLAR, CEILING = 0.74, 0.0, 0.10
OUTER, INSULATION, WINDOW = 0.60, 0.07, 0.40
PARTITION = 0.30  # 間仕切壁。壁面あたり。実荷重だけに使う
INNER = 0.20  # 内壁。床面積あたり。長方形と仮定するときだけに使う
FLOOR, LIVE = 0.61, 0.60
SLOPE, OPENING = 1.3, 0.09  # 屋根面の面積の比と開口の比は、長方形と仮定するときだけに使う
CO = 0.2


def shell(area: float) -> float:
    """実荷重の外壁の重さ kN。面積は開口を除かない"""
    return area * (OUTER + INSULATION)


def actual(
    floor: tuple[float, float],
    wall: tuple[float, float],
    roof: tuple[float, float],
    ceiling: tuple[float, float],
    gable: tuple[float, float] = (0, 0),
    partition: tuple[float, float] = (0, 0),
    attic: tuple[float, float] = (0, 0),
    h: float = 7.2,
    floor2: float | None = None,
    extra: tuple[float, float] = (0, 0),
) -> dict[str, float]:
    """実荷重の集計。それぞれ (1階, 2階) の順。

    floor は床面積、wall は階の部屋を囲む外壁、roof は階(と上の小屋裏)を覆う屋根の勾配なりの面積、
    ceiling は上に部屋のない天井、gable は階の上の小屋裏を囲む外壁、partition は階の間仕切壁、attic は階の上の小屋裏の間仕切壁の面積 m²。
    h は建築物の高さ m。
    floor2 は2階の床と積載の重さの合計 kN で、床ごとに固定荷重と積載が違うときに与える。
    extra は、ほかに階の上の層に入る重さ kN
    """
    walls = [shell(wall[i]) + PARTITION * partition[i] for i in (0, 1)]
    tops = [
        roof[i] * (ROOF + SOLAR) + ceiling[i] * CEILING + shell(gable[i]) + PARTITION * attic[i] + extra[i] for i in (0, 1)
    ]
    w2 = tops[1] + walls[1] / 2
    if floor2 is None:
        floor2 = floor[1] * (FLOOR + LIVE)
    w1 = tops[0] + tops[1] + walls[1] + floor2 + walls[0] / 2
    return result(w1, w2, 0.03 * h)


def result(w1: float, w2: float, t: float) -> dict[str, float]:
    alpha = w2 / w1
    ai2 = 1 + (1 / sqrt(alpha) - alpha) * 2 * t / (1 + 3 * t)
    return {"Σw1 kN": w1, "Σw2 kN": w2, "A2": ai2, "1階 cm": CO * w1 / 0.0196, "2階 cm": ai2 * CO * w2 / 0.0196}


def rectangle(a1: float, a2: float, h1: float = 2.8, h2: float = 2.7) -> dict[str, float]:
    """長方形と仮定する集計。屋根と外壁は、床面積に床面積あたりの重さを掛ける。吹抜けの分は入らない"""
    def up(v: float) -> float:
        return ceil(v * 100 - 1e-9) / 100
    def face(height: float) -> float:
        r = 45 * height / 99
        return up(OUTER * r * (1 - OPENING)) + up(INSULATION * r * (1 - OPENING)) + up(WINDOW * r * OPENING)
    def roof(a: float) -> float:
        return a * SLOPE * (ROOF + SOLAR) + a * CEILING
    wall1 = face(h1) * a1 + INNER * a1 * h1 / 2.8
    wall2 = face(h2) * a2 + INNER * a2 * h2 / 2.8
    w2 = roof(a2) + wall2 / 2
    w1 = roof(max(a1, a2)) + wall2 + a2 * (FLOOR + LIVE) + wall1 / 2
    v = result(w1, w2, 0.03 * (0.5 + h1 + h2 + 0.9))
    for name, a in [("1階 cm", a1), ("2階 cm", a2)]:
        v[name] = ceil(v[name] / a) * a
    return v


S, V, E = 3.64**2, 1.82**2, 4 * 3.64  # 見本の床面積、吹抜けや中庭の面積、外周の長さ
STEEP = sqrt(1 + 0.4**2)  # 4寸勾配の伸び
# 切妻。棟は X 方向で、軒とけらばの出は 0.455 m。妻壁は底辺 3.64 m、高さ 1.82×0.4 m の三角形が2つ
SAMPLE = dict(
    floor=(S, S), wall=(E * 2.8, E * 2.7), roof=(0, 4.55 * 4.55 * STEEP), ceiling=(0, S),
    gable=(0, 3.64 * 1.82 * 0.4), partition=(3.64 * 2.8, 3.64 * 2.7),
)
print("見本", actual(**SAMPLE))
# 西半分は自重 0.61、積載 0.60。東半分は自重 1.10、積載 2.10
print("見本の2階の東半分だけ、床の固定荷重と積載を変える", actual(**SAMPLE, floor2=S / 2 * 0.61 + S / 2 * 0.60 + S / 2 * 1.10 + S / 2 * 2.10))
print("見本から間仕切壁を除く", actual(**{**SAMPLE, "partition": (0, 0)}))
print(
    "5寸勾配の切妻。棟の下に1階の床から屋根までの間仕切壁と、1階に斜め 45° の間仕切壁",
    actual(
        (S, S), (E * 2.8, E * 2.7), (0, 4.55 * 4.55 * sqrt(1.25)), (0, S), gable=(0, 3.64 * 0.91),
        partition=(3.64 * 2.8 + 0.91 * sqrt(2) * 2.8, 3.64 * 2.7), attic=(0, 3.64 * 0.91),
    ),
)
print("以下は、間仕切壁がなく、屋根を小屋梁面の高さの陸屋根とする")
print("見本の平面", actual((S, S), (E * 2.8, E * 2.7), (0, S), (0, S)))
print("1階 10×8、2階 6×8", actual((80, 48), (36 * 2.8, 28 * 2.7), (32, 48), (32, 48)))
SOFFIT = 0.91 * 3.64
print(
    "2階を東へ 0.91 m 張り出し、軒天を外壁の重さで書く",
    actual((S, 4.55 * 3.64), (E * 2.8, 16.38 * 2.7), (0, 4.55 * 3.64), (0, 4.55 * 3.64), gable=(SOFFIT, 0)),
)
print(
    "半分を 1400 mm 上げるスキップフロア。1階は、床下に面する段差の壁も入る",
    actual((S, S), (E * 2.8 + 3.64 * 1.4, E * 4.078 - E / 2 * 1.4), (0, S), (0, S), h=8.6),
)
print("見本の2階の半分を 300 mm 下げる", actual((S, S), (E * 2.8 - E / 2 * 0.3, E * 2.7 + E / 2 * 0.3), (0, S), (0, S)))
print("見本の2階に 1.82×1.82 の吹抜け", actual((S, S - V), (E * 2.8, E * 2.7), (0, S), (0, S)))
print("同じ吹抜け、長方形と仮定", rectangle(S, S - V))
RING = E + 4 * 1.82
print("見本の真ん中に、1階から空まで抜ける 1.82×1.82 の中庭", actual((S - V, S - V), (RING * 2.8, RING * 2.7), (0, S - V), (0, S - V)))
W = S / 2
print(
    "東の半分が平屋で、2階の壁へ上がる片流れの下屋(屋根は 2.275 m で 1 m 下がる)。2階は片流れで 1.82 m で 0.5 m 上がる",
    actual(
        (S, W), (E * 2.8, 2 * (1.82 + 3.64) * 2.7), (4.55 * sqrt(2.275**2 + 1), 3.64 * sqrt(1.82**2 + 0.5**2)),
        (W, W), gable=(1.82 * 0.8, 1.82 * 0.5 + 3.64 * 0.5),
    ),
)
LEAN, REST = 3.64 * sqrt(0.91**2 + 2.7**2), (3.64 + 2.73) * 2.7 + 3.64 * 2.7
PARAPET = 2 * (3.64 + 2.73) * 0.4
print("2階の南の壁が内側へ 0.91 m 傾く。外壁とする", actual((S, S), (E * 2.8, REST + LEAN), (0, 3.64 * 2.73), (0, 3.64 * 2.73), (0, PARAPET)))
print("同じ壁を屋根とする", actual((S, S), (E * 2.8, REST), (0, 3.64 * 2.73 + LEAN), (0, 3.64 * 2.73), (0, PARAPET)))
LEAN_TO = dict(
    floor=(S, W), wall=(E * 2.8, 10.92 * 2.7), roof=(4.55 * sqrt(2.275**2 + 1), 3.64 * sqrt(1.82**2 + 0.5**2)),
    ceiling=(0, W), gable=(1.82 * 0.8, 1.82 * 0.5 + 3.64 * 0.5),
)
print("下屋の建物で、2階の床と下屋の小屋梁面を、固定荷重 0.61 の1枚の面で書く", actual(**LEAN_TO, extra=(W * 0.61, 0)))
HALF = dict(floor=(S, W), roof=(0, 3.64 * sqrt(1.82**2 + 0.5**2)), ceiling=(0, W), gable=(0, 1.82 * 0.5 + 3.64 * 0.5))
TERRACE = (W * (1.10 + 0.60), 0)
print("同じ平面の下屋を、固定荷重 1.10、積載 0.60 の屋上にする", actual(**HALF, wall=(E * 2.8, 10.92 * 2.7), extra=TERRACE))
print("同じ所の1階をなくし、2階の外のバルコニーにする", actual(**{**HALF, "floor": (W, W)}, wall=(10.92 * 2.8, 10.92 * 2.7), extra=TERRACE))
SIDE = 4.55 * 2.275 * STEEP  # 見本の屋根の片面
print("見本の屋根の片面に、固定荷重 0.15 を重ねる", actual(**SAMPLE, extra=(0, SIDE * 0.15)))
print("見本の屋根の片面に、積載 0.60 をかける", actual(**SAMPLE, extra=(0, SIDE * 0.60)))
print("下屋の建物の屋上で、積載を見込まない", actual(**HALF, wall=(E * 2.8, 10.92 * 2.7), extra=(W * 1.10, 0)))


def balance(required: tuple[float, float], existing: tuple[float, float]) -> str:
    """四分割法。両側の必要壁量と存在壁量 cm から、壁量充足率と壁率比を求める"""
    a, b = (e / r for e, r in zip(existing, required))
    ok = min(a, b) > 1 or min(a, b) / max(a, b) >= 0.5
    return f"必要 {required[0]:.6f} {required[1]:.6f} 充足率 {a:.6f} {b:.6f} 壁率比 {min(a, b) / max(a, b):.6f} {'OK' if ok else 'NG'}"


print("以下は四分割法。側端部分は 0.91 m × 3.64 m。(下、上)か(左、右)の順")
Q = 0.91 * 3.64
v = actual(**SAMPLE)
R1, R2 = v["1階 cm"] / S * Q, v["2階 cm"] / S * Q
PLY, CROSS = 91 * 2.5, 91 * 4.0  # 長さ 0.91 m の面材と、たすき掛けの筋かい
print("見本 1階 X方向", balance((R1, R1), (2 * PLY, 2 * PLY + 91 * 2.0)))
print("見本 1階 Y方向", balance((R1, R1), (4 * PLY, PLY + CROSS)))
print("見本 2階 X方向", balance((R2, R2), (2 * PLY, 2 * PLY)))
print("見本 2階 Y方向", balance((R2, R2), (2 * PLY, 2 * PLY)))
print("右のたすき掛けの両面に面材を重ねる。上限 7", balance((R1, R1), (4 * PLY, PLY + 91 * 7)))
print("同じ所で、上限をかけない和 9", balance((R1, R1), (4 * PLY, PLY + 91 * 9.0)))
# 下屋の建物の東の端から 0.91 m。屋根は軒の出 0.455 m とけらばの出を含む。妻壁は高さ 0.4 m から 0 の三角形が2つ
end_roof = (0.91 + 0.455) * sqrt(2.275**2 + 1) / 2.275 * 4.55
end_weight = end_roof * (ROOF + SOLAR) + Q * CEILING + shell(0.91 * 0.4) + shell((3.64 + 2 * 0.91) * 2.8) / 2
one = CO * end_weight / 0.0196
v = actual(**{**LEAN_TO, "ceiling": (W, W)})
print("下屋の建物の、平屋とみなす右の側端部分。重さ kN", end_weight, "1 m² あたり", one / Q)
print("下屋の建物 1階 Y方向", balance((v["1階 cm"] / S * Q, one), (4 * PLY, PLY + CROSS)))
w1 = rectangle(S, W)["1階 cm"] / S
wall1 = 45 * 2.8 / 99
wall1 = sum(ceil(p * 100 - 1e-9) / 100 for p in (OUTER * wall1 * 0.91, INSULATION * wall1 * 0.91, WINDOW * wall1 * 0.09)) + INNER
one = ceil(CO * (SLOPE * (ROOF + SOLAR) + CEILING + wall1 / 2) / 0.0196)
print("同じ建物、長方形と仮定。1 m² あたり", w1, one, balance((w1 * Q, one * Q), (4 * PLY, PLY + CROSS)))


def projected(z0: float, wall: float = 0.103, roof: float = 0.130, soffit: float = 0.012) -> tuple[float, float]:
    """見本を X方向と Y方向から見た、高さ z0 m(設計GLから)より上の見付面積 m²。

    wall と roof は、通り芯と垂木の下端から仕上げ面までの厚み。外壁の上端は屋根の下の面までで、屋根の軒先と
    けらばは屋根面に直角に切る。棟では2枚の屋根の仕上げ面を、交わる所まで延ばす。
    soffit は、垂木の下端から軒天の仕上げ面までの厚み。軒天は外壁の仕上げ面で止まり、軒先では面に直角に切る
    """
    eaves, width, slope = 6.022, 3.64 + 2 * wall, 0.4
    # 妻側。屋根の下の五角形と、屋根2枚の断面。断面は、棟まで延ばした分だけ三角形が付く
    below = width * (eaves - slope * wall - z0) + width**2 * slope / 4
    band = 2 * (2.275 * STEEP * roof + roof**2 * slope / 2)
    # 外壁の外に見える軒天の断面。壁に接する端だけが鉛直な台形
    band += 2 * soffit * ((2.275 - 1.82 - wall) * STEEP - soffit * slope / 2)
    # 桁側。軒先から棟までの長方形と、その下の外壁
    ridge, low = eaves + 0.728 + roof * STEEP, eaves - 0.182 - soffit / STEEP
    return below + band, 4.55 * (ridge - low) + width * (low - z0)


print("見本の見付面積 1階 (X, Y)", projected(0.55 + 1.35))
print("見本の見付面積 2階 (X, Y)", projected(3.35 + 1.35))
print("厚みを 0 としたとき 1階、2階", projected(0.55 + 1.35, 0, 0, 0), projected(3.35 + 1.35, 0, 0, 0))
