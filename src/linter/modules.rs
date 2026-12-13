// SPDX-License-Identifier: MPL-2.0
/* This Source Code Form is subject to the terms of the Mozilla Public
License, v. 2.0. If a copy of the MPL was not distributed with this
file, You can obtain one at https://mozilla.org/MPL/2.0/. */


use std::collections::HashMap;
use std::path::{Path, PathBuf};

use oxc_span::SourceType;
use oxc_resolver::{ResolveOptions, Resolver};

use super::analyzer::{ImportBinding, ModuleAnalysis, ThrowAnalyzer};
use super::flow::{Binding, FlowNode};
use crate::language::Language;

pub struct ModuleEntry {
    pub absolute_path: PathBuf,
    pub relative_path: PathBuf,
    pub language: Language,
    pub source: String,
    pub analysis: ModuleAnalysis,
    pub bindings: HashMap<String, Binding>,
    pub owned: bool,
}

#[derive(Default)]
pub struct ModuleSet {
    pub modules: Vec<ModuleEntry>,
}

pub fn load(
    entry_source: &str,
    entry_source_type: SourceType,
    entry_absolute_path: PathBuf,
    entry_relative_path: PathBuf,
) -> ModuleSet {
    let mut set = ModuleSet::default();
    let mut cache: HashMap<PathBuf, usize> = HashMap::new();
    let resolver = build_resolver();

    let language = Language::from_source_type(&entry_source_type);
    let analysis = analyze_source(entry_source, entry_source_type.clone())
        .expect("entry module is validated for parse errors by the caller");
    set.modules.push(ModuleEntry {
        owned: !is_dependency(&entry_absolute_path),
        absolute_path: entry_absolute_path.clone(),
        relative_path: entry_relative_path,
        language,
        source: entry_source.to_string(),
        analysis,
        bindings: HashMap::new(),
    });
    cache.insert(entry_absolute_path.clone(), 0);

    let imports = std::mem::take(&mut set.modules[0].analysis.imports);
    follow_imports(&mut set, &mut cache, &resolver, 0, imports);
    register_local_bindings(&mut set, 0);
    set
}

fn follow_imports(
    set: &mut ModuleSet,
    cache: &mut HashMap<PathBuf, usize>,
    resolver: &Resolver,
    module_index: usize,
    imports: Vec<ImportBinding>,
) {
    for import in imports {
        let resolved = resolve_module(resolver, set, module_index, &import.source)
            .and_then(|path| load_one(set, cache, resolver, &path));
        let binding = match resolved {
            Some(target_index) => {
                if import.via_require {
                    // `require('pkg')` binds the module's `module.exports`;
                    // named requires look up `exports.name` style bindings.
                    let export_name = import
                        .imported_name
                        .clone()
                        .unwrap_or_else(|| String::from("default"));
                    match set.modules[target_index]
                        .analysis
                        .exports
                        .iter()
                        .find(|entry| entry.exported_name == export_name)
                    {
                        Some(entry) => Binding::Internal(FlowNode::Function(
                            target_index,
                            entry.local.clone(),
                        )),
                        None => Binding::External,
                    }
                } else {
                    match &import.imported_name {
                        Some(name) => {
                            Binding::Internal(FlowNode::Function(target_index, name.clone()))
                        }
                        None => Binding::External,
                    }
                }
            }
            None => Binding::External,
        };
        set.modules[module_index].bindings.insert(import.local_name.clone(), binding);
    }
}

fn load_one(
    set: &mut ModuleSet,
    cache: &mut HashMap<PathBuf, usize>,
    resolver: &Resolver,
    path: &Path,
) -> Option<usize> {
    let absolute_path = std::fs::canonicalize(path).ok()?;
    if let Some(index) = cache.get(&absolute_path) {
        return Some(*index);
    }
    let source = std::fs::read_to_string(&absolute_path).ok()?;
    let source_type = SourceType::from_path(&absolute_path).ok()?;
    let relative_path = std::env::current_dir()
        .ok()
        .and_then(|cwd| absolute_path.strip_prefix(&cwd).map(Path::to_path_buf).ok())
        .unwrap_or_else(|| absolute_path.clone());
    let language = Language::from_source_type(&source_type);

    let analysis = analyze_source(&source, source_type)?;

    let index = set.modules.len();
    cache.insert(absolute_path.clone(), index);
    set.modules.push(ModuleEntry {
        owned: !is_dependency(&absolute_path),
        absolute_path: absolute_path.clone(),
        relative_path,
        language,
        source,
        analysis,
        bindings: HashMap::new(),
    });

    let imports = std::mem::take(&mut set.modules[index].analysis.imports);
    follow_imports(set, cache, resolver, index, imports);
    register_local_bindings(set, index);
    Some(index)
}

fn register_local_bindings(set: &mut ModuleSet, index: usize) {
    let names: Vec<String> = set.modules[index].analysis.functions.keys().cloned().collect();
    for name in names {
        set.modules[index]
            .bindings
            .insert(name.clone(), Binding::Internal(FlowNode::Function(index, name)));
    }
}

fn resolve_module(
    resolver: &Resolver,
    set: &ModuleSet,
    module_index: usize,
    specifier: &str,
) -> Option<PathBuf> {
    let importer = set.modules[module_index].absolute_path.parent()?.to_path_buf();
    resolver.resolve(importer, specifier).ok().map(|resolution| resolution.into_path_buf())
}

/// Whether a path lives inside any `node_modules` directory.
fn is_dependency(path: &Path) -> bool {
    path.components().any(|component| component.as_os_str() == "node_modules")
}

/// Node-flavored resolver: workspace root traversal, `main`/`exports`
/// package entry points, and JS/TS extension inference.
fn build_resolver() -> Resolver {
    Resolver::new(ResolveOptions {
        condition_names: vec![
            String::from("node"),
            String::from("require"),
            String::from("import"),
            String::from("default"),
        ],
        extensions: vec![
            String::from(".js"),
            String::from(".ts"),
            String::from(".tsx"),
            String::from(".mjs"),
            String::from(".cjs"),
            String::from(".json"),
        ],
        ..ResolveOptions::default()
    })
}

fn analyze_source(source: &str, source_type: SourceType) -> Option<ModuleAnalysis> {
    let allocator = Allocator::default();
    let ret = oxc_parser::Parser::new(&allocator, source, source_type).parse();
    if !ret.errors.is_empty() {
        return None;
    }
    let program = allocator.alloc(ret.program);
    Some(ThrowAnalyzer::new().analyze(&program))
}

use oxc_allocator::Allocator;
