//! Arithmetic outside the circuit: the sextic extension of the BLS12-381 base
//! field as six base-field coefficients, and the compressed form of
//! target-group elements.
//!
//! The target group lives in the degree-twelve extension, built as
//! `Fp2 = Fp[u]/(u² + 1)`, `Fp6 = Fp2[v]/(v³ - (1 + u))`, `Fp12 = Fp6[w]/(w² - v)`.
//! A target-group element `a + b·w` satisfies `a² - v·b² = 1`, so the single
//! sextic element `(1 + a)/b` determines it. Multiplying two elements in that
//! compressed form costs two sextic multiplications instead of a full
//! degree-twelve one.

use ff::Field;
use midnight_curves::{
    bls12_381::{Fp12, Fp2, Fp6},
    Fp, Gt,
};

/// A sextic-extension element as coefficients of `1, u, v, u·v, v², u·v²`.
pub type Sextic = [Fp; 6];

/// Converts the library's sextic element into coefficients.
pub fn sextic_from_library(element: &Fp6) -> Sextic {
    [
        element.c0().c0(),
        element.c0().c1(),
        element.c1().c0(),
        element.c1().c1(),
        element.c2().c0(),
        element.c2().c1(),
    ]
}

/// Converts coefficients into the library's sextic element.
pub fn sextic_to_library(coefficients: &Sextic) -> Fp6 {
    Fp6::new(
        Fp2::new(coefficients[0], coefficients[1]),
        Fp2::new(coefficients[2], coefficients[3]),
        Fp2::new(coefficients[4], coefficients[5]),
    )
}

/// The element `v`, whose square root `w` generates the degree-twelve
/// extension.
pub fn sextic_v() -> Fp6 {
    Fp6::new(Fp2::ZERO, Fp2::ONE, Fp2::ZERO)
}

/// For each output coefficient, the products of input coefficients that make
/// it up: `(left index, right index, sign)` with sign `+1` or `-1`.
///
/// Derived from the library's own multiplication on the twelve basis
/// elements, so the circuit computes exactly what the library computes.
pub fn sextic_multiplication_terms() -> [Vec<(usize, usize, bool)>; 6] {
    let basis = |index: usize| {
        let mut coefficients = [Fp::ZERO; 6];
        coefficients[index] = Fp::ONE;
        sextic_to_library(&coefficients)
    };
    let mut terms: [Vec<(usize, usize, bool)>; 6] = Default::default();
    for left in 0..6 {
        for right in 0..6 {
            let product = sextic_from_library(&(basis(left) * basis(right)));
            for (output, coefficient) in product.iter().enumerate() {
                if *coefficient == Fp::ONE {
                    terms[output].push((left, right, true));
                } else if *coefficient == -Fp::ONE {
                    terms[output].push((left, right, false));
                } else {
                    assert_eq!(*coefficient, Fp::ZERO, "unexpected structure constant");
                }
            }
        }
    }
    terms
}

/// The compressed form `(1 + a)/b` of a target-group element `a + b·w`.
///
/// Returns `None` for the two elements with `b = 0`, which are `1` and `-1`.
pub fn compress(element: &Gt) -> Option<Fp6> {
    let element: Fp12 = (*element).into();
    let denominator: Option<Fp6> = element.c1().invert().into();
    denominator.map(|inverse| (Fp6::ONE + element.c0()) * inverse)
}

/// The target-group element `(gamma + w)/(gamma - w)` as its two sextic halves
/// `(a, b)`, with `b = 2·gamma/(gamma² - v)` and `a = b·gamma - 1`.
pub fn decompress(gamma: &Fp6) -> (Fp6, Fp6) {
    let denominator = (gamma.square() - sextic_v()).invert().unwrap();
    let b = gamma.double() * denominator;
    let a = b * gamma - Fp6::ONE;
    (a, b)
}

