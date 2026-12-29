//! Random numbers from the source of the system: tokens and project IDs.

/// Fill `bytes` from the random source of the system.
///
/// # Errors
///
/// Gives a message if the system has no random source.
#[cfg(unix)]
pub fn fill(bytes: &mut [u8]) -> Result<(), String> {
    use std::io::Read;
    std::fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(bytes))
        .map_err(|e| format!("Cannot read /dev/urandom: {e}"))
}

/// Fill `bytes` from the random source of the system.
///
/// # Errors
///
/// Gives a message if the system has no random source.
#[cfg(not(unix))]
pub fn fill(bytes: &mut [u8]) -> Result<(), String> {
    getrandom::fill(bytes).map_err(|e| format!("Cannot read the random source of the system: {e}"))
}

/// Give a number that no other call gives. Without a random source it comes from the time and
/// the process: good for an ID, not for a secret.
pub fn unique_number() -> u64 {
    let mut bytes = [0; 8];
    match fill(&mut bytes) {
        Ok(()) => u64::from_le_bytes(bytes),
        Err(error) => {
            tracing::warn!(error, "No random source");
            use std::hash::BuildHasher;
            // The keys of the state are different for each call.
            let now = (std::time::SystemTime::now(), std::process::id());
            std::hash::RandomState::new().hash_one(now)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn numbers_are_different() {
        assert_ne!(super::unique_number(), super::unique_number());
    }
}
