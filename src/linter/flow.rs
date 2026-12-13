// SPDX-License-Identifier: MPL-2.0
/* This Source Code Form is subject to the terms of the Mozilla Public
License, v. 2.0. If a copy of the MPL was not distributed with this
file, You can obtain one at https://mozilla.org/MPL/2.0/. */


use std::collections::HashMap;

use super::analyzer::{ModuleAnalysis, RawItem, UNKNOWN_ERROR};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FlowNode {
    Function(usize, String),
    Scope(usize, usize),
}

#[derive(Debug, Clone)]
pub enum Binding {
    Internal(FlowNode),
    External,
}

pub struct FlowInput<'a> {
    pub modules: &'a [ModuleAnalysis],
    pub bindings: &'a [HashMap<String, Binding>],
}

pub fn escaping_sets(input: &FlowInput<'_>) -> HashMap<FlowNode, Vec<String>> {
    let mut values: HashMap<FlowNode, Vec<String>> = HashMap::new();
    for (module_index, analysis) in input.modules.iter().enumerate() {
        for name in analysis.functions.keys() {
            values.entry(FlowNode::Function(module_index, name.clone())).or_default();
        }
        for scope_index in 0..analysis.scopes.len() {
            values.entry(FlowNode::Scope(module_index, scope_index)).or_default();
        }
    }

    let nodes: Vec<FlowNode> = values.keys().cloned().collect();
    loop {
        let mut changed = false;
        let mut updates: Vec<(FlowNode, Vec<String>)> = Vec::new();
        for node in &nodes {
            let mut merged = values.get(node).cloned().unwrap_or_default();
            for item in node_items(input, node) {
                match item {
                    RawItem::Throw(error_type) => {
                        changed |= merge(&mut merged, &[error_type]);
                    }
                    RawItem::Call { callee, silenced } => {
                        if !silenced || matches!(node, FlowNode::Scope(..)) {
                            let types = callee_types(input, node, &callee, &values);
                            changed |= merge(&mut merged, &types);
                        }
                    }
                    RawItem::Rethrow { scope } => {
                        let scope_node = FlowNode::Scope(owner_module(node), scope);
                        let bound = values.get(&scope_node).cloned().unwrap_or_default();
                        changed |= merge(&mut merged, &bound);
                    }
                    RawItem::Await { node: promise_name } => {
                        // A rejection graduating through `await` carries the
                        // awaited promise's rejection types.
                        let promise_node =
                            FlowNode::Function(owner_module(node), promise_name.clone());
                        let rejected = values.get(&promise_node).cloned().unwrap_or_default();
                        changed |= merge(&mut merged, &rejected);
                    }
                }
            }
            if values.get(node) != Some(&merged) {
                updates.push((node.clone(), merged));
                changed = true;
            }
        }
        for (node, value) in updates {
            values.insert(node, value);
        }
        if !changed {
            break;
        }
    }
    values
}

pub fn callee_types(
    input: &FlowInput<'_>,
    caller: &FlowNode,
    callee: &str,
    values: &HashMap<FlowNode, Vec<String>>,
) -> Vec<String> {
    match input.bindings[owner_module(caller)].get(callee) {
        Some(Binding::Internal(node)) => values.get(node).cloned().unwrap_or_default(),
        Some(Binding::External) => vec![String::from(UNKNOWN_ERROR)],
        None => Vec::new(),
    }
}

fn node_items(input: &FlowInput<'_>, node: &FlowNode) -> Vec<RawItem> {
    let module = &input.modules[owner_module(node)];
    match node {
        FlowNode::Function(_, name) => module.functions.get(name).cloned().unwrap_or_default(),
        FlowNode::Scope(_, index) => module.scopes.get(*index).cloned().unwrap_or_default(),
    }
}

fn owner_module(node: &FlowNode) -> usize {
    match node {
        FlowNode::Function(module, _) | FlowNode::Scope(module, _) => *module,
    }
}

fn merge(destination: &mut Vec<String>, source: &[String]) -> bool {
    let mut changed = false;
    for error_type in source {
        if !destination.contains(error_type) {
            destination.push(error_type.clone());
            changed = true;
        }
    }
    changed
}
