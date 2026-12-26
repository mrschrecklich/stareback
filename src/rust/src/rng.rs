//! Random numbers with the names of Python's `random.Random`. Not the same sequence.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        let mut r = Rng(seed ^ 0x9e37_79b9_7f4a_7c15);
        r.next();
        r
    }

    /// Seeded from the clock and the process id.
    pub fn fresh() -> Rng {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        Rng::new(t.map_or(1, |d| d.as_nanos() as u64) ^ (std::process::id() as u64) << 32)
    }

    fn next(&mut self) -> u64 {
        // splitmix64: small, and good enough for jokes
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ z >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ z >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ z >> 31
    }

    /// 0 up to but not 1.
    pub fn random(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.random()
    }

    /// 0 up to but not `n`.
    pub fn randrange(&mut self, n: i32) -> i32 {
        (self.random() * n.max(1) as f64) as i32
    }

    /// `a` to `b`, both included.
    pub fn randint(&mut self, a: i32, b: i32) -> i32 {
        a + self.randrange(b - a + 1)
    }

    /// One of them; panics on none, as Python does.
    pub fn choice<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.randrange(from.len() as i32) as usize]
    }

    /// An index, each as likely as its weight.
    pub fn weighted(&mut self, weights: &[f64]) -> usize {
        let mut left = self.random() * weights.iter().sum::<f64>();
        for (i, w) in weights.iter().enumerate() {
            left -= w;
            if left < 0.0 {
                return i;
            }
        }
        weights.len().saturating_sub(1)
    }

    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.randrange(i as i32 + 1) as usize);
        }
    }

    /// `n` different ones.
    pub fn sample<T: Clone>(&mut self, from: &[T], n: usize) -> Vec<T> {
        let mut v = from.to_vec();
        self.shuffle(&mut v);
        v.truncate(n);
        v
    }

    pub fn expovariate(&mut self, rate: f64) -> f64 {
        -(1.0 - self.random()).ln() / rate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_stay_in_range_and_reach_both_ends() {
        let mut r = Rng::new(4);
        let v: Vec<i32> = (0..500).map(|_| r.randint(2, 5)).collect();
        assert_eq!((v.iter().min(), v.iter().max()), (Some(&2), Some(&5)));
        let mean = (0..4000).map(|_| r.expovariate(1.0)).sum::<f64>() / 4000.0;
        assert!((0.9..1.1).contains(&mean), "{mean}");
        let hits = (0..1000).filter(|_| r.weighted(&[1.0, 3.0]) == 1).count();
        assert!((680..820).contains(&hits), "{hits}");
        let mut s = r.sample(&[1, 2, 3, 4, 5], 3);
        s.sort();
        s.dedup();
        assert_eq!(s.len(), 3);
    }
}
