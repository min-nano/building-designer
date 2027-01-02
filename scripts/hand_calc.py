"""Rust とは別に書いた、地震力に対する必要壁量、柱の小径、柱頭・柱脚のN値の検算。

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


def rectangle(
    a1: float, a2: float, h1: float = 2.8, h2: float = 2.7, top: float = 7.2 - 6.022, slope: float = SLOPE
) -> dict[str, float]:
    """長方形と仮定する集計。屋根と外壁は、床面積に床面積あたりの重さを掛ける。

    top は小屋の層から最高の高さまで m、slope は屋根面の面積の比
    """
    def up(v: float) -> float:
        return ceil(v * 100 - 1e-9) / 100
    def face(height: float) -> float:
        r = 45 * height / 99
        return up(OUTER * r * (1 - OPENING)) + up(INSULATION * r * (1 - OPENING)) + up(WINDOW * r * OPENING)
    def roof(a: float) -> float:
        return a * slope * (ROOF + SOLAR) + a * CEILING
    wall1 = face(h1) * a1 + INNER * a1 * h1 / 2.8
    wall2 = face(h2) * a2 + INNER * a2 * h2 / 2.8
    w2 = roof(a2) + wall2 / 2
    w1 = roof(max(a1, a2)) + wall2 + a2 * (FLOOR + LIVE) + wall1 / 2
    v = result(w1, w2, 0.03 * (0.5 + h1 + h2 + top / 2))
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
print("同じ吹抜け、長方形と仮定し、吹抜けの面を書かない", rectangle(S, S - V))
per_area = rectangle(S, S - V)["2階 cm"] / (S - V)  # 単位面積あたりの必要壁量は、吹抜けを除いて求める
print("同じ吹抜け、長方形と仮定し、吹抜けの面を書く", "2階 cm", per_area * S, "側端部分", per_area * 0.91 * 3.64)
print("見本の平面、長方形と仮定", rectangle(S, S))
EAVES = (6 + 0.91) * (16.5 + 0.91) / 99 * STEEP
print("同じ平面で、軒の出 455 mm、4寸勾配", EAVES, rectangle(S, S, slope=EAVES))
RIDGE = 6.022 + 0.728 + 0.130 * STEEP  # 垂木の下端の棟に、屋根の厚みを鉛直に測って足す
print("同じ平面で、高さも屋根の形から求める", RIDGE, rectangle(S, S, top=RIDGE - 6.022, slope=EAVES))
print("同じ高さの、見本の実荷重", actual(**SAMPLE, h=RIDGE))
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
# 2階の東の半分が、屋根の下で柱に囲まれた屋外床。陸屋根が全体を覆い、天井は西だけ。床の固定荷重 1.10、積載 0.60
INNER_BALCONY = actual(
    floor=(S, S), wall=(E * 2.8, 10.92 * 2.7), roof=(0, S), ceiling=(0, W), floor2=W * (FLOOR + LIVE), extra=TERRACE)
print("2階の東の半分をインナーバルコニーにする", INNER_BALCONY, "側端部分", INNER_BALCONY["2階 cm"] / 4)
print("同じ建物、長方形と仮定", rectangle(S, S))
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
# 東の外の 0.91 m × 1.82 m のポーチを1階の床面積に入れる。端から 1/4 は 4.55 m の 1/4
P = 0.91 * 1.82
west, east = 4.55 / 4 * 3.64, (4.55 / 4 - 0.91) * 3.64 + P
side = v["1階 cm"] / (S + P)
print("見本にポーチの床。1階の床面積", S + P, "Y方向", balance((side * west, side * east), (4 * PLY, PLY + CROSS + PLY)))
print("同じ建物、長方形と仮定。床面積に入れないとき", rectangle(S, S)["1階 cm"], "入れるとき", rectangle(S + P, S)["1階 cm"])
# 下屋の建物から2階の床と壁を除き、2階の屋根、妻壁、天井を1階に載せた平屋。Σw と Afi は階全体の値
v = actual(**{**LEAN_TO, "ceiling": (W, W)})
roofs, gables = sum(LEAN_TO["roof"]), sum(LEAN_TO["gable"])
flat = roofs * (ROOF + SOLAR) + shell(gables) + S * CEILING + shell(E * 2.8) / 2
one = CO * flat / 0.0196 / S * Q
print("下屋の建物を平屋とみなす。重さ kN", flat, "1 m² あたり", one / Q)
print("下屋の建物 1階 Y方向", balance((v["1階 cm"] / S * Q, one), (4 * PLY, PLY + CROSS)))
flat = S * (ROOF + SOLAR) + W * CEILING + shell(E * 2.8) / 2
print("2階の東の半分がインナーバルコニーで、1階の東に 1.82 m のポーチ。平屋とみなす重さ kN", flat, "1 m² あたり", CO * flat / 0.0196 / (S + W))
w1 = rectangle(S, W)["1階 cm"] / S
wall1 = 45 * 2.8 / 99
wall1 = sum(ceil(p * 100 - 1e-9) / 100 for p in (OUTER * wall1 * 0.91, INSULATION * wall1 * 0.91, WINDOW * wall1 * 0.09)) + INNER
one = ceil(CO * (SLOPE * (ROOF + SOLAR) + CEILING + wall1 / 2) / 0.0196)
print("同じ建物、長方形と仮定。1 m² あたり", w1, one, balance((w1 * Q, one * Q), (4 * PLY, PLY + CROSS)))


print("以下は、物置などに使う小屋裏(ロフト)。床の固定荷重 0.61、積載 0.60")
# 告示の Afi は小屋裏面積を加えた床面積なので、掛けるときに約されて、階の必要壁量は Ai·Co·Σw/0.0196 になる
LOFT = V * (FLOOR + LIVE)
ADDED = V * 0.6 / 2.1  # 1.82 m 四方、内法高さの平均 0.6 m
HALF_IN = 0.91 * 1.82 * 0.6 / 2.1  # そのうち東の側端部分に入る半分
v = actual(**SAMPLE, extra=(0, LOFT))
print("見本の2階の小屋裏。小屋裏面積", ADDED, v)
print("  東の側端部分", [v[k] / (S + ADDED) * (Q + HALF_IN) for k in ("1階 cm", "2階 cm")])
v = rectangle(S, S)
print("同じ建物、長方形と仮定", [v[k] / S * (S + ADDED) for k in ("1階 cm", "2階 cm")])
print("  東の側端部分", [v[k] / S * (Q + HALF_IN) for k in ("1階 cm", "2階 cm")])
print("床面積のちょうど 1/8 の小屋裏", S / 8, actual(**SAMPLE, extra=(0, S / 8 * (FLOOR + LIVE))))
TALLER = (V + S / 8) * 0.9 / 2.1  # 高さの平均が 0.6 m と 0.9 m の2つ。高い方をどちらにも使う
print("2つの小屋裏。小屋裏面積", TALLER, "長方形と仮定", v["2階 cm"] / S * (S + TALLER))
v = rectangle(S, S / 2)  # 単位面積あたりの必要壁量は、吹抜けも小屋裏も除いた床面積で求める
print("2階の東半分が吹抜けで、その上に同じ小屋裏。長方形と仮定", v["1階 cm"] / S * (S + ADDED), v["2階 cm"] / (S / 2) * (S + ADDED))
v = actual(**LEAN_TO, extra=(Q * (FLOOR + LIVE), 0))
ADDED = Q * 0.6 / 2.1
print("下屋の建物で、下屋の小屋裏の東の端 0.91 m を使う", v, "西の側端部分", v["1階 cm"] / (S + ADDED) * Q)
v = actual(**{**LEAN_TO, "ceiling": (W, W)}, extra=(Q * (FLOOR + LIVE), 0))
flat = roofs * (ROOF + SOLAR) + shell(gables) + S * CEILING + shell(E * 2.8) / 2 + Q * (FLOOR + LIVE)
print("  小屋梁面の天井も数える", v, "平屋とみなす東の側端部分", CO * flat / 0.0196 / (S + ADDED) * (Q + ADDED))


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


FRAME_LIVE = 1.30  # 架構用の積載


def capacity(d: float, l: float, strength: float) -> float:
    """1辺 d mm の正方形の柱が、長期に支えられる荷重 N。必要な小径の式は使わず、座屈の低減から直接求める"""
    slenderness = sqrt(12) * l / d
    if slenderness <= 30:
        eta = 1.0
    elif slenderness <= 100:
        eta = 1.3 - 0.01 * slenderness
    else:
        eta = 3000 / slenderness**2
    return 1.1 / 3 * eta * strength * d * d


def column(name: str, wd: tuple[float, float], lengths: tuple[tuple[float, ...], ...]) -> None:
    """wd は床面積あたりの荷重 N/m²、lengths は横架材の間の距離 mm。どちらも (1階, 2階)"""
    print(name, "床面積あたりの荷重 N/m²", wd)
    for i, storey in enumerate(lengths):
        for l in storey:
            print(f"  {i + 1}階 l={l}: 必要な小径(告示の算定式) {(0.027 + 22.5 * wd[i] / l**2) * l}、120 角が負担できる床面積(座屈の理論式) {capacity(120, l, 17.7) / wd[i]}")


def round_capacity(d: float, l: float, strength: float) -> float:
    """直径 d mm の円の柱が、長期に支えられる荷重 N。細長比は 4l/d、断面積は πd²/4"""
    return capacity(d * sqrt(12) / 4, l, strength) * (3.141592653589793 / 4) / (12 / 16)


def shares(columns: list[tuple[float, float]], width: float, height: float, strips: int = 3640) -> list[float]:
    """長方形の床を、いちばん近い柱に割り振った面積 m²。横の帯ごとに、帯の中心線の上で境を求めて足す"""
    out = [0.0] * len(columns)
    for n in range(strips):
        y = (n + 0.5) * height / strips
        cuts = {0.0, width}
        for i, (ax, ay) in enumerate(columns):
            for bx, by in columns[i + 1 :]:
                if ax != bx:  # 2本から同じ距離にある x
                    x = (bx**2 + (by - y) ** 2 - ax**2 - (ay - y) ** 2) / (2 * (bx - ax))
                    if 0 < x < width:
                        cuts.add(x)
        ordered = sorted(cuts)
        for a, b in zip(ordered, ordered[1:]):
            middle = (a + b) / 2
            nearest = min(range(len(columns)), key=lambda i: (columns[i][0] - middle) ** 2 + (columns[i][1] - y) ** 2)
            out[nearest] += (b - a) * height / strips / 1e6
    return out


# 見本の柱。1階は、せい 240 と 180 の胴差の下まで。角の通し柱は、X方向をせい 240、Y方向を 180 の胴差の下までで測る。2階は、せい 180 の軒桁と小屋梁の下まで
LENGTHS = ((2800 - 240, 2800 - 180), (2700 - 180,))
v = actual(**SAMPLE, floor2=S * (FLOOR + FRAME_LIVE))
column("見本の柱", (v["Σw1 kN"] / S * 1000, v["Σw2 kN"] / S * 1000), LENGTHS)
wd = v["Σw1 kN"] / S * 1000
for l in (2560, 2620):
    print(f"円の柱 1階 l={l}: 負担できる床面積 m²", {d: round_capacity(d, l, 17.7) / wd for d in (102, 103, 104, 120)})
print("長方形の柱 1階 l=2560: 90×130 の X方向と Y方向の負担できる床面積 m²", [capacity(d, 2560, 17.7) * 90 * 130 / d**2 / wd for d in (90, 130)])
v = rectangle(S, S)  # 積載だけを架構用に替える
column("見本の柱、長方形と仮定", ((v["Σw1 kN"] / S - LIVE + FRAME_LIVE) * 1000, v["Σw2 kN"] / S * 1000), LENGTHS)
at = [(0, 0), (910, 0), (2730, 0), (3640, 0), (0, 1820), (3640, 910), (3640, 2730), (0, 3640), (910, 3640), (2730, 3640), (3640, 3640)]
print("見本の柱が負担する床面積 m²", dict(zip(at, shares(at, 3640, 3640))))
at.append((1820, 1820))
v, wall, gable = actual(**SAMPLE, floor2=S * (FLOOR + FRAME_LIVE)), [shell(a) for a in SAMPLE["wall"]], shell(SAMPLE["gable"][1])
outer = (wall[0] / 2 + wall[1] + gable, wall[1] / 2 + gable)
print("内部の柱の床面積あたりの荷重 N/m²", [(v[k] - w) / S * 1000 for k, w in zip(("Σw1 kN", "Σw2 kN"), outer)])
print("中央に柱を足したとき m²", dict(zip(at, shares(at, 3640, 3640))))


def tension(l: float, *terms: tuple[float, float, float]) -> float:
    """N値。terms は、階ごとの (柱の両側の倍率の差と補正値の和, 周りの部材の押さえ, 横架材の間の距離 m)"""
    return sum(a * b * (h / 2.7 if h > 3.2 else 1) for a, b, h in terms) - l


def show(title: str, values: dict[str, float]) -> None:
    print(title, {k: round(v, 6) if isinstance(v, float) else v for k, v in values.items()})


# 面材 2.5、片筋かい 2.0(上端が付く柱は +0.5、下端が付く柱は -0.5)、たすき掛け 4.0。
# 出隅は B = 0.8、L は上に2階があれば 1.0、なければ 0.4。その他は B = 0.5、L は 1.6 と 0.6
print("以下は、柱頭・柱脚のN値。柱の位置と向きごと")
UPPER_CORNER, UPPER = (2.5, 0.8, 2.7), (2.5, 0.5, 2.7)
show("見本の2階", {"出隅": tension(0.4, UPPER_CORNER), "その他": tension(0.6, UPPER)})
show("見本の1階", {
    "X1Y5 X": tension(1.0, (2.5 + 2.0 + 0.5, 0.8, 2.8), UPPER_CORNER),
    "X1Y5 Y(2階のこの向きに壁がない)": tension(1.0, (2.5, 0.8, 2.8)),
    "X2Y5 X": tension(1.6, (2.5 + 2.0 - 0.5, 0.5, 2.8), UPPER),
    "X5Y5 X、X1Y1、X5Y1": tension(1.0, (2.5, 0.8, 2.8), UPPER_CORNER),
    "X5Y5 Y": tension(1.0, (4.0, 0.8, 2.8), UPPER_CORNER),
    "X5Y4 Y": tension(1.6, (4.0, 0.5, 2.8), UPPER),
    "X1Y3 Y(両側に同じ壁)": tension(1.6, (0.0, 0.5, 2.8), UPPER),
    "X2Y1、X4Y1、X4Y5、X5Y2": tension(1.6, (2.5, 0.5, 2.8), UPPER),
})
show("見本の X1〜X2・Y5 を、面材2面とたすき掛け(和は 9.0)にする", {
    "X1Y5 X": tension(1.0, (9.0, 0.8, 2.8), UPPER_CORNER),
    "X2Y5 X": tension(1.6, (9.0, 0.5, 2.8), UPPER),
    "X2Y5 X(上限 7 をかけた誤りの値)": tension(1.6, (7.0, 0.5, 2.8), UPPER),
})
ALPHA = 3.5 * 0.91 / 3.4  # 階高 3.4 m、幅 0.91 m の筋かいの低減 αh
show("見本の1階の階高を 3.4 m にする", {
    "X1Y5 X": tension(1.0, (2.5 + 2.0 * ALPHA + 0.5, 0.8, 3.4), UPPER_CORNER),
    "X2Y5 X": tension(1.6, (2.5 + 2.0 * ALPHA - 0.5, 0.5, 3.4), UPPER),
    "X5Y5 Y": tension(1.0, (4.0 * ALPHA, 0.8, 3.4), UPPER_CORNER),
    "X2Y1 X": tension(1.6, (2.5, 0.5, 3.4), UPPER),
})
show("見本の東の外に、面材の壁を2枚付けたポーチ", {
    "隅(出隅)": tension(0.4, (2.5, 0.8, 2.8)),
    "梁が両側へ続く柱": tension(0.6, (2.5, 0.5, 2.8)),
})
show("見本の X3〜X5 を平屋にする。2階の東の壁は X3 に移る", {
    "X5Y1(下屋の出隅)": tension(0.4, (2.5, 0.8, 2.8)),
    "X5Y5 Y(下屋の出隅)": tension(0.4, (4.0, 0.8, 2.8)),
    "X4Y1(下屋)": tension(0.6, (2.5, 0.5, 2.8)),
    "X5Y4 Y(下屋)": tension(0.6, (4.0, 0.5, 2.8)),
    "X3Y1 X(1階に壁がなく、2階の出隅を受ける)": tension(1.6, (0.0, 0.5, 2.8), UPPER_CORNER),
    "X3Y1 Y(X3 の梁に載る2階の柱2本も受ける)": tension(1.6, (0.0, 0.5, 2.8), UPPER_CORNER, UPPER, UPPER),
    "X2Y1 X(2階は両側に同じ壁)": tension(1.6, (2.5, 0.5, 2.8), (0.0, 0.5, 2.7)),
    "X2Y5 X(同じ)": tension(1.6, (4.0, 0.5, 2.8), (0.0, 0.5, 2.7)),
})
show("見本の2階の柱 X2Y1 を、1階の柱のない X3Y1 へ移す", {
    "X2Y1 X(X3Y1 の2階の柱を受ける)": tension(1.6, (2.5, 0.5, 2.8), UPPER),
    "X4Y1 X(真上と X3Y1 の両方を受ける)": tension(1.6, (2.5, 0.5, 2.8), UPPER, UPPER),
})
show("見本の片筋かいの下端を、出隅の側にする", {
    "X1Y5 X": tension(1.0, (2.5 + 2.0 - 0.5, 0.8, 2.8), UPPER_CORNER),
    "X2Y5 X": tension(1.6, (2.5 + 2.0 + 0.5, 0.5, 2.8), UPPER),
})
show("見本の1階の X4〜X5 を屋外にし、2階の張り出しを1階の柱で支える", {
    "X5Y1 X(2階の出隅を受ける)": tension(1.0, (0.0, 0.8, 2.8), UPPER_CORNER),
    "X5Y2 Y": tension(1.6, (0.0, 0.5, 2.8), UPPER),
})
# 告示の表二(審査マニュアル 104頁 表3-15)の「上階が出隅、当該階が平部」の欄は へ、と、ち で、上限は 1.8、2.8、3.7。
# L = 1.6 なら3つとも合い、1.0 ならどれも上限を超える
show("上階が出隅で、当該階が平部の柱。上下とも同じ壁が片側に付く(L = 1.6、1.0)", {
    f"倍率 {m}": [round(tension(l, (m, 0.5, 2.7), (m, 0.8, 2.7)), 6) for l in (1.6, 1.0)] for m in (2.5, 3.0, 4.0)
})


def stacked(tops: list[float], walls: list[float], t: float, areas: list[float]) -> list[dict[str, float]]:
    """何階建てでも使う実荷重の集計。1階からの順。tops は階の上の層に全部入る重さ、walls は階の壁の重さ kN"""
    loaded = [sum(tops[i:]) + walls[i] / 2 + sum(walls[i + 1 :]) for i in range(len(tops))]
    out = []
    for w, a in zip(loaded, areas):
        alpha = w / loaded[0]
        ai = 1 + (1 / sqrt(alpha) - alpha) * 2 * t / (1 + 3 * t)
        out.append({"Σw kN": w, "α": alpha, "Ai": ai, "Lw": ai * CO * w / (0.0196 * a), "必要 cm": ai * CO * w / 0.0196})
    return out


print("以下は3階建ての見本(examples/sample-three-storeys)。東の端が1階から順に 0.91 m ずつ引っ込み、どれも陸屋根")
WIDTHS, HEIGHTS = [3.64, 2.73, 1.82], [2.8, 2.8, 2.7]
AREAS = [w * 3.64 for w in WIDTHS]
STEPS = [AREAS[0] - AREAS[1], AREAS[1] - AREAS[2], AREAS[2]]  # 階の上の屋根の面積
COVER, ON_FLOOR = ROOF + CEILING, FLOOR + LIVE
WALLS3 = [shell(2 * (w + 3.64) * h) + PARTITION * w * h for w, h in zip(WIDTHS, HEIGHTS)]
r1, r2, r3 = (a * COVER for a in STEPS)
f2, f3 = AREAS[1] * ON_FLOOR, AREAS[2] * ON_FLOOR
T3 = 0.03 * 9.0
BY_STOREYS = {
    3: stacked([r1 + f2, r2 + f3, r3], WALLS3, T3, AREAS),
    2: stacked([r1 + f2, r2 + r3], WALLS3[:2], T3, AREAS[:2]),  # 3階の床と壁を除き、屋根を2階に載せる
    1: stacked([r1 + r2 + r3], WALLS3[:1], T3, AREAS[:1]),  # 2階と3階の床と壁を除き、屋根を1階に載せる
}
for storeys, rows in BY_STOREYS.items():
    for i, row in enumerate(rows):
        show(f"{storeys}階建ての部分の {i + 1}階", row)
LW3 = {(n, i + 1): row["Lw"] for n, rows in BY_STOREYS.items() for i, row in enumerate(rows)}
for i, (west, east) in {1: (4 * PLY, 2 * (PLY + CROSS)), 2: (4 * PLY, 2 * PLY), 3: (4 * PLY, 2 * PLY)}.items():
    side = AREAS[i - 1] / 4
    print(f"{i}階 Y方向", balance((LW3[3, i] * side, LW3[i, i] * side), (west, east)))

print("以下は斜めの壁の見本(examples/sample-slanted)。7.28 m × 5.46 m の南東の角を、X 1.82 m、Y 0.91 m の三角形で落とした総2階の陸屋根")
CUT_X, CUT_Y = 1.82, 0.91
CUT = CUT_X * CUT_Y / 2
SLANT = sqrt(CUT_X**2 + CUT_Y**2)  # 斜めの外壁の長さ。その西の半分が耐力壁
IN_X, IN_Y = CUT_X / SLANT, CUT_Y / SLANT  # 斜めの壁と X軸、Y軸のなす角の余弦
AREA_S = 7.28 * 5.46 - CUT
AROUND = 5.46 + SLANT + (5.46 - CUT_Y) + 7.28 + 5.46
s1, s2 = stacked(
    [AREA_S * (FLOOR + LIVE), AREA_S * (0.50 + CEILING)],
    [shell(AROUND * 2.8), shell(AROUND * 2.7)], 0.03 * 6.2, [AREA_S, AREA_S],
)
show("床面積と外壁の面積", {"床 m²": AREA_S, "1階の外壁 m²": AROUND * 2.8, "2階の外壁 m²": AROUND * 2.7})
show("1階", s1)
show("2階", s2)
SIDES_S = [7.28 * 1.365 - CUT, 7.28 * 1.365, 5.46 * 1.82, 5.46 * 1.82 - CUT]  # Y1側、Y4側、X1側、X5側
HALF = SLANT * 100 / 2
for i, (row, m, east) in enumerate(((s1, 4.5, 455), (s2, 2.5, 273))):
    x = (364 * 2.5 + m * HALF * IN_X**2, 364 * 2.5)
    y = (364 * 2.5, east * 2.5 + m * HALF * IN_Y**2)
    show(f"{i + 1}階の存在壁量 cm", {"X": sum(x), "Y": sum(y)})
    need = [row["Lw"] * a for a in SIDES_S]
    print(f"{i + 1}階 必要壁量", [round(v, 6) for v in need])
    print(f"{i + 1}階 壁量充足率", [round(v / r, 6) for v, r in zip((*x, *y), need)])
    # X3・Y3 と X4・Y4 を結ぶ壁(X 1.82 m、Y 2.73 m)を足す。上の側端部分は Y 4.095 m からで、壁の半分が入る。X5側には入らない
    if i == 0:
        share = 1.82**2 / (1.82**2 + 2.73**2)
        more = 2.5 * 100 * sqrt(1.82**2 + 2.73**2)
        show("1階に、側端部分の境をまたぐ斜めの壁を足す", {
            "X": sum(x) + more * share, "Y": sum(y) + more * (1 - share), "Y4側": x[1] + more * share / 2, "X5側": y[1],
        })
# N値。向きの違う壁は、なす角の余弦を掛けて向こう側の倍率とする。角の柱には筋かいの上端、中間の柱には下端が付く
up_x, up_s = (abs(2.5 - 2.5 * IN_X), 0.8, 2.7), (abs(2.5 * IN_X - 2.5), 0.8, 2.7)
show("斜めの壁の2階", {
    "角 X": tension(0.4, up_x), "角 斜め": tension(0.4, up_s), "中間 斜め": tension(0.6, UPPER),
})
show("斜めの壁の1階", {
    "角 X": tension(1.0, (abs(2.5 - 4.5 * IN_X) + 0.5 * IN_X, 0.8, 2.7), up_x),
    "角 斜め": tension(1.0, (abs(2.5 * IN_X - 4.5) + 0.5, 0.8, 2.7), up_s),
    "中間 斜め": tension(1.6, (4.5 - 0.5, 0.5, 2.7), UPPER),
})
