//! The entry in the application menu for an AppImage. A .deb or .rpm brings its own; an AppImage is one file that the desktop
//! knows nothing about, so without this it can only be started from its folder.
use std::path::Path;

/// Also the name the window gives itself, by which the desktop finds the entry (and so the icon) of a running window.
const ID: &str = "hz-app";
const ICON: &[u8] = include_bytes!("../icons/128x128@2x.png");

/// A path as the program of an `Exec` line: quoted, with the characters escaped that the Desktop Entry Specification names
/// (section 7, and once more as every string value).
fn exec(path: &str) -> String {
    let quoted: String = path.chars().flat_map(|c| if matches!(c, '"' | '`' | '$' | '\\') { vec!['\\', c] } else if c == '%' { vec!['%', '%'] } else { vec![c] }).collect();
    format!("\"{}\"", quoted.replace('\\', r"\\"))
}

fn entry(appimage: &str) -> String {
    // TryExec hides the entry once the AppImage is deleted
    format!(
        "[Desktop Entry]\nType=Application\nName=HorizonMods\nComment=Mod launcher\nExec={}\nTryExec={}\nIcon={ID}\nCategories=Game;\nKeywords=mods;mod;launcher;horizon;\nStartupWMClass={ID}\nTerminal=false\n",
        exec(appimage),
        appimage.replace('\\', r"\\")
    )
}

/// Whether an AppImage has taken the horizon:// links for itself (tauri-plugin-deep-link, when it was started).
pub fn holds_links(data_home: &Path) -> bool {
    std::fs::read_to_string(data_home.join("applications").join(format!("{ID}-handler.desktop"))).is_ok_and(|text| text.contains("x-scheme-handler/horizon"))
}

/// Writes the entry and its icon below `data_home`. One that starts this AppImage already stays as it is: the person may have
/// changed it, or have another program that adds AppImages to the menu.
pub fn add(data_home: &Path, appimage: &Path) -> std::io::Result<()> {
    let Some(path) = appimage.to_str().filter(|p| !p.contains(char::is_control)) else { return Ok(()) };
    let menu = data_home.join("applications");
    std::fs::create_dir_all(&menu)?;
    let handler = format!("{ID}-handler.desktop"); // the hidden entry for horizon:// links (tauri-plugin-deep-link)
    let known = std::fs::read_dir(&menu)?.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "desktop") && *e.file_name() != *handler).any(|e| {
        std::fs::read_to_string(e.path()).is_ok_and(|text| text.lines().any(|l| l.strip_prefix("Exec=").is_some_and(|x| x.contains(&exec(path)) || x.split(' ').next() == Some(path))))
    });
    if known {
        return Ok(());
    }
    let icons = data_home.join("icons/hicolor/256x256/apps");
    std::fs::create_dir_all(&icons)?;
    std::fs::write(icons.join(format!("{ID}.png")), ICON)?;
    crate::core::paths::write_atomic(&menu.join(format!("{ID}.desktop")), entry(path).as_bytes()).map_err(|e| std::io::Error::other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_appimage_gets_a_visible_entry_that_follows_it() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("applications/hz-app.desktop");
        let read = || std::fs::read_to_string(&file).unwrap();
        // the hidden entry for links does not count as one
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file.with_file_name("hz-app-handler.desktop"), "[Desktop Entry]\nExec=\"/apps/HM 1.AppImage\" %u\nNoDisplay=true\n").unwrap();
        add(home.path(), Path::new("/apps/HM 1.AppImage")).unwrap();
        assert!(read().contains("\nExec=\"/apps/HM 1.AppImage\"\n") && !read().contains("NoDisplay"));
        assert!(home.path().join("icons/hicolor/256x256/apps/hz-app.png").is_file());
        // what the person changed stays, until the AppImage is another file
        std::fs::write(&file, read() + "NoDisplay=true\n").unwrap();
        add(home.path(), Path::new("/apps/HM 1.AppImage")).unwrap();
        assert!(read().contains("NoDisplay=true"));
        add(home.path(), Path::new("/apps/HM 2.AppImage")).unwrap();
        assert!(read().contains("\nTryExec=/apps/HM 2.AppImage\n") && !read().contains("HM 1"));
    }

    #[test]
    fn links_are_taken_over_once() {
        let home = tempfile::tempdir().unwrap();
        assert!(!holds_links(home.path()));
        let file = home.path().join("applications/hz-app-handler.desktop");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "[Desktop Entry]\nExec=\"/apps/HM.AppImage\" %u\nMimeType=x-scheme-handler/horizon\n").unwrap();
        assert!(holds_links(home.path()));
        // what unregistering leaves behind
        std::fs::write(&file, "[Desktop Entry]\nExec=\"/apps/HM.AppImage\" %u\n").unwrap();
        assert!(!holds_links(home.path()));
    }

    #[test]
    fn an_entry_made_by_another_program_is_enough() {
        let home = tempfile::tempdir().unwrap();
        let menu = home.path().join("applications");
        std::fs::create_dir_all(&menu).unwrap();
        std::fs::write(menu.join("other.desktop"), "[Desktop Entry]\nExec=/apps/HM.AppImage %U\n").unwrap();
        add(home.path(), Path::new("/apps/HM.AppImage")).unwrap();
        assert!(!menu.join("hz-app.desktop").exists());
    }

    #[test]
    fn a_path_cannot_add_anything_to_the_command() {
        assert_eq!(exec(r#"/a "b" $c %f\d"#), r#""/a \\"b\\" \\$c %%f\\\\d""#);
        let home = tempfile::tempdir().unwrap();
        add(home.path(), Path::new("/a\nExec=evil")).unwrap();
        assert!(!home.path().join("applications").exists());
    }
}
