//! Tables of public constants for raising a fixed base to a secret scalar.
//!
//! The scalar's 255 bits are cut into windows. For each window the table holds
//! one constant per value of the window, so the power is a product of one
//! table entry per window, with no squarings.

use ff::Field;
use group::{Curve, Group};
use midnight_curves::{Fp, Fq, G2Affine, G2Projective, Gt};

use crate::tower::{compress, compressed_product, sextic_from_library, sextic_to_library, Sextic};

/// The number of bits of a scalar accepted by drand's rejection sampling.
pub const SCALAR_BITS: usize = 255;

/// The affine coordinates of a point of G2: real and imaginary part of `x`,
/// then of `y`.
pub type PointCoordinates = [Fp; 4];

/// The number of bits in each window, lowest window first.
pub fn window_sizes(width: usize) -> Vec<usize> {
    assert!((1..=8).contains(&width));
    (0..SCALAR_BITS)
        .step_by(width)
        .map(|start| width.min(SCALAR_BITS - start))
        .collect()
}

fn two_to_the(exponent: usize) -> Fq {
    Fq::from(2).pow([exponent as u64])
}

/// Compressed target-group constants.
///
/// The entry for value `d` of window `i` is the base raised to
/// `(d + 1)·2^(width·i)`. The `+ 1` keeps every entry different from the
/// group's identity, which has no compressed form. The last window subtracts
/// the sum of all the `2^(width·i)` again, so the product of one entry per
/// window is the base raised to the scalar.
pub fn target_group_tables(base: &Gt, width: usize) -> Vec<Vec<Sextic>> {
    let sizes = window_sizes(width);
    let correction: Fq = (0..sizes.len()).map(|i| two_to_the(width * i)).sum();
    sizes
        .iter()
        .enumerate()
        .map(|(window, bits)| {
            (0..1u64 << bits)
                .map(|digit| {
                    let mut exponent = Fq::from(digit + 1) * two_to_the(width * window);
                    if window == sizes.len() - 1 {
                        exponent -= correction;
                    }
                    assert!(!bool::from(exponent.is_zero()));
                    sextic_from_library(&compress(&(*base * exponent)).unwrap())
                })
                .collect()
        })
        .collect()
}

/// A point of G2 nobody knows the discrete logarithm of, one per window.
fn offset(window: usize) -> G2Projective {
    G2Projective::hash_to_curve(
        format!("window {window}").as_bytes(),
        b"cardano-timelock-research fixed-base offset",
        &[],
    )
}

/// Constants for multiplying the generator of G2 by the scalar.
///
/// The entry for value `d` of window `i` is `d·2^(width·i)·P + O_i`, where the
/// offsets `O_i` have unknown discrete logarithms. The offsets keep the
/// additions away from the cases the addition formula does not cover: reaching
/// one would reveal a relation between the offsets and the generator. The last
/// window subtracts the sum of all offsets, so the sum of one entry per window
/// is the scalar times the generator.
pub fn generator_tables(width: usize) -> Vec<Vec<PointCoordinates>> {
    let sizes = window_sizes(width);
    let offsets: Vec<G2Projective> = (0..sizes.len()).map(offset).collect();
    let all_offsets: G2Projective = offsets.iter().sum();
    sizes
        .iter()
        .enumerate()
        .map(|(window, bits)| {
            (0..1u64 << bits)
                .map(|digit| {
                    let scalar = Fq::from(digit) * two_to_the(width * window);
                    let mut point = G2Projective::generator() * scalar + offsets[window];
                    if window == sizes.len() - 1 {
                        point -= all_offsets;
                    }
                    assert!(!bool::from(point.is_identity()));
                    point_coordinates(&point.to_affine())
                })
                .collect()
        })
        .collect()
}

/// The coordinates of an affine point of G2.
pub fn point_coordinates(point: &G2Affine) -> PointCoordinates {
    [point.x().c0(), point.x().c1(), point.y().c0(), point.y().c1()]
}

/// The value of each window of a scalar, lowest window first.
pub fn window_values(scalar: &Fq, width: usize) -> Vec<usize> {
    let bytes = scalar.to_bytes_le();
    let bit = |index: usize| ((bytes[index / 8] >> (index % 8)) & 1) as usize;
    let mut start = 0;
    window_sizes(width)
        .iter()
        .map(|size| {
            let value = (0..*size).map(|offset| bit(start + offset) << offset).sum();
            start += size;
            value
        })
        .collect()
}

/// The compressed power the target-group tables give for a scalar, computed
/// outside the circuit the way the circuit computes it.
pub fn compressed_power(tables: &[Vec<Sextic>], scalar: &Fq, width: usize) -> Option<Sextic> {
    let mut entries = tables
        .iter()
        .zip(window_values(scalar, width))
        .map(|(table, value)| sextic_to_library(&table[value]));
    let first = entries.next()?;
    entries
        .try_fold(first, |product, entry| compressed_product(&product, &entry))
        .map(|product| sextic_from_library(&product))
}

#[cfg(test)]
mod tests {
    use midnight_curves::{bls12_381::Fp12, CurveAffine};
    use rand::SeedableRng;
    use rand_chacha::ChaCha20Rng;

    use super::*;
    use crate::tower::decompress;

    #[test]
    fn the_windows_cover_the_scalar() {
        for width in 1..=8 {
            assert_eq!(window_sizes(width).iter().sum::<usize>(), SCALAR_BITS);
        }
    }

    #[test]
    fn the_target_group_tables_give_the_power() {
        let mut rng = ChaCha20Rng::seed_from_u64(5);
        let base = Gt::random(&mut rng);
        for width in [3, 4, 5] {
            let tables = target_group_tables(&base, width);
            for _ in 0..5 {
                let scalar = Fq::random(&mut rng);
                let compressed = compressed_power(&tables, &scalar, width).unwrap();
                let expected: Fp12 = (base * scalar).into();
                assert_eq!(
                    decompress(&sextic_to_library(&compressed)),
                    (expected.c0(), expected.c1())
                );
            }
        }
    }

    #[test]
    fn the_generator_tables_give_the_multiple() {
        let mut rng = ChaCha20Rng::seed_from_u64(6);
        for width in [3, 4, 5] {
            let tables = generator_tables(width);
            for _ in 0..5 {
                let scalar = Fq::random(&mut rng);
                let sum: G2Projective = tables
                    .iter()
                    .zip(window_values(&scalar, width))
                    .map(|(table, value)| {
                        let [x0, x1, y0, y1] = table[value];
                        G2Projective::from(
                            G2Affine::from_xy(
                                midnight_curves::bls12_381::Fp2::new(x0, x1),
                                midnight_curves::bls12_381::Fp2::new(y0, y1),
                            )
                            .unwrap(),
                        )
                    })
                    .sum();
                assert_eq!(sum, G2Projective::generator() * scalar);
            }
        }
    }
}
