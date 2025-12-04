use std::{env::temp_dir, fmt::Write as _, fs, path::PathBuf, process::Command, time::SystemTime};

use serde::Deserialize;

#[derive(Deserialize)]
struct Config {
    background: String,
}

const GNOME_SHELL_DIR: &str = "/usr/share/gnome-shell";
const THEME_FILE: &str = "gnome-shell-theme.gresource";
const ORIGINAL_THEME_FILE: &str = "gnome-shell-theme-original.gresource";
const BACKUP_THEME_FILE: &str = "gnome-shell-theme-original-backup.gresource";
const PREFIX: &str = "/org/gnome/shell/theme/";

const CSS_FILES: [&str; 3] = [
    "gnome-shell-dark.css",
    "gnome-shell-light.css",
    "gnome-shell-high-contrast.css",
];

const CSS_APPEND: &str = r#"
#lockDialogGroup {
    background: url("background.png");
    background-position: 0px 0px;
    background-repeat: repeat; }
"#;

fn main() {
    // Read config
    let config_data = fs::read_to_string("config.json").expect("failed to read config JSON");
    let config = serde_json::from_str::<Config>(&config_data).expect("invalid config file");

    // Initialize paths
    let mut theme_path = PathBuf::from(GNOME_SHELL_DIR);
    theme_path.push(THEME_FILE);

    let mut original_theme_path = PathBuf::from(GNOME_SHELL_DIR);
    original_theme_path.push(ORIGINAL_THEME_FILE);

    let mut backup_theme_path = PathBuf::from(GNOME_SHELL_DIR);
    backup_theme_path.push(BACKUP_THEME_FILE);

    let mut workdir = temp_dir();
    workdir.push("style_gdm");

    if workdir.exists() {
        fs::remove_dir_all(&workdir).expect("failed to remove stale working directory");
    }

    // Detect whether the theme has changed
    let theme_modified = fs::metadata(&theme_path)
        .expect("theme file missing")
        .modified()
        .expect("failed to get theme modified time");
    let original_modified = fs::metadata(&original_theme_path)
        .expect("original theme file missing")
        .modified()
        .expect("failed to get original theme modified time");

    if original_modified < theme_modified {
        println!("theme was updated, making backups");
        fs::copy(&original_theme_path, &backup_theme_path)
            .expect("failed to backup original theme");
        println!(
            "gnome-shell-theme-original.gresource -> gnome-shell-theme-original-backup.gresource"
        );
        fs::copy(&theme_path, &original_theme_path)
            .expect("failed to copy theme to original backup");
        println!("gnome-shell-theme.gresource -> gnome-shell-theme-original.gresource");
    }

    // Extract resources
    let output = Command::new("/usr/bin/gresource")
        .arg("list")
        .arg(&original_theme_path)
        .output()
        .expect("failed to list theme resources")
        .stdout;
    let resources = str::from_utf8(&output).expect("`gresource` output was not UTF-8");

    let mut relative_paths = Vec::new();
    for resource_path in resources.lines() {
        let relative_path = resource_path
            .strip_prefix(PREFIX)
            .expect("gdm theme resource did not have expected prefix");
        relative_paths.push(relative_path);

        let mut workdir_path = workdir.clone();
        workdir_path.push(relative_path);
        let parent = workdir_path.parent().unwrap();
        fs::create_dir_all(parent).expect("failed to create working directory resource path");
        let bytes = Command::new("/usr/bin/gresource")
            .arg("extract")
            .arg(&original_theme_path)
            .arg(resource_path)
            .output()
            .expect("failed to extract theme resource")
            .stdout;
        fs::write(workdir_path, bytes).expect("failed to write theme resource data");
    }

    // Copy background
    let mut background_path = workdir.clone();
    background_path.push("background.png");
    fs::copy(&config.background, background_path).expect("failed to copy background image");

    // Modify CSS
    for css_file in CSS_FILES {
        let mut css_path = workdir.clone();
        css_path.push(css_file);

        let mut contents = fs::read_to_string(&css_path).expect("failed to read CSS file");
        contents += CSS_APPEND;

        fs::write(&css_path, contents).expect("failed to write CSS file");
    }

    // Create .gresource.xml file
    let mut xml = String::new();

    writeln!(
        &mut xml,
        r#"
        <?xml version="1.0" encoding="UTF-8"?>
        <gresources>
          <gresource prefix="/org/gnome/shell/theme">
        "#,
    )
    .unwrap();
    for relative_path in relative_paths {
        writeln!(&mut xml, "    <file>{relative_path}</file>",).unwrap();
    }
    writeln!(
        &mut xml,
        r#"
            <file>background.png</file>
          </gresource>
        </gresources>
        "#,
    )
    .unwrap();

    let mut xml_path = workdir.clone();
    xml_path.push("gnome-shell-theme.gresource.xml");
    fs::write(&xml_path, xml).expect("failed to write theme XML");

    // Compile theme
    let output = Command::new("/usr/bin/glib-compile-resources")
        .arg(&xml_path)
        .current_dir(&workdir)
        .output()
        .expect("failed to compile theme resource file");
    if !output.status.success() {
        panic!(
            "compiling theme resource file failed: {}",
            str::from_utf8(&output.stderr)
                .expect("glib-compile-resources stderr was not valid UTF-8")
        );
    }

    let mut gresource_path = workdir.clone();
    gresource_path.push("gnome-shell-theme.gresource");

    // Copy to GDM directory
    fs::copy(&gresource_path, &theme_path).expect("failed to copy styled theme to GDM directory");

    fs::OpenOptions::new()
        .write(true)
        .open(original_theme_path)
        .expect("failed to open original theme for write")
        .set_modified(SystemTime::now())
        .expect("failed to update original theme modfiied time");
}
