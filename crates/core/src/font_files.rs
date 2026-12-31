//! Font file discovery on Linux systems, covering `/usr/share/fonts`, XDG data folders,
//! NixOS system font directories, and fontconfig `<dir>` entries.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Return every font file on this Linux system, deduplicated by canonical path, with
/// `/usr/share/fonts` entries ordered first.
pub fn linux_font_files() -> Vec<PathBuf> {
    files_in(&folders(Path::new("/"), |name| std::env::var_os(name)))
}

fn folders(root: &Path, env: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let whole = |path: PathBuf| path.is_absolute().then_some(path);
    let home = env("HOME").map(PathBuf::from).and_then(whole);
    let data = env("XDG_DATA_HOME")
        .map(PathBuf::from)
        .and_then(whole)
        .or_else(|| Some(home.as_ref()?.join(".local/share")));
    let mut folders = vec![root.join("usr/share/fonts"), root.join("usr/local/share/fonts")];
    folders.extend(data.as_ref().map(|dir| dir.join("fonts")));
    folders.extend(home.as_ref().map(|dir| dir.join(".fonts")));
    if let Some(dirs) = env("XDG_DATA_DIRS") {
        folders.extend(std::env::split_paths(&dirs).filter_map(whole).map(|dir| dir.join("fonts")));
    }
    folders.push(root.join("run/current-system/sw/share/X11/fonts"));
    folders.extend(fontconfig_folders(&root.join("etc/fonts"), home.as_deref(), data.as_deref()));
    folders
}

fn fontconfig_folders(etc: &Path, home: Option<&Path>, data: Option<&Path>) -> Vec<PathBuf> {
    let mut parts: Vec<PathBuf> = std::fs::read_dir(etc.join("conf.d"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    parts.retain(|part| part.extension().is_some_and(|ext| ext == "conf"));
    parts.sort();
    let mut folders = Vec::new();
    for file in [etc.join("fonts.conf"), etc.join("local.conf")].into_iter().chain(parts) {
        let Ok(text) = std::fs::read_to_string(file) else { continue };
        let stripped: String = text
            .split("<!--")
            .enumerate()
            .map(|(i, part)| if i == 0 { part } else { after(part, "-->") })
            .collect();
        for dir in stripped.split("<dir").skip(1) {
            let Some((attrs, rest)) = dir.split_once('>') else { continue };
            let Some((path, _)) = rest.split_once("</dir>") else { continue };
            let path = path.trim();
            let folder = if attrs.contains("\"xdg\"") {
                data.map(|dir| dir.join(path))
            } else if let Some(rel) = path.strip_prefix("~/") {
                home.map(|dir| dir.join(rel))
            } else {
                Some(PathBuf::from(path))
            };
            folders.extend(folder.filter(|folder| folder.is_absolute()));
        }
    }
    folders
}

fn after<'a>(text: &'a str, mark: &str) -> &'a str {
    text.split_once(mark).map_or("", |(_, rest)| rest)
}

fn files_in(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut files = Vec::new();
    let mut left: Vec<PathBuf> =
        folders.iter().rev().filter_map(|folder| folder.canonicalize().ok()).collect();
    while let Some(folder) = left.pop() {
        if !seen.insert(folder.clone()) {
            continue;
        }
        let mut inside = Vec::new();
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let (Ok(kind), path) = (entry.file_type(), entry.path()) else { continue };
            if kind.is_symlink() {
                inside.extend(path.canonicalize().ok().map(|target| (target.is_dir(), target)));
            } else {
                inside.push((kind.is_dir(), path));
            }
        }
        inside.sort();
        for (_, file) in inside.iter().filter(|(dir, path)| !dir && is_font(path)) {
            if seen.insert(file.clone()) {
                files.push(file.clone());
            }
        }
        left.extend(inside.into_iter().rev().filter_map(|(dir, path)| dir.then_some(path)));
    }
    files
}

