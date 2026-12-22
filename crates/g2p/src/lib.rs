//! GF(2^p) 有限域运算（p ≤ 8），替换 crates.io 上的同名 crate。
//!
//! 上游为每个域生成一张 256×256 的乘法表，rqrr 用到的 GF16、GF256 合计 128 KB，全部进入
//! `din.exe`。二维码纠错的运算量很小，这里改为逐位计算，只实现 rqrr 需要的接口。

use std::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Sub, SubAssign};

pub trait GaloisField:
    Copy
    + Eq
    + Add<Output = Self>
    + AddAssign
    + Sub<Output = Self>
    + SubAssign
    + Mul<Output = Self>
    + MulAssign
    + Div<Output = Self>
    + DivAssign
{
    const SIZE: usize;
    const ZERO: Self;
    const ONE: Self;
    /// 乘法群的生成元。
    const GENERATOR: Self;

    fn pow(self, mut p: usize) -> Self {
        let mut out = Self::ONE;
        let mut base = self;
        while p > 0 {
            if p & 1 == 1 {
                out *= base;
            }
            base *= base;
            p >>= 1;
        }
        out
    }
}

/// 多项式乘法，每步按 `modulus`（含最高次项）约简。
#[doc(hidden)]
pub fn mul(a: u8, b: u8, p: u32, modulus: u32) -> u8 {
    let (mut a, mut b, mut out) = (u32::from(a), b, 0u32);
    while b != 0 {
        if b & 1 == 1 {
            out ^= a;
        }
        a <<= 1;
        if a >> p != 0 {
            a ^= modulus;
        }
        b >>= 1;
    }
    out as u8
}

/// 定义域类型。约定元素 2（即多项式 x）是生成元，`modulus` 必须是本原多项式。
#[macro_export]
macro_rules! g2p {
    ($name:ident, $p:literal, modulus: $modulus:literal) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct $name(pub u8);

        impl $crate::GaloisField for $name {
            const SIZE: usize = 1 << $p;
            const ZERO: Self = Self(0);
            const ONE: Self = Self(1);
            const GENERATOR: Self = Self(2);
        }

        impl ::core::convert::From<u8> for $name {
            fn from(v: u8) -> Self {
                Self(v & ((1u32 << $p) - 1) as u8)
            }
        }

        impl ::core::convert::From<$name> for u8 {
            fn from(v: $name) -> u8 {
                v.0
            }
        }

        impl ::core::ops::Add for $name {
            type Output = Self;
            #[allow(clippy::suspicious_arithmetic_impl)]
            fn add(self, rhs: Self) -> Self {
                Self(self.0 ^ rhs.0)
            }
        }

        impl ::core::ops::Sub for $name {
            type Output = Self;
            #[allow(clippy::suspicious_arithmetic_impl)]
            fn sub(self, rhs: Self) -> Self {
                Self(self.0 ^ rhs.0)
            }
        }

        impl ::core::ops::Mul for $name {
            type Output = Self;
            fn mul(self, rhs: Self) -> Self {
                Self($crate::mul(self.0, rhs.0, $p, $modulus))
            }
        }

        impl ::core::ops::Div for $name {
            type Output = Self;
            #[allow(clippy::suspicious_arithmetic_impl)]
            fn div(self, rhs: Self) -> Self {
                assert!(rhs.0 != 0, "有限域除以 0");
                // a^(SIZE-2) 即乘法逆元。
                self * $crate::GaloisField::pow(rhs, (1 << $p) - 2)
            }
        }

        $crate::g2p!(@assign $name, AddAssign add_assign +);
        $crate::g2p!(@assign $name, SubAssign sub_assign -);
        $crate::g2p!(@assign $name, MulAssign mul_assign *);
        $crate::g2p!(@assign $name, DivAssign div_assign /);
    };
    (@assign $name:ident, $tr:ident $f:ident $op:tt) => {
        impl ::core::ops::$tr for $name {
            fn $f(&mut self, rhs: Self) {
                *self = *self $op rhs;
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::GaloisField;

    crate::g2p!(GF16, 4, modulus: 0b1_0011);
    crate::g2p!(GF256, 8, modulus: 0b1_0001_1101);

    /// 独立的参照算法：先求完整乘积，再从高位长除约简。
    fn reference(a: u8, b: u8, p: u32, modulus: u32) -> u8 {
        let mut v = (0..8)
            .filter(|i| b >> i & 1 == 1)
            .fold(0u32, |acc, i| acc ^ (u32::from(a) << i));
        for bit in (p..16).rev() {
            if v >> bit & 1 == 1 {
                v ^= modulus << (bit - p);
            }
        }
        v as u8
    }

    #[test]
    fn every_product_and_quotient_is_correct() {
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                let prod = GF256(a) * GF256(b);
                assert_eq!(prod.0, reference(a, b, 8, 0b1_0001_1101));
                if b != 0 {
                    assert_eq!(prod / GF256(b), GF256(a));
                }
                if a < 16 && b < 16 {
                    let prod = GF16(a) * GF16(b);
                    assert_eq!(prod.0, reference(a, b, 4, 0b1_0011));
                    if b != 0 {
                        assert_eq!(prod / GF16(b), GF16(a));
                    }
                }
            }
        }
    }

    #[test]
    fn generator_visits_every_nonzero_element() {
        fn check<F: GaloisField>() {
            let mut seen = Vec::new();
            for i in 0..F::SIZE - 1 {
                let v = F::GENERATOR.pow(i);
                assert!(v != F::ZERO && !seen.contains(&v));
                seen.push(v);
            }
            assert!(F::GENERATOR.pow(F::SIZE - 1) == F::ONE);
        }
        check::<GF16>();
        check::<GF256>();
    }
}
