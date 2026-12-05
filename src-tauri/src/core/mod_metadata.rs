//! Bounded reads of loader metadata inside a mod JAR. Compatibility parsing is
//! local to Fabric/Quilt descriptors, not launcher settings or pack manifests.
use serde_json::Value;
use std::fmt::Write as _;
use std::io::{Read, Seek};
use zip::ZipArchive;

pub(super) const MAX_MANIFEST: u64 = 1024 * 1024;

pub(super) fn manifest<R: Read + Seek>(
    jar: &mut ZipArchive<R>,
    name: &str,
) -> Result<String, String> {
    let entry = jar
        .by_name(name)
        .map_err(|_| format!("В .jar не найден {name}"))?;
    if entry.size() > MAX_MANIFEST {
        return Err(format!("Слишком большой {name}"));
    }
    let mut text = String::new();
    entry
        .take(MAX_MANIFEST + 1)
        .read_to_string(&mut text)
        .map_err(|e| format!("Не прочитать {name}: {e}"))?;
    if text.len() as u64 > MAX_MANIFEST {
        return Err(format!("Слишком большой {name}"));
    }
    Ok(text)
}

pub(super) fn read_mod_json<R: Read + Seek>(
    jar: &mut ZipArchive<R>,
    name: &str,
) -> Result<Value, String> {
    let text = manifest(jar, name)?;
    parse_mod_json(&text).map_err(|e| format!("Некорректный {name}: {e}"))
}

fn parse_mod_json(text: &str) -> serde_json::Result<Value> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    serde_json::from_str(text).or_else(|original| {
        // Some published mods have literal line breaks in quoted descriptions
        // after build-time resource expansion. Escape only raw controls inside
        // strings, preserving the value, existing escapes and JSON structure.
        let (mut quoted, mut escaped) = (false, false);
        let mut repaired = String::new();
        let mut start = 0;
        for (i, byte) in text.bytes().enumerate() {
            if escaped {
                escaped = false;
                continue;
            }
            match byte {
                b'"' => quoted = !quoted,
                b'\\' if quoted => escaped = true,
                0..=0x1f if quoted => {
                    repaired.push_str(&text[start..i]);
                    write!(repaired, "\\u{byte:04x}").expect("writing to a String cannot fail");
                    start = i + 1;
                }
                _ => (),
            }
        }
        if start == 0 {
            return Err(original);
        }
        repaired.push_str(&text[start..]);
        serde_json::from_str(&repaired)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_control_characters_unicode_and_existing_escapes_in_quoted_values() {
        let text = concat!(
            "\u{feff}{\r\n",
            r#""description":"Край \"The End\"; literal \\n; backslash \\"#,
            "\r\n\t\0\x1f",
            r#"остров","environment":"server"}"#,
        );
        let parsed = parse_mod_json(text).unwrap();
        assert_eq!(
            parsed["description"],
            "Край \"The End\"; literal \\n; backslash \\\r\n\t\0\x1fостров"
        );
        assert_eq!(parsed["environment"], "server");
        // Already-valid escaped descriptions give the same values on the strict path.
        assert_eq!(parse_mod_json(&parsed.to_string()).unwrap(), parsed);
    }

    #[test]
    fn does_not_relax_structure_or_turn_invalid_escapes_into_valid_json() {
        for broken in [
            "{\"desc\":\"one\ntwo\",\x00\"environment\":\"server\"}",
            "{\"desc\":\"one\ntwo\" \"environment\":\"server\"}",
            "{\"desc\":\"dangling\nstring}",
            "{\"desc\":\"invalid\\\n\"}",
        ] {
            assert!(parse_mod_json(broken).is_err(), "accepted {broken:?}");
        }
    }
}
