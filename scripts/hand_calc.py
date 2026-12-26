"""Rust とは別に書いた、地震力に対する必要壁量の検算(重さを建物の外形から集計する場合)。

Rust の出力は読まない。式は docs/sources.md の資料から直接書き起こした。
重さは床面積あたりに直さず、部位ごとの面積に掛けて合計する。
"""

from math import sqrt

ROOF, SOLAR, CEILING = 0.74, 0.0, 0.10
OUTER, INSULATION, WINDOW, INNER = 0.60, 0.07, 0.40, 0.20
FLOOR, LIVE = 0.61, 0.60
SLOPE, OPENING = 1.3, 0.09
CO, H = 0.2, 7.2
H1, H2 = 2.8, 2.7


def wall(x: float, y: float, h: float) -> float:
    """1つの階の壁全体の重さ kN"""
    face = 2 * (x + y) * h
    return face * (1 - OPENING) * (OUTER + INSULATION) + face * OPENING * WINDOW + INNER * x * y * h / 2.8


def roof(a: float) -> float:
    return a * SLOPE * (ROOF + SOLAR) + a * CEILING


def required(first: tuple[float, float], second: tuple[float, float]) -> dict[str, float]:
    a1, a2 = first[0] * first[1], second[0] * second[1]
    wall1, wall2 = wall(*first, H1), wall(*second, H2)
    w2 = roof(a2) + wall2 / 2
    w1 = w2 + wall2 / 2 + a2 * (FLOOR + LIVE) + roof(a1 - a2) + wall1 / 2
    t, alpha = 0.03 * H, w2 / w1
    ai2 = 1 + (1 / sqrt(alpha) - alpha) * 2 * t / (1 + 3 * t)
    return {
        "Σw1 kN": w1, "Σw2 kN": w2, "A2": ai2,
        "1階 cm": CO * w1 / 0.0196, "2階 cm": ai2 * CO * w2 / 0.0196,
    }


print("見本 3.64×3.64", required((3.64, 3.64), (3.64, 3.64)))
print("1階 10×8、2階 6×8", required((10, 8), (6, 8)))


def stepped(first: list[float], second: list[float], h: float) -> dict[str, float]:
    """床を 1.82 m × 3.64 m の2つに分け、階高がそれぞれ違う総2階。値は2つの部分の階高"""
    x, y = 1.82, 3.64
    face = 2 * x + y  # 建物の外に面する長さ
    a = 2 * x * y

    def walls(heights: list[float]) -> float:
        outer = sum(face * v for v in heights)
        inner = sum(INNER * x * y * v / 2.8 for v in heights)
        return outer * (1 - OPENING) * (OUTER + INSULATION) + outer * OPENING * WINDOW + inner

    w2 = roof(a) + walls(second) / 2
    w1 = w2 + walls(second) / 2 + a * (FLOOR + LIVE) + walls(first) / 2
    t, alpha = 0.03 * h, w2 / w1
    ai2 = 1 + (1 / sqrt(alpha) - alpha) * 2 * t / (1 + 3 * t)
    return {
        "Σw1 kN": w1, "Σw2 kN": w2,
        "1階 cm": CO * w1 / 0.0196, "2階 cm": ai2 * CO * w2 / 0.0196,
    }


print("見本の2階の半分を 300 mm 下げる", stepped([2.8, 2.5], [2.7, 3.0], 7.2))
print("半分を 1400 mm 上げるスキップフロア", stepped([2.8, 2.8], [4.078, 2.678], 8.6))
