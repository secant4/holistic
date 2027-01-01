use crate::error::Result;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

const CHUNK: u64 = 1024 * 1024;

/// SHA-256 over the file size plus its first and last MiB. Constant cost for any file size;
/// enough to recognise copies and moved files, not a proof of equality.
pub fn partial_hash(path: &Path) -> Result<String> {
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    let mut h = Sha256::new();
    h.update(len.to_le_bytes());
    let mut buf = Vec::with_capacity(CHUNK as usize);
    f.by_ref().take(CHUNK).read_to_end(&mut buf)?;
    h.update(&buf);
    if len > CHUNK {
        buf.clear();
        f.seek(SeekFrom::Start(CHUNK.max(len.saturating_sub(CHUNK))))?;
        f.take(CHUNK).read_to_end(&mut buf)?;
        h.update(&buf);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_content_matches_and_edges_matter() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, data: &[u8]| {
            let p = dir.path().join(name);
            std::fs::write(&p, data).unwrap();
            partial_hash(&p).unwrap()
        };
        let mut data = vec![7u8; 3 * CHUNK as usize];
        let a = write("a", &data);
        assert_eq!(a, write("b", &data));
        *data.last_mut().unwrap() = 8;
        assert_ne!(a, write("tail", &data));
        data[0] = 1;
        assert_ne!(a, write("head", &data));
        assert_ne!(write("s1", b"x"), write("s2", b"xx"));
        assert_eq!(write("empty", b"").len(), 64);
        // Between one and two chunks the tail must not re-read the head.
        let mut mid = vec![1u8; CHUNK as usize + 10];
        let m = write("m1", &mid);
        *mid.last_mut().unwrap() = 2;
        assert_ne!(m, write("m2", &mid));
    }
}
