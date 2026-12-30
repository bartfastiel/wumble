//! Small numeric helpers shared by both instruments.

pub const TAU: f32 = std::f32::consts::TAU;
/// log2(10) / 20: decibels to the exponent of a power of two
pub const DB: f32 = 0.166_096_4;

/// 2^x by a polynomial – accurate to about 1e-6, and far cheaper than the library call in the partial loop
#[inline(always)]
pub fn exp2(x: f32) -> f32 {
    let x = x.clamp(-120.0, 120.0);
    let whole = x.floor();
    let f = x - whole;
    let p = 1.0
        + f * (0.693_147_04
            + f * (0.240_229_33 + f * (0.055_485_22 + f * (0.009_675_53 + f * (0.001_246_74 + f * 0.000_216_14)))));
    p * f32::from_bits(((whole as i32 + 127) << 23) as u32)
}

/// Cosine and sine of a small angle by polynomials, accurate to about 1e-4: good enough for the phase of a partial
#[inline(always)]
pub fn turn_of(angle: f32) -> (f32, f32) {
    let half_turns = (angle * std::f32::consts::FRAC_1_PI).round();
    let x = angle - half_turns * std::f32::consts::PI;
    let sign = 1.0 - 2.0 * (half_turns as i32 & 1) as f32;
    let y = x * x;
    let sine = x * (1.0 - y * (1.0 / 6.0 - y * (1.0 / 120.0 - y * (1.0 / 5040.0 - y / 362_880.0))));
    let cosine = 1.0 - y * (0.5 - y * (1.0 / 24.0 - y * (1.0 / 720.0 - y * (1.0 / 40_320.0 - y / 3_628_800.0))));
    (cosine * sign, sine * sign)
}

pub fn midi_of(hz: f32) -> f32 {
    69.0 + 12.0 * (hz / 440.0).log2()
}

pub fn hz_of(midi: f32) -> f32 {
    440.0 * ((midi - 69.0) / 12.0).exp2()
}

/// Smooth step from 0 to 1
pub fn ramp(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Share of the way a one-pole follower covers in `dt` seconds
pub fn follow(dt: f32, seconds: f32) -> f32 {
    1.0 - (-dt / seconds).exp()
}

/// xorshift32: cheap noise in -1..1, never seeded with 0
#[derive(Clone, Copy)]
pub struct Noise(pub u32);

impl Noise {
    #[inline(always)]
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as i32 as f32 * (1.0 / 2_147_483_648.0)
    }

    /// Sum of two draws scaled to variance 1
    #[inline(always)]
    pub fn bell(&mut self) -> f32 {
        (self.next() + self.next()) * 1.224_745
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exp2_matches_the_library() {
        for i in -4000..4000 {
            let x = i as f32 * 0.01;
            assert!((exp2(x) / x.exp2() - 1.0).abs() < 3e-6, "{x}");
        }
    }

    #[test]
    fn turns_match_the_library() {
        for i in -2000..2000 {
            let angle = i as f32 * 0.01;
            let (c, s) = turn_of(angle);
            assert!((c - angle.cos()).abs() < 1e-4 && (s - angle.sin()).abs() < 1e-4, "{angle}");
        }
    }

    #[test]
    fn midi_and_hertz_are_inverse() {
        assert!((midi_of(440.0) - 69.0).abs() < 1e-5);
        assert!((hz_of(midi_of(123.4)) - 123.4).abs() < 1e-3);
    }
}
