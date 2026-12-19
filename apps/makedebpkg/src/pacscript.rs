// SPDX-License-Identifier: GPL-3.0-or-later

//! Static Bash metadata reader. Recipe code is emitted only into target packaging.
//! Format reference: https://wiki.rhinolinux.org/dev/pacstall-101

use crate::debscript::Recipe;
use crate::pacscript_sources::source_parts;
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};
use tree_sitter::Node;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Value {
    Scalar(String),
    Array(Vec<String>),
}
impl Value {
    pub(crate) fn values(&self) -> Vec<String> {
        match self {
            Self::Scalar(s) => vec![s.clone()],
            Self::Array(a) => a.clone(),
        }
    }
    fn first(&self) -> &str {
        match self {
            Self::Scalar(s) => s,
            Self::Array(a) => a.first().map(String::as_str).unwrap_or(""),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Program {
    pub variables: BTreeMap<String, Value>,
    pub functions: BTreeMap<String, String>,
    pub packages: BTreeMap<String, BTreeMap<String, Value>>,
    #[serde(default)]
    pub resolved: Option<crate::pacscript_context::Resolved>,
}

fn text<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    &source[node.byte_range()]
}
fn error(node: Node<'_>, message: impl std::fmt::Display) -> String {
    format!("pacscript:{}: {message}", node.start_position().row + 1)
}

use crate::pacscript_values::literal;

fn assignment(
    node: Node<'_>,
    source: &str,
    variables: &mut BTreeMap<String, Value>,
) -> Result<(), String> {
    let name = node
        .child_by_field_name("name")
        .ok_or_else(|| error(node, t!("pacscript.variable_name")))?;
    let name = text(name, source);
    if ubuntu_variant(name) {
        return Ok(());
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || name.starts_with("_makedebpkg_")
    {
        return Err(error(node, t!("pacscript.variable_name")));
    }
    let value = node.child_by_field_name("value");
    let parsed = if let Some(value) = value {
        if value.kind() == "array" {
            let mut cursor = value.walk();
            let values = value
                .named_children(&mut cursor)
                .filter(|n| n.kind() != "comment")
                .map(|n| {
                    crate::pacscript_values::array_word(text(n, source), variables)
                        .map_err(|e| error(n, e))
                })
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .flatten()
                .collect();
            Value::Array(values)
        } else {
            Value::Scalar(literal(text(value, source), variables).map_err(|e| error(value, e))?)
        }
    } else {
        Value::Scalar(String::new())
    };
    let parsed = if text(node, source).starts_with(&format!("{name}+=")) {
        match (variables.get(name), parsed) {
            (None, value) => value,
            (Some(Value::Scalar(old)), Value::Scalar(new)) => Value::Scalar(old.clone() + &new),
            (Some(Value::Array(old)), Value::Array(new)) => {
                Value::Array(old.iter().cloned().chain(new).collect())
            }
            _ => return Err(error(node, t!("pacscript.append_type"))),
        }
    } else {
        parsed
    };
    variables.insert(name.into(), parsed);
    Ok(())
}

pub fn parse(source: &str) -> Result<Program, String> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_bash::LANGUAGE.into())
        .map_err(|e| e.to_string())?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| t!("pacscript.syntax").into_owned())?;
    if tree.root_node().has_error() {
        return Err(t!("pacscript.syntax").into_owned());
    }
    let mut program = Program {
        variables: BTreeMap::new(),
        functions: BTreeMap::new(),
        packages: BTreeMap::new(),
        resolved: None,
    };
    let mut cursor = tree.root_node().walk();
    let mut package_functions = Vec::new();
    let mut allowed_metadata = std::collections::BTreeSet::new();
    for node in tree.root_node().named_children(&mut cursor) {
        match node.kind() {
            "comment" => {}
            "variable_assignment" => assignment(node, source, &mut program.variables)?,
            "function_definition" => {
                let name = text(
                    node.child_by_field_name("name")
                        .ok_or_else(|| t!("pacscript.function_name").into_owned())?,
                    source,
                );
                if name.starts_with("_makedebpkg_")
                    || program
                        .functions
                        .insert(name.into(), text(node, source).into())
                        .is_some()
                {
                    return Err(error(node, t!("pacscript.function_name")));
                }
                if name == "package" || name.starts_with("package_") {
                    package_functions.push((name.to_owned(), node));
                }
            }
            _ => {
                return Err(error(node, t!("pacscript.static_scope")));
            }
        }
    }
    // Function bodies see the final global environment, even when their
    // definition precedes a later literal declaration.
    for (name, node) in package_functions {
        let mut variables = program.variables.clone();
        let body = node
            .child_by_field_name("body")
            .ok_or_else(|| t!("pacscript.function_body").into_owned())?;
        let mut cursor = body.walk();
        let mut commands = false;
        let mut metadata_spans = Vec::new();
        for child in body.named_children(&mut cursor) {
            if child.kind() == "comment" {
                continue;
            }
            if child.kind() == "variable_assignment" && !commands {
                match assignment(child, source, &mut variables) {
                    Ok(()) => {
                        allowed_metadata.insert(child.start_byte());
                        if child
                            .child_by_field_name("name")
                            .is_some_and(|n| package_metadata(text(n, source)))
                        {
                            metadata_spans.push(child.byte_range());
                        }
                    }
                    Err(message) => {
                        let name = child
                            .child_by_field_name("name")
                            .map(|n| text(n, source))
                            .unwrap_or("");
                        if package_metadata(name) {
                            return Err(message);
                        }
                        // Custom shell state is executable code, not metadata.
                        commands = true;
                    }
                }
            } else {
                commands = true;
            }
        }
        let mut function = text(node, source).to_owned();
        for span in metadata_spans.into_iter().rev() {
            function.replace_range(
                span.start - node.start_byte()..span.end - node.start_byte(),
                ":",
            );
        }
        program.functions.insert(name.clone(), function);
        program.packages.insert(name, variables);
    }
    fn check_assignments(
        node: Node<'_>,
        source: &str,
        allowed: &std::collections::BTreeSet<usize>,
    ) -> Result<(), String> {
        if node.kind() == "variable_assignment" && !allowed.contains(&node.start_byte()) {
            let name = node
                .child_by_field_name("name")
                .map(|n| text(n, source))
                .unwrap_or("");
            if package_metadata(name) {
                return Err(error(node, t!("pacscript.static_package")));
            }
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            check_assignments(child, source, allowed)?;
        }
        Ok(())
    }
    let mut cursor = tree.root_node().walk();
    for node in tree
        .root_node()
        .named_children(&mut cursor)
        .filter(|n| n.kind() == "function_definition")
    {
        check_assignments(node, source, &allowed_metadata)?;
    }
    Ok(program)
}
pub(crate) fn values(vars: &BTreeMap<String, Value>, key: &str) -> Vec<String> {
    vars.get(key).map(Value::values).unwrap_or_default()
}
fn package_metadata(name: &str) -> bool {
    if unsupported_checksum(name) {
        return true;
    }
    if name == "pacdeps"
        || name.starts_with("pacdeps_")
        || name == "mask"
        || name.starts_with("mask_")
    {
        return true;
    }
    [
        "pkgname",
        "pkgbase",
        "pkgver",
        "pkgrel",
        "epoch",
        "gives",
        "pkgdesc",
        "arch",
        "url",
        "license",
        "maintainer",
        "repology",
        "depends",
        "makedepends",
        "checkdepends",
        "optdepends",
        "source",
        "sha256sums",
        "sha512sums",
        "provides",
        "conflicts",
        "breaks",
        "replaces",
        "enhances",
        "recommends",
        "suggests",
        "priority",
        "backup",
        "autodepends",
        "extradepends",
        "extramakedepends",
    ]
    .contains(&name)
        || name == "coinstallable"
        || name.starts_with("coinstallable_")
        || crate::pacscript_context::known_variant(name)
        || [
            "custom_fields",
            "makeconflicts",
            "checkconflicts",
            "limit_kver",
        ]
        .contains(&name)
}

