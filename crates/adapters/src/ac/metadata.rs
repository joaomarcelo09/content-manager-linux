use super::files::Directory;
use cm_domain::content::{Problem, Source, Warning};
use serde_json::Value;
use std::io::Read;

pub(super) const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_DEPTH: usize = 64;

fn check_depth(bytes: &[u8]) -> Result<(), Problem> {
    let mut depth: usize = 0;
    let mut quoted = false;
    let mut escaped = false;
    for &byte in bytes {
        if escaped {
            escaped = false;
        } else if quoted && byte == b'\\' {
            escaped = true;
        } else if byte == b'"' {
            quoted = !quoted;
        } else if !quoted {
            match byte {
                b'{' | b'[' => {
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return Err(Problem::TooDeep);
                    }
                }
                b'}' | b']' => depth = depth.checked_sub(1).ok_or(Problem::Malformed)?,
                _ => {}
            }
        }
    }
    Ok(())
}

pub(super) fn read(dir: &Directory, file: &str, field: &str) -> Result<String, Problem> {
    let mut bytes = Vec::new();
    dir.regular(file)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Problem::Inaccessible)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Problem::TooLarge);
    }
    check_depth(&bytes)?;
    let json: Value = serde_json::from_slice(&bytes).map_err(|_| Problem::Malformed)?;
    let object = json.as_object().ok_or(Problem::Malformed)?;
    let name = object
        .get(field)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or(Problem::MissingName)?;
    Ok(name.to_owned())
}

pub(super) fn display(
    result: Result<String, Problem>,
    fallback: &str,
    warnings: &mut Vec<Warning>,
) -> String {
    result.unwrap_or_else(|problem| {
        warnings.push(Warning {
            source: Source::Metadata,
            problem,
        });
        fallback.to_owned()
    })
}
