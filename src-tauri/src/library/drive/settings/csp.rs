use super::*;
use serde::Serialize;
const CATALOG: &str = include_str!("csp-3465.txt");
#[derive(Serialize)]
pub(super) struct Control {
    default: &'static str,
    spec: &'static str,
    description: String,
    hint: String,
}
impl Control {
    pub(super) fn accepts(&self, value: &str) -> bool {
        if value.is_empty()
            || value.len() > 20
            || !value
                .bytes()
                .all(|b| b.is_ascii_digit() || b".-".contains(&b))
        {
            return false;
        }
        if !self.spec.contains(':') {
            return self.spec.split(',').any(|v| v == value);
        }
        let Ok(n) = value.parse::<f64>() else {
            return false;
        };
        let range = self
            .spec
            .split(':')
            .filter_map(|v| v.parse::<f64>().ok())
            .collect::<Vec<_>>();
        matches!(range.as_slice(),[low,high,step] if (*low..=*high).contains(&n) && (*step==0. || ((n-low)/step-((n-low)/step).round()).abs()<1e-7))
    }
}
pub(super) fn controls(file: &str, bytes: &[u8]) -> Result<BTreeMap<&'static str, Control>> {
    let mut controls = BTreeMap::new();
    for row in CATALOG.lines() {
        let mut fields = row.split_whitespace();
        if fields.next() != file.strip_suffix(".ini") {
            continue;
        }
        let key = fields.next().ok_or(INVALID)?;
        let default = fields.next().ok_or(INVALID)?;
        let spec = fields.next().ok_or(INVALID)?;
        controls.insert(
            key,
            Control {
                default,
                spec,
                description: String::new(),
                hint: String::new(),
            },
        );
    }
    let mut section = String::new();
    for line in std::str::from_utf8(bytes)
        .map_err(|_| INVALID)?
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
    {
        if let Some(header) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = header.to_ascii_uppercase();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let id = format!("{section}.{}", key.trim().to_ascii_uppercase());
        if let Some(field) = controls.get_mut(id.as_str()) {
            let mut comments = value.split(';').skip(1).map(str::trim);
            field.description = comments.next().unwrap_or("").chars().take(320).collect();
            field.hint = comments
                .take(3)
                .collect::<Vec<_>>()
                .join(" · ")
                .chars()
                .take(260)
                .collect();
        }
    }
    Ok(controls)
}
#[test]
fn all_defaults_valid_and_numeric_only() {
    let mut seen = HashSet::new();
    for row in CATALOG.lines() {
        let mut parts = row.split_whitespace();
        let name = parts.next().unwrap();
        let key = parts.next().unwrap();
        assert!(seen.insert((name, key)));
        let fields = controls(&format!("{name}.ini"), b"").unwrap();
        let field = &fields[key];
        assert!(field.accepts(field.default), "{row}");
        for bad in ["1\nFOO=1", "NaN", "inf", "999999999999999999999", ""] {
            assert!(!field.accepts(bad))
        }
    }
}
#[test]
#[ignore = "Read-only compatibility check with a supplied local CSP config folder"]
fn installed_catalog() {
    let folder = std::env::var_os("CM_CSP_TEST_DIR").unwrap();
    let modules = CATALOG
        .lines()
        .map(|row| row.split_once(' ').unwrap().0)
        .collect::<HashSet<_>>();
    for name in modules {
        let file = format!("{name}.ini");
        let bytes = fs::read(Path::new(&folder).join(&file)).unwrap();
        let controls = controls(&file, &bytes).unwrap();
        let ids = controls.keys().copied().collect::<Vec<_>>();
        let (values, unchanged) =
            edit(&bytes, &ids, &Values::new()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(values.len(), controls.len(), "{name}");
        assert!(bytes == unchanged);
        for (id, field) in controls {
            assert!(field.accepts(&values[id]), "{name} {id}")
        }
    }
}
