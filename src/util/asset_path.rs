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

    // [spec:drt:req:bundle.assets.confined+1/test]
    #[test]
    fn paths_within_the_assets_are_read_lexically() {
        for (path, read) in [
            ("a/b.hfst", "a/b.hfst"),
            ("./a//b.hfst", "a/b.hfst"),
            ("a/../b.hfst", "b.hfst"),
            ("a/b/../../c", "c"),
            ("a/~b@:c", "a/~b@:c"),
            ("", ""),
        ] {
            assert_eq!(normalise(path).as_deref(), Ok(read), "{path}");
        }
    }

    // [spec:drt:req:bundle.assets.confined+1/test]
    #[test]
    fn paths_that_could_leave_the_assets_are_refused() {
        for (path, why) in [
            ("/etc/passwd", "an absolute path"),
            ("C:/x", "a Windows drive"),
            ("c:x", "a Windows drive"),
            ("~/x", "a home directory"),
            ("~user/x", "a home directory"),
            ("a\\b", "a backslash"),
            ("..\\x", "a backslash"),
            ("../x", "outside the bundle's assets"),
            ("a/../../x", "outside the bundle's assets"),
            ("a/./../..", "outside the bundle's assets"),
        ] {
            let refused = normalise(path).unwrap_err();
            assert!(refused.starts_with(why), "{path}: {refused}");
        }
    }

    // [spec:drt:req:bundle.assets.confined+1/test]
    /// What a grammar's includes rely on: `unrooted` judges a path by how it
    /// starts and what it holds, and leaves its `..`s to whoever knows where
    /// the path is read from.
    #[test]
    fn unrooted_leaves_climbing_to_the_caller() {
        for path in ["../x", "a/../../x", "..", "a/C:/x", "a/~", "a@b"] {
            assert_eq!(unrooted(path), Ok(()), "{path}");
        }
        for path in ["/x", "//server/share", "Z:", "~", "a/b\\c"] {
            assert!(unrooted(path).is_err(), "{path}");
        }
    }

    // [spec:drt:req:bundle.assets.confined+1/test]
    #[test]
    fn a_lexical_path_counts_how_far_it_climbs() {
        for (path, ups, read) in [
            ("a/b", 0, "a/b"),
            ("../a", 1, "../a"),
            ("a/../../b", 1, "../b"),
            ("../../a/./b/..", 2, "../../a"),
            ("/a/../../b", 0, "/b"),
            ("/", 0, "/"),
            ("./", 0, ""),
        ] {
            let lexical = Lexical::of(path);
            assert_eq!(lexical.ups, ups, "{path}");
            assert_eq!(lexical.to_string(), read, "{path}");
        }
    }

    // [spec:drt:req:bundle.assets.links/test]
    #[cfg(all(unix, feature = "fs"))]
    #[test]
    fn the_first_link_that_leaves_is_named() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().unwrap();
        let assets = root.path().join("assets");
        std::fs::create_dir_all(assets.join("a")).unwrap();
        std::fs::create_dir_all(root.path().join("out")).unwrap();
        symlink("../../out", assets.join("a/out")).unwrap();
        symlink("a", assets.join("in")).unwrap();
        symlink("a/nowhere", assets.join("dangling")).unwrap();
        let out = std::fs::canonicalize(root.path().join("out")).unwrap();
        let out = out.display();

        for (path, why) in [
            ("a/out/x", format!("`a/out` links to `{out}`, outside")),
            ("in/out/x", format!("`in/out` links to `{out}`, outside")),
            ("in/out", format!("`in/out` links to `{out}`, outside")),
        ] {
            let refused = linked_within(&assets, path).unwrap_err();
            assert!(refused.starts_with(&why), "{path}: {refused}");
        }
        for path in ["", "a", "in", "in/x", "missing/out/x", "dangling/x"] {
            assert_eq!(linked_within(&assets, path), Ok(()), "{path}");
        }
        assert_eq!(linked_within(&root.path().join("none"), "a/out/x"), Ok(()));
    }

    // [spec:drt:req:bundle.assets.confined+1/test]
    #[test]
    fn a_normalised_path_reads_the_same_again() {
        for path in ["a/./b/../c", "x//y/", "a/b/c/../../d", "./."] {
            let once = normalise(path).unwrap();
            assert_eq!(normalise(&once).as_deref(), Ok(once.as_str()), "{path}");
        }
    }
}
