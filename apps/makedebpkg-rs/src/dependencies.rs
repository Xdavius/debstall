// SPDX-License-Identifier: GPL-3.0-or-later

//! Parse recipe relations and normalize them to Debian control syntax.
//! APT remains responsible for dependency resolution and version selection.

use std::fmt;

use rust_i18n::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Less,
    LessOrEqual,
    Equal,
    GreaterOrEqual,
    Greater,
}

impl fmt::Display for Operator {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Less => "<<",
            Self::LessOrEqual => "<=",
            Self::Equal => "=",
            Self::GreaterOrEqual => ">=",
            Self::Greater => ">>",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    pub name: String,
    pub architecture: Option<String>,
    pub constraint: Option<(Operator, String)>,
}

impl fmt::Display for Dependency {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.name)?;
        if let Some(architecture) = &self.architecture {
            write!(out, ":{architecture}")?;
        }
        if let Some((operator, version)) = &self.constraint {
            write!(out, " ({operator} {version})")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relation {
    pub alternatives: Vec<Dependency>,
}

impl fmt::Display for Relation {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, dependency) in self.alternatives.iter().enumerate() {
            if index != 0 {
                out.write_str(" | ")?;
            }
            write!(out, "{dependency}")?;
        }
        Ok(())
    }
}

impl Relation {
    /// Each recipe array entry is one relation. Commas and build profiles
    /// are deliberately outside the currently supported recipe syntax.
    pub fn parse(field: &str, value: &str) -> Result<Self, String> {
        let error = || t!("dependency.invalid", field = field, value = value).into_owned();
        if value.is_empty() || value.chars().any(char::is_control) {
            return Err(error());
        }
        let alternatives: Vec<_> = value
            .split('|')
            .map(|part| parse_dependency(part.trim()).ok_or_else(error))
            .collect::<Result<_, _>>()?;
        let allows_alternatives =
            matches!(field, "depends" | "makedepends" | "recommends" | "suggests")
                || field.ends_with(".depends");
        if alternatives.len() > 1 && !allows_alternatives {
            return Err(t!("dependency.alternatives", field = field).into_owned());
        }
        if field == "provides"
            && alternatives.iter().any(|dependency| {
                dependency
                    .constraint
                    .as_ref()
                    .is_some_and(|(op, _)| *op != Operator::Equal)
            })
        {
            return Err(t!("dependency.provides").into_owned());
        }
        Ok(Self { alternatives })
    }
}

fn parse_dependency(value: &str) -> Option<Dependency> {
    let end = value
        .find(|c: char| c.is_whitespace() || "(<=>".contains(c))
        .unwrap_or(value.len());
    let name = &value[..end];
    let mut parts = name.split(':');
    let name = parts.next()?;
    if !package_name(name) {
        return None;
    }
    let architecture = parts.next();
    if parts.next().is_some()
        || architecture.is_some_and(|arch| !crate::config::valid_target(arch) || arch == "all")
    {
        return None;
    }
    let remainder = value[end..].trim();
    let constraint = if remainder.is_empty() {
        None
    } else {
        let parenthesized = remainder.starts_with('(');
        let remainder = if parenthesized {
            remainder.strip_prefix('(')?.strip_suffix(')')?.trim()
        } else {
            remainder
        };
        let (token, operator) = [
            ("<<", Operator::Less),
            ("<=", Operator::LessOrEqual),
            (">>", Operator::Greater),
            (">=", Operator::GreaterOrEqual),
            ("=", Operator::Equal),
            ("<", Operator::Less),
            (">", Operator::Greater),
        ]
        .into_iter()
        .find(|(token, _)| remainder.starts_with(token))?;
        if parenthesized && matches!(token, "<" | ">") {
            return None;
        }
        let version = remainder[token.len()..].trim();
        if !valid_version(version) {
            return None;
        }
        Some((operator, version.into()))
    };
    Some(Dependency {
        name: name.into(),
        architecture: architecture.map(String::from),
        constraint,
    })
}

pub fn package_name(name: &str) -> bool {
    name.len() >= 2
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"+.-".contains(&c))
}

/// Check version syntax without interpreting or comparing Debian versions.
pub fn valid_version(version: &str) -> bool {
    let version = if let Some((epoch, rest)) = version.split_once(':') {
        if epoch.is_empty() || !epoch.bytes().all(|c| c.is_ascii_digit()) {
            return false;
        }
        rest
    } else {
        version
    };
    let upstream = if let Some((upstream, revision)) = version.rsplit_once('-') {
        if revision.is_empty()
            || !revision
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"+.~".contains(&c))
        {
            return false;
        }
        upstream
    } else {
        version
    };
    !upstream.is_empty()
        && upstream.as_bytes()[0].is_ascii_digit()
        && upstream
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".+:~-".contains(&c))
}
