// SPDX-License-Identifier: GPL-3.0-or-later

//! Bounded, filesystem-independent Bash word expansion for static metadata.

use crate::{pacscript::Value, pacscript_context::glob};
use rust_i18n::t;
use std::collections::BTreeMap;
type Variables = BTreeMap<String, Value>;

// Operators interpret patterns themselves; pathname expansion must not run.
fn operand(word: &str, vars: &Variables) -> Result<String, String> {
    literal_mode(word, vars, true)
}

fn variable(expression: &str, vars: &Variables) -> Result<Option<String>, String> {
    if let Some((name, index)) = expression.strip_suffix(']').and_then(|v| v.split_once('[')) {
        let index = index
            .parse::<usize>()
            .map_err(|_| t!("pacscript.array_index").into_owned())?;
        return Ok(vars.get(name).and_then(|v| v.values().get(index).cloned()));
    }
    Ok(vars
        .get(expression)
        .map(|v| v.values().first().cloned().unwrap_or_default()))
}

fn parameter(expression: &str, vars: &Variables) -> Result<String, String> {
    if let Some(name) = expression.strip_prefix('#') {
        if let Some(name) = name
            .strip_suffix("[@]")
            .or_else(|| name.strip_suffix("[*]"))
        {
            return Ok(vars.get(name).map_or(0, |v| v.values().len()).to_string());
        }
        return Ok(variable(name, vars)?
            .unwrap_or_default()
            .chars()
            .count()
            .to_string());
    }
    let end = expression
        .char_indices()
        .find(|(_, c)| !c.is_ascii_alphanumeric() && *c != '_')
        .map(|(i, _)| i)
        .unwrap_or(expression.len());
    if end == 0 {
        return Err(t!("pacscript.expansion", value = expression).into_owned());
    }
    let mut name_end = end;
    if expression[end..].starts_with('[') {
        name_end = expression[end..]
            .find(']')
            .map(|i| end + i + 1)
            .ok_or_else(|| t!("pacscript.array_index").into_owned())?;
    }
    let name = &expression[..name_end];
    let tail = &expression[name_end..];
    let current = variable(name, vars)?;
    if tail.is_empty() {
        return current.ok_or_else(|| t!("pacscript.expansion", value = expression).into_owned());
    }
    for (operator, empty_is_unset, alternate) in [
        (":-", true, false),
        ("-", false, false),
        (":+", true, true),
        ("+", false, true),
    ] {
        if let Some(fallback) = tail.strip_prefix(operator) {
            let set = current
                .as_ref()
                .is_some_and(|s| !empty_is_unset || !s.is_empty());
            return if alternate {
                if set {
                    literal(fallback, vars)
                } else {
                    Ok(String::new())
                }
            } else if set {
                Ok(current.unwrap())
            } else {
                literal(fallback, vars)
            };
        }
    }
    let value =
        current.ok_or_else(|| t!("pacscript.expansion", value = expression).into_owned())?;
    for (operator, prefix, longest) in [
        ("##", true, true),
        ("#", true, false),
        ("%%", false, true),
        ("%", false, false),
    ] {
        if let Some(pattern) = tail.strip_prefix(operator) {
            if pattern.contains(['\'', '"', '\\']) {
                return Err(t!("pacscript.expansion", value = expression).into_owned());
            }
            let pattern = operand(pattern, vars)?;
            let chars: Vec<_> = value.chars().collect();
            let indices: Box<dyn Iterator<Item = usize>> = if longest {
                Box::new((0..=chars.len()).rev())
            } else {
                Box::new(0..=chars.len())
            };
            for count in indices {
                let piece: String = if prefix {
                    chars[..count].iter().collect()
                } else {
                    chars[chars.len() - count..].iter().collect()
                };
                if glob(&pattern, &piece) {
                    return Ok(if prefix {
                        chars[count..].iter().collect()
                    } else {
                        chars[..chars.len() - count].iter().collect()
                    });
                }
            }
            return Ok(value);
        }
    }
    if let Some(replacement) = tail.strip_prefix('/') {
        let (all, replacement) = replacement
            .strip_prefix('/')
            .map_or((false, replacement), |s| (true, s));
        let (pattern, replacement) = replacement.split_once('/').unwrap_or((replacement, ""));
        if pattern.contains(['\'', '"', '\\']) || replacement.contains('&') {
            return Err(t!("pacscript.expansion", value = expression).into_owned());
        }
        let (prefix, suffix, pattern) = match pattern.as_bytes().first() {
            Some(b'#') => (true, false, &pattern[1..]),
            Some(b'%') => (false, true, &pattern[1..]),
            _ => (false, false, pattern),
        };
        let pattern = operand(pattern, vars)?;
        let replacement = operand(replacement, vars)?;
        if pattern.is_empty() {
            return Err(t!("pacscript.expansion", value = expression).into_owned());
        }
        let chars: Vec<_> = value.chars().collect();
        let mut result = String::new();
        let mut cursor = 0;
        let mut replaced = false;
        while cursor < chars.len() {
            let matched = if (!replaced || all) && (!prefix || cursor == 0) {
                (cursor + 1..=chars.len()).rev().find(|end| {
                    (!suffix || *end == chars.len())
                        && glob(&pattern, &chars[cursor..*end].iter().collect::<String>())
                })
            } else {
                None
            };
            if let Some(end) = matched {
                result.push_str(&replacement);
                cursor = end;
                replaced = true;
            } else {
                result.push(chars[cursor]);
                cursor += 1;
            }
        }
        return Ok(result);
    }
    match tail {
        ",," => return Ok(value.to_lowercase()),
        "^^" => return Ok(value.to_uppercase()),
        "," | "^" => {
            let mut chars = value.chars();
            return Ok(chars
                .next()
                .map(|c| {
                    if tail == "," {
                        c.to_lowercase().collect::<String>()
                    } else {
                        c.to_uppercase().collect()
                    }
                })
                .unwrap_or_default()
                + chars.as_str());
        }
        _ => {}
    }
    if let Some(offset) = tail.strip_prefix(':') {
        let (offset, length) = offset
            .split_once(':')
            .map_or((offset, None), |(a, b)| (a, Some(b)));
        let offset = offset
            .trim()
            .parse::<i64>()
            .map_err(|_| t!("pacscript.expansion", value = expression).into_owned())?;
        let chars: Vec<_> = value.chars().collect();
        let start = if offset < 0 {
            (chars.len() as i64 + offset).max(0) as usize
        } else {
            (offset as usize).min(chars.len())
        };
        let end = match length {
            Some(length) => {
                let length = length
                    .trim()
                    .parse::<i64>()
                    .map_err(|_| t!("pacscript.expansion", value = expression).into_owned())?;
                if length < 0 {
                    (chars.len() as i64 + length).max(start as i64) as usize
                } else {
                    start.saturating_add(length as usize).min(chars.len())
                }
            }
            None => chars.len(),
        };
        return Ok(chars[start..end].iter().collect());
    }
    Err(t!("pacscript.expansion", value = expression).into_owned())
}

