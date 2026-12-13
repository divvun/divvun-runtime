//! Asset paths, read lexically, and refused when they could name anything but
//! the bundle's assets.

use std::path::{Component, Path};

// [spec:drt:req:bundle.assets.confined+1]
/// Fails, saying why, for a path that names something outside whatever
/// directory it is read from, whatever its `..`s: an absolute path, one on a
/// Windows drive, one in a home directory, and one with a backslash, which
/// Windows would read as a separator.
pub(crate) fn unrooted(path: &str) -> Result<(), &'static str> {
    let absolute = Path::new(path)
        .components()
        .any(|c| matches!(c, Component::Prefix(_) | Component::RootDir));
    if path.starts_with('/') || absolute {
        return Err("an absolute path, outside the bundle's assets");
    }
    if let [drive, b':', ..] = path.as_bytes()
        && drive.is_ascii_alphabetic()
    {
        return Err("a Windows drive, outside the bundle's assets");
    }
    if path.starts_with('~') {
        return Err("a home directory, outside the bundle's assets");
    }
    if path.contains('\\') {
        return Err("a backslash, which no asset path has");
    }
    Ok(())
}

// [spec:drt:req:bundle.assets.confined+1]
/// `path`, an asset path, read lexically as [`Lexical`] reads it. Fails,
/// saying why, for one that is [`unrooted`] or whose `..`s climb out of the
/// assets.
pub(crate) fn normalise(path: &str) -> Result<String, &'static str> {
    unrooted(path)?;
    let lexical = Lexical::of(path);
    if lexical.ups > 0 {
        return Err("outside the bundle's assets");
    }
    Ok(lexical.to_string())
}

// [spec:drt:req:bundle.assets.links]
/// Fails, saying which link leads where, when `path`, a normalised asset path
/// under the directory `assets`, leads through a link to anything outside the
/// real path of `assets`. Only what is there is followed: a path whose next
/// component is missing, or a link that does not resolve, leads nowhere a
/// read could reach, and passes, as does any path under an `assets` that is
/// not there.
#[cfg(feature = "fs")]
pub(crate) fn linked_within(assets: &Path, path: &str) -> Result<(), String> {
    let Ok(root) = std::fs::canonicalize(assets) else {
        return Ok(());
    };
    let mut on_disk = assets.to_path_buf();
    let mut link = String::new();
    for part in path.split('/').filter(|part| !part.is_empty()) {
        on_disk.push(part);
        if !link.is_empty() {
            link.push('/');
        }
        link.push_str(part);
        match std::fs::symlink_metadata(&on_disk) {
            Ok(meta) if meta.file_type().is_symlink() => {}
            Ok(_) => continue,
            Err(_) => return Ok(()),
        }
        match std::fs::canonicalize(&on_disk) {
            Ok(real) if real.starts_with(&root) => {}
            Ok(real) => {
                return Err(format!(
                    "`{link}` links to `{}`, outside the bundle's assets",
                    real.display()
                ));
            }
            Err(_) => return Ok(()),
        }
    }
    Ok(())
}

/// A `/`-separated path read lexically: `.` and empty components dropped, and
/// each `..` taking away the component before it, or, with none, climbing
/// above where the path starts.
pub(crate) struct Lexical<'a> {
    absolute: bool,
    /// How many directories above where it starts the path climbs.
    pub(crate) ups: usize,
    parts: Vec<&'a str>,
}

impl<'a> Lexical<'a> {
    // [spec:drt:req:bundle.assets.confined+1]
    pub(crate) fn of(path: &'a str) -> Lexical<'a> {
        let mut lexical = Lexical {
            absolute: path.starts_with('/'),
            ups: 0,
            parts: Vec::new(),
        };
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    if lexical.parts.pop().is_none() && !lexical.absolute {
                        lexical.ups += 1;
                    }
                }
                part => lexical.parts.push(part),
            }
        }
        lexical
    }
}

