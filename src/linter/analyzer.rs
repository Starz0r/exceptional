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

#[derive(Debug, Default)]
pub struct Analysis {
    pub throwers: HashMap<String, Vec<String>>,
    pub call_sites: Vec<CallSite>,
}

#[derive(Debug)]
pub struct CallSite {
    pub callee: String,
    pub span: Span,
    pub enclosing: Option<String>,
    pub silenced: bool,
}

#[derive(Debug)]
struct Frame {
    name: Option<String>,
    throws: Vec<String>,
    saved_suppress: u32,
}

#[derive(Debug, Default)]
pub struct ThrowAnalyzer {
    frames: Vec<Frame>,
    throwers: HashMap<String, Vec<String>>,
    call_sites: Vec<CallSite>,
    pending_name: Option<String>,
    suppress: u32,
}

impl ThrowAnalyzer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn analyze<'a>(&mut self, program: &ast::Program<'a>) -> Analysis {
        self.visit_program(program);
        Analysis {
            throwers: std::mem::take(&mut self.throwers),
            call_sites: std::mem::take(&mut self.call_sites),
        }
    }

    fn enter_function(&mut self, name: Option<String>) {
        let saved_suppress = std::mem::replace(&mut self.suppress, 0);
        self.frames.push(Frame { name, throws: Vec::new(), saved_suppress });
    }

    fn leave_function(&mut self) {
        let frame = self.frames.pop().expect("function frames are balanced");
        self.suppress = frame.saved_suppress;
        if let Some(name) = frame.name {
            if !frame.throws.is_empty() {
                self.throwers.entry(name).or_default().extend(frame.throws);
            }
        }
    }
}

impl<'a> Visit<'a> for ThrowAnalyzer {
    fn visit_function(&mut self, func: &ast::Function<'a>, _flags: Option<oxc_syntax::scope::ScopeFlags>) {
        let name = self
            .pending_name
            .take()
            .or_else(|| func.id.as_ref().map(|id| id.name.to_string()));
        self.enter_function(name);
        self.visit_formal_parameters(&func.params);
        if let Some(body) = &func.body {
            self.visit_function_body(body);
        }
        self.leave_function();
    }

    fn visit_arrow_expression(&mut self, expr: &ast::ArrowExpression<'a>) {
        let name = self.pending_name.take();
        self.enter_function(name);
        self.visit_formal_parameters(&expr.params);
        self.visit_function_body(&expr.body);
        self.leave_function();
    }

    fn visit_try_statement(&mut self, stmt: &ast::TryStatement<'a>) {
        let caught = stmt.handler.is_some();
        if caught {
            self.suppress += 1;
        }
        self.visit_block_statement(&stmt.block);
        if caught {
            self.suppress -= 1;
        }
        // Throws and calls inside the handler/finalizer are not silenced by
        // this try statement.
        if let Some(handler) = &stmt.handler {
            self.visit_catch_clause(handler);
        }
        if let Some(finalizer) = &stmt.finalizer {
            self.visit_block_statement(finalizer);
        }
    }

    fn visit_throw_statement(&mut self, stmt: &ast::ThrowStatement<'a>) {
        if self.suppress == 0 {
            if let Some(frame) = self.frames.last_mut() {
                frame.throws.push(thrown_type(&stmt.argument));
            }
        }
        self.visit_expression(&stmt.argument);
    }

    fn visit_call_expression(&mut self, expr: &ast::CallExpression<'a>) {
        if let Some(callee) = identifier_callee(&expr.callee) {
            self.call_sites.push(CallSite {
                callee,
                span: expr.span,
                enclosing: self.frames.last().and_then(|f| f.name.clone()),
                silenced: self.suppress > 0,
            });
        }
        self.visit_expression(&expr.callee);
        for argument in &expr.arguments {
            self.visit_argument(argument);
        }
    }

    fn visit_new_expression(&mut self, expr: &ast::NewExpression<'a>) {
        if let Some(callee) = identifier_callee(&expr.callee) {
            self.call_sites.push(CallSite {
                callee,
                span: expr.span,
                enclosing: self.frames.last().and_then(|f| f.name.clone()),
                silenced: self.suppress > 0,
            });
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
            if matches!(
                init,
                Expression::FunctionExpression(_) | Expression::ArrowExpression(_)
            ) {
                self.pending_name = Some(ident.name.to_string());
            }
        }
        if let Some(init) = &declarator.init {
            self.visit_expression(init);
        }
    }
}

fn identifier_callee(callee: &Expression<'_>) -> Option<String> {
    match callee {
        Expression::Identifier(ident) => Some(ident.name.to_string()),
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