pub(crate) fn literal(word: &str, vars: &Variables) -> Result<String, String> {
    literal_mode(word, vars, false)
}

fn literal_mode(word: &str, vars: &Variables, pattern: bool) -> Result<String, String> {
    let mut result = String::new();
    let mut chars = word.chars().peekable();
    let mut quote = None;
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' if quote.is_none() => quote = Some(c),
            c if Some(c) == quote => quote = None,
            '\\' if quote != Some('\'') => {
                let c = chars
                    .next()
                    .ok_or_else(|| t!("pacscript.escape").into_owned())?;
                if quote == Some('"') && !matches!(c, '$' | '`' | '"' | '\\' | '\n') {
                    result.push('\\');
                }
                if c != '\n' {
                    result.push(c);
                }
            }
            '$' if quote != Some('\'') => {
                let mut expression = String::new();
                if chars.peek() == Some(&'{') {
                    chars.next();
                    let mut depth = 1;
                    loop {
                        match chars.next() {
                            Some('{') => {
                                depth += 1;
                                expression.push('{');
                            }
                            Some('}') => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                                expression.push('}');
                            }
                            Some(c) => expression.push(c),
                            None => return Err(t!("pacscript.unclosed_expansion").into_owned()),
                        }
                    }
                } else {
                    while chars
                        .peek()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
                    {
                        expression.push(chars.next().unwrap());
                    }
                }
                result.push_str(&parameter(&expression, vars)?);
            }
            '`' if quote != Some('\'') => return Err(t!("pacscript.command_metadata").into_owned()),
            '*' | '?' | '[' | ']' | '{' | '}' | '~' if quote.is_none() && !pattern => {
                return Err(t!("pacscript.filesystem_expansion").into_owned());
            }
            c => result.push(c),
        }
        if result.len() > 1024 * 1024 {
            return Err(t!("pacscript.expansion_limit").into_owned());
        }
    }
    if quote.is_some() {
        return Err(t!("pacscript.unclosed_quote").into_owned());
    }
    if result.chars().any(|c| c == '\0' || c == '\r') {
        return Err(t!("pacscript.metadata_character").into_owned());
    }
    Ok(result)
}

