//! The example models that come with Smoldyn, for the Examples menu.
//!
//! Examples write output files next to themselves, so the window opens a
//! copy of an example's folder rather than the original.

use std::path::{Path, PathBuf};

/// Example categories that are for testing Smoldyn, not for learning it.
const SKIPPED: [&str; 5] = ["S94_archive", "S95_regression", "S96_bugs", "S97_libsmoldyn", "S98_utilityprograms"];

/// Files larger than this, such as movies and image stacks, aren't copied.
const MAX_COPIED_FILE: u64 = 2_000_000;

/// One category, such as "S8_reactions", with its models.
#[derive(Clone, Debug, PartialEq)]
pub struct Category {
    pub name: String,
    /// Models directly in the category folder.
    pub models: Vec<PathBuf>,
    /// Example folders, each with its models.
    pub folders: Vec<(String, Vec<PathBuf>)>,
}

/// Finds Smoldyn's examples folder: `SMOLDYN_EXAMPLES` if set, then next to
/// the program (in a macOS app's Resources, or an installation's share
/// folder), then the source tree the program was built from.
pub fn examples_folder() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::var_os("SMOLDYN_EXAMPLES") {
        candidates.push(PathBuf::from(dir));
    }
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        candidates.push(exe_dir.join("../Resources/examples"));
        candidates.push(exe_dir.join("../share/smoldyn/examples"));
    }
    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples"));
    candidates.into_iter().find(|d| d.is_dir()).and_then(|d| d.canonicalize().ok())
}

/// Lists the example models under `root`, by category, in a natural order
/// (S2 before S10).
pub fn scan(root: &Path) -> Vec<Category> {
    let mut categories: Vec<Category> = subfolders(root)
        .into_iter()
        .filter_map(|dir| {
            let name = file_name(&dir);
            if !name.starts_with('S') || SKIPPED.contains(&name.as_str()) {
                return None;
            }
            let folders: Vec<(String, Vec<PathBuf>)> = subfolders(&dir).into_iter().map(|f| (file_name(&f), models_in(&f))).filter(|(_, m)| !m.is_empty()).collect();
            let category = Category { name, models: models_in(&dir), folders };
            (!category.models.is_empty() || !category.folders.is_empty()).then_some(category)
        })
        .collect();
    categories.sort_by_key(|c| natural_key(&c.name));
    categories
}

/// Copies the folder holding `model`, which is under `root`, to the same
/// place under `copy_root`, and returns the copied model's path. A folder
/// that was copied before is reused, so changes made to it are kept. Only
/// the folder's own files are copied, not large ones, and its subfolders
/// are made empty, since models sometimes write into them.
pub fn copy_example(root: &Path, model: &Path, copy_root: &Path) -> std::io::Result<PathBuf> {
    let relative = model.strip_prefix(root).map_err(|_| std::io::Error::other("the model is not in the examples folder"))?;
    let copy = copy_root.join(relative);
    if copy.is_file() {
        return Ok(copy);
    }
    let from = model.parent().unwrap_or(root);
    let to = copy.parent().unwrap_or(copy_root);
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            std::fs::create_dir_all(&target)?;
        } else if kind.is_file() && entry.metadata()?.len() <= MAX_COPIED_FILE && !target.exists() {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(copy)
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    found.sort_by_key(|p| natural_key(&file_name(p)));
    found
}

/// The configuration files in `dir`: text files with a `dim` statement,
/// which leaves out output files and files that other models read.
fn models_in(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt") && p.is_file() && is_model(p))
        .collect();
    found.sort_by_key(|p| natural_key(&file_name(p)));
    found
}

fn is_model(path: &Path) -> bool {
    if std::fs::metadata(path).map(|m| m.len() > MAX_COPIED_FILE).unwrap_or(true) {
        return false;
    }
    let Ok(text) = std::fs::read(path) else { return false };
    String::from_utf8_lossy(&text).lines().any(|line| {
        let mut words = line.split_whitespace();
        words.next() == Some("dim") && words.next().is_some_and(|w| w.parse::<u32>().is_ok())
    })
}

fn file_name(path: &Path) -> String { path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() }

/// Sorts numbers within names by value, so "S2" comes before "S10".
fn natural_key(name: &str) -> Vec<(String, u64)> {
    let mut key = Vec::new();
    let mut text = String::new();
    let mut digits = String::new();
    for c in name.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            if !digits.is_empty() {
                key.push((std::mem::take(&mut text), digits.parse().unwrap_or(0)));
                digits.clear();
            }
            text.push(c.to_ascii_lowercase());
        }
    }
    key.push((text, digits.parse().unwrap_or(0)));
    key
}

#[cfg(test)]
mod tests {
    use super::{copy_example, examples_folder, natural_key, scan};

    #[test]
    fn natural_order() {
        let mut names = vec!["S10_boxes", "S2_config", "S1_intro", "S9_compartments"];
        names.sort_by_key(|n| natural_key(n));
        assert_eq!(names, vec!["S1_intro", "S2_config", "S9_compartments", "S10_boxes"]);
    }

    #[test]
    fn finds_smoldyns_examples() {
        let root = examples_folder().expect("the examples in the source tree");
        let categories = scan(&root);
        let names: Vec<&str> = categories.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names[0], "S1_intro");
        assert!(names.contains(&"S8_reactions") && !names.contains(&"S95_regression"), "{names:?}");
        let reactions = categories.iter().find(|c| c.name == "S8_reactions").unwrap();
        let bireact = &reactions.folders.iter().find(|(f, _)| f == "bireact").unwrap().1;
        assert!(bireact.iter().any(|m| m.ends_with("bireactAB.txt")));
        assert!(!bireact.iter().any(|m| m.ends_with("bireactABout.txt")), "output files aren't models");
    }

    #[test]
    fn copies_an_example_folder_once() {
        let dir = std::env::temp_dir().join(format!("smoldyn-gui-examples-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("examples");
        let example = root.join("S1_intro").join("demo");
        std::fs::create_dir_all(example.join("images")).unwrap();
        std::fs::write(example.join("model.txt"), "dim 2\nread_file other.txt\n").unwrap();
        std::fs::write(example.join("other.txt"), "species A\n").unwrap();
        std::fs::write(example.join("images").join("big.tif"), "x").unwrap();

        let copies = dir.join("copies");
        let copy = copy_example(&root, &example.join("model.txt"), &copies).unwrap();
        assert_eq!(copy, copies.join("S1_intro/demo/model.txt"));
        assert!(copy.is_file() && copies.join("S1_intro/demo/other.txt").is_file(), "the files it reads come too");
        assert!(copies.join("S1_intro/demo/images").is_dir() && !copies.join("S1_intro/demo/images/big.tif").exists());

        std::fs::write(&copy, "dim 2\n# edited\n").unwrap();
        assert_eq!(copy_example(&root, &example.join("model.txt"), &copies).unwrap(), copy);
        assert!(std::fs::read_to_string(&copy).unwrap().contains("edited"), "an earlier copy is kept");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
