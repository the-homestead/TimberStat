//! The checksum algorithms TimberStat offers and a streaming hasher over all of them.

use std::{fmt, hash::Hasher as _, str::FromStr};

use md5::Digest as _;

/// A checksum algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Algorithm {
    Crc32,
    Md5,
    Sha1,
    Sha256,
    Sha512,
    Blake3,
    Xxh3,
}

impl Algorithm {
    /// Every algorithm, fastest-to-strongest order for menus.
    pub const ALL: [Algorithm; 7] = [
        Algorithm::Crc32,
        Algorithm::Xxh3,
        Algorithm::Md5,
        Algorithm::Sha1,
        Algorithm::Sha256,
        Algorithm::Sha512,
        Algorithm::Blake3,
    ];

    /// Lower-case id used on the command line and in JSON (`sha256`).
    pub fn id(self) -> &'static str {
        match self {
            Algorithm::Crc32 => "crc32",
            Algorithm::Md5 => "md5",
            Algorithm::Sha1 => "sha1",
            Algorithm::Sha256 => "sha256",
            Algorithm::Sha512 => "sha512",
            Algorithm::Blake3 => "blake3",
            Algorithm::Xxh3 => "xxh3",
        }
    }

    /// Display name (`SHA-256`).
    pub fn label(self) -> &'static str {
        match self {
            Algorithm::Crc32 => "CRC32",
            Algorithm::Md5 => "MD5",
            Algorithm::Sha1 => "SHA-1",
            Algorithm::Sha256 => "SHA-256",
            Algorithm::Sha512 => "SHA-512",
            Algorithm::Blake3 => "BLAKE3",
            Algorithm::Xxh3 => "XXH3-64",
        }
    }

    /// Tag used by BSD-style manifest lines (`SHA256 (file) = ...`).
    pub fn bsd_tag(self) -> &'static str {
        match self {
            Algorithm::Crc32 => "CRC32",
            Algorithm::Md5 => "MD5",
            Algorithm::Sha1 => "SHA1",
            Algorithm::Sha256 => "SHA256",
            Algorithm::Sha512 => "SHA512",
            Algorithm::Blake3 => "BLAKE3",
            Algorithm::Xxh3 => "XXH3",
        }
    }

    /// Usual manifest file extension, without the dot.
    pub fn manifest_extension(self) -> &'static str {
        match self {
            Algorithm::Crc32 => "sfv",
            Algorithm::Md5 => "md5",
            Algorithm::Sha1 => "sha1",
            Algorithm::Sha256 => "sha256",
            Algorithm::Sha512 => "sha512",
            Algorithm::Blake3 => "b3",
            Algorithm::Xxh3 => "xxh3",
        }
    }

    /// Length of the lower-case hex digest.
    pub fn hex_len(self) -> usize {
        match self {
            Algorithm::Crc32 => 8,
            Algorithm::Xxh3 => 16,
            Algorithm::Md5 => 32,
            Algorithm::Sha1 => 40,
            Algorithm::Sha256 | Algorithm::Blake3 => 64,
            Algorithm::Sha512 => 128,
        }
    }

    /// True for algorithms that only detect accidental corruption.
    pub fn is_non_cryptographic(self) -> bool {
        matches!(self, Algorithm::Crc32 | Algorithm::Xxh3)
    }

    /// Algorithm for a manifest extension (`sha256`, `md5sum`, `b3`, `sfv`...).
    pub fn from_extension(extension: &str) -> Option<Algorithm> {
        let extension = extension.to_ascii_lowercase();
        let extension = extension.strip_suffix("sum").unwrap_or(&extension);
        let extension = extension.strip_suffix("sums").unwrap_or(extension);
        match extension {
            "sfv" | "crc" | "crc32" => Some(Algorithm::Crc32),
            "md5" => Some(Algorithm::Md5),
            "sha1" => Some(Algorithm::Sha1),
            "sha256" => Some(Algorithm::Sha256),
            "sha512" => Some(Algorithm::Sha512),
            "b3" | "blake3" => Some(Algorithm::Blake3),
            "xxh3" | "xxh" => Some(Algorithm::Xxh3),
            _ => None,
        }
    }

    /// Algorithm for a BSD tag (`SHA256`, `SHA-256`, `MD5`...).
    pub fn from_bsd_tag(tag: &str) -> Option<Algorithm> {
        let tag = tag.replace('-', "").to_ascii_uppercase();
        Algorithm::ALL.into_iter().find(|a| a.bsd_tag() == tag)
    }

    /// Best guess from digest length alone. 64 hex digits is read as SHA-256.
    pub fn from_hex_len(len: usize) -> Option<Algorithm> {
        match len {
            8 => Some(Algorithm::Crc32),
            16 => Some(Algorithm::Xxh3),
            32 => Some(Algorithm::Md5),
            40 => Some(Algorithm::Sha1),
            64 => Some(Algorithm::Sha256),
            128 => Some(Algorithm::Sha512),
            _ => None,
        }
    }
}

impl fmt::Display for Algorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Error for an unknown algorithm name.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown hash algorithm '{0}' (use crc32, xxh3, md5, sha1, sha256, sha512 or blake3)")]
pub struct UnknownAlgorithm(pub String);

