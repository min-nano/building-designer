//! 単位付きの値。mm と cm、kN と kN/m² の取り違えをコンパイル時に防ぐ。

use serde::Serialize;

macro_rules! unit {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize, Default)]
        #[serde(transparent)]
        pub struct $name(pub f64);
        impl std::ops::Add for $name {
            type Output = Self;
            fn add(self, o: Self) -> Self { Self(self.0 + o.0) }
        }
        impl std::ops::Sub for $name {
            type Output = Self;
            fn sub(self, o: Self) -> Self { Self(self.0 - o.0) }
        }
        impl std::ops::Mul<f64> for $name {
            type Output = Self;
            fn mul(self, k: f64) -> Self { Self(self.0 * k) }
        }
        impl std::iter::Sum for $name {
            fn sum<I: Iterator<Item = Self>>(it: I) -> Self { Self(it.map(|v| v.0).sum()) }
        }
    };
}

unit!(/// 長さ mm
    Mm);
unit!(/// 長さ m
    Meter);
unit!(/// 壁量 cm(壁の長さ cm × 倍率)
    WallCm);
unit!(/// 面積 m²
    SquareMeter);
unit!(/// 重さ kN
    KiloNewton);
unit!(/// 面積あたりの重さ kN/m²
    KnPerM2);

unit!(/// 応力度と強度 N/mm²
    NPerMm2);

impl std::ops::Mul<SquareMeter> for KnPerM2 {
    type Output = KiloNewton;
    fn mul(self, a: SquareMeter) -> KiloNewton {
        KiloNewton(self.0 * a.0)
    }
}

impl Mm {
    /// 壁の長さに倍率を掛けて壁量にする
    pub fn wall_quantity(self, multiplier: f64) -> WallCm {
        WallCm(self.0 / 10.0 * multiplier)
    }
}
