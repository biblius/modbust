//! Linux desktop integration. Desktops such as KDE and GNOME show a window's
//! icon from a `.desktop` entry whose name matches the window's app id, so on
//! first launch (and whenever the binary moves) the app writes that entry under
//! the user's data directory. Nothing outside the user's home is touched.

use std::fs;
use std::io;
use std::path::Path;

/// The app id of the window and the basename of the desktop entry.
pub const APP_ID: &str = "modbust";

/// Writes the launcher entry and the icon it refers to. Files are only rewritten
/// when their contents differ, so this is cheap on every launch.
pub fn install(icon_png: &[u8]) -> io::Result<()> {
    let data = dirs::data_dir()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no data directory"))?;
    let icon = data.join(APP_ID).join("icon.png");
    let entry_path = data.join("applications").join(format!("{APP_ID}.desktop"));
    let exe = std::env::current_exe()?;

    write_if_changed(&icon, icon_png)?;
    write_if_changed(&entry_path, entry(&exe, &icon).as_bytes())
}

fn write_if_changed(path: &Path, contents: &[u8]) -> io::Result<()> {
    if fs::read(path).is_ok_and(|existing| existing == contents) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, contents)
}

/// The desktop entry that launches `exe` and shows `icon`.
fn entry(exe: &Path, icon: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=modbust\n\
         Comment=MODBUS/TCP master for testing slaves\n\
         Exec={exec}\n\
         Icon={icon}\n\
         Terminal=false\n\
         Categories=Development;Utility;\n\
         StartupWMClass={APP_ID}\n",
        exec = quote_exec(exe),
        icon = icon.display(),
    )
}

/// Quotes a path for the `Exec` key. Inside double quotes the spec requires
/// `"`, `` ` ``, `$` and `\` to be escaped, and `%` is a field code that must be
/// doubled.
fn quote_exec(path: &Path) -> String {
    let mut quoted = String::from('"');
    for c in path.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn paths_with_spaces_are_quoted() {
        assert_eq!(
            quote_exec(&PathBuf::from("/home/me/My Apps/modbust")),
            "\"/home/me/My Apps/modbust\""
        );
    }

    #[test]
    fn reserved_characters_are_escaped() {
        assert_eq!(
            quote_exec(&PathBuf::from(r#"/x/"a"$b`c\d%e"#)),
            r#""/x/\"a\"\$b\`c\\d%%e""#
        );
    }

    #[test]
    fn the_entry_launches_the_binary_with_the_icon() {
        let text = entry(
            &PathBuf::from("/opt/modbust/modbust-gui"),
            &PathBuf::from("/home/me/.local/share/modbust/icon.png"),
        );
        assert!(text.starts_with("[Desktop Entry]\n"));
        assert!(text.contains("\nExec=\"/opt/modbust/modbust-gui\"\n"));
        assert!(text.contains("\nIcon=/home/me/.local/share/modbust/icon.png\n"));
        assert!(text.contains("\nStartupWMClass=modbust\n"));
    }
}
