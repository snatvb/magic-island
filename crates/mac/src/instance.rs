use std::io;

pub struct InstanceGuard;

pub fn claim_instance(_name: &str) -> io::Result<Option<InstanceGuard>> {
    Ok(Some(InstanceGuard))
}
