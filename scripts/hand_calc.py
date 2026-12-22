"""Rust とは別に書いた、地震力に対する必要壁量の検算。

Rust の出力は読まない。式は docs/sources.md の資料から直接書き起こした。
"""

from math import sqrt

G1, G2, G3, G4, P1 = 0.95, 1.20, 0.20, 0.60, 0.60
D1, D2, D3, D4 = 0.05, 0.0, 0.07, 0.05
CO, H = 0.2, 7.2


def required(af1: float, af2: float) -> dict[str, float]:
    roof, wall, floor = G1 + D1 + D2, G2 + G3 + D3 + D4, G4 + P1
    w2 = roof * af2 + 0.5 * wall * af2
    w1 = (af1 - af2) * roof + 0.5 * wall * af2 + 0.5 * wall * af1 + floor * af2 + w2
    t, alpha = 0.03 * H, w2 / w1
    a2 = 1 + (1 / sqrt(alpha) - alpha) * 2 * t / (1 + 3 * t)
    return {
        "Σw1 kN": w1, "Σw2 kN": w2, "A2": a2,
        "1階 cm": CO * w1 / 0.0196, "2階 cm": a2 * CO * w2 / 0.0196,
    }


for name, areas in {"見本 3.64×3.64": (3.64**2, 3.64**2), "1階 10×8、2階 6×8": (80.0, 48.0)}.items():
    print(name, required(*areas))
