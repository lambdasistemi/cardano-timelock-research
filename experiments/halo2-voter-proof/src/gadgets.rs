//! Circuit pieces built on the emulated BLS12-381 base field of the Midnight
//! standard library: selection of public constants by a secret window value,
//! multiplication of compressed target-group elements, and addition of points
//! of G2.
//!
//! The field chip multiplies only elements whose limbs are range-checked, and
//! it re-checks any other operand at every use. So a value used as an operand
//! is always a fresh witness, tied to what it must equal by one assertion,
//! and everything else stays an unreduced sum of products.

use ff::Field;
use midnight_circuits::{
    instructions::{
        ArithInstructions, AssertionInstructions, AssignmentInstructions,
        DecompositionInstructions, ZeroInstructions,
    },
    types::{AssignedBit, AssignedByte, AssignedField, AssignedNative, InnerValue},
};
use midnight_curves::{
    bls12_381::{Fp2, Fp6},
    Fp, Fq, G1Projective,
};
use midnight_proofs::{
    circuit::{Layouter, Value},
    plonk::Error,
};
use midnight_zk_stdlib::ZkStdLib;

use crate::{
    tables::PointCoordinates,
    tower::{
        compressed_product, decompress, serialisation_order, sextic_from_library,
        sextic_multiplication_terms, sextic_to_library, sextic_v, Sextic,
    },
};

/// An element of the BLS12-381 base field inside the circuit.
pub type Base = AssignedField<Fq, Fp, G1Projective>;

/// A sextic-extension element inside the circuit.
pub type AssignedSextic = [Base; 6];

/// A point of G2 inside the circuit: real and imaginary part of `x`, then of
/// `y`.
pub type AssignedPoint = [Base; 4];

/// Terms of a sum that must vanish in the base field.
#[derive(Default)]
struct SignedSum {
    positive: Vec<Base>,
    negative: Vec<Base>,
}

impl SignedSum {
    fn add(&mut self, term: &Base, positive: bool) {
        if positive {
            self.positive.push(term.clone());
        } else {
            self.negative.push(term.clone());
        }
    }

    /// Asserts `sum(positive) - sum(negative) + constant = 0`.
    fn assert_zero(
        &self,
        std: &ZkStdLib,
        layouter: &mut impl Layouter<Fq>,
        constant: Fp,
    ) -> Result<(), Error> {
        let field = std.bls12_381().base_field_chip();
        let total = field.sum(layouter, &self.positive, &self.negative, constant)?;
        field.assert_zero(layouter, &total)
    }
}

/// The limbs the field chip stores for a constant: `constant - 1` in base
/// `2^56`, seven limbs, lowest first.
fn chip_limbs(constant: &Fp) -> Vec<Fq> {
    let bytes = (*constant - Fp::ONE).to_bytes_le();
    bytes
        .chunks(7)
        .map(|chunk| {
            let mut limb = [0u8; 8];
            limb[..chunk.len()].copy_from_slice(chunk);
            Fq::from(u64::from_le_bytes(limb))
        })
        .collect()
}

/// One indicator per value of a window: the indicator of the window's value
/// is one, the others are zero. Bits are given lowest first.
pub fn one_hot(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    bits: &[AssignedBit<Fq>],
) -> Result<Vec<AssignedNative<Fq>>, Error> {
    let one: AssignedNative<Fq> = std.assign_fixed(layouter, Fq::ONE)?;
    let mut indicators = vec![one];
    for bit in bits {
        let bit: AssignedNative<Fq> = bit.clone().into();
        let mut clear = Vec::with_capacity(indicators.len());
        let mut set = Vec::with_capacity(indicators.len());
        for indicator in &indicators {
            let with_bit = std.mul(layouter, indicator, &bit, None)?;
            clear.push(std.sub(layouter, indicator, &with_bit)?);
            set.push(with_bit);
        }
        indicators = clear;
        indicators.extend(set);
    }
    Ok(indicators)
}

/// The public constant the indicators point at, as a base-field element.
///
/// The element is a witness whose every limb is pinned to the indicator-weighted
/// sum of the constants' limbs.
pub fn select_constant(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    indicators: &[AssignedNative<Fq>],
    constants: &[Fp],
) -> Result<Base, Error> {
    assert_eq!(indicators.len(), constants.len());
    let field = std.bls12_381().base_field_chip();
    let value = indicators.iter().zip(constants).fold(
        Value::known(Fp::ZERO),
        |selected, (indicator, constant)| {
            selected.zip(indicator.value()).map(|(selected, indicator)| {
                if *indicator == Fq::ONE {
                    *constant
                } else {
                    selected
                }
            })
        },
    );
    let selected: Base = field.assign(layouter, value)?;
    let limbs: Vec<Vec<Fq>> = constants.iter().map(chip_limbs).collect();
    for (position, cell) in selected.limb_values().iter().enumerate() {
        let terms: Vec<(Fq, AssignedNative<Fq>)> = indicators
            .iter()
            .zip(&limbs)
            .map(|(indicator, limbs)| (limbs[position], indicator.clone()))
            .filter(|(coefficient, _)| !bool::from(coefficient.is_zero()))
            .collect();
        let expected = std.linear_combination(layouter, &terms, Fq::ZERO)?;
        std.assert_equal(layouter, &expected, cell)?;
    }
    Ok(selected)
}

