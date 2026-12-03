use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use crate::{
    CompileError,
    ast::{Item, Program},
    parse_source,
};

/// Carga un archivo `.fr` y resuelve recursivamente sus declaraciones `import "..."`
/// en un único `Program` unificado, previniendo ciclos de importación.
pub fn load_program_from_file(entry: &Path) -> Result<Program, CompileError> {
    let abs_entry = fs::canonicalize(entry).map_err(|err| CompileError::IoError {
        path: entry.display().to_string(),
        message: err.to_string(),
    })?;

    let mut visited = HashSet::new();
    let mut stack = HashSet::new();
    let mut items = Vec::new();

    load_recursive(&abs_entry, &mut visited, &mut stack, &mut items)?;
    Ok(Program { items })
}

fn load_recursive(
    file_path: &Path,
    visited: &mut HashSet<PathBuf>,
    stack: &mut HashSet<PathBuf>,
    out_items: &mut Vec<crate::span::Spanned<Item>>,
) -> Result<(), CompileError> {
    if stack.contains(file_path) {
        return Err(CompileError::CodegenError {
            message: format!("Ciclo de importación detectado en '{}'", file_path.display()),
        });
    }
    if visited.contains(file_path) {
        return Ok(());
    }

    stack.insert(file_path.to_path_buf());
    let src = fs::read_to_string(file_path).map_err(|err| CompileError::IoError {
        path: file_path.display().to_string(),
        message: err.to_string(),
    })?;
    let program = parse_source(&src)?;
    let base_dir = file_path.parent().unwrap_or_else(|| Path::new("."));

    for item in program.items {
        if let Item::Import(rel_path) = &item.node {
            let target = base_dir.join(rel_path);
            let abs_target = fs::canonicalize(&target).map_err(|err| CompileError::IoError {
                path: target.display().to_string(),
                message: err.to_string(),
            })?;
            load_recursive(&abs_target, visited, stack, out_items)?;
        } else {
            out_items.push(item);
        }
    }

    stack.remove(file_path);
    visited.insert(file_path.to_path_buf());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_multi_file_imports_into_single_program() {
        let dir = std::env::temp_dir().join("flowrust_loader_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        fs::write(
            dir.join("types.fr"),
            "enum Role {\n    Admin,\n    Member,\n}\n",
        )
        .unwrap();
        fs::write(
            dir.join("main.fr"),
            "import \"types.fr\"\nstruct UserDto {\n    id: int\n    role: Role\n}\n",
        )
        .unwrap();

        let program = load_program_from_file(&dir.join("main.fr")).unwrap();
        assert_eq!(program.items.len(), 2);
        assert!(matches!(program.items[0].node, Item::Enum(_)));
        assert!(matches!(program.items[1].node, Item::Struct(_)));

        let _ = fs::remove_dir_all(&dir);
    }
}
