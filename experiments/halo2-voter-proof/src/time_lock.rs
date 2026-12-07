//! drand's time-lock encryption for its fast network, outside the circuit.
//!
//! Follows `EncryptCCAonG2` and `DecryptCCAonG2` of drand/kyber at
//! `3a8c7fdaf54a`, `encrypt/ibe/ibe.go`. The one restriction: the scalar must
//! come out of the first round of drand's rejection sampling. A voter whose
//! random `sigma` needs a second round draws another `sigma`; about one draw in
//! ten is rejected. Every vote sealed this way opens with the unmodified drand
//! decryption.

use ff::Field;
use group::{prime::PrimeCurveAffine, Curve, Group, GroupEncoding};
use midnight_curves::{
    bls12_381::{pairing, Fp12},
    Fq, G1Affine, G1Projective, G2Affine, G2Projective, Gt,
};
use sha2::{Digest, Sha256};

use crate::tower::target_group_bytes;

/// The public key of drand's fast network, `quicknet`, chain hash
/// `52db9ba70e0cc0f6eaf7803dd07447a1f5477735fd3f661792ba94600c84e971`.
pub const QUICKNET_PUBLIC_KEY: &str = "83cf0f2896adee7eb8b5f01fcad3912212c437e0073e911fb90022d3e760183c8c4b450b6a0a6c3ac6a5776a2d1064510d1fec758c921cc22b0e17e63aaf4bcb5ed66304de9cf809bd274ca73bab4af5a6e9c76a4bc09e76eae8991ef5ece45a";

/// The domain tag of the network's signatures (scheme
/// `bls-unchained-g1-rfc9380`).
pub const ROUND_SIGNATURE_DOMAIN: &[u8] = b"BLS_SIG_BLS12381G1_XMD:SHA-256_SSWU_RO_NUL_";

/// The length of a vote and of `sigma` in the circuit, in bytes. The
/// functions here take any length up to 32, as drand does.
pub const MESSAGE_LENGTH: usize = 32;

/// A vote sealed to a round.
#[derive(Clone, Debug, PartialEq)]
pub struct SealedVote {
    /// `r·P` in G2.
    pub u: G2Affine,
    /// `sigma` masked with a hash of the round's element raised to `r`.
    pub v: Vec<u8>,
    /// The vote masked with a hash of `sigma`.
    pub w: Vec<u8>,
}

/// Decodes the network's public key.
pub fn quicknet_public_key() -> G2Affine {
    let bytes = hex::decode(QUICKNET_PUBLIC_KEY).unwrap();
    let mut encoding = <G2Affine as GroupEncoding>::Repr::default();
    encoding.as_mut().copy_from_slice(&bytes);
    G2Affine::from_bytes(&encoding).unwrap()
}

/// The point of G1 the network signs for a round.
pub fn round_identity(round: u64) -> G1Affine {
    let digest = Sha256::digest(round.to_be_bytes());
    G1Projective::hash_to_curve(&digest, ROUND_SIGNATURE_DOMAIN, &[]).to_affine()
}

/// The target-group element every vote of a round is sealed with: the pairing
/// of the round's identity with the network's key. Public, and the same for
/// every voter of a ballot.
pub fn round_element(round: u64) -> Gt {
    pairing(&round_identity(round), &quicknet_public_key())
}

/// Whether a signature is the network's signature of a round.
pub fn is_round_signature(round: u64, signature: &G1Affine) -> bool {
    pairing(signature, &G2Affine::generator()) == round_element(round)
}

