//! Validation of stable HostDeck release tags. Release metadata is not a
//! signature: callers must still verify an update before running or installing it.

#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) struct Version(pub u64, pub u64, pub u64);

/// Accept only a numeric stable version, with at most one optional `v` prefix.
/// This also prevents a release tag from becoming an arbitrary URL path.
pub(crate) fn stable_version(value: &str) -> Option<Version> {
    let value = value.strip_prefix('v').unwrap_or(value);
    let mut parts = value.split('.');
    fn number(s: &str) -> Option<u64> {
        if s.is_empty()
            || (s.len() > 1 && s.starts_with('0'))
            || !s.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        s.parse().ok()
    }
    let version = Version(
        number(parts.next()?)?,
        number(parts.next()?)?,
        number(parts.next()?)?,
    );
    if parts.next().is_some() {
        return None;
    }
    Some(version)
}

/// An installed prerelease is older than the stable version with the same core.
pub(crate) fn is_newer(tag: &str, current: &str) -> Result<bool, &'static str> {
    let latest = stable_version(tag).ok_or("Некорректная версия релиза GitHub")?;
    let (current_core, prerelease) = match current.split_once('-') {
        Some((base, suffix))
            if !suffix.is_empty()
                && suffix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') =>
        {
            (base, true)
        }
        Some(_) => return Err("Некорректная установленная версия"),
        None => (current, false),
    };
    let installed = stable_version(current_core).ok_or("Некорректная установленная версия")?;
    Ok(latest > installed || latest == installed && prerelease)
}

pub(crate) fn artifact_name(tag: &str, kind: &str) -> Result<String, String> {
    stable_version(tag).ok_or("Некорректная версия обновления")?;
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let suffix = match kind {
        "nsis" => "-setup.exe",
        "msi" => ".msi",
        "portable" => "-portable.zip",
        _ => return Err("Неизвестный формат установки лаунчера".into()),
    };
    Ok(format!("HostDeck-Launcher-{version}-windows-x64{suffix}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_versions_compare_numerically_and_never_downgrade() {
        assert_eq!(is_newer("v0.5.10", "0.5.9"), Ok(true));
        assert_eq!(is_newer("v0.5.3", "0.5.3"), Ok(false));
        assert_eq!(is_newer("v0.5.2", "0.5.3"), Ok(false));
        assert_eq!(is_newer("v1.0.0", "0.99.999"), Ok(true));
        assert_eq!(is_newer("v1.0.0", "1.0.0-beta.1"), Ok(true));
    }

    #[test]
    fn names_are_fixed_for_each_distribution() {
        assert_eq!(
            artifact_name("v0.5.3", "nsis").unwrap(),
            "HostDeck-Launcher-0.5.3-windows-x64-setup.exe"
        );
        assert_eq!(
            artifact_name("v0.5.3", "msi").unwrap(),
            "HostDeck-Launcher-0.5.3-windows-x64.msi"
        );
        assert_eq!(
            artifact_name("v0.5.3", "portable").unwrap(),
            "HostDeck-Launcher-0.5.3-windows-x64-portable.zip"
        );
        assert!(artifact_name("v0.5.3/../../bad", "portable").is_err());
        assert!(artifact_name("v0.5.3", "other").is_err());
    }

    #[test]
    fn untrusted_tags_cannot_escape_into_paths_or_pass_as_versions() {
        for tag in [
            "",
            "v1.2.3/../../x",
            "v1.2.3-beta",
            "v01.2.3",
            "v1.2",
            "v1.2.3.4",
            "vv1.2.3",
            "v1.2.3?x",
            "v999999999999999999999.0.0",
        ] {
            assert_eq!(stable_version(tag), None, "{tag}");
        }
        assert!(is_newer("v1.2.3", "1.2.3-").is_err());
    }
}
