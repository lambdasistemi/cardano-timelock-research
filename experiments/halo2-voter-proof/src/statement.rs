//! The two statements that are measured.
//!
//! [`TargetGroupPower`] is the expensive step alone: the round's element raised
//! to a secret scalar, with the bytes drand would hash made public.
//!
//! [`SealedVoteOpens`] is the whole statement of
//! `docs/findings/ways-to-guarantee-a-vote-opens.md`: the public sealed vote
//! `(U, V, W)` is drand's time-lock encryption, to the ballot's round, of a
//! secret vote with a secret `sigma`.

use ff::{Field, PrimeField};
use midnight_circuits::{
    instructions::{
        AssertionInstructions, AssignmentInstructions, BitwiseInstructions,
        CanonicityInstructions, DecompositionInstructions, PublicInputInstructions,
    },
    types::{AssignedBit, AssignedByte, AssignedNative, Instantiable},
};
use midnight_curves::Fq;
use midnight_proofs::{
    circuit::{Layouter, Value},
    plonk::Error,
};
use midnight_zk_stdlib::{Relation, ZkStdLib, ZkStdLibArch};
use num_bigint::BigUint;

use crate::{
    gadgets::{
        decompress_element, fixed_base_multiple, fixed_base_power, one_hot, pack_bytes,
        packed_bytes, target_group_bytes, Base,
    },
    tables::{
        generator_tables, point_coordinates, target_group_tables, PointCoordinates, SCALAR_BITS,
    },
    time_lock::{round_element, SealedVote, MESSAGE_LENGTH},
    tower::Sextic,
};

/// How many bytes go into one public input.
const BYTES_PER_PUBLIC_INPUT: usize = 31;

/// How many bytes of `V` and of `W` go into one public input.
const MASKED_BYTES_PER_PUBLIC_INPUT: usize = 16;

/// Choices that change the circuit's shape but not what it proves.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    /// Bits of the scalar consumed by one table lookup.
    pub window_width: usize,
    /// Parallel range-check lookups per row.
    pub range_check_columns: u8,
}

fn architecture(layout: &Layout, sha2_256: bool) -> ZkStdLibArch {
    ZkStdLibArch {
        bls12_381: true,
        sha2_256,
        nr_pow2range_cols: layout.range_check_columns,
        ..ZkStdLibArch::default()
    }
}

fn write_round_and_layout<W: std::io::Write>(
    writer: &mut W,
    round: u64,
    layout: &Layout,
) -> std::io::Result<()> {
    writer.write_all(&round.to_le_bytes())?;
    writer.write_all(&[layout.window_width as u8, layout.range_check_columns])
}

fn read_round_and_layout<R: std::io::Read>(reader: &mut R) -> std::io::Result<(u64, Layout)> {
    let mut round = [0u8; 8];
    reader.read_exact(&mut round)?;
    let mut layout = [0u8; 2];
    reader.read_exact(&mut layout)?;
    Ok((
        u64::from_le_bytes(round),
        Layout {
            window_width: layout[0] as usize,
            range_check_columns: layout[1],
        },
    ))
}

fn scalar_modulus() -> BigUint {
    BigUint::parse_bytes(Fq::MODULUS.trim_start_matches("0x").as_bytes(), 16).unwrap()
}

fn window_indicators(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    scalar_bits: &[AssignedBit<Fq>],
    width: usize,
) -> Result<Vec<Vec<AssignedNative<Fq>>>, Error> {
    assert_eq!(scalar_bits.len(), SCALAR_BITS);
    scalar_bits.chunks(width).map(|window| one_hot(std, layouter, window)).collect()
}

/// The round's element raised to a secret scalar.
#[derive(Clone)]
pub struct TargetGroupPower {
    round: u64,
    layout: Layout,
    tables: Vec<Vec<Sextic>>,
}

impl TargetGroupPower {
    /// The statement for one round.
    pub fn new(round: u64, layout: Layout) -> Self {
        Self {
            round,
            layout,
            tables: target_group_tables(&round_element(round), layout.window_width),
        }
    }
}

impl Relation for TargetGroupPower {
    /// The 576 bytes drand hashes for the power.
    type Instance = Vec<u8>;
    /// The scalar.
    type Witness = Fq;
    type Error = Error;

