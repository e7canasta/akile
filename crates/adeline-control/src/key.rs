use std::fmt;
use std::sync::Arc;

/// A key expression for matching hierarchical keys.
///
/// Segments are separated by `/`. Wildcards:
/// - `*` matches exactly one segment
/// - `**` matches zero or more segments (only at the end)
///
/// Examples matching `adeline/v1/streams/paddle/status`:
/// - `adeline/v1/streams/paddle/status` — exact
/// - `adeline/v1/streams/*/status` — single wildcard
/// - `adeline/v1/streams/**` — multi wildcard
/// - `adeline/v1/**` — multi wildcard
/// - `adeline/**/status` — NOT supported (multi wildcard only at end)
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyExpr {
    raw: Arc<str>,
    segments: Vec<Segment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Segment {
    Exact(Arc<str>),
    SingleWildcard,
    MultiWildcard,
}

#[derive(Debug, thiserror::Error)]
pub enum KeyExprError {
    #[error("empty key expression")]
    Empty,
    #[error("multi-wildcard `**` must be at the end")]
    MultiWildcardNotAtEnd,
}

impl KeyExpr {
    pub fn new(pattern: &str) -> Result<Self, KeyExprError> {
        if pattern.is_empty() {
            return Err(KeyExprError::Empty);
        }

        let segments: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
        if segments.is_empty() {
            return Err(KeyExprError::Empty);
        }

        let mut parsed = Vec::with_capacity(segments.len());
        for (i, seg) in segments.iter().enumerate() {
            let s = match *seg {
                "**" => {
                    if i != segments.len() - 1 {
                        return Err(KeyExprError::MultiWildcardNotAtEnd);
                    }
                    Segment::MultiWildcard
                }
                "*" => Segment::SingleWildcard,
                _ => Segment::Exact(Arc::from(*seg)),
            };
            parsed.push(s);
        }

        Ok(KeyExpr {
            raw: Arc::from(pattern),
            segments: parsed,
        })
    }

    pub fn as_str(&self) -> &str {
        &self.raw
    }

    /// Check if an exact key matches this expression.
    pub fn matches(&self, key: &str) -> bool {
        let key_segs: Vec<&str> = key.split('/').filter(|s| !s.is_empty()).collect();

        if key_segs.is_empty() {
            return false;
        }

        let mut ki = 0;
        let mut ei = 0;

        while ei < self.segments.len() {
            match &self.segments[ei] {
                Segment::MultiWildcard => {
                    // ** matches everything remaining, including zero segments
                    return true;
                }
                Segment::SingleWildcard => {
                    if ki >= key_segs.len() {
                        return false;
                    }
                    ki += 1;
                    ei += 1;
                }
                Segment::Exact(seg) => {
                    if ki >= key_segs.len() || key_segs[ki] != seg.as_ref() {
                        return false;
                    }
                    ki += 1;
                    ei += 1;
                }
            }
        }

        ki == key_segs.len()
    }
}

impl fmt::Display for KeyExpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.raw)
    }
}

impl TryFrom<&str> for KeyExpr {
    type Error = KeyExprError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        KeyExpr::new(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(expr: &str, key: &str) -> bool {
        KeyExpr::new(expr).unwrap().matches(key)
    }

    #[test]
    fn exact_match() {
        assert!(matches("a/b/c", "a/b/c"));
        assert!(!matches("a/b/c", "a/b/d"));
    }

    #[test]
    fn single_wildcard() {
        assert!(matches("a/*/c", "a/b/c"));
        assert!(matches("a/*/c", "a/x/c"));
        assert!(!matches("a/*/c", "a/b/d"));
        assert!(!matches("a/*/c", "a/b/c/d"));
    }

    #[test]
    fn multi_wildcard() {
        assert!(matches("a/**", "a/b/c"));
        assert!(matches("a/**", "a/b"));
        assert!(matches("a/**", "a"));
        assert!(!matches("a/**", "x/b/c"));
    }

    #[test]
    fn stream_keys() {
        assert!(matches(
            "adeline/v1/streams/*/status",
            "adeline/v1/streams/paddle/status"
        ));
        assert!(matches(
            "adeline/v1/streams/**",
            "adeline/v1/streams/paddle/status"
        ));
        assert!(matches(
            "adeline/v1/streams/**",
            "adeline/v1/streams/paddle/stats/frames"
        ));
    }

    #[test]
    fn rejected_multi_wildcard_mid() {
        assert!(KeyExpr::new("a/**/c").is_err());
    }

    #[test]
    fn rejected_empty() {
        assert!(KeyExpr::new("").is_err());
    }

    #[test]
    fn rejected_multi_wildcard_mid_pattern() {
        assert!(KeyExpr::new("a/**/b").is_err());
    }

    #[test]
    fn display_roundtrip() {
        let expr = KeyExpr::new("adeline/v1/streams/*/status").unwrap();
        assert_eq!(expr.to_string(), "adeline/v1/streams/*/status");
    }

    #[test]
    fn try_from_str() {
        let expr: KeyExpr = "a/b/c".try_into().unwrap();
        assert_eq!(expr.to_string(), "a/b/c");
    }
}
