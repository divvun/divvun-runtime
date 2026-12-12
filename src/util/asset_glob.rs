//! Glob patterns over a bundle's asset paths, which match alike in an
//! archive, in memory and in a directory.

#[cfg(feature = "fs")]
use std::path::Path;

#[cfg(feature = "fs")]
use crate::modules::Error;

// [spec:drt:req:bundle.assets.glob+3]
// [spec:drt:req:bundle.assets.glob-uniform]
/// A glob over asset paths. Its components are what `/` separates, empty
/// ones and `.` left out. In a component, `*` matches any run of characters
/// and `?` any one; a component that is `**` matches any number of
/// components, none among them but at the end. Everything else matches
/// itself.
///
/// A pattern that starts with `@` matches development paths, relative to the
/// bundle's directory, as `@` paths name files.
pub(crate) struct AssetGlob<'a> {
    dev: bool,
    components: Vec<&'a str>,
    /// How many leading components hold no wildcard: the directory the
    /// matches are under, which a walk of the file system starts from. The
    /// last component is never counted, so that a walk has something to
    /// match.
    literal: usize,
}

// [spec:drt:req:bundle.assets.glob+3]
// [spec:drt:req:bundle.assets.glob-uniform]
impl<'a> AssetGlob<'a> {
    pub(crate) fn new(pattern: &'a str) -> Self {
        let dev = pattern.starts_with('@');
        let components: Vec<&str> = pattern
            .strip_prefix('@')
            .unwrap_or(pattern)
            .split('/')
            .filter(|c| !c.is_empty() && *c != ".")
            .collect();
        let literal = components
            .iter()
            .take(components.len().saturating_sub(1))
            .take_while(|c| !is_wild(c))
            .count();
        Self {
            dev,
            components,
            literal,
        }
    }

    /// Whether the pattern is of development paths, starting with `@`.
    pub(crate) fn is_dev(&self) -> bool {
        self.dev
    }

    /// The asset path of the directory every match is under: the pattern's
    /// leading components that hold no wildcard, after the `@` of a
    /// development pattern.
    pub(crate) fn dir(&self) -> String {
        let dir = self.components[..self.literal].join("/");
        if self.dev { format!("@{dir}") } else { dir }
    }

    /// Whether `path`, an asset path with `/` between its components, matches.
    pub(crate) fn matches(&self, path: &str) -> bool {
        let path: Vec<&str> = path
            .split('/')
            .filter(|c| !c.is_empty() && *c != ".")
            .collect();
        match_components(&self.components, &path)
    }

    // [spec:drt:req:bundle.assets.glob.links]
    // [spec:drt:req:bundle.assets.links]
    /// The asset paths, `@` paths for a development pattern, of the files
    /// under `dir`, the host directory [`dir`](Self::dir) names, that match,
    /// links followed, so that a file is found under each path that reaches
    /// it. They come in order of their components, whatever order the file
    /// system lists a directory's entries in. A `dir` that does not exist, or is not
    /// a directory, has none; one that cannot be read fails, naming it. Names
    /// that are not UTF-8 name no asset, and are passed over. Before entering
    /// a directory through a link, the walk calls `enter` with its asset
    /// path, and stops at the first error that gives.
    #[cfg(feature = "fs")]
    pub(crate) fn walk(
        &self,
        dir: &Path,
        enter: &mut dyn FnMut(&str) -> Result<(), Error>,
    ) -> Result<Vec<String>, Error> {
        let rest = &self.components[self.literal..];
        let depth = (!rest.contains(&"**")).then_some(rest.len());
        let mut found = Vec::new();
        let mut link = |relative: &[String]| enter(&self.asset_path(relative));
        let mut file = |relative: &[String]| {
            if match_components(rest, relative) {
                found.push(self.asset_path(relative));
            }
        };
        walk_dir(
            dir,
            &mut Vec::new(),
            depth,
            &mut Vec::new(),
            &mut link,
            &mut file,
        )?;
        Ok(found)
    }

