use std::mem;

use num_bigint::BigUint;

use crate::budget;
use crate::error::Fault;

const LEADING: u32 = 60;

struct Turns {
    count: usize,
    large: [u64; 2],
    small: [u64; 2],
}

pub(crate) fn gcd(left: &BigUint, right: &BigUint) -> Result<BigUint, Fault> {
    let [mut large, mut small] = [left.max(right), left.min(right)].map(BigUint::to_u64_digits);
    while small.len() > 1 {
        budget::spend_count(large.len())?;
        let turns = turns(&large, &small);
        if turns.count == 0 {
            let rest = integer(&large) % integer(&small);
            large = mem::replace(&mut small, rest.to_u64_digits());
        } else {
            turns.take(&mut large, &mut small);
        }
    }
    let large = integer(&large);
    let Some(&small) = small.first() else { return Ok(large) };
    let rest = large % small;
    Ok(words(small, rest.iter_u64_digits().next().unwrap_or_default()).into())
}

pub(crate) fn words(mut large: u64, mut small: u64) -> u64 {
    while small != 0 {
        (large, small) = (small, large % small);
    }
    large
}

fn integer(digits: &[u64]) -> BigUint {
    BigUint::new(digits.iter().flat_map(|&digit| [digit as u32, (digit >> 32) as u32]).collect())
}

fn turns(large: &[u64], small: &[u64]) -> Turns {
    let [.., first] = large else { unreachable!("the large integer is past one word") };
    let shift = 2 * u64::BITS - first.leading_zeros() - LEADING;
    let leading = |digits: &[u64]| {
        let [first, second] = [1, 2].map(|back| digits.get(large.len() - back).copied().unwrap_or_default());
        ((u128::from(first) << u64::BITS | u128::from(second)) >> shift) as i64
    };
    let (mut one, mut other) = (leading(large), leading(small));
    let ([mut a, mut b], [mut c, mut d]) = ([1, 0], [0, 1]);
    let mut count = 0;
    while other != c {
        let quotient = (one + a - 1) / (other - c);
        let (next, rest) = (b + quotient * d, one - quotient * other);
        if next > rest {
            break;
        }
        (one, other) = (other, rest);
        (a, b, c, d) = (d, c, next, a + quotient * c);
        count += 1;
    }
    Turns { count, large: [a, b].map(i64::cast_unsigned), small: [c, d].map(i64::cast_unsigned) }
}

impl Turns {
    fn take(&self, large: &mut Vec<u64>, small: &mut Vec<u64>) {
        small.resize(large.len(), 0);
        if self.count % 2 == 1 {
            mem::swap(large, small);
        }
        let ([a, b], [c, d]) = (self.large.map(u128::from), self.small.map(u128::from));
        let (mut first, mut second) = (0, 0);
        for (one, other) in large.iter_mut().zip(small.iter_mut()) {
            let (left, right) = (u128::from(*one), u128::from(*other));
            first += (a * left).cast_signed() - (b * right).cast_signed();
            second += (d * right).cast_signed() - (c * left).cast_signed();
            (*one, *other) = (first as u64, second as u64);
            first >>= u64::BITS;
            second >>= u64::BITS;
        }
        for digits in [large, small] {
            digits.truncate(digits.iter().rposition(|&digit| digit != 0).map_or(0, |last| last + 1));
        }
    }
}
