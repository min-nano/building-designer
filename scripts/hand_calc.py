"""Rust とは別に書いた、地震力に対する必要壁量の検算(重さを建物の外形から集計する場合)。

Rust の出力は読まない。式は docs/sources.md の資料から直接書き起こした。
重さは床面積あたりに直さず、部位ごとの面積に掛けて合計する。
"""

from math import sqrt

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


print("見本 3.64×3.64", required((3.64, 3.64), (3.64, 3.64)))
print("1階 10×8、2階 6×8", required((10, 8), (6, 8)))
print("半分を 1400 mm 上げるスキップフロア", required((3.64, 3.64), (3.64, 3.64), 2.8, 4.078, 8.6))
print("見本の2階の半分を 300 mm 下げ、平均を代表の高さとする", required((3.64, 3.64), (3.64, 3.64), 2.65, 2.85))