    /// The asset path of the file at `relative` under [`dir`](Self::dir).
    #[cfg(feature = "fs")]
    fn asset_path(&self, relative: &[String]) -> String {
        let components = self.components[..self.literal]
            .iter()
            .copied()
            .chain(relative.iter().map(String::as_str));
        let path = components.collect::<Vec<_>>().join("/");
        if self.dev { format!("@{path}") } else { path }
    }
}

fn is_wild(component: &str) -> bool {
    component.contains(['*', '?'])
}

/// Whether the pattern's components match the path's, a `**` among them
/// taking any number of the path's, and one at the end at least one: so
/// `dir/**` is what is under `dir`, in an archive as in a directory.
fn match_components<P: AsRef<str>>(pattern: &[&str], path: &[P]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", [])) => !path.is_empty(),
        Some((&"**", rest)) => (0..=path.len()).any(|skip| match_components(rest, &path[skip..])),
        Some((first, rest)) => match path.split_first() {
            Some((name, path)) => {
                match_component(first, name.as_ref()) && match_components(rest, path)
            }
            None => false,
        },
    }
}

// [spec:drt:req:bundle.assets.glob+3]
/// Whether `name` matches `pattern`, a component in which `*` matches any
/// run of characters and `?` any one.
fn match_component(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let (mut p, mut n) = (0, 0);
    // Where the last `*` is, and where in the name what it matches ends so
    // far: on a mismatch it takes one character more.
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
            }
            Some(&c) if c == '?' || c == name[n] => {
                p += 1;
                n += 1;
            }
            _ => match star {
                Some((star_p, star_n)) => {
                    p = star_p + 1;
                    n = star_n + 1;
                    star = Some((star_p, star_n + 1));
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

/// What tells a directory apart from every other on the host, however a
/// path reaches it.
#[cfg(all(unix, feature = "fs"))]
type DirId = (u64, u64);
#[cfg(all(not(unix), feature = "fs"))]
type DirId = std::path::PathBuf;

/// The device and inode of `dir`, or its real path where there are none.
#[cfg(feature = "fs")]
fn dir_id(dir: &Path) -> std::io::Result<DirId> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = std::fs::metadata(dir)?;
        Ok((metadata.dev(), metadata.ino()))
    }
    #[cfg(not(unix))]
    {
        std::fs::canonicalize(dir)
    }
}

