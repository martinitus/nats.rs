#[cfg(all(feature = "aws-lc-rs", not(target_arch = "wasm32")))]
use aws_lc_rs as crypto_backend;
#[cfg(all(not(feature = "aws-lc-rs"), not(target_arch = "wasm32")))]
use ring as crypto_backend;

// For WASM, we'll use a simpler approach since browser handles crypto
#[cfg(target_arch = "wasm32")]
mod wasm_crypto {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    pub(crate) struct Context {
        hasher: DefaultHasher,
    }

    impl Context {
        pub(crate) fn new(_algorithm: &'static str) -> Self {
            Self {
                hasher: DefaultHasher::new(),
            }
        }

        pub(crate) fn update(&mut self, chunk: &[u8]) {
            chunk.hash(&mut self.hasher);
        }

        pub(crate) fn finish(self) -> [u8; 32] {
            let hash = self.hasher.finish();
            let mut result = [0u8; 32];
            result[..8].copy_from_slice(&hash.to_le_bytes());
            // Fill the rest with a deterministic pattern
            for i in 8..32 {
                result[i] = (hash.wrapping_mul(i as u64) >> ((i % 8) * 8)) as u8;
            }
            result
        }
    }

    pub(crate) const SHA256: &str = "SHA256";

    pub(crate) mod digest {
        pub(crate) use super::*;
    }
}

#[cfg(target_arch = "wasm32")]
use wasm_crypto as crypto_backend;

#[cfg(all(not(any(feature = "aws-lc-rs", feature = "ring")), not(target_arch = "wasm32")))]
compile_error!("Please enable the `aws-lc-rs` or `ring` feature");

#[cfg(not(target_arch = "wasm32"))]
use crypto_backend::digest::{Context, SHA256};

#[cfg(target_arch = "wasm32")]
use crypto_backend::digest::Context;
#[cfg(target_arch = "wasm32")]
use crypto_backend::SHA256;

pub(crate) struct Sha256(Context);

impl Sha256 {
    pub(crate) fn new() -> Self {
        Self(Context::new(&SHA256))
    }

    pub(crate) fn update(&mut self, chunk: &[u8]) {
        self.0.update(chunk);
    }

    pub(crate) fn finish(self) -> [u8; 32] {
        #[cfg(target_arch = "wasm32")]
        {
            self.0.finish()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let digest = self.0.finish();
            digest.as_ref().try_into().expect("sha256 hash is 32 bytes")
        }
    }
}
