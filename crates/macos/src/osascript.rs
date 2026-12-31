//! Running AppleScript through `osascript`, and quoting strings for it.
//! Platform-independent so the quoting is unit-tested everywhere.

use std::process::Command;

/// Quotes a string as an AppleScript string literal.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' | '\r' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OsaError {
    /// -128: the user pressed Cancel.
    Cancelled,
    /// -1743: Automation permission denied for the target app.
    NotPermitted,
    Other(String),
}

/// Runs a script and returns its trimmed stdout.
pub fn run(script: &str) -> Result<String, OsaError> {
    let o = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(script)
        .output()
        .map_err(|e| OsaError::Other(e.to_string()))?;
    if o.status.success() {
        return Ok(String::from_utf8_lossy(&o.stdout).trim().to_string());
    }
    let err = String::from_utf8_lossy(&o.stderr).to_string();
    Err(classify(&err))
}

pub fn classify(stderr: &str) -> OsaError {
    if stderr.contains("(-128)") {
        OsaError::Cancelled
    } else if stderr.contains("(-1743)") || stderr.contains("Not authorized to send Apple events") {
        OsaError::NotPermitted
    } else {
        OsaError::Other(stderr.lines().last().unwrap_or("").trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(quote(r#"a "b" \c"#), r#""a \"b\" \\c""#);
        assert_eq!(quote("x\ny"), "\"x y\"");
    }

    #[test]
    fn classify_errors() {
        assert_eq!(
            classify("execution error: User canceled. (-128)"),
            OsaError::Cancelled
        );
        assert_eq!(
            classify("execution error: Not authorized to send Apple events to Orion. (-1743)"),
            OsaError::NotPermitted
        );
    }
}
