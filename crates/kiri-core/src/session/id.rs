//! Session IDs: UUIDv7, so they sort by creation time.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::time::{SystemTime, UNIX_EPOCH};

/// A new UUIDv7 for a session.
// shortcut: the random bits come from std's OS-seeded hasher and are not cryptographic, upgrade when std::random is stable or an ID becomes a secret.
pub(crate) fn new_session_id() -> String {
    let random = || RandomState::new().build_hasher().finish();
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64);
    uuid_v7(millis, random(), random())
}

fn uuid_v7(millis: u64, random_high: u64, random_low: u64) -> String {
    let variant_and_random = (random_low & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-7{:03x}-{:04x}-{:012x}",
        (millis >> 16) & 0xffff_ffff,
        millis & 0xffff,
        random_high & 0xfff,
        variant_and_random >> 48,
        variant_and_random & 0xffff_ffff_ffff,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_id_is_a_uuid_v7_with_the_time_in_front() {
        assert_eq!(
            uuid_v7(0x0190_1234_5678, u64::MAX, 0),
            "01901234-5678-7fff-8000-000000000000"
        );
        assert_eq!(
            uuid_v7(u64::MAX, 0, u64::MAX),
            "ffffffff-ffff-7000-bfff-ffffffffffff"
        );
    }

    #[test]
    fn two_session_ids_differ() {
        assert_ne!(new_session_id(), new_session_id());
    }
}