fn is_font(path: &Path) -> bool {
    let Some(ext) = path.extension() else { return false };
    ["ttf", "ttc", "otf", "otc"].iter().any(|kind| ext.eq_ignore_ascii_case(kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct System(PathBuf);

    impl System {
        fn new(name: &str) -> System {
            let root = std::env::temp_dir().join(format!("hanacreate-font-files-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            System(root.canonicalize().unwrap())
        }

        fn file(&self, path: &str, text: &str) {
            let at = self.0.join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }

        fn found(&self, env: &[(&str, OsString)]) -> Vec<String> {
            let lookup = |name: &str| env.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone());
            files_in(&folders(&self.0, lookup))
                .iter()
                .map(|file| file.strip_prefix(&self.0).unwrap().to_string_lossy().replace('\\', "/"))
                .collect()
        }

        fn at(&self, path: &str) -> OsString {
            self.0.join(path).into_os_string()
        }
    }

    impl Drop for System {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn finds_fonts_from_standard_and_xdg_folders_with_usr_share_first() {
        let system = System::new("named");
        for font in [
            "usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf",
            "usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "usr/local/share/fonts/Local.OTF",
            "home/u/data/fonts/Mine.ttf",
            "home/u/.fonts/old/Older.ttf",
            "home/u/.local/share/fonts/IgnoredBecauseXdgDataHomeIsSet.ttf",
            "opt/one/share/fonts/One.ttf",
            "opt/two/share/fonts/deep/down/Two.otc",
            "run/current-system/sw/share/X11/fonts/Nix.ttf",
        ] {
            system.file(font, "");
        }
        system.file("usr/share/fonts/truetype/noto/README.txt", "");
        system.file("usr/share/fonts/X11/misc/6x13.pcf.gz", "");
        let dirs = std::env::join_paths([
            system.at("opt/one/share"),
            system.at("usr/share"),
            system.at("opt/two/share"),
        ]);
        let env = [
            ("HOME", system.at("home/u")),
            ("XDG_DATA_HOME", system.at("home/u/data")),
            ("XDG_DATA_DIRS", dirs.unwrap()),
        ];
        assert_eq!(
            system.found(&env),
            [
                "usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf",
                "usr/local/share/fonts/Local.OTF",
                "home/u/data/fonts/Mine.ttf",
                "home/u/.fonts/old/Older.ttf",
                "opt/one/share/fonts/One.ttf",
                "opt/two/share/fonts/deep/down/Two.otc",
                "run/current-system/sw/share/X11/fonts/Nix.ttf",
            ]
        );
        assert_eq!(system.found(&[("HOME", system.at("home/u")), ("XDG_DATA_HOME", OsString::new())]).len(), 6);
        let relative = [("XDG_DATA_HOME", "data".into()), ("XDG_DATA_DIRS", "share".into())];
        assert_eq!(system.found(&relative).len(), 4);
    }

    #[test]
    fn reads_fontconfig_directories_and_skips_comments() {
        let system = System::new("fontconfig");
        system.file("nix/store/a-noto/share/fonts/noto/NotoSansThai[wdth,wght].ttf", "");
        system.file("nix/store/b-dejavu/share/fonts/truetype/DejaVuSans.ttf", "");
        system.file("nix/store/c-commented/share/fonts/Commented.ttf", "");
        system.file("home/u/.local/share/fonts/Mine.ttf", "");
        system.file("home/u/more/More.ttf", "");
        let store = |pkg: &str| system.0.join("nix/store").join(pkg).to_string_lossy().into_owned();
        system.file(
            "etc/fonts/fonts.conf",
            "<fontconfig><dir>/no/such/folder</dir><dir prefix=\"xdg\">fonts</dir><dir>~/more</dir><dir>rel</dir></fontconfig>",
        );
        let conf = format!(
            "<fontconfig>\n<!-- Font dirs -->\n<dir>{}</dir>\n<dir> {} </dir>\n<!-- <dir>{}</dir> -->\n</fontconfig>",
            store("a-noto"),
            store("b-dejavu"),
            store("c-commented")
        );
        system.file("etc/fonts/conf.d/00-nixos-cache.conf", &conf);
        system.file("etc/fonts/conf.d/README", &format!("<dir>{}</dir>", store("c-commented")));
        system.file("etc/fonts/conf.d/99-truncated.conf", "<fontconfig><dir>/half");
        assert_eq!(
            system.found(&[("HOME", system.at("home/u"))]),
            [
                "home/u/.local/share/fonts/Mine.ttf",
                "home/u/more/More.ttf",
                "nix/store/a-noto/share/fonts/noto/NotoSansThai[wdth,wght].ttf",
                "nix/store/b-dejavu/share/fonts/truetype/DejaVuSans.ttf",
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn follows_symlinks_once_and_breaks_cycles() {
        use std::os::unix::fs::symlink;
        let system = System::new("links");
        system.file("nix/store/a/Arabic.ttf", "");
        system.file("nix/store/b/fonts/Thai.ttf", "");
        let all = system.0.join("run/current-system/sw/share/X11/fonts");
        std::fs::create_dir_all(&all).unwrap();
        symlink(system.0.join("nix/store/a/Arabic.ttf"), all.join("Arabic.ttf")).unwrap();
        symlink(system.0.join("nix/store/a/Arabic.ttf"), all.join("Again.ttf")).unwrap();
        symlink(system.0.join("nix/store/b/fonts"), all.join("more")).unwrap();
        symlink(system.0.join("nowhere.ttf"), all.join("Broken.ttf")).unwrap();
        symlink(&all, system.0.join("nix/store/b/fonts/round")).unwrap();
        assert_eq!(system.found(&[]), ["nix/store/a/Arabic.ttf", "nix/store/b/fonts/Thai.ttf"]);
    }
}