fn tagged_hash(tag: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(tag);
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

/// The scalar `r` and the round of drand's rejection sampling that produced
/// it. Round `i`, counted from one, hashes
/// `i as two little-endian bytes ‖ SHA-256("IBE-H3" ‖ sigma ‖ vote)`, shifts the
/// first byte of the digest right by one bit, reads the digest as a big-endian
/// integer and accepts it when it is below the group order.
pub fn derive_scalar_in_any_round(sigma: &[u8], vote: &[u8]) -> (Fq, u16) {
    let first = tagged_hash(b"IBE-H3", &[sigma, vote]);
    (1u16..)
        .find_map(|round| {
            let mut digest = tagged_hash(&round.to_le_bytes(), &[&first]);
            digest[0] >>= 1;
            Option::<Fq>::from(Fq::from_bytes_be(&digest)).map(|scalar| (scalar, round))
        })
        .unwrap()
}

/// The integer the first round of rejection sampling tests against the group
/// order, as 32 big-endian bytes.
pub fn first_round_candidate(sigma: &[u8], vote: &[u8]) -> [u8; 32] {
    let mut digest = tagged_hash(&1u16.to_le_bytes(), &[&tagged_hash(b"IBE-H3", &[sigma, vote])]);
    digest[0] >>= 1;
    digest
}

/// The scalar `r`, when the first round of drand's rejection sampling accepts
/// it. The circuit proves only such scalars.
pub fn derive_scalar(sigma: &[u8], vote: &[u8]) -> Option<Fq> {
    let (scalar, round) = derive_scalar_in_any_round(sigma, vote);
    (round == 1).then_some(scalar)
}

/// The mask applied to `sigma`: `SHA-256("IBE-H2" ‖ bytes of the element)`.
pub fn sigma_mask(element: &Gt) -> [u8; 32] {
    let element: Fp12 = (*element).into();
    tagged_hash(b"IBE-H2", &[&target_group_bytes(&element.c0(), &element.c1())])
}

/// The mask applied to the vote: `SHA-256("IBE-H4" ‖ sigma)`.
pub fn vote_mask(sigma: &[u8]) -> [u8; 32] {
    tagged_hash(b"IBE-H4", &[sigma])
}

/// The bytes masked with as many bytes of the mask.
fn xor(bytes: &[u8], mask: &[u8; 32]) -> Vec<u8> {
    bytes.iter().zip(mask).map(|(byte, mask)| byte ^ mask).collect()
}

/// Seals a vote with the round's element. `None` when `sigma` is one the
/// first round of rejection sampling rejects, or gives the scalar zero.
pub fn seal(round_element: &Gt, sigma: &[u8], vote: &[u8]) -> Option<SealedVote> {
    let scalar = derive_scalar(sigma, vote)?;
    (!bool::from(scalar.is_zero())).then(|| seal_with_scalar(round_element, &scalar, sigma, vote))
}

/// The sealed vote for a given scalar, whether or not the scalar is the one
/// drand derives from `sigma` and the vote.
pub fn seal_with_scalar(round_element: &Gt, scalar: &Fq, sigma: &[u8], vote: &[u8]) -> SealedVote {
    assert!(sigma.len() == vote.len() && vote.len() <= 32);
    SealedVote {
        u: (G2Projective::generator() * scalar).to_affine(),
        v: xor(sigma, &sigma_mask(&(*round_element * scalar))),
        w: xor(vote, &vote_mask(sigma)),
    }
}

/// Opens a sealed vote with the round's signature, as drand's decryption does,
/// including its check that `U` is the scalar derived from the opened values.
pub fn open(signature: &G1Affine, sealed: &SealedVote) -> Option<Vec<u8>> {
    let sigma = xor(&sealed.v, &sigma_mask(&pairing(signature, &sealed.u)));
    let vote = xor(&sealed.w, &vote_mask(&sigma));
    let (scalar, _) = derive_scalar_in_any_round(&sigma, &vote);
    ((G2Projective::generator() * scalar).to_affine() == sealed.u).then_some(vote)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Round 1000 of quicknet, read from
    /// `https://api.drand.sh/52db9ba70e0cc0f6eaf7803dd07447a1f5477735fd3f661792ba94600c84e971/public/1000`
    /// on 2026-12-07.
    const ROUND: u64 = 1000;
    const ROUND_SIGNATURE: &str = "b44679b9a59af2ec876b1a6b1ad52ea9b1615fc3982b19576350f93447cb1125e342b73a8dd2bacbe47e4b6b63ed5e39";

    pub fn round_signature() -> G1Affine {
        let bytes = hex::decode(ROUND_SIGNATURE).unwrap();
        let mut encoding = <G1Affine as GroupEncoding>::Repr::default();
        encoding.as_mut().copy_from_slice(&bytes);
        G1Affine::from_bytes(&encoding).unwrap()
    }

    fn accepted_sigma(vote: &[u8; 32]) -> [u8; 32] {
        (0u8..)
            .map(|seed| [seed; 32])
            .find(|sigma| derive_scalar(sigma, vote).is_some())
            .unwrap()
    }

    #[test]
    fn the_published_signature_is_the_signature_of_the_round() {
        assert!(is_round_signature(ROUND, &round_signature()));
        assert!(!is_round_signature(ROUND + 1, &round_signature()));
    }

    #[test]
    fn a_sealed_vote_opens_with_the_published_signature() {
        let vote = *b"choice, amount and salt: 32 byte";
        let sigma = accepted_sigma(&vote);
        let sealed = seal(&round_element(ROUND), &sigma, &vote).unwrap();
        assert_eq!(open(&round_signature(), &sealed), Some(vote.to_vec()));
    }

    #[test]
    fn a_vote_sealed_to_another_round_does_not_open() {
        let vote = *b"choice, amount and salt: 32 byte";
        let sigma = accepted_sigma(&vote);
        let sealed = seal(&round_element(ROUND + 1), &sigma, &vote).unwrap();
        assert_eq!(open(&round_signature(), &sealed), None);
    }

    #[test]
    fn about_one_sigma_in_ten_is_rejected() {
        let vote = [7u8; 32];
        let rejected = (0u16..1000)
            .filter(|seed| {
                let mut sigma = [0u8; 32];
                sigma[..2].copy_from_slice(&seed.to_be_bytes());
                derive_scalar(&sigma, &vote).is_none()
            })
            .count();
        assert!((50..150).contains(&rejected), "rejected {rejected} of 1000");
    }
}
