"""Rust とは別に書いた、地震力に対する必要壁量の検算(重さを建物の外形から集計する場合)。

Rust の出力は読まない。式は docs/sources.md の資料から直接書き起こした。
重さは床面積あたりに直さず、部位ごとの面積に掛けて合計する。
"""

from math import ceil, sqrt

ROOF, SOLAR, CEILING = 0.74, 0.0, 0.10
OUTER, INSULATION, WINDOW, INNER = 0.60, 0.07, 0.40, 0.20
FLOOR, LIVE = 0.61, 0.60
SLOPE, OPENING = 1.3, 0.09
CO = 0.2


def wall(x: float, y: float, h: float) -> float:
    """1つの階の壁全体の重さ kN"""
    face = 2 * (x + y) * h
    return face * (1 - OPENING) * (OUTER + INSULATION) + face * OPENING * WINDOW + INNER * x * y * h / 2.8


def roof(a: float) -> float:
    return a * SLOPE * (ROOF + SOLAR) + a * CEILING


def required(
    first: tuple[float, float], second: tuple[float, float], h1: float = 2.8, h2: float = 2.7, h: float = 7.2
) -> dict[str, float]:
    """1階と2階の平面の2辺、階高、建築物の高さ m から求める"""
    a1, a2 = first[0] * first[1], second[0] * second[1]
    wall1, wall2 = wall(*first, h1), wall(*second, h2)
    w2 = roof(a2) + wall2 / 2
    w1 = w2 + wall2 / 2 + a2 * (FLOOR + LIVE) + roof(a1 - a2) + wall1 / 2
    t, alpha = 0.03 * h, w2 / w1
    ai2 = 1 + (1 / sqrt(alpha) - alpha) * 2 * t / (1 + 3 * t)
    return {
        "Σw1 kN": w1, "Σw2 kN": w2, "A2": ai2,
        "1階 cm": CO * w1 / 0.0196, "2階 cm": ai2 * CO * w2 / 0.0196,
    }


def general(
    a1: float, a2: float, roof2: float, edge1: float, edge2: float, h1: float = 2.8, h2: float = 2.7, h: float = 7.2,
    floor2: float | None = None, on_roof: float = 0.0
) -> dict[str, float]:
    """床面積 a1、a2、2階の屋根が載る面積 roof2、各階の外壁の長さ edge1、edge2 を分けて与える。吹抜けや中庭のある建物。

    floor2 は2階の床と積載の重さの合計 kN。床ごとに仕様と積載が違うときに与える。
    on_roof は小屋の層に加える床と積載の重さの合計 kN(小屋裏の床や屋上)"""
    def shell(edge: float, height: float) -> float:
        return edge * height * ((1 - OPENING) * (OUTER + INSULATION) + OPENING * WINDOW)
    wall1 = shell(edge1, h1) + INNER * a1 * h1 / 2.8
    wall2 = shell(edge2, h2) + INNER * a2 * h2 / 2.8
    w2 = roof(roof2) + on_roof + wall2 / 2
    w1 = roof(a1) + on_roof + wall2 + (a2 * (FLOOR + LIVE) if floor2 is None else floor2) + wall1 / 2
    return result(w1, w2, 0.03 * h)


def result(w1: float, w2: float, t: float) -> dict[str, float]:
    alpha = w2 / w1
    ai2 = 1 + (1 / sqrt(alpha) - alpha) * 2 * t / (1 + 3 * t)
    return {"Σw1 kN": w1, "Σw2 kN": w2, "A2": ai2, "1階 cm": CO * w1 / 0.0196, "2階 cm": ai2 * CO * w2 / 0.0196}


def rectangle(a1: float, a2: float, roof2: float, h1: float = 2.8, h2: float = 2.7) -> dict[str, float]:
    """長方形と仮定する集計。外壁は、屋内の面積(2階は吹抜けを含む roof2)に、床面積あたりの重さを掛ける"""
    def up(v: float) -> float:
        return ceil(v * 100 - 1e-9) / 100
    def shell(height: float) -> float:
        r = 45 * height / 99
        return up(OUTER * r * (1 - OPENING)) + up(INSULATION * r * (1 - OPENING)) + up(WINDOW * r * OPENING)
    wall1 = shell(h1) * a1 + INNER * a1 * h1 / 2.8
    wall2 = shell(h2) * roof2 + INNER * a2 * h2 / 2.8
    w2 = roof(roof2) + wall2 / 2
    w1 = roof(max(a1, roof2)) + wall2 + a2 * (FLOOR + LIVE) + wall1 / 2
    v = result(w1, w2, 0.03 * (0.5 + h1 + h2 + 0.9))
    for name, a in [("1階 cm", a1), ("2階 cm", a2)]:
        v[name] = ceil(v[name] / a) * a
    return v


print("見本 3.64×3.64", required((3.64, 3.64), (3.64, 3.64)))
print("1階 10×8、2階 6×8", required((10, 8), (6, 8)))
print("半分を 1400 mm 上げるスキップフロア", required((3.64, 3.64), (3.64, 3.64), 2.8, 4.078, 8.6))
print("見本の2階の半分を 300 mm 下げ、平均を代表の高さとする", required((3.64, 3.64), (3.64, 3.64), 2.65, 2.85))
S, V = 3.64**2, 1.82**2
print("見本の2階に 1.82×1.82 の吹抜け", general(S, S - V, S, 4 * 3.64, 4 * 3.64))
print("同じ吹抜け、長方形と仮定", rectangle(S, S - V, S))
print("見本の真ん中に、1階から空まで抜ける 1.82×1.82 の中庭", general(S - V, S - V, S - V, 6 * 3.64, 6 * 3.64))
# 西半分は自重 0.61、積載 0.60。東半分は自重 1.10、積載 2.10
print("見本の2階の東半分だけ、床の仕様と積載を変える", general(S, S, S, 4 * 3.64, 4 * 3.64, floor2=S / 2 * 0.61 + S / 2 * 0.60 + S / 2 * 1.10 + S / 2 * 2.10))
H = S / 2
print("見本の小屋の層の東半分に、自重 1.10、積載 2.10 の床", general(S, S, S, 4 * 3.64, 4 * 3.64, on_roof=H * 1.10 + H * 2.10))
print("見本の2階の東半分を、自重 1.10、積載 2.10 の屋上にする", general(S, H, H, 4 * 3.64, 3 * 3.64, floor2=H * 0.61 + H * 0.60 + H * 1.10 + H * 2.10))
print("見本の2階から東へ 0.91 m 張り出す、自重 1.10、積載 2.10 のバルコニー", general(S, S, S, 4 * 3.64, 4 * 3.64, floor2=S * 0.61 + S * 0.60 + 0.91 * 3.64 * 1.10 + 0.91 * 3.64 * 2.10))