// [spec:drt:req:bundle.assets.glob.links]
/// Calls `found` with the path, relative to the walk's start, of each file
/// under `dir`, `depth` levels down at most, every level when `None`, and
/// `enter` with that of each directory it is about to enter through a link,
/// stopping at the first error `enter` gives. It takes each directory's
/// entries in order of name, and does not enter a directory that `within`,
/// the directories on the walk's path down to `dir`, already holds, so a
/// link that loops is not followed round while every other path to a
/// directory is.
#[cfg(feature = "fs")]
fn walk_dir(
    dir: &Path,
    relative: &mut Vec<String>,
    depth: Option<usize>,
    within: &mut Vec<DirId>,
    enter: &mut dyn FnMut(&[String]) -> Result<(), Error>,
    found: &mut dyn FnMut(&[String]),
) -> Result<(), Error> {
    if depth == Some(0) {
        return Ok(());
    }
    let unreadable = |e| Error::wrap(e).at_file(dir.display().to_string());
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e)
            if relative.is_empty()
                && matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
        {
            return Ok(());
        }
        Err(e) => return Err(unreadable(e)),
    };
    let id = dir_id(dir).map_err(unreadable)?;
    if within.contains(&id) {
        return Ok(());
    }
    let mut named = Vec::new();
    for entry in entries {
        let entry = entry.map_err(unreadable)?;
        if let Ok(name) = entry.file_name().into_string() {
            named.push((name, entry));
        }
    }
    named.sort_by(|(a, _), (b, _)| a.cmp(b));
    within.push(id);
    for (name, entry) in named {
        let path = entry.path();
        relative.push(name);
        let below = depth.map(|d| d - 1);
        if path.is_dir() && below != Some(0) {
            if entry.file_type().is_ok_and(|kind| kind.is_symlink()) {
                enter(relative)?;
            }
            walk_dir(&path, relative, below, within, enter, found)?;
        } else if path.is_file() {
            found(relative);
        }
        relative.pop();
    }
    within.pop();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same<T: PartialEq<U> + std::fmt::Debug, U: std::fmt::Debug>(
        seen: &[T],
        want: &[U],
    ) -> Result<(), String> {
        if seen == want {
            Ok(())
        } else {
            Err(format!("got {seen:#?}\nwant {want:#?}"))
        }
    }

    // [spec:drt:req:bundle.assets.glob+3/test]
    #[test]
    fn a_star_stays_within_its_component() -> Result<(), String> {
        fn step() -> Vec<&'static str> {
            let glob = AssetGlob::new("errors-*.ftl");
            let paths = [
                "errors-en.ftl",
                "errors-.ftl",
                "errors-x/y.ftl",
                "sub/errors-en.ftl",
                "errors-en.ftl.bak",
            ];
            paths
                .into_iter()
                .filter(|path| glob.matches(path))
                .collect()
        }
        only_the_locale_files_match(step())
    }

    fn only_the_locale_files_match(matched: Vec<&'static str>) -> Result<(), String> {
        same(&matched, &["errors-en.ftl", "errors-.ftl"])?;
        Ok(())
    }

    // [spec:drt:req:bundle.assets.glob+3/test]
    #[test]
    fn stars_and_question_marks_backtrack() -> Result<(), String> {
        fn step() -> Vec<String> {
            let names = [
                ("a*b*c", "aXbYbZc"),
                ("*.?", "x.y"),
                ("**", "anything"),
                ("a*b", "aXc"),
                ("?", ""),
                ("é?", "éü"),
            ];
            (names.into_iter())
                .filter(|(pattern, name)| match_component(pattern, name))
                .map(|(pattern, name)| format!("{pattern} ~ {name}"))
                .collect()
        }
        components_backtrack(step())
    }

    fn components_backtrack(matched: Vec<String>) -> Result<(), String> {
        same(
            &matched,
            &["a*b*c ~ aXbYbZc", "*.? ~ x.y", "** ~ anything", "é? ~ éü"],
        )?;
        Ok(())
    }

    // [spec:drt:req:bundle.assets.glob+3/test]
    #[test]
    fn double_star_takes_any_number_of_components() -> Result<(), String> {
        fn step() -> Vec<String> {
            let paths = [
                ("models/**/*.hfst", "models/a.hfst"),
                ("models/**/*.hfst", "models/x/y/a.hfst"),
                ("models/**/*.hfst", "other/a.hfst"),
                ("**", "a/b/c"),
            ];
            (paths.into_iter())
                .filter(|(pattern, path)| AssetGlob::new(pattern).matches(path))
                .map(|(pattern, path)| format!("{pattern} ~ {path}"))
                .collect()
        }
        any_depth_matches(step())
    }

    fn any_depth_matches(matched: Vec<String>) -> Result<(), String> {
        let want = [
            "models/**/*.hfst ~ models/a.hfst",
            "models/**/*.hfst ~ models/x/y/a.hfst",
            "** ~ a/b/c",
        ];
        same(&matched, &want)?;
        Ok(())
    }

    // [spec:drt:req:bundle.assets.glob+3/test]
    #[test]
    fn a_trailing_double_star_takes_one_or_more() -> Result<(), String> {
        fn step() -> Vec<String> {
            let paths = [
                ("models/**", "models/a.hfst"),
                ("models/**", "models/sub/b.hfst"),
                ("models/**", "models"),
                ("a/**/b", "a/b"),
                ("**", ""),
            ];
            (paths.into_iter())
                .filter(|(pattern, path)| AssetGlob::new(pattern).matches(path))
                .map(|(pattern, path)| format!("{pattern} ~ {path}"))
                .collect()
        }
        something_under_matches(step())
    }

    fn something_under_matches(matched: Vec<String>) -> Result<(), String> {
        let want = [
            "models/** ~ models/a.hfst",
            "models/** ~ models/sub/b.hfst",
            "a/**/b ~ a/b",
        ];
        same(&matched, &want)?;
        Ok(())
    }

    // [spec:drt:req:bundle.assets.glob+3/test]
    #[test]
    fn the_literal_directory_is_where_walks_start() -> Result<(), String> {
        fn step() -> Vec<String> {
            let patterns = [
                "./models//sub/*.hfst",
                "@../data/*/x.ftl",
                "a/b",
                "*.ftl",
                "",
            ];
            let mut seen: Vec<String> = (patterns.into_iter())
                .map(|pattern| {
                    let dir = AssetGlob::new(pattern).dir();
                    format!("{pattern} -> {dir}")
                })
                .collect();
            let matched = AssetGlob::new("").matches("x");
            seen.push(format!("matches x: {matched}"));
            seen
        }
        walks_start_at_the_literal_directory(step())
    }

    fn walks_start_at_the_literal_directory(seen: Vec<String>) -> Result<(), String> {
        let want = [
            "./models//sub/*.hfst -> models/sub",
            "@../data/*/x.ftl -> @../data",
            "a/b -> a",
            "*.ftl -> ",
            " -> ",
            "matches x: false",
        ];
        same(&seen, &want)?;
        Ok(())
    }

    /// A new directory holding an empty file at each of `paths`.
    #[cfg(feature = "fs")]
    fn tree(paths: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for path in paths {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        dir
    }

    // [spec:drt:req:bundle.assets.glob+3/test]
    #[cfg(feature = "fs")]
    #[test]
    fn a_walk_gives_asset_paths_from_its_root() -> Result<(), String> {
        /// What each pattern matches under a tree, walked from the directory
        /// its literal components name there, as `load_files_glob` walks it.
        fn step() -> Vec<Vec<String>> {
            let root = tree(&["x.ftl", "m/a.hfst", "m/s/b.hfst", "m/s/t/c.hfst"]);
            let patterns = [
                "m/*.hfst",
                "m/*/*.hfst",
                "*/s/?.hfst",
                "m/**/*.hfst",
                "m/s/**",
                "**/x.ftl",
                "@./m/s/*.hfst",
                "x.ftl",
                "nowhere/*",
                "nowhere/**",
                "x.ftl/*",
                "m",
            ];
            (patterns.into_iter())
                .map(|pattern| {
                    let glob = AssetGlob::new(pattern);
                    let dir = root.path().join(glob.dir().trim_start_matches('@'));
                    let mut found = glob.walk(&dir, &mut |_| Ok(())).unwrap();
                    found.sort();
                    found
                })
                .collect()
        }
        walks_give_asset_paths(step())
    }

    fn walks_give_asset_paths(found: Vec<Vec<String>>) -> Result<(), String> {
        let want: [&[&str]; 12] = [
            &["m/a.hfst"],
            &["m/s/b.hfst"],
            &["m/s/b.hfst"],
            &["m/a.hfst", "m/s/b.hfst", "m/s/t/c.hfst"],
            &["m/s/b.hfst", "m/s/t/c.hfst"],
            &["x.ftl"],
            &["@m/s/b.hfst"],
            &["x.ftl"],
            &[],
            &[],
            &[],
            &[],
        ];
        same(&found, &want)?;
        Ok(())
    }

    // [spec:drt:req:bundle.assets.glob+3/test]
    #[cfg(all(unix, feature = "fs"))]
    #[test]
    fn walks_go_only_as_deep_as_the_pattern() -> Result<(), String> {
        // As root the lock does not hold and the deep walk reads the
        // directory, so then only the shallow walk is judged.
        fn step() -> Vec<Result<Vec<String>, String>> {
            use std::os::unix::fs::PermissionsExt;

            let dir = tree(&["m/a.hfst", "m/locked/b.hfst"]);
            let locked = dir.path().join("m/locked");
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
            let readable = std::fs::read_dir(&locked).is_ok();
            let shallow = AssetGlob::new("m/*.hfst").walk(&dir.path().join("m"), &mut |_| Ok(()));
            let deep = AssetGlob::new("m/**/*.hfst").walk(&dir.path().join("m"), &mut |_| Ok(()));
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();

            let walks = if readable {
                vec![shallow]
            } else {
                vec![shallow, deep]
            };
            (walks.into_iter())
                .map(|walk| walk.map_err(|e| format!("{e:?}")))
                .collect()
        }
        only_the_deep_walk_meets_the_lock(step())
    }

    fn only_the_deep_walk_meets_the_lock(
        walks: Vec<Result<Vec<String>, String>>,
    ) -> Result<(), String> {
        match walks.as_slice() {
            [Ok(shallow)] | [Ok(shallow), Err(..)] if shallow != &["m/a.hfst"] => {
                Err(format!("the shallow walk found {shallow:?}"))
            }
            [Ok(..)] => Ok(()),
            [Ok(..), Err(deep)] if deep.contains("locked") => Ok(()),
            other => Err(format!("walked {other:#?}")),
        }
    }

    // [spec:drt:req:bundle.assets.glob+3/test]
    #[cfg(all(unix, feature = "fs"))]
    #[test]
    fn links_are_followed_but_not_round_loops() -> Result<(), String> {
        fn step() -> Vec<Vec<String>> {
            let dir = tempfile::tempdir().unwrap();
            let outside = tempfile::tempdir().unwrap();
            std::fs::create_dir(dir.path().join("sub")).unwrap();
            std::fs::write(dir.path().join("x.ftl"), "").unwrap();
            std::fs::write(outside.path().join("y.ftl"), "").unwrap();
            std::os::unix::fs::symlink(dir.path(), dir.path().join("sub/back")).unwrap();
            std::os::unix::fs::symlink(outside.path(), dir.path().join("sub/out")).unwrap();

            let mut everywhere = AssetGlob::new("**/*.ftl")
                .walk(dir.path(), &mut |_| Ok(()))
                .unwrap();
            everywhere.sort();
            let mut under_sub = AssetGlob::new("sub/*/*.ftl")
                .walk(&dir.path().join("sub"), &mut |_| Ok(()))
                .unwrap();
            under_sub.sort();
            vec![everywhere, under_sub]
        }
        each_link_followed_once(step())
    }

    fn each_link_followed_once(found: Vec<Vec<String>>) -> Result<(), String> {
        let want: [&[&str]; 2] = [
            &["sub/out/y.ftl", "x.ftl"],
            &["sub/back/x.ftl", "sub/out/y.ftl"],
        ];
        same(&found, &want)?;
        Ok(())
    }

    // [spec:drt:req:bundle.assets.glob.links/test]
    #[cfg(all(unix, feature = "fs"))]
    #[test]
    fn a_linked_sibling_gives_both_paths_in_order() -> Result<(), String> {
        fn step() -> Vec<Vec<String>> {
            let dir = tree(&["a/s/y.ftl", "a/x.ftl", "c/x.ftl", "d/x.ftl", "e/x.ftl"]);
            std::os::unix::fs::symlink("a", dir.path().join("b")).unwrap();
            std::os::unix::fs::symlink("../c", dir.path().join("e/f")).unwrap();

            let mut found: Vec<Vec<String>> = (0..3)
                .map(|_| {
                    AssetGlob::new("**/*.ftl")
                        .walk(dir.path(), &mut |_| Ok(()))
                        .unwrap()
                })
                .collect();
            let siblings = AssetGlob::new("*/x.ftl")
                .walk(dir.path(), &mut |_| Ok(()))
                .unwrap();
            found.push(siblings);
            found
        }
        both_paths_in_order(step())
    }

    fn both_paths_in_order(found: Vec<Vec<String>>) -> Result<(), String> {
        let every: &[&str] = &[
            "a/s/y.ftl",
            "a/x.ftl",
            "b/s/y.ftl",
            "b/x.ftl",
            "c/x.ftl",
            "d/x.ftl",
            "e/f/x.ftl",
            "e/x.ftl",
        ];
        let siblings: &[&str] = &["a/x.ftl", "b/x.ftl", "c/x.ftl", "d/x.ftl", "e/x.ftl"];
        same(&found, &[every, every, every, siblings])?;
        Ok(())
    }

    // [spec:drt:req:bundle.assets.glob.links/test]
    #[cfg(all(unix, feature = "fs"))]
    #[test]
    fn a_walk_round_a_link_loop_ends() -> Result<(), String> {
        fn step() -> Vec<Vec<String>> {
            let dir = tree(&["a/x.ftl", "b/y.ftl", "c/z.ftl"]);
            std::os::unix::fs::symlink(".", dir.path().join("a/self")).unwrap();
            std::os::unix::fs::symlink("../b", dir.path().join("a/to-b")).unwrap();
            std::os::unix::fs::symlink("..", dir.path().join("a/up")).unwrap();
            std::os::unix::fs::symlink("../a", dir.path().join("b/to-a")).unwrap();

            let from_root = AssetGlob::new("**/*.ftl")
                .walk(dir.path(), &mut |_| Ok(()))
                .unwrap();
            let from_b = AssetGlob::new("**/*.ftl")
                .walk(&dir.path().join("b"), &mut |_| Ok(()))
                .unwrap();
            vec![from_root, from_b]
        }
        loops_walked_once(step())
    }

    fn loops_walked_once(found: Vec<Vec<String>>) -> Result<(), String> {
        let want: [&[&str]; 2] = [
            &[
                "a/to-b/y.ftl",
                "a/x.ftl",
                "b/to-a/x.ftl",
                "b/y.ftl",
                "c/z.ftl",
            ],
            &["to-a/up/c/z.ftl", "to-a/x.ftl", "y.ftl"],
        ];
        same(&found, &want)?;
        Ok(())
    }

    // [spec:drt:req:bundle.assets.links/test]
    #[cfg(all(unix, feature = "fs"))]
    #[test]
    fn a_walk_asks_before_entering_a_linked_directory() -> Result<(), String> {
        fn step() -> Vec<String> {
            let dir = tree(&["m/a.ftl", "x.ftl"]);
            std::os::unix::fs::symlink("m", dir.path().join("n")).unwrap();
            std::os::unix::fs::symlink("x.ftl", dir.path().join("y.ftl")).unwrap();

            let mut asked = Vec::new();
            let mut found = AssetGlob::new("*/*.ftl")
                .walk(dir.path(), &mut |link| {
                    asked.push(link.to_string());
                    Ok(())
                })
                .unwrap();
            found.sort();
            let nested = format!("`*/*.ftl` found {found:?}, asked about {asked:?}");

            let mut asked = Vec::new();
            let found = AssetGlob::new("*.ftl")
                .walk(dir.path(), &mut |link| {
                    asked.push(link.to_string());
                    Ok(())
                })
                .unwrap();
            let flat = format!("`*.ftl` found {}, asked about {asked:?}", found.len());

            let refused = AssetGlob::new("**/*.ftl")
                .walk(dir.path(), &mut |link| {
                    Err(Error::msg(format!("no {link}")))
                })
                .map_err(|e| e.to_string());
            vec![nested, flat, format!("`**/*.ftl` gave {refused:?}")]
        }
        asked_before_each_link(step())
    }

    fn asked_before_each_link(seen: Vec<String>) -> Result<(), String> {
        let want = [
            r#"`*/*.ftl` found ["m/a.ftl", "n/a.ftl"], asked about ["n"]"#,
            "`*.ftl` found 2, asked about []",
            r#"`**/*.ftl` gave Err("no n")"#,
        ];
        same(&seen, &want)?;
        Ok(())
    }
}
