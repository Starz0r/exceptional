// SPDX-License-Identifier: MPL-2.0
/* This Source Code Form is subject to the terms of the Mozilla Public
License, v. 2.0. If a copy of the MPL was not distributed with this
file, You can obtain one at https://mozilla.org/MPL/2.0/. */


use std::collections::HashMap;

use oxc_ast::{
    ast::{self, Expression},
    Visit,
};
use oxc_span::{Atom, Span};

pub const UNKNOWN_ERROR: &str = "unknown";

#[derive(Debug, Clone)]
pub enum RawItem {
    Throw(String),
    Call { callee: String, silenced: bool },
    Rethrow { scope: usize },
    Await { node: String },
}

#[derive(Debug, Clone, Default)]
pub struct ModuleAnalysis {
    pub functions: HashMap<String, Vec<RawItem>>,
    pub scopes: Vec<Vec<RawItem>>,
    pub call_sites: Vec<CallSite>,
    pub imports: Vec<ImportBinding>,
    pub exports: Vec<ExportEntry>,
    pub promises: Vec<PromiseRecord>,
}

#[derive(Debug, Clone)]
pub struct ExportEntry {
    pub exported_name: String,
    pub local: String,
}

#[derive(Debug, Clone)]
pub struct CallSite {
    pub callee: String,
    pub span: Span,
    pub enclosing: Option<String>,
    pub silenced: bool,
    pub executor_of: Option<usize>,
    pub awaited_node: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PromiseRecord {
    pub node: String,
    pub span: Span,
    pub enclosing: Option<String>,
    pub handled: bool,
    pub awaited: bool,
}

#[derive(Debug, Clone)]
pub struct ImportBinding {
    pub local_name: String,
    pub imported_name: Option<String>,
    pub source: String,
    pub via_require: bool,
}

#[derive(Debug)]
struct Frame {
    name: Option<String>,
    items: Vec<RawItem>,
    saved_suppress: u32,
    saved_scope_depth: usize,
    executor_of: Option<usize>,
}

#[derive(Debug)]
struct HandlerContext {
    scope: usize,
    param: Option<String>,
}

#[derive(Debug, Default)]
pub struct ThrowAnalyzer {
    frames: Vec<Frame>,
    functions: HashMap<String, Vec<RawItem>>,
    scopes: Vec<Vec<RawItem>>,
    scope_stack: Vec<usize>,
    handler_stack: Vec<HandlerContext>,
    call_sites: Vec<CallSite>,
    imports: Vec<ImportBinding>,
    exports: Vec<ExportEntry>,
    promises: Vec<PromiseRecord>,
    promise_count: usize,
    class_stack: Vec<Option<String>>,
    pending_name: Option<String>,
    pending_executor: Option<usize>,
    suppress: u32,
}

impl ThrowAnalyzer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn analyze<'a>(&mut self, program: &ast::Program<'a>) -> ModuleAnalysis {
        self.visit_program(program);
        ModuleAnalysis {
            functions: std::mem::take(&mut self.functions),
            scopes: std::mem::take(&mut self.scopes),
            call_sites: std::mem::take(&mut self.call_sites),
            imports: std::mem::take(&mut self.imports),
            exports: std::mem::take(&mut self.exports),
            promises: std::mem::take(&mut self.promises),
        }
    }

    fn enter_function(&mut self, name: Option<String>, executor_of: Option<usize>) {
        let saved_suppress = std::mem::replace(&mut self.suppress, 0);
        let saved_scope_depth = self.scope_stack.len();
        self.scope_stack.clear();
        self.frames.push(Frame { name, items: Vec::new(), saved_suppress, saved_scope_depth, executor_of });
    }

    fn leave_function(&mut self) {
        let frame = self.frames.pop().expect("function frames are balanced");
        self.suppress = frame.saved_suppress;
        self.scope_stack.truncate(frame.saved_scope_depth);
        if let Some(name) = frame.name {
            if !frame.items.is_empty() {
                self.functions.entry(name).or_default().extend(frame.items);
            }
        }
    }

    fn record_item(&mut self, item: RawItem) {
        if let Some(scope) = self.scope_stack.last() {
            self.scopes[*scope].push(item.clone());
        }
        if self.suppress == 0 {
            if let Some(frame) = self.frames.last_mut() {
                frame.items.push(item);
            }
        }
    }
}

