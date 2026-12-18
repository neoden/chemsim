//! Streams of random numbers: mulberry32, the algorithm a model names in `rng.algorithm`.
//!
//! A stream is nothing but its state, one 32-bit number, so it can be saved with the world and
//! go on exactly where it stopped. Every action that takes a seed starts a stream of its own
//! from that seed; the thermostat's stream runs from step to step and its state is part of the
//! model.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RandomStream {
    pub state: u32,
}

impl RandomStream {
    pub fn from_seed(seed: u32) -> RandomStream {
        RandomStream { state: seed }
    }

    /// The next number, uniform in [0, 1).
    pub fn uniform(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut mixed = self.state;
        mixed = (mixed ^ (mixed >> 15)).wrapping_mul(mixed | 1);
        mixed ^= mixed.wrapping_add((mixed ^ (mixed >> 7)).wrapping_mul(mixed | 61));
        let bits = mixed ^ (mixed >> 14);
        f64::from(bits) / 4_294_967_296.0
    }

    /// The next number from the normal distribution with mean 0 and variance 1 (Box–Muller).
    pub fn gaussian(&mut self) -> f64 {
        let mut first = 0.0;
        while first == 0.0 {
            first = self.uniform();
        }
        let second = self.uniform();
        (-2.0 * first.ln()).sqrt() * (2.0 * std::f64::consts::PI * second).cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first numbers of mulberry32 from seed 1, as the JavaScript engine gives them.
    #[test]
    fn the_stream_is_the_javascript_one() {
        let mut stream = RandomStream::from_seed(1);
        let expected = [0.6270739405881613, 0.002735721180215478, 0.5274470399599522];
        for value in expected {
            assert_eq!(stream.uniform(), value);
        }
    }

    #[test]
    fn the_same_seed_gives_the_same_numbers() {
        let mut first = RandomStream::from_seed(7);
        let mut second = RandomStream::from_seed(7);
        for _ in 0..100 {
            assert_eq!(first.gaussian(), second.gaussian());
        }
    }

    #[test]
    fn gaussian_numbers_have_mean_zero_and_variance_one() {
        let mut stream = RandomStream::from_seed(3);
        let count = 200_000;
        let samples: Vec<f64> = (0..count).map(|_| stream.gaussian()).collect();
        let mean = samples.iter().sum::<f64>() / count as f64;
        let variance = samples.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / count as f64;
        assert!(mean.abs() < 0.01, "mean {mean}");
        assert!((variance - 1.0).abs() < 0.01, "variance {variance}");
    }
}
