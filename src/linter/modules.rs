// SPDX-License-Identifier: MPL-2.0
/* This Source Code Form is subject to the terms of the Mozilla Public
License, v. 2.0. If a copy of the MPL was not distributed with this
file, You can obtain one at https://mozilla.org/MPL/2.0/. */


use std::collections::HashMap;
use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use oxc_span::SourceType;

use super::analyzer::{ImportBinding, ModuleAnalysis, ThrowAnalyzer};
use super::flow::FlowNode;
use crate::language::Language;

pub struct ModuleEntry {
    pub absolute_path: PathBuf,
    pub relative_path: PathBuf,
    pub language: Language,
    pub source: String,
    pub analysis: ModuleAnalysis,
    pub bindings: HashMap<String, super::flow::Binding>,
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

    let language = Language::from_source_type(&entry_source_type);
    let analysis = analyze_source(entry_source, entry_source_type.clone())
        .expect("entry module is validated for parse errors by the caller");
    set.modules.push(ModuleEntry {
        absolute_path: entry_absolute_path.clone(),
        relative_path: entry_relative_path,
        language,
        source: entry_source.to_string(),
        analysis,
        bindings: HashMap::new(),
    });
    cache.insert(entry_absolute_path.clone(), 0);

    let imports = std::mem::take(&mut set.modules[0].analysis.imports);
    follow_imports(&mut set, &mut cache, 0, imports);
    register_local_bindings(&mut set, 0);
    set
}

fn follow_imports(
    set: &mut ModuleSet,
    cache: &mut HashMap<PathBuf, usize>,
    module_index: usize,
    imports: Vec<ImportBinding>,
) {
    for import in imports {
        let resolved = match &import.imported_name {
            Some(_) => resolve_internal(set, module_index, &import.source)
                .and_then(|path| load_one(set, cache, &path)),
            None => None,
        };
        let binding = match resolved {
            Some(target_index) => {
                let imported_name = import
                    .imported_name
                    .expect("internal bindings always have an imported name");
                super::flow::Binding::Internal(super::flow::FlowNode::Function(
                    target_index,
                    imported_name,
                ))
            }
            None => super::flow::Binding::External,
        };
        set.modules[module_index].bindings.insert(import.local_name.clone(), binding);
    }
}

fn load_one(
    set: &mut ModuleSet,
    cache: &mut HashMap<PathBuf, usize>,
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
        absolute_path: absolute_path.clone(),
        relative_path,
        language,
        source,
        analysis,
        bindings: HashMap::new(),
    });

    let imports = std::mem::take(&mut set.modules[index].analysis.imports);
    follow_imports(set, cache, index, imports);
    register_local_bindings(set, index);
    Some(index)
}

fn register_local_bindings(set: &mut ModuleSet, index: usize) {
    let names: Vec<String> = set.modules[index].analysis.functions.keys().cloned().collect();
    for name in names {
        set.modules[index]
            .bindings
            .insert(name.clone(), super::flow::Binding::Internal(FlowNode::Function(index, name)));
    }
}

fn resolve_internal(set: &ModuleSet, module_index: usize, specifier: &str) -> Option<PathBuf> {
    if !specifier.starts_with("./") && !specifier.starts_with("../") {
        return None;
    }
    let base = set.modules[module_index].absolute_path.parent()?.to_path_buf();
    let direct = base.join(specifier);
    let mut candidates = vec![direct.clone(), with_extension_suffix(&direct, "js"), with_extension_suffix(&direct, "ts")];
    candidates.dedup();
    candidates.into_iter().find(|candidate| candidate.is_file())
}

fn with_extension_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut owned = path.as_os_str().to_os_string();
    owned.push(format!(".{suffix}"));
    PathBuf::from(owned)
}

fn analyze_source(source: &str, source_type: SourceType) -> Option<ModuleAnalysis> {
    let allocator = Allocator::default();
    let ret = Parser::new(&allocator, source, source_type).parse();
    if !ret.errors.is_empty() {
        return None;
    }
    let program = allocator.alloc(ret.program);
    Some(ThrowAnalyzer::new().analyze(&program))
}

use oxc_parser::Parser;