impl std::fmt::Display for Lexical<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.absolute {
            f.write_str("/")?;
        }
        for _ in 0..self.ups {
            f.write_str("../")?;
        }
        f.write_str(&self.parts.join("/"))
    }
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

    // [spec:drt:req:bundle.assets.confined+1/test]
    #[test]
    fn paths_within_the_assets_are_read_lexically() -> Result<(), String> {
        fn step() -> Vec<Result<String, &'static str>> {
            [
                "a/b.hfst",
                "./a//b.hfst",
                "a/../b.hfst",
                "a/b/../../c",
                "a/~b@:c",
                "",
            ]
            .into_iter()
            .map(|path| normalise(path))
            .collect()
        }
        read_within(step())
    }

    fn read_within(seen: Vec<Result<String, &'static str>>) -> Result<(), String> {
        let want = ["a/b.hfst", "a/b.hfst", "b.hfst", "c", "a/~b@:c", ""];
        let seen: Vec<_> = seen.iter().map(Result::as_deref).collect();
        same(&seen, &want.map(Ok))?;
        Ok(())
    }

    // [spec:drt:req:bundle.assets.confined+1/test]
    #[test]
    fn paths_that_could_leave_the_assets_are_refused() -> Result<(), String> {
        fn step() -> Vec<Result<String, &'static str>> {
            [
                "/etc/passwd",
                "C:/x",
                "c:x",
                "~/x",
                "~user/x",
                "a\\b",
                "..\\x",
                "../x",
                "a/../../x",
                "a/./../..",
            ]
            .into_iter()
            .map(|path| normalise(path))
            .collect()
        }
        refused_as_outside(step())
    }

    fn refused_as_outside(seen: Vec<Result<String, &'static str>>) -> Result<(), String> {
        let why = [
            "an absolute path",
            "a Windows drive",
            "a Windows drive",
            "a home directory",
            "a home directory",
            "a backslash",
            "a backslash",
            "outside the bundle's assets",
            "outside the bundle's assets",
            "outside the bundle's assets",
        ];
        let refused = seen
            .iter()
            .zip(why)
            .all(|(seen, why)| seen.as_ref().is_err_and(|refused| refused.starts_with(why)));
        if refused && seen.len() == why.len() {
            Ok(())
        } else {
            Err(format!("got {seen:#?}\nwant refusals starting {why:#?}"))
        }
    }

    // [spec:drt:req:bundle.assets.confined+1/test]
    /// What a grammar's includes rely on: `unrooted` judges a path by how it
    /// starts and what it holds, and leaves its `..`s to whoever knows where
    /// the path is read from.
    #[test]
    fn unrooted_leaves_climbing_to_the_caller() -> Result<(), String> {
        fn step() -> Vec<&'static str> {
            let paths = [
                "../x",
                "a/../../x",
                "..",
                "a/C:/x",
                "a/~",
                "a@b",
                "/x",
                "//server/share",
                "Z:",
                "~",
                "a/b\\c",
            ];
            paths
                .into_iter()
                .filter(|path| unrooted(path).is_ok())
                .collect()
        }
        only_the_rooted_pass(step())
    }

    fn only_the_rooted_pass(passed: Vec<&'static str>) -> Result<(), String> {
        same(
            &passed,
            &["../x", "a/../../x", "..", "a/C:/x", "a/~", "a@b"],
        )?;
        Ok(())
    }

    // [spec:drt:req:bundle.assets.confined+1/test]
    #[test]
    fn a_lexical_path_counts_how_far_it_climbs() -> Result<(), String> {
        fn step() -> Vec<(usize, String)> {
            let paths = [
                "a/b",
                "../a",
                "a/../../b",
                "../../a/./b/..",
                "/a/../../b",
                "/",
                "./",
            ];
            (paths.into_iter())
                .map(|path| {
                    let lexical = Lexical::of(path);
                    (lexical.ups, lexical.to_string())
                })
                .collect()
        }
        climbs_counted(step())
    }

    fn climbs_counted(seen: Vec<(usize, String)>) -> Result<(), String> {
        let want = [
            (0, "a/b"),
            (1, "../a"),
            (1, "../b"),
            (2, "../../a"),
            (0, "/b"),
            (0, "/"),
            (0, ""),
        ];
        let seen: Vec<_> = (seen.iter())
            .map(|(ups, read)| (*ups, read.as_str()))
            .collect();
        same(&seen, &want)?;
        Ok(())
    }

    // [spec:drt:req:bundle.assets.links/test]
    #[cfg(all(unix, feature = "fs"))]
    #[test]
    fn the_first_link_that_leaves_is_named() -> Result<(), String> {
        fn step() -> Vec<Result<(), String>> {
            use std::os::unix::fs::symlink;

            let root = tempfile::tempdir().unwrap();
            let assets = root.path().join("assets");
            std::fs::create_dir_all(assets.join("a")).unwrap();
            std::fs::create_dir_all(root.path().join("out")).unwrap();
            symlink("../../out", assets.join("a/out")).unwrap();
            symlink("a", assets.join("in")).unwrap();
            symlink("a/nowhere", assets.join("dangling")).unwrap();
            let out = std::fs::canonicalize(root.path().join("out")).unwrap();
            let out = out.display().to_string();

            let paths = [
                "a/out/x",
                "in/out/x",
                "in/out",
                "",
                "a",
                "in",
                "in/x",
                "missing/out/x",
                "dangling/x",
            ];
            let mut seen: Vec<_> = (paths.into_iter())
                .map(|path| linked_within(&assets, path))
                .collect();
            seen.push(linked_within(&root.path().join("none"), "a/out/x"));
            (seen.into_iter())
                .map(|gave| gave.map_err(|e| e.replace(&out, "OUT")))
                .collect()
        }
        refused_at_the_link_out(step())
    }

    fn refused_at_the_link_out(seen: Vec<Result<(), String>>) -> Result<(), String> {
        let refused = [
            "`a/out` links to `OUT`, outside",
            "`in/out` links to `OUT`, outside",
            "`in/out` links to `OUT`, outside",
        ];
        let named = (seen.iter().zip(refused))
            .all(|(seen, why)| seen.as_ref().is_err_and(|e| e.starts_with(why)));
        let passed = seen.len() == 10 && seen[refused.len()..].iter().all(Result::is_ok);
        if named && passed {
            Ok(())
        } else {
            Err(format!(
                "got {seen:#?}\nwant refusals starting {refused:#?}, then 7 passes"
            ))
        }
    }

    // [spec:drt:req:bundle.assets.confined+1/test]
    #[test]
    fn a_normalised_path_reads_the_same_again() -> Result<(), String> {
        fn step() -> Vec<(String, Result<String, &'static str>)> {
            (["a/./b/../c", "x//y/", "a/b/c/../../d", "./."].into_iter())
                .map(|path| {
                    let once = normalise(path).expect(path);
                    let again = normalise(&once);
                    (once, again)
                })
                .collect()
        }
        read_the_same_again(step())
    }

    fn read_the_same_again(
        seen: Vec<(String, Result<String, &'static str>)>,
    ) -> Result<(), String> {
        match (seen.iter()).find(|(once, again)| again.as_deref() != Ok(once.as_str())) {
            Some((once, again)) => Err(format!("{once:?} read again as {again:?}")),
            None if seen.len() == 4 => Ok(()),
            None => Err(format!("{} paths read", seen.len())),
        }
    }
}
