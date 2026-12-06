//! Detect corruption using the SHA-256 digest reported by GitHub Releases.
//! This is not a signature and does not protect against a compromised release.
use sha2::{Digest, Sha256};

pub(crate) fn parse_github_sha256(value: &str) -> Result<&str, String> {
    let hex = value
        .strip_prefix("sha256:")
        .ok_or("GitHub не сообщил SHA-256 файла")?;
    if hex.len() != 64
        || !hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("Некорректная контрольная сумма SHA-256 в GitHub".into());
    }
    Ok(hex)
}

pub(crate) fn verify_sha256(data: &[u8], digest: &str) -> Result<(), String> {
    let expected = parse_github_sha256(digest)?;
    let actual = format!("{:x}", Sha256::digest(data));
    if actual != expected {
        return Err("SHA-256 загруженного файла не совпадает с GitHub".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn correct_file_passes_and_changed_file_fails() {
        let hash = "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify_sha256(b"abc", hash).is_ok());
        assert!(verify_sha256(b"abd", hash).is_err());
        assert!(verify_sha256(b"abc", "sha256:abc").is_err());
        assert!(verify_sha256(
            b"abc",
            "md5:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        )
        .is_err());
    }
}
