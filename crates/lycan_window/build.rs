//! Compiles the interface.

use std::collections::HashMap;
use std::path::PathBuf;

use slint_build::{CompileError, CompilerConfiguration};

fn main() -> Result<(), CompileError> {
    let library = PathBuf::from("ui/material/material.slint");
    let libraries = HashMap::from([("material".to_owned(), library)]);
    let config = CompilerConfiguration::new()
        .with_edition((1, 19))
        .with_library_paths(libraries);
    slint_build::compile_with_config("ui/app.slint", config)
}