/// The product of two compressed elements, `(g1·g2 + v)/(g1 + g2)`.
///
/// Returns `None` when the two elements are inverse to each other, because
/// their product, `1`, has no compressed form.
pub fn compressed_product(left: &Fp6, right: &Fp6) -> Option<Fp6> {
    let denominator: Option<Fp6> = (*left + *right).invert().into();
    denominator.map(|inverse| (*left * *right + sextic_v()) * inverse)
}

/// The bytes drand hashes for a target-group element: the twelve base-field
/// coefficients, highest first, each as 48 big-endian bytes
/// (kilic/bls12-381 v0.1.0, `fp12.toBytes`, `fp6.toBytes`, `fp2.toBytes`).
pub fn target_group_bytes(a: &Fp6, b: &Fp6) -> Vec<u8> {
    serialisation_order(&sextic_from_library(a), &sextic_from_library(b))
        .iter()
        .flat_map(|coefficient| coefficient.to_bytes_be())
        .collect()
}

/// The twelve coefficients of `a + b·w` in the order drand serialises them.
pub fn serialisation_order<T: Clone>(a: &[T; 6], b: &[T; 6]) -> Vec<T> {
    let highest_first = |half: &[T; 6]| {
        vec![
            half[5].clone(),
            half[4].clone(),
            half[3].clone(),
            half[2].clone(),
            half[1].clone(),
            half[0].clone(),
        ]
    };
    let mut ordered = highest_first(b);
    ordered.extend(highest_first(a));
    ordered
}

#[cfg(test)]
mod tests {
    use group::Group;
    use rand::SeedableRng;
    use rand_chacha::ChaCha20Rng;

    use super::*;

    fn halves(element: &Gt) -> (Fp6, Fp6) {
        let element: Fp12 = (*element).into();
        (element.c0(), element.c1())
    }

    #[test]
    fn every_structure_constant_is_a_sign() {
        let terms = sextic_multiplication_terms();
        let counts: Vec<usize> = terms.iter().map(Vec::len).collect();
        assert_eq!(counts, vec![10, 10, 8, 8, 6, 6]);
    }

    #[test]
    fn the_terms_reproduce_the_library_multiplication() {
        let mut rng = ChaCha20Rng::seed_from_u64(1);
        let terms = sextic_multiplication_terms();
        for _ in 0..20 {
            let left = Fp6::random(&mut rng);
            let right = Fp6::random(&mut rng);
            let (l, r) = (sextic_from_library(&left), sextic_from_library(&right));
            let mut product = [Fp::ZERO; 6];
            for (output, output_terms) in terms.iter().enumerate() {
                for (i, j, positive) in output_terms {
                    if *positive {
                        product[output] += l[*i] * r[*j];
                    } else {
                        product[output] -= l[*i] * r[*j];
                    }
                }
            }
            assert_eq!(sextic_to_library(&product), left * right);
        }
    }

    #[test]
    fn decompressing_undoes_compressing() {
        let mut rng = ChaCha20Rng::seed_from_u64(2);
        for _ in 0..20 {
            let element = Gt::random(&mut rng);
            let gamma = compress(&element).unwrap();
            assert_eq!(decompress(&gamma), halves(&element));
        }
    }

    #[test]
    fn the_compressed_product_is_the_group_operation() {
        let mut rng = ChaCha20Rng::seed_from_u64(3);
        for _ in 0..20 {
            let left = Gt::random(&mut rng);
            let right = Gt::random(&mut rng);
            let product =
                compressed_product(&compress(&left).unwrap(), &compress(&right).unwrap()).unwrap();
            // The library writes the target group additively.
            assert_eq!(decompress(&product), halves(&(left + right)));
        }
    }

    #[test]
    fn inverse_elements_have_no_compressed_product() {
        let mut rng = ChaCha20Rng::seed_from_u64(4);
        let element = Gt::random(&mut rng);
        let inverse = -element;
        assert!(
            compressed_product(&compress(&element).unwrap(), &compress(&inverse).unwrap())
                .is_none()
        );
    }
}