impl<'a> Visit<'a> for ThrowAnalyzer {
    fn visit_function(&mut self, func: &ast::Function<'a>, _flags: Option<oxc_syntax::scope::ScopeFlags>) {
        let executor_of = self.pending_executor.take();
        let name = self
            .pending_name
            .take()
            .or_else(|| func.id.as_ref().map(|id| id.name.to_string()));
        self.enter_function(name, executor_of);
        self.visit_formal_parameters(&func.params);
        if let Some(body) = &func.body {
            self.visit_function_body(body);
        }
        self.leave_function();
    }

    fn visit_arrow_expression(&mut self, expr: &ast::ArrowExpression<'a>) {
        let executor_of = self.pending_executor.take();
        let name = self.pending_name.take();
        self.enter_function(name, executor_of);
        self.visit_formal_parameters(&expr.params);
        self.visit_function_body(&expr.body);
        self.leave_function();
    }

    fn visit_class(&mut self, class: &ast::Class<'a>) {
        // A named class (declaration or expression) lets `new ClassName()`
        // resolve to its constructor's throws.
        let name =
            class.id.as_ref().map(|id| id.name.to_string()).or_else(|| self.pending_name.take());
        self.class_stack.push(name);
        if let Some(id) = &class.id {
            self.visit_binding_identifier(id);
        }
        if let Some(super_class) = &class.super_class {
            self.visit_expression(super_class);
        }
        self.visit_class_body(&class.body);
        self.class_stack.pop();
    }

    fn visit_method_definition(&mut self, def: &ast::MethodDefinition<'a>) {
        if matches!(def.kind, ast::MethodDefinitionKind::Constructor) {
            let class_name = self.class_stack.last().cloned().flatten();
            if let Some(class_name) = class_name {
                self.pending_name = Some(class_name);
                self.pending_executor = None;
            }
        }
        self.visit_function(&def.value, None);
    }

    fn visit_import_declaration(&mut self, decl: &ast::ImportDeclaration<'a>) {
        let source = decl.source.value.to_string();
        for specifier in decl.specifiers.iter().flatten() {
            match specifier {
                ast::ImportDeclarationSpecifier::ImportSpecifier(spec) => {
                    let imported_name = match &spec.imported {
                        ast::ModuleExportName::Identifier(ident) => Some(ident.name.to_string()),
                        ast::ModuleExportName::StringLiteral(literal) => {
                            Some(literal.value.to_string())
                        }
                    };
                    self.imports.push(ImportBinding {
                        local_name: spec.local.name.to_string(),
                        imported_name,
                        source: source.clone(),
                        via_require: false,
                    });
                }
                // Default and namespace imports carry no named export to
                // resolve; treated as opaque (external) bindings.
                _ => {}
            }
        }
    }

    fn visit_try_statement(&mut self, stmt: &ast::TryStatement<'a>) {
        let scope_index = stmt.handler.as_ref().map(|_| {
            let index = self.scopes.len();
            self.scopes.push(Vec::new());
            self.scope_stack.push(index);
            self.suppress += 1;
            index
        });
        self.visit_block_statement(&stmt.block);
        if scope_index.is_some() {
            self.scope_stack.pop();
            self.suppress -= 1;
        }
        // The handler and finalizer are not silenced by this try statement.
        if let Some(handler) = &stmt.handler {
            let param = handler.param.as_ref().and_then(binding_pattern_name);
            self.handler_stack.push(HandlerContext { scope: scope_index.expect("handler implies scope"), param });
            self.visit_catch_clause(handler);
            self.handler_stack.pop();
        }
        if let Some(finalizer) = &stmt.finalizer {
            self.visit_block_statement(finalizer);
        }
    }

    fn visit_throw_statement(&mut self, stmt: &ast::ThrowStatement<'a>) {
        // `throw <catch param>` inside its own handler is a rethrow: the
        // types bound to that handler flow out instead of a fresh type.
        if let Some(handler) = self.handler_stack.last() {
            if let Expression::Identifier(ident) = &stmt.argument {
                if handler.param.as_deref() == Some(&*ident.name) {
                    self.record_item(RawItem::Rethrow { scope: handler.scope });
                    return;
                }
            }
        }
        self.record_item(RawItem::Throw(thrown_type(&stmt.argument)));
        // The thrown expression itself may contain calls (`throw f()`).
        self.visit_expression(&stmt.argument);
    }

