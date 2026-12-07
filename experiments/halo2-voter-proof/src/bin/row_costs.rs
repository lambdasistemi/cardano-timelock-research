//! Rows used by single operations of the emulated BLS12-381 base field.
//!
//! Each operation is laid out `COUNT` times in an otherwise empty circuit and
//! the row count is compared with the empty circuit, so the output is the
//! marginal cost of one operation.

use ff::Field;
use midnight_circuits::instructions::{
    ArithInstructions, AssertionInstructions, AssignmentInstructions, DecompositionInstructions,
};
use midnight_circuits::types::AssignedField;
use midnight_curves::{Fp, Fq, G1Projective};
use midnight_proofs::{
    circuit::{Layouter, Value},
    plonk::Error,
};
use midnight_zk_stdlib::{cost_model, Relation, ZkStdLib, ZkStdLibArch};

const COUNT: usize = 200;

type Element = AssignedField<Fq, Fp, G1Projective>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Operation {
    Nothing,
    AssignOnly,
    Multiply,
    Add,
    SumOfTwelve,
    AddThenMultiply,
    AssertEqualOfSums,
    ToBytes,
}

#[derive(Clone)]
struct Probe {
    operation: Operation,
    pow2range_columns: u8,
}

impl Relation for Probe {
    type Instance = ();
    type Witness = ();
    type Error = Error;

    fn format_instance(_: &Self::Instance) -> Result<Vec<Fq>, Error> {
        Ok(vec![])
    }

    fn circuit(
        &self,
        std_lib: &ZkStdLib,
        layouter: &mut impl Layouter<Fq>,
        _instance: Value<()>,
        _witness: Value<()>,
    ) -> Result<(), Error> {
        let field = std_lib.bls12_381().base_field_chip();
        let value = Value::known(Fp::from(7u64).invert().unwrap());
        // Twelve well-formed elements shared by every repetition.
        let elements = (0..12)
            .map(|_| field.assign(layouter, value))
            .collect::<Result<Vec<Element>, _>>()?;
        for _ in 0..COUNT {
            match self.operation {
                Operation::Nothing => {}
                Operation::AssignOnly => {
                    let _: Element = field.assign(layouter, value)?;
                }
                Operation::Multiply => {
                    let _ = field.mul(layouter, &elements[0], &elements[1], None)?;
                }
                Operation::Add => {
                    let _ = field.add(layouter, &elements[0], &elements[1])?;
                }
                Operation::SumOfTwelve => {
                    let _ = field.sum(layouter, &elements[..8], &elements[8..], Fp::ZERO)?;
                }
                Operation::AddThenMultiply => {
                    let sum = field.add(layouter, &elements[0], &elements[1])?;
                    let _ = field.mul(layouter, &sum, &elements[2], None)?;
                }
                Operation::AssertEqualOfSums => {
                    let left = field.add(layouter, &elements[0], &elements[1])?;
                    let right = field.add(layouter, &elements[1], &elements[0])?;
                    field.assert_equal(layouter, &left, &right)?;
                }
                Operation::ToBytes => {
                    field.assigned_to_be_bytes(layouter, &elements[0], None)?;
                }
            }
        }
        Ok(())
    }

    fn used_chips(&self) -> ZkStdLibArch {
        ZkStdLibArch {
            bls12_381: true,
            nr_pow2range_cols: self.pow2range_columns,
            ..ZkStdLibArch::default()
        }
    }

    fn write_relation<W: std::io::Write>(&self, _writer: &mut W) -> std::io::Result<()> {
        Ok(())
    }

    fn read_relation<R: std::io::Read>(_reader: &mut R) -> std::io::Result<Self> {
        unimplemented!()
    }
}

fn main() {
    let k = 17;
    for pow2range_columns in [1u8, 2, 4] {
        let rows = |operation| {
            cost_model(
                &Probe {
                    operation,
                    pow2range_columns,
                },
                Some(k),
            )
            .rows
        };
        let empty = rows(Operation::Nothing);
        println!("range-check columns: {pow2range_columns}, k: {k}, empty circuit rows: {empty}");
        for operation in [
            Operation::AssignOnly,
            Operation::Multiply,
            Operation::Add,
            Operation::SumOfTwelve,
            Operation::AddThenMultiply,
            Operation::AssertEqualOfSums,
            Operation::ToBytes,
        ] {
            let marginal = (rows(operation) - empty) as f64 / COUNT as f64;
            println!("  {operation:?}: {marginal:.1} rows each");
        }
    }
}