fn unsupported_checksum(name: &str) -> bool {
    ["sha384sums", "sha224sums", "sha1sums", "md5sums", "b2sums"]
        .iter()
        .any(|field| name == *field || name.starts_with(&format!("{field}_")))
}

/// PAC variants may name either a distribution or an unqualified release.
/// Recognize Ubuntu metadata solely to discard it; custom variables stay intact.
fn ubuntu_variant(name: &str) -> bool {
    const FIELDS: &[&str] = &[
        "source",
        "sha256sums",
        "sha512sums",
        "sha384sums",
        "sha224sums",
        "sha1sums",
        "md5sums",
        "b2sums",
        "depends",
        "makedepends",
        "checkdepends",
        "optdepends",
        "gives",
        "provides",
        "conflicts",
        "breaks",
        "replaces",
        "recommends",
        "suggests",
        "enhances",
        "pkgdesc",
        "arch",
        "url",
        "license",
        "backup",
        "repology",
        "priority",
        "pacdeps",
        "makeconflicts",
        "checkconflicts",
        "custom_fields",
        "noextract",
        "nosubmodules",
        "private_libdirs",
        "autodepends",
    ];
    const UBUNTU: &str = "ubuntu warty hoary breezy dapper edgy feisty gutsy hardy intrepid jaunty karmic lucid maverick natty oneiric precise quantal raring saucy trusty utopic vivid wily xenial yakkety zesty artful bionic cosmic disco eoan focal groovy hirsute impish jammy kinetic lunar mantic noble oracular plucky questing resolute";
    FIELDS
        .iter()
        .filter_map(|field| {
            name.strip_prefix(field)
                .and_then(|suffix| suffix.strip_prefix('_'))
        })
        .any(|suffix| {
            suffix
                .split('_')
                .any(|part| UBUNTU.split_whitespace().any(|ubuntu| part == ubuntu))
        })
}
pub(crate) fn scalar(vars: &BTreeMap<String, Value>, key: &str) -> Option<String> {
    vars.get(key).map(|v| v.first().to_owned())
}

