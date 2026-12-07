//! The reference encryption the circuit is checked against agrees with an
//! independent implementation of drand's time-lock encryption: the `tlock`
//! crate, built on arkworks, which shares no code with the libraries the
//! circuit uses.
//!
//! That crate fixes the message length at 16 bytes, so the comparison is made
//! at 16 bytes. The circuit seals 32 bytes with the same steps: drand takes
//! the first bytes of each mask, as many as the message has.

use group::GroupEncoding;
use halo2_voter_proof::time_lock::{
    derive_scalar, open, quicknet_public_key, round_element, seal, SealedVote,
};
use midnight_curves::{G1Affine, G2Affine};

/// Round 1000 of drand's fast network, read from
/// `https://api.drand.sh/52db9ba70e0cc0f6eaf7803dd07447a1f5477735fd3f661792ba94600c84e971/public/1000`
/// on 2026-12-07.
const ROUND: u64 = 1000;
const ROUND_SIGNATURE: &str = "b44679b9a59af2ec876b1a6b1ad52ea9b1615fc3982b19576350f93447cb1125e342b73a8dd2bacbe47e4b6b63ed5e39";

const VOTE: [u8; 16] = *b"16 bytes of vote";

fn signature_bytes() -> Vec<u8> {
    hex::decode(ROUND_SIGNATURE).unwrap()
}

fn our_signature() -> G1Affine {
    let mut encoding = <G1Affine as GroupEncoding>::Repr::default();
    encoding.as_mut().copy_from_slice(&signature_bytes());
    G1Affine::from_bytes(&encoding).unwrap()
}

fn our_sealed_vote() -> SealedVote {
    let sigma = (0u8..)
        .map(|seed| [seed; 16])
        .find(|sigma| derive_scalar(sigma, &VOTE).is_some())
        .unwrap();
    seal(&round_element(ROUND), &sigma, &VOTE).unwrap()
}

#[test]
fn their_decryption_opens_our_sealed_vote() {
    let sealed = our_sealed_vote();
    let ciphertext = [sealed.u.to_bytes().as_ref(), &sealed.v, &sealed.w].concat();
    let mut opened = vec![];
    tlock::decrypt(&mut opened, ciphertext.as_slice(), &signature_bytes()).unwrap();
    assert_eq!(opened, VOTE.to_vec());
}

/// The control for the test above: their decryption can refuse. With one bit
/// of the masked vote flipped it either fails or panics on its own check that
/// `U` matches, and never returns the vote.
#[test]
fn their_decryption_does_not_open_a_tampered_sealed_vote() {
    let sealed = our_sealed_vote();
    let mut tampered = [sealed.u.to_bytes().as_ref(), &sealed.v, &sealed.w].concat();
    *tampered.last_mut().unwrap() ^= 1;
    let result = std::panic::catch_unwind(move || {
        let mut opened = vec![];
        tlock::decrypt(&mut opened, tampered.as_slice(), &signature_bytes()).map(|_| opened)
    });
    assert!(!matches!(result, Ok(Ok(_))));
}

#[test]
fn our_opening_opens_their_sealed_vote() {
    let network_key = quicknet_public_key().to_bytes();
    for _ in 0..10 {
        let mut ciphertext = vec![];
        tlock::encrypt(&mut ciphertext, VOTE.as_slice(), network_key.as_ref(), ROUND).unwrap();
        let mut u = <G2Affine as GroupEncoding>::Repr::default();
        u.as_mut().copy_from_slice(&ciphertext[..96]);
        let sealed = SealedVote {
            u: G2Affine::from_bytes(&u).unwrap(),
            v: ciphertext[96..112].to_vec(),
            w: ciphertext[112..].to_vec(),
        };
        assert_eq!(open(&our_signature(), &sealed), Some(VOTE.to_vec()));
    }
}
