use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Bytes read from each end of a file for the partial hash.
pub const PARTIAL_CHUNK: u64 = 64 * 1024;

/// Hash of the first and last 64 KiB. For files up to 128 KiB this equals the
/// full hash, which `is_partial_full` reports so the full pass can be skipped.
pub fn partial_hash(path: &Path, size: u64) -> std::io::Result<String> {
    if size <= 2 * PARTIAL_CHUNK {
        return full_hash(path);
    }
    let mut f = File::open(path)?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; PARTIAL_CHUNK as usize];
    f.read_exact(&mut buf)?;
    h.update(&buf);
    f.seek(SeekFrom::Start(size - PARTIAL_CHUNK))?;
    f.read_exact(&mut buf)?;
    h.update(&buf);
    h.update(&size.to_le_bytes());
    Ok(h.finalize().to_hex().to_string())
}

pub fn is_partial_full(size: u64) -> bool {
    size <= 2 * PARTIAL_CHUNK
}

/// BLAKE3 of the whole file, streamed in 256 KiB blocks.
pub fn full_hash(path: &Path) -> std::io::Result<String> {
    let mut f = File::open(path)?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().to_hex().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_hash_sees_only_ends() {
        let d = tempfile::tempdir().unwrap();
        let size = 512 * 1024;
        let mut a = vec![7u8; size];
        let mut b = a.clone();
        b[size / 2] = 9; // differs only in the middle
        std::fs::write(d.path().join("a"), &a).unwrap();
        std::fs::write(d.path().join("b"), &b).unwrap();
        let pa = partial_hash(&d.path().join("a"), size as u64).unwrap();
        let pb = partial_hash(&d.path().join("b"), size as u64).unwrap();
        assert_eq!(pa, pb, "partial hash ignores the middle");
        assert_ne!(full_hash(&d.path().join("a")).unwrap(), full_hash(&d.path().join("b")).unwrap());
        a[0] = 1;
        std::fs::write(d.path().join("a"), &a).unwrap();
        assert_ne!(partial_hash(&d.path().join("a"), size as u64).unwrap(), pb);
    }
}