    fn format_instance(instance: &Self::Instance) -> Result<Vec<Fq>, Error> {
        Ok(instance.chunks(BYTES_PER_PUBLIC_INPUT).map(packed_bytes).collect())
    }

    fn circuit(
        &self,
        std: &ZkStdLib,
        layouter: &mut impl Layouter<Fq>,
        _instance: Value<Self::Instance>,
        witness: Value<Self::Witness>,
    ) -> Result<(), Error> {
        let scalar: AssignedNative<Fq> = std.assign(layouter, witness)?;
        let bits = std.assigned_to_le_bits(layouter, &scalar, Some(SCALAR_BITS), true)?;
        let indicators = window_indicators(std, layouter, &bits, self.layout.window_width)?;
        let compressed = fixed_base_power(std, layouter, &indicators, &self.tables)?;
        let (a, b) = decompress_element(std, layouter, &compressed)?;
        let bytes = target_group_bytes(std, layouter, &a, &b)?;
        for chunk in bytes.chunks(BYTES_PER_PUBLIC_INPUT) {
            let packed = pack_bytes(std, layouter, chunk)?;
            std.constrain_as_public_input(layouter, &packed)?;
        }
        Ok(())
    }

    fn used_chips(&self) -> ZkStdLibArch {
        architecture(&self.layout, false)
    }

    fn write_relation<W: std::io::Write>(&self, writer: &mut W) -> std::io::Result<()> {
        write_round_and_layout(writer, self.round, &self.layout)
    }

    fn read_relation<R: std::io::Read>(reader: &mut R) -> std::io::Result<Self> {
        let (round, layout) = read_round_and_layout(reader)?;
        Ok(Self::new(round, layout))
    }
}

/// A public sealed vote is the time-lock encryption of a secret vote.
#[derive(Clone)]
pub struct SealedVoteOpens {
    round: u64,
    layout: Layout,
    target_group_tables: Vec<Vec<Sextic>>,
    generator_tables: Vec<Vec<PointCoordinates>>,
}

impl SealedVoteOpens {
    /// The statement for one round.
    pub fn new(round: u64, layout: Layout) -> Self {
        Self {
            round,
            layout,
            target_group_tables: target_group_tables(&round_element(round), layout.window_width),
            generator_tables: generator_tables(layout.window_width),
        }
    }
}

/// The secrets of a voter.
#[derive(Clone, Debug)]
pub struct VoteSecrets {
    /// The random value the encryption derives its scalar from.
    pub sigma: [u8; MESSAGE_LENGTH],
    /// The vote: choice, amount and salt.
    pub vote: [u8; MESSAGE_LENGTH],
}

fn assign_secret_bytes(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    bytes: Value<[u8; MESSAGE_LENGTH]>,
) -> Result<Vec<AssignedByte<Fq>>, Error> {
    let values: Vec<Value<u8>> = (0..MESSAGE_LENGTH).map(|i| bytes.map(|b| b[i])).collect();
    std.assign_many(layouter, &values)
}

fn tagged_hash(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    tag: &[u8],
    parts: &[&[AssignedByte<Fq>]],
) -> Result<[AssignedByte<Fq>; 32], Error> {
    let mut input: Vec<AssignedByte<Fq>> = std.assign_many_fixed(layouter, tag)?;
    for part in parts {
        input.extend_from_slice(part);
    }
    std.sha2_256(layouter, &input)
}

/// The masked bytes, packed into public inputs.
fn constrain_masked_as_public(
    std: &ZkStdLib,
    layouter: &mut impl Layouter<Fq>,
    secret: &[AssignedByte<Fq>],
    mask: &[AssignedByte<Fq>],
) -> Result<(), Error> {
    let masked = secret
        .iter()
        .zip(mask)
        .map(|(secret, mask)| {
            let (secret, mask): (AssignedNative<Fq>, AssignedNative<Fq>) =
                (secret.into(), mask.into());
            std.bxor(layouter, &secret, &mask, 8)
        })
        .collect::<Result<Vec<_>, _>>()?;
    for chunk in masked.chunks(MASKED_BYTES_PER_PUBLIC_INPUT) {
        let mut weight = Fq::ONE;
        let mut terms = Vec::with_capacity(chunk.len());
        for byte in chunk.iter().rev() {
            terms.push((weight, byte.clone()));
            weight *= Fq::from(256);
        }
        let packed =
            midnight_circuits::instructions::ArithInstructions::linear_combination(
                std, layouter, &terms, Fq::ZERO,
            )?;
        std.constrain_as_public_input(layouter, &packed)?;
    }
    Ok(())
}

