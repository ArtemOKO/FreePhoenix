use std::sync::{Arc, Once};

use rustls::crypto::CryptoProvider;

/// `ring` is marked as deprecated for having no post-quantum key exchange. The
/// alternative, aws-lc, is a large C library with its own build tools.
#[allow(deprecated)]
pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// rustls cannot choose between its implementations when a program contains
/// several, so it has to be told once.
pub fn install_provider() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // Fails only if one is installed already, which is just as good.
        let _ = CryptoProvider::clone(&provider()).install_default();
    });
}