    fn visit_await_expression(&mut self, expr: &ast::AwaitExpression<'a>) {
        // The argument is walked first: it creates the promise record this
        // await consumes.
        self.visit_expression(&expr.argument);
        // `await promise` graduates the promise's rejection types to a
        // throw in the current context, catchable here like any throw. The
        // promise itself needs no rejection handler anymore.
        if let Some(span) = promise_origin_span(&expr.argument) {
            let record_index = self.promises.iter().position(|record| record.span == span);
            if let Some(index) = record_index {
                let node = self.promises[index].node.clone();
                self.promises[index].awaited = true;
                self.record_item(RawItem::Await { node: node.clone() });
                let silenced = self.suppress > 0;
                let enclosing = self.frames.last().and_then(|frame| frame.name.clone());
                self.call_sites.push(CallSite {
                    callee: String::from("Promise"),
                    span: expr.span,
                    enclosing,
                    silenced,
                    executor_of: None,
                    awaited_node: Some(node),
                });
            }
        }
    }

    fn visit_call_expression(&mut self, expr: &ast::CallExpression<'a>) {
        if let Some(callee) = identifier_callee(&expr.callee) {
            self.record_call_site(callee, expr.span);
        }
        self.visit_expression(&expr.callee);
        for argument in &expr.arguments {
            self.visit_argument(argument);
        }
        if let Some((property, object)) = member_call_parts(&expr.callee) {
            if matches!(property.as_str(), "then" | "catch" | "finally") {
                if let Some(span) = promise_origin_span(object) {
                    if let Some(record) =
                        self.promises.iter_mut().find(|record| record.span == span)
                    {
                        match property.as_str() {
                            "catch" => record.handled = true,
                            "then" if expr.arguments.len() >= 2 => record.handled = true,
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    fn visit_new_expression(&mut self, expr: &ast::NewExpression<'a>) {
        if identifier_callee(&expr.callee).as_deref() == Some("Promise") {
            let node = format!("Promise@{}", self.promise_count);
            self.promise_count += 1;
            let enclosing = self.frames.last().and_then(|frame| frame.name.clone());
            self.promises.push(PromiseRecord {
                node: node.clone(),
                span: expr.span,
                enclosing,
                handled: false,
                awaited: false,
            });
            let executor_of = Some(self.promises.len() - 1);
            self.pending_name = Some(node.clone());
            self.pending_executor = executor_of;

            self.visit_expression(&expr.callee);
            for argument in &expr.arguments {
                self.visit_argument(argument);
            }

            // `new Promise(nonFunction)` leaves the synthetic name unused.
            if self.pending_name.as_deref() == Some(node.as_str()) {
                self.pending_name = None;
                self.pending_executor = None;
            }
            return;
        }
        if let Some(callee) = identifier_callee(&expr.callee) {
            self.record_call_site(callee, expr.span);
        }
        self.visit_expression(&expr.callee);
        for argument in &expr.arguments {
            self.visit_argument(argument);
        }
    }

    fn visit_variable_declarator(&mut self, declarator: &ast::VariableDeclarator<'a>) {
        if let (ast::BindingPatternKind::BindingIdentifier(ident), Some(init)) =
            (&declarator.id.kind, &declarator.init)
        {
            match init {
                Expression::FunctionExpression(_) | Expression::ArrowExpression(_) => {
                    self.pending_name = Some(ident.name.to_string());
                }
                Expression::CallExpression(call) => {
                    if let Some(source) = require_call_source(call) {
                        self.imports.push(ImportBinding {
                            local_name: ident.name.to_string(),
                            imported_name: None,
                            source,
                            via_require: true,
                        });
                    }
                }
                _ => {}
            }
        }
        if let Some(init) = &declarator.init {
            self.visit_expression(init);
        }
    }

    fn visit_assignment_expression(&mut self, expr: &ast::AssignmentExpression<'a>) {
        if matches!(expr.operator, oxc_syntax::operator::AssignmentOperator::Assign) {
            if let Some(entry) = cjs_export_entry(&expr.left, &expr.right) {
                self.exports.push(entry);
            }
        }
        // The assigned value may contain calls (`module.exports = f()`).
        self.visit_expression(&expr.right);
    }
}

impl ThrowAnalyzer {
    fn record_call_site(&mut self, callee: String, span: Span) {
        let silenced = self.suppress > 0;
        let enclosing = self.frames.last().and_then(|frame| frame.name.clone());
        let executor_of = self.frames.last().and_then(|frame| frame.executor_of);
        self.call_sites.push(CallSite {
            callee: callee.clone(),
            span,
            enclosing,
            silenced,
            executor_of,
            awaited_node: None,
        });
        self.record_item(RawItem::Call { callee, silenced });
    }
}

fn cjs_export_entry(
    left: &ast::AssignmentTarget<'_>,
    right: &ast::Expression<'_>,
) -> Option<ExportEntry> {
    let local = match right {
        Expression::Identifier(ident) => ident.name.to_string(),
        _ => return None,
    };
    let target = match left {
        ast::AssignmentTarget::SimpleAssignmentTarget(simple) => match simple {
            ast::SimpleAssignmentTarget::MemberAssignmentTarget(member) => &**member,
            _ => return None,
        },
        _ => return None,
    };
    let static_member = match target {
        ast::MemberExpression::StaticMemberExpression(static_member) => static_member,
        _ => return None,
    };
    let property = static_member.property.name.to_string();
    let object = &static_member.object;

    // `module.exports = X` -> the module's default export.
    if let Expression::Identifier(object) = object {
        if &*object.name == "module" && property == "exports" {
            return Some(ExportEntry { exported_name: String::from("default"), local });
        }
        // `exports.name = X` -> named export.
        if &*object.name == "exports" {
            return Some(ExportEntry { exported_name: property, local });
        }
    }

    // `module.exports.name = X` -> named export.
    if let Expression::MemberExpression(inner) = object {
        if let ast::MemberExpression::StaticMemberExpression(inner_static) = &**inner {
            if let Expression::Identifier(object) = &inner_static.object {
                if &*object.name == "module" && inner_static.property.name == "exports" {
                    return Some(ExportEntry { exported_name: property, local });
                }
            }
        }
    }
    None
}

fn require_call_source(call: &ast::CallExpression<'_>) -> Option<String> {
    if identifier_callee(&call.callee).as_deref() != Some("require") || call.arguments.len() != 1 {
        return None;
    }
    match &call.arguments[0] {
        ast::Argument::Expression(Expression::StringLiteral(literal)) => {
            Some(literal.value.to_string())
        }
        _ => None,
    }
}

/// The property name and object of a static member call (`x.then(...)`) —
/// computed members and private fields are not tracked.
fn member_call_parts<'a, 'b>(
    callee: &'a Expression<'b>,
) -> Option<(String, &'a Expression<'b>)> {
    match callee {
        Expression::MemberExpression(member) => match &**member {
            ast::MemberExpression::StaticMemberExpression(static_member) => {
                Some((static_member.property.name.to_string(), &static_member.object))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Follows a `.then`/`.catch` chain back to the `new Promise(...)` that
/// started it, if it did start at one.
fn promise_origin_span(expression: &Expression<'_>) -> Option<Span> {
    match expression {
        Expression::NewExpression(new) => {
            identifier_callee(&new.callee).filter(|name| name == "Promise").map(|_| new.span)
        }
        Expression::CallExpression(call) => {
            member_call_parts(&call.callee).and_then(|(_, object)| promise_origin_span(object))
        }
        Expression::ParenthesizedExpression(paren) => promise_origin_span(&paren.expression),
        _ => None,
    }
}

/// The callable name of a call/new callee, if it is a plain identifier.
fn identifier_callee(callee: &Expression<'_>) -> Option<String> {
    match callee {
        Expression::Identifier(ident) => Some(ident.name.to_string()),
        _ => None,
    }
}

fn binding_pattern_name(pattern: &ast::BindingPattern<'_>) -> Option<String> {
    match &pattern.kind {
        ast::BindingPatternKind::BindingIdentifier(ident) => Some(ident.name.to_string()),
        _ => None,
    }
}

pub fn thrown_type(argument: &Expression<'_>) -> String {
    match argument {
        Expression::NewExpression(new) => constructor_name(&new.callee),
        _ => String::from(UNKNOWN_ERROR),
    }
}

fn constructor_name(callee: &Expression<'_>) -> String {
    match callee {
        Expression::Identifier(ident) => atom_to_string(&ident.name),
        Expression::MemberExpression(member) => match &**member {
            ast::MemberExpression::StaticMemberExpression(static_member) => {
                static_member.property.name.to_string()
            }
            _ => String::from(UNKNOWN_ERROR),
        },
        _ => String::from(UNKNOWN_ERROR),
    }
}

fn atom_to_string(atom: &Atom) -> String {
    atom.to_string()
}
