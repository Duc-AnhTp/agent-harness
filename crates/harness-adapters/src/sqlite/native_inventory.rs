//! SHA-256 evidence encoding for the application's read-only recovery inventory.
use harness_application::native_recovery::NativeInventoryHasher;
use harness_application::persistence::StoreError;
use harness_domain::Digest;

pub struct Sha256InventoryHasher;
impl NativeInventoryHasher for Sha256InventoryHasher {
    fn digest_inventory(&self, canonical_bytes: &[u8]) -> Result<Digest, StoreError> {
        crate::records::digest_bytes(canonical_bytes)
    }
}
