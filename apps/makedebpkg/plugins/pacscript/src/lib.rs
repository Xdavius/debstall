// SPDX-License-Identifier: GPL-3.0-or-later
pub mod pacscript;
mod pacscript_context;
mod pacscript_git;
mod pacscript_packaging;
mod pacscript_sources;
mod pacscript_values;
pub use makedebpkg::{
    cache, checksums, config, debscript, dependencies, packaging, sources, translator,
};
rust_i18n::i18n!("locales", fallback = "en");

pub fn handle(request: translator::Request) -> translator::Response {
    use translator::{Operation, PROTOCOL_VERSION, Reply, Response};
    let result = if request.version != PROTOCOL_VERSION {
        Err("Unsupported translator protocol".into())
    } else {
        match request.operation {
            Operation::Translate { path, text } => {
                pacscript::translate(&path, &text).map(|recipe| Reply::Recipe(Box::new(recipe)))
            }
            Operation::Resolve {
                recipe,
                suite,
                architecture,
            } => pacscript_context::resolve(&recipe, &suite, &architecture)
                .map(|recipe| Reply::Recipe(Box::new(recipe))),
            Operation::Prepare {
                recipe,
                destination,
                inputs,
                suite,
                architecture,
                cache,
                ttl_seconds,
                refresh,
            } => {
                let cache = cache::Cache::new(cache);
                let policy = cache::CachePolicy {
                    ttl: std::time::Duration::from_secs(ttl_seconds),
                    force_refresh: refresh,
                };
                pacscript_packaging::prepare_snapshot(
                    &recipe,
                    &destination,
                    &suite,
                    &architecture,
                    &cache,
                    &policy,
                    inputs,
                )
                .map(Reply::Packaging)
            }
        }
    };
    Response {
        version: PROTOCOL_VERSION,
        result: result.unwrap_or_else(Reply::Error),
    }
}
