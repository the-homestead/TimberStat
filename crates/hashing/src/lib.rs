//! Checksums for TimberStat: CRC32, XXH3-64, MD5, SHA-1, SHA-256, SHA-512 and
//! BLAKE3 over files and folders, plus checksum manifests in the GNU
//! (`sha256sum`), BSD (`--tag`) and SFV formats.
//!
//! Everything here only reads. Hashing is blocking: run it on a worker thread
//! and cancel it through an [`Observer`].

mod algorithm;
mod file;
mod manifest;

pub use algorithm::{Algorithm, Hasher, UnknownAlgorithm, hash_bytes};
pub use file::{Digest, Failure, FolderFile, Observer, hash_file, hash_reader, list_files};
pub use manifest::{
    BuiltManifest, Manifest, ManifestEntry, ManifestError, ManifestFormat, VerifyEntry,
    VerifyReport, VerifyStatus, build_manifest, verify_manifest,
};
