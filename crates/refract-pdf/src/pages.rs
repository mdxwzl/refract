//! Page-range syntax: `1-3,5,7-` (a trailing `-` runs to the last page, a leading `-3` means `1-3`).

use refract_core::{Error, Result};

fn bad(msg: String) -> Error {
    Error::InvalidOption { key: "pages".into(), message: msg }
}

fn number(s: &str, total: u32) -> Result<u32> {
    let n: u32 = s.trim().parse().map_err(|_| bad(format!("'{}' is not a page number", s.trim())))?;
    if n == 0 || n > total {
        return Err(bad(format!(
            "page {n} is out of range (the document has {total} page{})",
            if total == 1 { "" } else { "s" }
        )));
    }
    Ok(n)
}

/// Each comma-separated part as its own group of pages (in the order written).
pub fn parse_groups(spec: &str, total: u32) -> Result<Vec<Vec<u32>>> {
    let mut groups = Vec::new();
    for part in spec.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()) {
        let group: Vec<u32> = match part.split_once('-') {
            None => vec![number(part, total)?],
            Some((a, b)) => {
                let (a, b) = (a.trim(), b.trim());
                let from = if a.is_empty() { 1 } else { number(a, total)? };
                let to = if b.is_empty() { total } else { number(b, total)? };
                if from > to {
                    return Err(bad(format!("range {from}-{to} runs backwards")));
                }
                (from..=to).collect()
            }
        };
        groups.push(group);
    }
    if groups.is_empty() {
        return Err(bad("enter at least one page, e.g. 1-3,5".into()));
    }
    Ok(groups)
}

/// All pages named by `spec`, in the order written, without repeats.
pub fn parse_pages(spec: &str, total: u32) -> Result<Vec<u32>> {
    let mut seen = std::collections::HashSet::new();
    Ok(parse_groups(spec, total)?.into_iter().flatten().filter(|p| seen.insert(*p)).collect())
}

/// Compact text for page numbers: `[1,2,3,5]` -> `1-3,5`.
pub fn format_pages(pages: &[u32]) -> String {
    let mut sorted: Vec<u32> = pages.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sorted.len() {
        let mut j = i;
        while j + 1 < sorted.len() && sorted[j + 1] == sorted[j] + 1 {
            j += 1;
        }
        parts.push(if j > i { format!("{}-{}", sorted[i], sorted[j]) } else { sorted[i].to_string() });
        i = j + 1;
    }
    parts.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(parse_pages("1-3,5,7-", 9).unwrap(), vec![1, 2, 3, 5, 7, 8, 9]);
        assert_eq!(parse_pages("-2, 4", 5).unwrap(), vec![1, 2, 4]);
        assert_eq!(parse_pages("3,1,3", 5).unwrap(), vec![3, 1]);
        assert_eq!(parse_groups("1-2,4", 5).unwrap(), vec![vec![1, 2], vec![4]]);
        assert_eq!(format_pages(&[8, 1, 2, 3, 5, 6]), "1-3,5-6,8");
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse_pages("0", 5).is_err());
        assert!(parse_pages("6", 5).is_err());
        assert!(parse_pages("4-2", 5).is_err());
        assert!(parse_pages("a", 5).is_err());
        assert!(parse_pages("  ", 5).is_err());
        assert!(parse_pages("1-9", 5).is_err());
    }
}
