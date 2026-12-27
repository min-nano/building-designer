"""Rust とは別に書いた、地震力に対する必要壁量の検算。

Rust の出力は読まない。式は docs/sources.md の資料から直接書き起こした。
重さは床面積あたりに直さず、部位ごとの面積に掛けて合計する。
"""

from math import ceil, sqrt

ROOF, SOLAR, CEILING = 0.74, 0.0, 0.10
OUTER, INSULATION, WINDOW, INNER = 0.60, 0.07, 0.40, 0.20
FLOOR, LIVE = 0.61, 0.60
SLOPE, OPENING = 1.3, 0.09  # SLOPE(屋根面の面積の比)は、長方形と仮定するときだけに使う
CO = 0.2


def shell(area: float) -> float:
    """外壁の重さ kN。面積は開口を除かない"""
    return area * ((1 - OPENING) * (OUTER + INSULATION) + OPENING * WINDOW)


def outline(
    floor: tuple[float, float],
    wall: tuple[float, float],
    roof: tuple[float, float],
    ceiling: tuple[float, float],
    gable: tuple[float, float] = (0, 0),
    heights: tuple[float, float] = (2.8, 2.7),
    h: float = 7.2,
    floor2: float | None = None,
) -> dict[str, float]:
    """建物の外形からの集計。それぞれ (1階, 2階) の順。

    floor は床面積、wall は階の部屋を囲む外壁、roof は階(と上の小屋裏)を覆う屋根の勾配なりの面積、
    ceiling は上に部屋のない天井、gable は階の上の小屋裏を囲む外壁の面積 m²。heights は階高、h は建築物の高さ m。
    floor2 は2階の床と積載の重さの合計 kN で、床ごとに仕様と積載が違うときに与える
    """
    walls = [shell(wall[i]) + INNER * floor[i] * heights[i] / 2.8 for i in (0, 1)]
    tops = [roof[i] * (ROOF + SOLAR) + ceiling[i] * CEILING + shell(gable[i]) for i in (0, 1)]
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
    gable=(0, 3.64 * 1.82 * 0.4),
)
print("見本", outline(**SAMPLE))
# 西半分は自重 0.61、積載 0.60。東半分は自重 1.10、積載 2.10
print("見本の2階の東半分だけ、床の仕様と積載を変える", outline(**SAMPLE, floor2=S / 2 * 0.61 + S / 2 * 0.60 + S / 2 * 1.10 + S / 2 * 2.10))
print("以下は、屋根を小屋梁面の高さの陸屋根とする")
print("見本の平面", outline((S, S), (E * 2.8, E * 2.7), (0, S), (0, S)))
print("1階 10×8、2階 6×8", outline((80, 48), (36 * 2.8, 28 * 2.7), (32, 48), (32, 48)))
print("2階を東へ 0.91 m 張り出す", outline((S, 4.55 * 3.64), (E * 2.8, 16.38 * 2.7), (0, 4.55 * 3.64), (0, 4.55 * 3.64)))
print(
    "半分を 1400 mm 上げるスキップフロア。1階は、床下に面する段差の壁も入る",
    outline((S, S), (E * 2.8 + 3.64 * 1.4, E * 4.078 - E / 2 * 1.4), (0, S), (0, S), heights=(2.8, 4.078), h=8.6),
)
print("見本の2階の半分を 300 mm 下げる", outline((S, S), (E * 2.8 - E / 2 * 0.3, E * 2.7 + E / 2 * 0.3), (0, S), (0, S)))
print("同じ。平均を代表の高さとする", outline((S, S), (E * 2.8 - E / 2 * 0.3, E * 2.7 + E / 2 * 0.3), (0, S), (0, S), heights=(2.65, 2.85)))
print("見本の2階に 1.82×1.82 の吹抜け", outline((S, S - V), (E * 2.8, E * 2.7), (0, S), (0, S)))
print("同じ吹抜け、長方形と仮定", rectangle(S, S - V))
RING = E + 4 * 1.82
print("見本の真ん中に、1階から空まで抜ける 1.82×1.82 の中庭", outline((S - V, S - V), (RING * 2.8, RING * 2.7), (0, S - V), (0, S - V)))
W = S / 2
print(
    "東の半分が平屋で、2階の壁へ上がる片流れの下屋(屋根は 2.275 m で 1 m 下がる)。2階は片流れで 1.82 m で 0.5 m 上がる",
    outline(
        (S, W), (E * 2.8, 2 * (1.82 + 3.64) * 2.7), (4.55 * sqrt(2.275**2 + 1), 3.64 * sqrt(1.82**2 + 0.5**2)),
        (W, W), gable=(1.82 * 0.8, 1.82 * 0.5 + 3.64 * 0.5),
    ),
)
LEAN, REST = 3.64 * sqrt(0.91**2 + 2.7**2), (3.64 + 2.73) * 2.7 + 3.64 * 2.7
PARAPET = 2 * (3.64 + 2.73) * 0.4
print("2階の南の壁が内側へ 0.91 m 傾く。外壁とする", outline((S, S), (E * 2.8, REST + LEAN), (0, 3.64 * 2.73), (0, S), (0, PARAPET)))
print("同じ壁を屋根とする", outline((S, S), (E * 2.8, REST), (0, 3.64 * 2.73 + LEAN), (0, S), (0, PARAPET)))
