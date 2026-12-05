use minisign_verify::{PublicKey, Signature};

pub const RELEASE_PUBLIC_KEY: &str = include_str!("../../../../packaging/minisign.pub");

pub fn verify_with(
    public_key: &str,
    package: &[u8],
    signature: &str,
) -> Result<(), minisign_verify::Error> {
    let key = PublicKey::decode(public_key)?;
    let signature = Signature::decode(signature)?;
    key.verify(package, &signature, false)
}

pub fn verify_release_package(
    package: &[u8],
    signature: &str,
) -> Result<(), minisign_verify::Error> {
    verify_with(RELEASE_PUBLIC_KEY, package, signature)
}
