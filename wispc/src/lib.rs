pub mod ast;
pub mod diag;
pub mod elements;
pub mod lexer;
pub mod module;
pub mod parser;
pub mod resolve;
pub mod token;
pub mod types;

use diag::{Diag, SourceMap};
use module::Program;

/// Everything up to and including type checking.
pub struct Checked {
    pub target: types::Target,
    pub prog: Program,
    pub ids: Vec<resolve::FileIds>,
    pub info: types::Info,
}

pub fn check_program(prog: Program) -> Result<Checked, (SourceMap, Vec<Diag>)> {
    check_for(prog, types::Target::Web)
}

pub fn check_for(prog: Program, target: types::Target) -> Result<Checked, (SourceMap, Vec<Diag>)> {
    let (ids, mut diags) = resolve::resolve(&prog);
    let (info, tdiags) = types::check(&prog, &ids, target);
    diags.extend(tdiags);
    if diags.is_empty() {
        Ok(Checked { target, prog, ids, info })
    } else {
        Err((prog.src, diags))
    }
}
pub mod codegen;
pub mod reactive;
pub mod theme;

/// Compiles a loaded program to one HTML page.
pub fn compile(prog: Program) -> Result<String, (SourceMap, Vec<Diag>)> {
    let checked = check_program(prog)?;
    Ok(codegen::generate(&checked))
}
pub mod fmt;
pub mod pwa;
pub mod serve;
pub mod tool;

/// Loads, checks and compiles `entry`; errors come back rendered with source excerpts.
pub fn build_file(entry: &std::path::Path) -> Result<String, String> {
    let prog = module::load(entry).map_err(|(src, ds)| src.render_all(&ds))?;
    compile(prog).map_err(|(src, ds)| src.render_all(&ds))
}
