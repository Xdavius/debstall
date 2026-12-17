// SPDX-License-Identifier: GPL-3.0-or-later

//! Resolve recipe task limits against the target's native nproc result.

use rust_i18n::t;
use serde::{Deserialize, Serialize};
use std::{fmt, path::Path, process::Stdio};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NprocLimit {
    Number(i64),
    Expression(String),
}

impl fmt::Display for NprocLimit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(value) => write!(formatter, "{value}"),
            Self::Expression(value) => formatter.write_str(value),
        }
    }
}

impl NprocLimit {
    pub fn resolve(&self, available: usize) -> Result<usize, String> {
        let invalid = || t!("parallelism.limit").into_owned();
        let available = available.max(1);
        let result = match self {
            Self::Number(value) => usize::try_from((*value).max(1)).map_err(|_| invalid())?,
            Self::Expression(value) => {
                let (operator, number) = match value.as_bytes().first() {
                    Some(b'-') => ('-', &value[1..]),
                    Some(b':') => (':', &value[1..]),
                    _ => ('=', value.as_str()),
                };
                if number.is_empty() || !number.bytes().all(|c| c.is_ascii_digit()) {
                    return Err(invalid());
                }
                let number = number.parse::<usize>().map_err(|_| invalid())?;
                match operator {
                    '-' => available.saturating_sub(number),
                    ':' => available.checked_div(number).unwrap_or(1),
                    _ => number,
                }
            }
        };
        Ok(result.max(1))
    }
}

pub(crate) fn target_nproc(root: &Path) -> Result<usize, String> {
    let output = crate::engine::target(root, "/usr/bin/nproc")
        .stdout(Stdio::piped())
        .output()
        .map_err(|error| t!("parallelism.detect", error = error).into_owned())?;
    if !output.status.success() {
        return Err(t!("parallelism.detect", error = output.status).into_owned());
    }
    let result = String::from_utf8_lossy(&output.stdout);
    result
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| t!("parallelism.detect", error = "invalid nproc output").into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_accept_arbitrary_counts_subtractions_and_integer_divisions() {
        for (available, expression, expected) in [
            (12, "4", 4),
            (32, "11", 11),
            (2, "17", 17),
            (12, "-2", 10),
            (32, "-7", 25),
            (12, "-0", 12),
            (12, ":2", 6),
            (17, ":3", 5),
            (37, ":7", 5),
            (1, "-2", 1),
            (12, "-12", 1),
            (12, "-99", 1),
            (1, ":9", 1),
            (12, ":99", 1),
            (12, ":0", 1),
            (12, "0", 1),
        ] {
            assert_eq!(
                NprocLimit::Expression(expression.into())
                    .resolve(available)
                    .unwrap(),
                expected,
                "{available}: {expression}"
            );
        }
        for number in [i64::MIN, -9, 0, 1, 23] {
            assert_eq!(
                NprocLimit::Number(number).resolve(12).unwrap(),
                number.max(1) as usize
            );
        }
        for expression in [
            "",
            "-",
            ":",
            "all",
            "1.5",
            " 4",
            "4 ",
            "1+2",
            "-2:3",
            "$(nproc)",
            "999999999999999999999999999999",
        ] {
            assert!(
                NprocLimit::Expression(expression.into())
                    .resolve(12)
                    .is_err(),
                "{expression}"
            );
        }
    }
}