pub(crate) fn array_word(word: &str, vars: &Variables) -> Result<Vec<String>, String> {
    let unquoted = word
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(word);
    if let Some(name) = unquoted
        .strip_prefix("${")
        .and_then(|v| v.strip_suffix("[@]}"))
    {
        let values = vars
            .get(name)
            .map(Value::values)
            .ok_or_else(|| t!("pacscript.expansion", value = name).into_owned())?;
        if unquoted == word
            && values.iter().any(|value| {
                value
                    .chars()
                    .any(|c| c.is_ascii_whitespace() || "*?[]".contains(c))
            })
        {
            return Err(t!("pacscript.array_quote").into_owned());
        }
        return Ok(values);
    }
    let value = literal(word, vars)?;
    let mut quote = None;
    let mut escaped = false;
    let mut unquoted_expansion = false;
    for c in word.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if quote != Some('\'') => escaped = true,
            '\'' | '"' if quote.is_none() => quote = Some(c),
            c if Some(c) == quote => quote = None,
            '$' if quote.is_none() => unquoted_expansion = true,
            _ => {}
        }
    }
    if unquoted_expansion
        && value
            .chars()
            .any(|c| c.is_ascii_whitespace() || "*?[]".contains(c))
    {
        return Err(t!("pacscript.array_quote").into_owned());
    }
    if unquoted_expansion && value.is_empty() && !word.contains(['\'', '"']) {
        return Ok(Vec::new());
    }
    Ok(vec![value])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_expansions_handle_paths_arrays_defaults_and_unicode_without_shell() {
        let vars = BTreeMap::from([
            (
                "path".into(),
                Value::Scalar("project/src/file.tar.gz".into()),
            ),
            ("word".into(), Value::Scalar("Écho-world-world".into())),
            ("empty".into(), Value::Scalar(String::new())),
            (
                "items".into(),
                Value::Array(vec!["a b".into(), "second".into()]),
            ),
        ]);
        for (input, expected) in [
            ("${path##*/}", "file.tar.gz"),
            ("${path#*/}", "src/file.tar.gz"),
            ("${path%.*}", "project/src/file.tar"),
            ("${path%%.*}", "project/src/file"),
            ("${word//world/test}", "Écho-test-test"),
            ("${word/world/test}", "Écho-test-world"),
            ("${word/#Écho/Hello}", "Hello-world-world"),
            ("${word/%world/test}", "Écho-world-test"),
            ("${word,,}", "écho-world-world"),
            ("${word^^}", "ÉCHO-WORLD-WORLD"),
            ("${word:1:3}", "cho"),
            ("${word: -5}", "world"),
            ("${items[1]}", "second"),
            ("${#items[@]}", "2"),
            ("${#word}", "16"),
            ("${missing:-${path##*/}}", "file.tar.gz"),
            ("${empty-fallback}", ""),
            ("${empty:-fallback}", "fallback"),
            ("${path:+present}", "present"),
        ] {
            assert_eq!(literal(input, &vars).unwrap(), expected, "{input}");
        }
        assert_eq!(
            array_word("\"${items[@]}\"", &vars).unwrap(),
            ["a b", "second"]
        );
        assert!(array_word("${items[@]}", &vars).is_err());
        assert!(array_word("${items[0]}", &vars).is_err());
        for word in [
            "$(touch forbidden)",
            "${missing}",
            "${items[$(id)]}",
            "*.tar",
            "${path@P}",
        ] {
            assert!(literal(word, &vars).is_err(), "{word}");
        }
    }
}