fn select_sextic(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    indicators: &[AssignedNative<Fq>],
    table: &[Sextic],
) -> Result<AssignedSextic, Error> {
    let coefficients = (0..6)
        .map(|k| {
            let constants: Vec<Fp> = table.iter().map(|entry| entry[k]).collect();
            select_constant(std, layouter, indicators, &constants)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(coefficients.try_into().unwrap())
}

fn select_point(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    indicators: &[AssignedNative<Fq>],
    table: &[PointCoordinates],
) -> Result<AssignedPoint, Error> {
    let coordinates = (0..4)
        .map(|k| {
            let constants: Vec<Fp> = table.iter().map(|entry| entry[k]).collect();
            select_constant(std, layouter, indicators, &constants)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(coordinates.try_into().unwrap())
}

fn sextic_value(element: &AssignedSextic) -> Value<Fp6> {
    let coefficients: Value<Vec<Fp>> = element.iter().map(|coefficient| coefficient.value()).collect();
    coefficients.map(|c| sextic_to_library(&[c[0], c[1], c[2], c[3], c[4], c[5]]))
}

fn assign_sextic(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    value: Value<Fp6>,
) -> Result<AssignedSextic, Error> {
    let field = std.bls12_381().base_field_chip();
    let coefficients = (0..6)
        .map(|k| field.assign(layouter, value.map(|v| sextic_from_library(&v)[k])))
        .collect::<Result<Vec<Base>, _>>()?;
    Ok(coefficients.try_into().unwrap())
}

/// All thirty-six products of one coefficient of each operand.
fn coefficient_products(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    left: &AssignedSextic,
    right: &AssignedSextic,
) -> Result<Vec<Vec<Base>>, Error> {
    let field = std.bls12_381().base_field_chip();
    left.iter()
        .map(|l| {
            right
                .iter()
                .map(|r| field.mul(layouter, l, r, None))
                .collect::<Result<Vec<_>, _>>()
        })
        .collect()
}

/// Adds to each of the six sums the products making up that coefficient of a
/// sextic product, with the given overall sign.
fn add_sextic_product(sums: &mut [SignedSum; 6], products: &[Vec<Base>], positive: bool) {
    for (output, terms) in sextic_multiplication_terms().iter().enumerate() {
        for (left, right, term_positive) in terms {
            sums[output].add(&products[*left][*right], *term_positive == positive);
        }
    }
}

fn assert_sextic_zero(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    sums: &[SignedSum; 6],
    constant: &Fp6,
) -> Result<(), Error> {
    let constants = sextic_from_library(constant);
    for (sum, constant) in sums.iter().zip(constants) {
        sum.assert_zero(std, layouter, constant)?;
    }
    Ok(())
}

/// The product of two compressed target-group elements: the witness `g3`
/// with `g3·(g1 + g2) = g1·g2 + v`.
///
/// When `g1 + g2 = 0` the constraint has no solution, because `v` is not a
/// square in the sextic extension. That leaves no freedom to a prover; it only
/// means the power `1` cannot be proven, which needs the scalar zero.
pub fn compressed_multiply(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    left: &AssignedSextic,
    right: &AssignedSextic,
) -> Result<AssignedSextic, Error> {
    let (left_value, right_value) = (sextic_value(left), sextic_value(right));

    // The sum of the operands, as a witness the field chip can multiply.
    let sum = assign_sextic(std, layouter, left_value + right_value)?;
    for k in 0..6 {
        let mut difference = SignedSum::default();
        difference.add(&sum[k], true);
        difference.add(&left[k], false);
        difference.add(&right[k], false);
        difference.assert_zero(std, layouter, Fp::ZERO)?;
    }

    let product_value = left_value
        .zip(right_value)
        .map(|(l, r)| compressed_product(&l, &r).unwrap_or(Fp6::ZERO));
    let product = assign_sextic(std, layouter, product_value)?;

    // product·sum - left·right - v = 0
    let mut sums: [SignedSum; 6] = Default::default();
    add_sextic_product(&mut sums, &coefficient_products(std, layouter, &product, &sum)?, true);
    add_sextic_product(&mut sums, &coefficient_products(std, layouter, left, right)?, false);
    assert_sextic_zero(std, layouter, &sums, &-sextic_v())?;
    Ok(product)
}

/// The fixed base raised to the scalar whose windows the indicators encode,
/// in compressed form.
pub fn fixed_base_power(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    indicators: &[Vec<AssignedNative<Fq>>],
    tables: &[Vec<Sextic>],
) -> Result<AssignedSextic, Error> {
    let mut power = select_sextic(std, layouter, &indicators[0], &tables[0])?;
    for (indicators, table) in indicators.iter().zip(tables).skip(1) {
        let entry = select_sextic(std, layouter, indicators, table)?;
        power = compressed_multiply(std, layouter, &power, &entry)?;
    }
    Ok(power)
}

/// The two sextic halves `(a, b)` of the target-group element `a + b·w` with
/// compressed form `gamma`: `b·(gamma² - v) = 2·gamma` and `a = b·gamma - 1`.
pub fn decompress_element(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    gamma: &AssignedSextic,
) -> Result<(AssignedSextic, AssignedSextic), Error> {
    let gamma_value = sextic_value(gamma);
    let halves = gamma_value.map(|g| {
        // Only a prover without a valid witness reaches an element with no
        // inverse here; the constraints then reject whatever is assigned.
        if bool::from((g.square() - sextic_v()).is_zero()) {
            (Fp6::ZERO, Fp6::ZERO)
        } else {
            decompress(&g)
        }
    });

    // denominator = gamma² - v
    let denominator = assign_sextic(std, layouter, gamma_value.map(|g| g.square() - sextic_v()))?;
    let mut sums: [SignedSum; 6] = Default::default();
    add_sextic_product(&mut sums, &coefficient_products(std, layouter, gamma, gamma)?, true);
    for k in 0..6 {
        sums[k].add(&denominator[k], false);
    }
    assert_sextic_zero(std, layouter, &sums, &-sextic_v())?;

    // b·denominator - 2·gamma = 0
    let b = assign_sextic(std, layouter, halves.map(|(_, b)| b))?;
    let mut sums: [SignedSum; 6] = Default::default();
    add_sextic_product(&mut sums, &coefficient_products(std, layouter, &b, &denominator)?, true);
    for k in 0..6 {
        sums[k].add(&gamma[k], false);
        sums[k].add(&gamma[k], false);
    }
    assert_sextic_zero(std, layouter, &sums, &Fp6::ZERO)?;

    // b·gamma - 1 - a = 0
    let a = assign_sextic(std, layouter, halves.map(|(a, _)| a))?;
    let mut sums: [SignedSum; 6] = Default::default();
    add_sextic_product(&mut sums, &coefficient_products(std, layouter, &b, gamma)?, true);
    for k in 0..6 {
        sums[k].add(&a[k], false);
    }
    assert_sextic_zero(std, layouter, &sums, &-Fp6::ONE)?;

    Ok((a, b))
}

/// The 576 bytes drand hashes for the target-group element `a + b·w`.
pub fn target_group_bytes(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    a: &AssignedSextic,
    b: &AssignedSextic,
) -> Result<Vec<AssignedByte<Fq>>, Error> {
    let field = std.bls12_381().base_field_chip();
    let mut bytes = Vec::with_capacity(576);
    for coefficient in serialisation_order(a, b) {
        bytes.extend(field.assigned_to_be_bytes(layouter, &coefficient, None)?);
    }
    Ok(bytes)
}

fn point_value(point: &AssignedPoint) -> Value<(Fp2, Fp2)> {
    let coordinates: Value<Vec<Fp>> = point.iter().map(|coordinate| coordinate.value()).collect();
    coordinates.map(|c| (Fp2::new(c[0], c[1]), Fp2::new(c[2], c[3])))
}

/// The four products of one coefficient of each quadratic operand:
/// `[l0·r0, l1·r1, l0·r1, l1·r0]`. The product's real part is the first minus
/// the second, its imaginary part the sum of the last two.
fn quadratic_products(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    left: &[Base],
    right: &[Base],
) -> Result<[Base; 4], Error> {
    let field = std.bls12_381().base_field_chip();
    Ok([
        field.mul(layouter, &left[0], &right[0], None)?,
        field.mul(layouter, &left[1], &right[1], None)?,
        field.mul(layouter, &left[0], &right[1], None)?,
        field.mul(layouter, &left[1], &right[0], None)?,
    ])
}

fn add_quadratic_product(real: &mut SignedSum, imaginary: &mut SignedSum, products: &[Base; 4], positive: bool) {
    real.add(&products[0], positive);
    real.add(&products[1], !positive);
    imaginary.add(&products[2], positive);
    imaginary.add(&products[3], positive);
}

/// The sum of two points of G2 with different `x` coordinates.
///
/// With slope `s`: `s·(x2 - x1) = y2 - y1`, `x3 = s² - x1 - x2` and
/// `y3 = s·(x1 - x3) - y1`. Equal `x` coordinates would leave the slope free;
/// the offsets in the tables rule them out.
pub fn add_points(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    first: &AssignedPoint,
    second: &AssignedPoint,
) -> Result<AssignedPoint, Error> {
    let field = std.bls12_381().base_field_chip();
    let values = point_value(first).zip(point_value(second)).map(|((x1, y1), (x2, y2))| {
        let inverse: Option<Fp2> = (x2 - x1).invert().into();
        let slope = (y2 - y1) * inverse.unwrap_or(Fp2::ZERO);
        let x3 = slope.square() - x1 - x2;
        let y3 = slope * (x1 - x3) - y1;
        (slope, x3, y3)
    });
    let slope: Vec<Base> = vec![
        field.assign(layouter, values.map(|(s, _, _)| s.c0()))?,
        field.assign(layouter, values.map(|(s, _, _)| s.c1()))?,
    ];
    let sum: AssignedPoint = [
        field.assign(layouter, values.map(|(_, x, _)| x.c0()))?,
        field.assign(layouter, values.map(|(_, x, _)| x.c1()))?,
        field.assign(layouter, values.map(|(_, _, y)| y.c0()))?,
        field.assign(layouter, values.map(|(_, _, y)| y.c1()))?,
    ];

    let slope_x1 = quadratic_products(std, layouter, &slope, &first[..2])?;
    let slope_x2 = quadratic_products(std, layouter, &slope, &second[..2])?;
    let slope_x3 = quadratic_products(std, layouter, &slope, &sum[..2])?;
    let slope_squared = quadratic_products(std, layouter, &slope, &slope)?;

    // s·x2 - s·x1 - y2 + y1 = 0
    let (mut real, mut imaginary) = (SignedSum::default(), SignedSum::default());
    add_quadratic_product(&mut real, &mut imaginary, &slope_x2, true);
    add_quadratic_product(&mut real, &mut imaginary, &slope_x1, false);
    real.add(&second[2], false);
    real.add(&first[2], true);
    imaginary.add(&second[3], false);
    imaginary.add(&first[3], true);
    real.assert_zero(std, layouter, Fp::ZERO)?;
    imaginary.assert_zero(std, layouter, Fp::ZERO)?;

    // s² - x1 - x2 - x3 = 0
    let (mut real, mut imaginary) = (SignedSum::default(), SignedSum::default());
    add_quadratic_product(&mut real, &mut imaginary, &slope_squared, true);
    for point in [first, second, &sum] {
        real.add(&point[0], false);
        imaginary.add(&point[1], false);
    }
    real.assert_zero(std, layouter, Fp::ZERO)?;
    imaginary.assert_zero(std, layouter, Fp::ZERO)?;

    // s·x1 - s·x3 - y1 - y3 = 0
    let (mut real, mut imaginary) = (SignedSum::default(), SignedSum::default());
    add_quadratic_product(&mut real, &mut imaginary, &slope_x1, true);
    add_quadratic_product(&mut real, &mut imaginary, &slope_x3, false);
    for point in [first, &sum] {
        real.add(&point[2], false);
        imaginary.add(&point[3], false);
    }
    real.assert_zero(std, layouter, Fp::ZERO)?;
    imaginary.assert_zero(std, layouter, Fp::ZERO)?;

    Ok(sum)
}

/// The generator of G2 multiplied by the scalar whose windows the indicators
/// encode.
pub fn fixed_base_multiple(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    indicators: &[Vec<AssignedNative<Fq>>],
    tables: &[Vec<PointCoordinates>],
) -> Result<AssignedPoint, Error> {
    let mut multiple = select_point(std, layouter, &indicators[0], &tables[0])?;
    for (indicators, table) in indicators.iter().zip(tables).skip(1) {
        let entry = select_point(std, layouter, indicators, table)?;
        multiple = add_points(std, layouter, &multiple, &entry)?;
    }
    Ok(multiple)
}

/// Bytes packed, most significant first, into one native field element. At
/// most 31 bytes fit.
pub fn pack_bytes(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    bytes: &[AssignedByte<Fq>],
) -> Result<AssignedNative<Fq>, Error> {
    assert!(bytes.len() <= 31);
    let mut weight = Fq::ONE;
    let mut terms: Vec<(Fq, AssignedNative<Fq>)> = Vec::with_capacity(bytes.len());
    for byte in bytes.iter().rev() {
        terms.push((weight, byte.into()));
        weight *= Fq::from(256);
    }
    std.linear_combination(layouter, &terms, Fq::ZERO)
}

/// What [`pack_bytes`] computes, outside the circuit.
pub fn packed_bytes(bytes: &[u8]) -> Fq {
    assert!(bytes.len() <= 31);
    bytes
        .iter()
        .fold(Fq::ZERO, |packed, byte| packed * Fq::from(256) + Fq::from(*byte as u64))
}