impl FromStr for Algorithm {
    type Err = UnknownAlgorithm;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let normalized = value.trim().replace(['-', '_'], "").to_ascii_lowercase();
        let found = match normalized.as_str() {
            "crc32" | "crc" => Some(Algorithm::Crc32),
            "md5" => Some(Algorithm::Md5),
            "sha1" => Some(Algorithm::Sha1),
            "sha256" => Some(Algorithm::Sha256),
            "sha512" => Some(Algorithm::Sha512),
            "blake3" | "b3" => Some(Algorithm::Blake3),
            "xxh3" | "xxh364" | "xxhash" | "xxhash3" => Some(Algorithm::Xxh3),
            _ => None,
        };
        found.ok_or_else(|| UnknownAlgorithm(value.to_owned()))
    }
}

/// Streaming state for one algorithm.
pub struct Hasher {
    algorithm: Algorithm,
    state: State,
}

enum State {
    Crc32(crc32fast::Hasher),
    Md5(md5::Md5),
    Sha1(sha1::Sha1),
    Sha256(sha2::Sha256),
    Sha512(sha2::Sha512),
    Blake3(Box<blake3::Hasher>),
    Xxh3(twox_hash::XxHash3_64),
}

impl Hasher {
    pub fn new(algorithm: Algorithm) -> Self {
        let state = match algorithm {
            Algorithm::Crc32 => State::Crc32(crc32fast::Hasher::new()),
            Algorithm::Md5 => State::Md5(md5::Md5::new()),
            Algorithm::Sha1 => State::Sha1(sha1::Sha1::new()),
            Algorithm::Sha256 => State::Sha256(sha2::Sha256::new()),
            Algorithm::Sha512 => State::Sha512(sha2::Sha512::new()),
            Algorithm::Blake3 => State::Blake3(Box::new(blake3::Hasher::new())),
            Algorithm::Xxh3 => State::Xxh3(twox_hash::XxHash3_64::with_seed(0)),
        };
        Self { algorithm, state }
    }

    pub fn algorithm(&self) -> Algorithm {
        self.algorithm
    }

    pub fn update(&mut self, bytes: &[u8]) {
        match &mut self.state {
            State::Crc32(h) => h.update(bytes),
            State::Md5(h) => h.update(bytes),
            State::Sha1(h) => h.update(bytes),
            State::Sha256(h) => h.update(bytes),
            State::Sha512(h) => h.update(bytes),
            State::Blake3(h) => {
                h.update(bytes);
            }
            State::Xxh3(h) => h.write(bytes),
        }
    }

    /// Lower-case hex digest. CRC32 and XXH3 use the big-endian form that
    /// `cksfv` and `xxhsum` print.
    pub fn finish_hex(self) -> String {
        match self.state {
            State::Crc32(h) => format!("{:08x}", h.finalize()),
            State::Md5(h) => hex(&h.finalize()),
            State::Sha1(h) => hex(&h.finalize()),
            State::Sha256(h) => hex(&h.finalize()),
            State::Sha512(h) => hex(&h.finalize()),
            State::Blake3(h) => h.finalize().to_hex().to_string(),
            State::Xxh3(h) => format!("{:016x}", h.finish()),
        }
    }
}

/// Hashes a byte slice in one call.
pub fn hash_bytes(algorithm: Algorithm, bytes: &[u8]) -> String {
    let mut hasher = Hasher::new(algorithm);
    hasher.update(bytes);
    hasher.finish_hex()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Published test vectors for the ASCII input "abc".
    #[test]
    fn known_vectors_for_abc() {
        let cases = [
            (Algorithm::Crc32, "352441c2"),
            (Algorithm::Md5, "900150983cd24fb0d6963f7d28e17f72"),
            (Algorithm::Sha1, "a9993e364706816aba3e25717850c26c9cd0d89d"),
            (
                Algorithm::Sha256,
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ),
            (
                Algorithm::Sha512,
                "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
                 2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
            ),
            (
                Algorithm::Blake3,
                "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85",
            ),
            (Algorithm::Xxh3, "78af5f94892f3950"),
        ];
        for (algorithm, expected) in cases {
            assert_eq!(hash_bytes(algorithm, b"abc"), expected, "{algorithm}");
            assert_eq!(expected.len(), algorithm.hex_len());
        }
    }

    #[test]
    fn streaming_matches_one_shot() {
        let data: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
        for algorithm in Algorithm::ALL {
            let mut hasher = Hasher::new(algorithm);
            for chunk in data.chunks(333) {
                hasher.update(chunk);
            }
            assert_eq!(hasher.finish_hex(), hash_bytes(algorithm, &data));
        }
    }

    #[test]
    fn names_parse_in_common_spellings() {
        assert_eq!("SHA-256".parse::<Algorithm>(), Ok(Algorithm::Sha256));
        assert_eq!("xxhash".parse::<Algorithm>(), Ok(Algorithm::Xxh3));
        assert_eq!("b3".parse::<Algorithm>(), Ok(Algorithm::Blake3));
        assert!("sha3".parse::<Algorithm>().is_err());
        for algorithm in Algorithm::ALL {
            assert_eq!(algorithm.id().parse::<Algorithm>(), Ok(algorithm));
            assert_eq!(
                Algorithm::from_bsd_tag(algorithm.bsd_tag()),
                Some(algorithm)
            );
            assert_eq!(
                Algorithm::from_extension(algorithm.manifest_extension()),
                Some(algorithm)
            );
        }
        assert_eq!(
            Algorithm::from_extension("sha256sums"),
            Some(Algorithm::Sha256)
        );
        assert_eq!(Algorithm::from_extension("MD5SUM"), Some(Algorithm::Md5));
    }
}