pub fn translate(_path: &Path, source: &str) -> Result<Recipe, String> {
    let program = parse(source)?;
    model(program)
}

pub(crate) fn model(program: Program) -> Result<Recipe, String> {
    let vars = program.globals();
    crate::pacscript_context::validate_kernel(vars)?;
    let epoch = scalar(vars, "epoch")
        .map(|value| {
            value
                .parse::<u64>()
                .map_err(|_| t!("pacscript.epoch").into_owned())
        })
        .transpose()?;
    for name in vars.keys() {
        if [
            "extramakedepends_",
            "extradepends_",
            "pkgname_",
            "pkgbase_",
            "pkgver_",
            "pkgrel_",
            "epoch_",
            "compatible_",
            "incompatible_",
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        {
            return Err(t!("pacscript.invariant", field = name).into_owned());
        }
        if [
            "BASH_ENV",
            "ENV",
            "PATH",
            "HOME",
            "IFS",
            "SHELLOPTS",
            "BASHOPTS",
            "CDPATH",
        ]
        .contains(&name.as_str())
        {
            return Err(t!("pacscript.reserved", field = name).into_owned());
        }
        if let Some(suffix) = ["source", "sha256sums", "sha512sums"]
            .iter()
            .find_map(|field| {
                name.strip_prefix(field)
                    .filter(|s| s.is_empty() || s.starts_with('_'))
            })
        {
            let entries = source_entries(vars, suffix)?;
            if name.starts_with("source") {
                for (source, _) in entries {
                    source_parts(&source)?;
                }
            }
        }
        if unsupported_checksum(name) {
            return Err(t!("pacscript.checksum_algorithm", field = name).into_owned());
        }
    }
    for field in vars.keys() {
        if field == "pacdeps"
            || field.starts_with("pacdeps_")
            || field == "mask"
            || field.starts_with("mask_")
            || field == "coinstallable"
            || field.starts_with("coinstallable_")
        {
            return Err(t!("pacscript.unsupported_field", field = field).into_owned());
        }
    }
    let names = values(vars, "pkgname");
    for path in values(vars, "private_libdirs") {
        if path.is_empty()
            || path.chars().any(|c| c.is_control() || c.is_whitespace())
            || Path::new(&path)
                .components()
                .any(|component| !matches!(component, std::path::Component::Normal(_)))
        {
            return Err(t!("pacscript.private_libdirs").into_owned());
        }
    }
    for metadata in program.package_maps().values() {
        crate::pacscript_context::custom_fields(metadata)?;
        if let Some(field) = metadata.keys().find(|field| unsupported_checksum(field)) {
            return Err(t!("pacscript.checksum_algorithm", field = field).into_owned());
        }
        if let Some(url) = scalar(metadata, "url") {
            if url.trim().is_empty() || url.chars().any(char::is_control) {
                return Err(t!("recipe.single_line", field = "url").into_owned());
            }
        }
        if let Some(field) = metadata.keys().find(|name| {
            name.as_str() == "pacdeps"
                || name.starts_with("pacdeps_")
                || name.as_str() == "mask"
                || name.starts_with("mask_")
                || name.as_str() == "coinstallable"
                || name.starts_with("coinstallable_")
        }) {
            return Err(t!("pacscript.unsupported_field", field = field).into_owned());
        }
        if let Some(priority) = scalar(metadata, "priority") {
            if !["required", "important", "standard", "optional", "extra"]
                .contains(&priority.as_str())
            {
                return Err(t!("pacscript.priority").into_owned());
            }
        }
        for field in ["makeconflicts", "checkconflicts"] {
            for value in values(metadata, field) {
                crate::dependencies::Relation::parse(field, &value)?;
            }
        }
        for field in [
            "pkgname",
            "pkgbase",
            "pkgver",
            "pkgrel",
            "epoch",
            "source",
            "sha256sums",
            "sha512sums",
            "makedepends",
            "extramakedepends",
            "extradepends",
            "maintainer",
            "compatible",
            "incompatible",
            "private_libdirs",
            "limit_kver",
            "mask",
            "makeconflicts",
            "pacdeps",
        ] {
            if metadata.get(field) != vars.get(field) {
                return Err(t!("pacscript.package_invariant", field = field).into_owned());
            }
        }
        for field in ["autodepends", "multiarch"] {
            if metadata.contains_key(field)
                && !matches!(scalar(metadata, field).as_deref(), Some("true" | "false"))
            {
                return Err(t!("pacscript.boolean", field = field).into_owned());
            }
        }
    }
    if names.is_empty() {
        return Err(t!("pacscript.pkgname").into_owned());
    }
    if !vars.contains_key("pkgver") {
        return Err(t!("pacscript.pkgver").into_owned());
    }
    let output_names: Vec<_> = names
        .iter()
        .map(|name| {
            let function = if names.len() == 1 {
                "package".into()
            } else {
                format!("package_{name}")
            };
            if !program.functions.contains_key(&function) {
                return Err(t!("pacscript.missing_function", function = function).into_owned());
            }
            Ok(program
                .package_maps()
                .get(&function)
                .and_then(|v| scalar(v, "gives"))
                .unwrap_or_else(|| name.clone()))
        })
        .collect::<Result<_, String>>()?;
    let mut map = serde_json::Map::new();
    let root = scalar(vars, "pkgbase").unwrap_or_else(|| names[0].clone());
    map.insert("pkgname".into(), root.into());
    map.insert("packages".into(), serde_json::json!(output_names));
    map.insert("source".into(), "pacscript-source".into());
    map.insert("from".into(), "pacscript".into());
    if let Some(epoch) = epoch {
        map.insert("epoch".into(), epoch.into());
    }
    for field in ["pkgver", "pkgrel", "pkgdesc", "url"] {
        if let Some(value) = scalar(vars, field) {
            map.insert(field.into(), value.into());
        }
    }
    for field in [
        "arch",
        "license",
        "maintainer",
        "repology",
        "makedepends",
        "depends",
        "provides",
        "conflicts",
        "breaks",
        "replaces",
        "recommends",
        "suggests",
        "enhances",
        "backup",
        "extramakedepends",
        "extradepends",
    ] {
        let items = values(vars, field);
        let items = if field == "arch" {
            let mut architectures = Vec::new();
            for item in &items {
                let architecture = crate::pacscript_context::debian_architecture(item).to_owned();
                if !architectures.contains(&architecture) {
                    architectures.push(architecture);
                }
            }
            architectures
        } else {
            items
        };
        map.insert(field.into(), serde_json::json!(items));
    }
    let mut depends = values(vars, "makedepends");
    depends.extend(values(vars, "checkdepends"));
    for metadata in program.package_maps().values() {
        for dependency in values(metadata, "checkdepends") {
            if !depends.contains(&dependency) {
                depends.push(dependency);
            }
        }
    }
    depends.push("bash".into());
    depends.push("libarchive-tools".into());
    if vars
        .iter()
        .filter(|(name, _)| *name == "source" || name.starts_with("source_"))
        .any(|(_, value)| {
            value.values().iter().any(|source| {
                crate::pacscript_sources::source_parts(source).is_ok_and(|(rename, location)| {
                    crate::pacscript_git::parse(rename, location).is_ok_and(|input| input.is_some())
                })
            })
        })
    {
        depends.push("git-lfs".into());
    }
    map.insert("makedepends".into(), serde_json::json!(depends));
    let mut suggests = values(vars, "suggests");
    suggests.extend(
        values(vars, "optdepends")
            .iter()
            .map(|s| s.split_once(": ").map(|v| v.0).unwrap_or(s).to_owned()),
    );
    map.insert("suggests".into(), serde_json::json!(suggests));
    crate::pacscript_context::validate_selectors(&program)?;
    if let Some(suite) = crate::pacscript_context::inferred_suite(&program) {
        map.insert("target".into(), suite.into());
    }
    let mut packages = serde_json::Map::new();
    for (index, name) in output_names.iter().enumerate() {
        let function = if names.len() == 1 {
            "package".into()
        } else {
            format!("package_{}", names[index])
        };
        let metadata = &program.package_maps()[&function];
        let mut package = serde_json::Map::new();
        let coinstallable = crate::pacscript_context::coinstallable(metadata)?;
        if coinstallable == Some(true) && program.architecture(name) == "all" {
            return Err(t!("recipe.coinstallable").into_owned());
        }
        package.insert("coinstallable".into(), serde_json::json!(coinstallable));
        if let Some(description) = scalar(metadata, "pkgdesc") {
            package.insert("pkgdesc".into(), description.into());
        }
        let dependencies = values(metadata, "depends")
            .into_iter()
            .map(|value| {
                output_relation("depends", &value, &output_names, epoch)
                    .map(|relation| relation.to_string())
            })
            .collect::<Result<Vec<_>, String>>()?;
        package.insert("depends".into(), serde_json::json!(dependencies));
        package.insert(
            "backup".into(),
            serde_json::json!(values(metadata, "backup")),
        );
        packages.insert(name.clone(), package.into());
    }
    map.insert("package".into(), packages.into());
    // Per-output metadata already includes the global defaults and can replace them.
    map.insert("depends".into(), serde_json::json!([]));
    map.insert("backup".into(), serde_json::json!([]));
    // Validate the common model with the effective architecture of each output.
    let mut recipe: Recipe = serde_json::from_value(map.into()).map_err(|e| e.to_string())?;
    recipe.pacscript = Some(program);
    recipe.validate()?;
    Ok(recipe)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceChecksums {
    pub sha256: Option<String>,
    pub sha512: Option<String>,
}

impl SourceChecksums {
    pub(crate) fn pinned(&self) -> impl Iterator<Item = &str> {
        self.sha256
            .iter()
            .chain(&self.sha512)
            .map(String::as_str)
            .filter(|sum| *sum != "SKIP")
    }
}

pub(crate) fn source_entries(
    vars: &BTreeMap<String, Value>,
    suffix: &str,
) -> Result<Vec<(String, SourceChecksums)>, String> {
    let source_field = format!("source{suffix}");
    let sources = values(vars, &source_field);
    let mut checksums = [None, None];
    for (index, (field, length, message)) in [
        ("sha256sums", 64, "pacscript.sha256"),
        ("sha512sums", 128, "pacscript.sha512"),
    ]
    .into_iter()
    .enumerate()
    {
        let field = format!("{field}{suffix}");
        if vars.contains_key(&field) {
            let sums = values(vars, &field);
            if sums.len() != sources.len() {
                return Err(t!("pacscript.checksum_count", field = source_field).into_owned());
            }
            if sums.iter().any(|sum| {
                sum != "SKIP"
                    && (sum.len() != length || !sum.bytes().all(|c| c.is_ascii_hexdigit()))
            }) {
                return Err(t!(message).into_owned());
            }
            checksums[index] = Some(sums);
        }
    }
    if !sources.is_empty() && checksums.iter().all(Option::is_none) {
        return Err(t!("pacscript.checksum_count", field = source_field).into_owned());
    }
    Ok(sources
        .into_iter()
        .enumerate()
        .map(|(index, source)| {
            (
                source,
                SourceChecksums {
                    sha256: checksums[0].as_ref().map(|sums| sums[index].clone()),
                    sha512: checksums[1].as_ref().map(|sums| sums[index].clone()),
                },
            )
        })
        .collect())
}

pub(crate) fn select_sources(
    vars: &BTreeMap<String, Value>,
    architecture: Option<&str>,
    suite: Option<&str>,
) -> Result<Vec<(String, SourceChecksums)>, String> {
    let mut result = source_entries(vars, "")?;
    let deb = values(vars, "pkgname")
        .first()
        .is_some_and(|name| name.ends_with("-deb"));
    for suffix in crate::pacscript_context::source_suffixes(architecture, suite) {
        if vars.contains_key(&format!("source{suffix}")) {
            let entries = source_entries(vars, &suffix)?;
            if deb {
                result = entries;
            } else {
                result.extend(entries);
            }
        }
    }
    Ok(result)
}

impl Program {
    pub(crate) fn globals(&self) -> &BTreeMap<String, Value> {
        self.resolved
            .as_ref()
            .map(|resolved| &resolved.variables)
            .unwrap_or(&self.variables)
    }

    pub(crate) fn package_maps(&self) -> &BTreeMap<String, BTreeMap<String, Value>> {
        self.resolved
            .as_ref()
            .map(|resolved| &resolved.packages)
            .unwrap_or(&self.packages)
    }

    pub fn metadata(&self, binary: &str) -> &BTreeMap<String, Value> {
        self.package_maps()
            .values()
            .find(|vars| {
                scalar(vars, "gives").as_deref() == Some(binary)
                    || values(vars, "pkgname").len() == 1 && values(vars, "pkgname")[0] == binary
            })
            .or_else(|| self.package_maps().get(&format!("package_{binary}")))
            .unwrap_or(self.globals())
    }
    pub fn architecture(&self, binary: &str) -> &'static str {
        if values(self.metadata(binary), "arch")
            .iter()
            .any(|arch| arch == "all")
        {
            "all"
        } else {
            "any"
        }
    }
    pub fn autodepends(&self, binary: &str) -> bool {
        scalar(self.metadata(binary), "autodepends").as_deref() != Some("false")
    }
    pub fn sources(
        &self,
        architecture: Option<&str>,
        suite: Option<&str>,
    ) -> Result<Vec<(String, SourceChecksums)>, String> {
        if self.resolved.is_some() {
            return source_entries(self.globals(), "");
        }
        select_sources(&self.variables, architecture, suite)
    }
    pub fn declarations(&self) -> String {
        let mut output = String::new();
        for (name, value) in self.globals() {
            let value = match value {
                Value::Scalar(s) => quote(s),
                Value::Array(a) => format!(
                    "({})",
                    a.iter().map(|v| quote(v)).collect::<Vec<_>>().join(" ")
                ),
            };
            output.push_str(&format!("{name}={value}\n"));
        }
        for function in self.functions.values() {
            output.push_str(function);
            output.push('\n');
        }
        output
    }

    pub(crate) fn package_declarations(&self, binary: &str) -> String {
        let mut output = String::new();
        for (name, value) in self.metadata(binary) {
            if !package_metadata(name) {
                continue;
            }
            let value = match value {
                Value::Scalar(value) => quote(value),
                Value::Array(values) => format!(
                    "({})",
                    values
                        .iter()
                        .map(|value| quote(value))
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
            };
            output.push_str(&format!("{name}={value}\n"));
        }
        output
    }
}

pub(crate) fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Adapt legacy versioned relations between outputs of the same PAC recipe.
pub(crate) fn output_relation(
    field: &str,
    value: &str,
    outputs: &[String],
    epoch: Option<u64>,
) -> Result<crate::dependencies::Relation, String> {
    let mut relation = crate::dependencies::Relation::parse(field, value)?;
    for dependency in &mut relation.alternatives {
        if !outputs.contains(&dependency.name) {
            continue;
        }
        if let Some((_, version)) = &mut dependency.constraint {
            let Some((upstream, suffix)) = version.rsplit_once('-') else {
                continue;
            };
            let revision = [
                "pacstall",
                "pacscript",
                "debscript",
                "debstall",
                "makedebpkg",
            ]
            .iter()
            .find_map(|marker| suffix.strip_prefix(marker))
            .filter(|revision| {
                !revision.is_empty() && revision.bytes().all(|byte| byte.is_ascii_digit())
            });
            if let Some(revision) = revision {
                *version = format!("{upstream}-makedebpkg{revision}");
                if !version.contains(':') {
                    if let Some(epoch) = epoch.filter(|epoch| *epoch != 0) {
                        *version = format!("{epoch}:{version}");
                    }
                }
            }
        }
    }
    Ok(relation)
}

pub(crate) fn relations(vars: &BTreeMap<String, Value>, key: &str) -> Vec<String> {
    let mut result = values(vars, key);
    if key == "suggests" {
        result.extend(values(vars, "optdepends").iter().map(|value| {
            value
                .split_once(": ")
                .map(|v| v.0)
                .unwrap_or(value)
                .to_owned()
        }));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn static_metadata_and_heredoc_are_preserved() {
        let source = "pkgname=demo\npkgver=1\nsource=()\nsha256sums=()\npackage() {\ncat <<'END' > \"$pkgdir/file\"\n} ${unknown} $(touch forbidden)\nEND\n}\n";
        let recipe = translate(Path::new("demo.pacscript"), source).unwrap();
        assert_eq!(recipe.binary_names(), ["demo"]);
        assert!(recipe.pacscript.unwrap().functions["package"].contains("$(touch forbidden)"));
    }
    #[test]
    fn host_code_and_dynamic_metadata_are_rejected() {
        for source in [
            "pkgname=$(touch /tmp/forbidden)",
            "touch /tmp/forbidden",
            "pkgname=`id`",
            "if true; then pkgname=demo; fi",
        ] {
            assert!(parse(source).is_err(), "{source}");
        }
    }
    #[test]
    fn metadata_expands_prior_literals() {
        let program = parse("pkgname=demo\npkgver='1.0'\nsource=(\"https://example.org/${pkgname}-${pkgver}.tar.gz\")\n").unwrap();
        assert_eq!(
            values(&program.variables, "source"),
            ["https://example.org/demo-1.0.tar.gz"]
        );
    }

    #[test]
    fn architecture_aliases_and_mixed_checksums_follow_the_target() {
        use crate::{build::Plan, config::Config};
        use std::fs;
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("probe.pacscript");
        let sha256 = "a".repeat(64);
        let sha512 = "b".repeat(128);
        fs::write(&path, format!("pkgname=probe\npkgver=1\narch=(x86_64 amd64 aarch64 i686 armv7h)\nsource=(https://example.org/base.tar)\nsha256sums=({sha256})\nsource_x86_64=(https://example.org/amd64.tar)\nsha512sums_x86_64=({sha512})\nsource_aarch64=(https://example.org/arm64.tar)\nsha512sums_aarch64=(SKIP)\npackage() {{ :; }}\n")).unwrap();
        let recipe = Recipe::load(&path).unwrap();
        assert_eq!(recipe.arch, ["amd64", "arm64", "i386", "armhf"]);
        let config = Config {
            suite: Some("trixie".into()),
            architectures: vec!["amd64".into(), "arm64".into()],
            ..Config::default()
        };
        let plan = Plan::prepare(std::slice::from_ref(&path), &config).unwrap();
        for (environment, jobs) in &plan.groups {
            let sources = jobs[0]
                .recipe
                .pacscript
                .as_ref()
                .unwrap()
                .sources(Some(&environment.architecture), Some("trixie"))
                .unwrap();
            assert_eq!(sources.len(), 2);
            assert_eq!(sources[0].1.sha256.as_deref(), Some(sha256.as_str()));
            assert_eq!(sources[0].1.sha512.as_deref(), Some("SKIP"));
            assert_eq!(sources[1].1.sha256.as_deref(), Some("SKIP"));
            if environment.architecture == "amd64" {
                assert_eq!(sources[1].0, "https://example.org/amd64.tar");
                assert_eq!(sources[1].1.sha512.as_deref(), Some(sha512.as_str()));
            } else {
                assert_eq!(sources[1].0, "https://example.org/arm64.tar");
                assert_eq!(sources[1].1.sha512.as_deref(), Some("SKIP"));
            }
        }
        for sums in [
            "sha512sums=(invalid)".to_owned(),
            format!("sha512sums=({sha512} {sha512})"),
            format!("sha256sums=({sha512})"),
        ] {
            let invalid = format!(
                "pkgname=probe\npkgver=1\nsource=(https://example.org/base.tar)\n{sums}\npackage() {{ :; }}\n"
            );
            assert!(Recipe::parse(&path, &invalid).is_err());
        }
    }
}