impl Relation for SealedVoteOpens {
    type Instance = SealedVote;
    type Witness = VoteSecrets;
    type Error = Error;

    /// Twelve public inputs: two for each of the four coordinates of `U`, two
    /// for `V` and two for `W`.
    fn format_instance(instance: &Self::Instance) -> Result<Vec<Fq>, Error> {
        let mut inputs: Vec<Fq> = point_coordinates(&instance.u)
            .iter()
            .flat_map(Base::as_public_input)
            .collect();
        for masked in [instance.v.as_slice(), instance.w.as_slice()] {
            inputs.extend(masked.chunks(MASKED_BYTES_PER_PUBLIC_INPUT).map(packed_bytes));
        }
        Ok(inputs)
    }

    fn circuit(
        &self,
        std: &ZkStdLib,
        layouter: &mut impl Layouter<Fq>,
        _instance: Value<Self::Instance>,
        witness: Value<Self::Witness>,
    ) -> Result<(), Error> {
        let sigma = assign_secret_bytes(std, layouter, witness.clone().map(|w| w.sigma))?;
        let vote = assign_secret_bytes(std, layouter, witness.map(|w| w.vote))?;

        // The scalar: drand's rejection sampling, accepted in its first round.
        let first = tagged_hash(std, layouter, b"IBE-H3", &[&sigma, &vote])?;
        let digest = tagged_hash(std, layouter, &[1, 0], &[&first])?;
        let mut bits: Vec<AssignedBit<Fq>> = Vec::with_capacity(SCALAR_BITS + 1);
        for byte in digest.iter().rev() {
            let byte: AssignedNative<Fq> = byte.into();
            bits.extend(std.assigned_to_le_bits(layouter, &byte, Some(8), true)?);
        }
        // drand shifts the first byte right by one bit, which drops its lowest
        // bit and moves the other seven down.
        let _dropped_bit = bits.remove(SCALAR_BITS - 7);
        let below_order = std.le_bits_lower_than(layouter, &bits, scalar_modulus())?;
        std.assert_equal_to_fixed(layouter, &below_order, true)?;
        let indicators = window_indicators(std, layouter, &bits, self.layout.window_width)?;

        // V: sigma masked with the hash of the round's element raised to the
        // scalar.
        let compressed = fixed_base_power(std, layouter, &indicators, &self.target_group_tables)?;
        let (a, b) = decompress_element(std, layouter, &compressed)?;
        let power_bytes = target_group_bytes(std, layouter, &a, &b)?;
        let sigma_mask = tagged_hash(std, layouter, b"IBE-H2", &[&power_bytes])?;

        // W: the vote masked with the hash of sigma.
        let vote_mask = tagged_hash(std, layouter, b"IBE-H4", &[&sigma])?;

        // U: the scalar times the generator of G2.
        let u = fixed_base_multiple(std, layouter, &indicators, &self.generator_tables)?;

        let field = std.bls12_381().base_field_chip();
        for coordinate in &u {
            field.constrain_as_public_input(layouter, coordinate)?;
        }
        constrain_masked_as_public(std, layouter, &sigma, &sigma_mask)?;
        constrain_masked_as_public(std, layouter, &vote, &vote_mask)
    }

    fn used_chips(&self) -> ZkStdLibArch {
        architecture(&self.layout, true)
    }

    fn write_relation<W: std::io::Write>(&self, writer: &mut W) -> std::io::Result<()> {
        write_round_and_layout(writer, self.round, &self.layout)
    }

    fn read_relation<R: std::io::Read>(reader: &mut R) -> std::io::Result<Self> {
        let (round, layout) = read_round_and_layout(reader)?;
        Ok(Self::new(round, layout))
    }
}
