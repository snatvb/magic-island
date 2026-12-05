use super::*;

const TEST_PUBLIC_KEY: &str = include_str!("../../tests/fixtures/update/test.pub");
const SAMPLE: &[u8] = include_bytes!("../../tests/fixtures/update/sample.txt");
const SAMPLE_SIGNATURE: &str = include_str!("../../tests/fixtures/update/sample.txt.minisig");

#[test]
fn a_package_signed_by_the_key_verifies() {
    assert!(verify_with(TEST_PUBLIC_KEY, SAMPLE, SAMPLE_SIGNATURE).is_ok());
}

#[test]
fn a_changed_package_does_not_verify() {
    let mut tampered = SAMPLE.to_vec();
    tampered[0] ^= 1;
    assert!(verify_with(TEST_PUBLIC_KEY, &tampered, SAMPLE_SIGNATURE).is_err());
}

#[test]
fn a_package_signed_by_another_key_does_not_verify_with_the_release_key() {
    assert!(verify_release_package(SAMPLE, SAMPLE_SIGNATURE).is_err());
}

#[test]
fn a_garbled_signature_does_not_verify() {
    assert!(verify_with(TEST_PUBLIC_KEY, SAMPLE, "not a signature").is_err());
}
