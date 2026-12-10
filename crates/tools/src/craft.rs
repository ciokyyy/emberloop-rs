//! The ArtCraft apps that ship both an MCP server and a web bundle.
//!
//! Kept in step with `scripts/verify-craft.tsv`; `filmcraft` stays out and `anicraft` has no web
//! bundle, so neither is listed here.

use serde_json::{json, Value};

pub struct Craft {
    pub name: &'static str,
    pub label: &'static str,
    pub cli: &'static str,
    pub summary: &'static str,
    pub url: &'static str,
}

pub const APPS: &[Craft] = &[
    Craft {
        name: "cadcraft",
        label: "CADCraft",
        cli: "cadcraft-cli",
        summary: "CADCraft computer-aided design and drafting app: models and drawings.",
        url: "https://getartcraft.com/apps/cadcraft",
    },
    Craft {
        name: "craftanything",
        label: "Craft Anything",
        cli: "craft-anything-cli",
        summary: "Craft Anything: understand how any software works, and craft your own.",
        url: "https://getartcraft.com/apps/craft-anything",
    },
    Craft {
        name: "deckcraft",
        label: "DeckCraft",
        cli: "deckcraft-cli",
        summary: "DeckCraft presentation app: slides and slide shows.",
        url: "https://getartcraft.com/apps/deckcraft",
    },
    Craft {
        name: "designcraft",
        label: "DesignCraft",
        cli: "designcraft-cli",
        summary: "DesignCraft page and layout design editor.",
        url: "https://getartcraft.com/apps/designcraft",
    },
    Craft {
        name: "effectcraft",
        label: "EffectCraft",
        cli: "effectcraft-cli",
        summary: "EffectCraft motion graphics and compositing tool.",
        url: "https://getartcraft.com/apps/effectcraft",
    },
    Craft {
        name: "gridcraft",
        label: "GridCraft",
        cli: "gridcraft-cli",
        summary: "GridCraft spreadsheet app: sheets, formulas and cells.",
        url: "https://getartcraft.com/apps/gridcraft",
    },
    Craft {
        name: "lightcraft",
        label: "LightCraft",
        cli: "lightcraft-cli",
        summary: "LightCraft non-destructive photo editor.",
        url: "https://getartcraft.com/apps/lightcraft",
    },
    Craft {
        name: "materialcraft",
        label: "MaterialCraft",
        cli: "materialcraft-cli",
        summary: "MaterialCraft node-based material designer.",
        url: "https://getartcraft.com/apps/materialcraft",
    },
    Craft {
        name: "pdfcraft",
        label: "PdfCraft",
        cli: "pdfcraft-cli",
        summary: "PdfCraft PDF reader and editor: pages, forms and export.",
        url: "https://getartcraft.com/apps/pdfcraft",
    },
    Craft {
        name: "photocraft",
        label: "PhotoCraft",
        cli: "photocraft-cli",
        summary: "PhotoCraft photo editor: open, adjust and export images.",
        url: "https://getartcraft.com/apps/photocraft",
    },
    Craft {
        name: "soundcraft",
        label: "SoundCraft",
        cli: "soundcraft-cli",
        summary: "SoundCraft digital audio workstation: tracks, clips and mixing.",
        url: "https://getartcraft.com/apps/soundcraft",
    },
    Craft {
        name: "texturecraft",
        label: "TextureCraft",
        cli: "texturecraft-cli",
        summary: "TextureCraft 3D texture painting workflow.",
        url: "https://getartcraft.com/apps/texturecraft",
    },
    Craft {
        name: "vectorcraft",
        label: "VectorCraft",
        cli: "vectorcraft-cli",
        summary: "VectorCraft vector art tool: paths, shapes and SVG.",
        url: "https://getartcraft.com/apps/vectorcraft",
    },
    Craft {
        name: "wordcraft",
        label: "WordCraft",
        cli: "wordcraft-cli",
        summary: "WordCraft word processor: documents and .docx export.",
        url: "https://getartcraft.com/apps/wordcraft",
    },
];

/// The `mcp.json` entry for an app: gated, so a Project must list it to see it.
pub fn default_entry(app: &Craft) -> Value {
    json!({
        "command": app.cli,
        "args": mcp_args(app.name),
        "enabled": true,
        "gated": true,
        "summary": app.summary
    })
}

pub fn mcp_args(server: &str) -> Vec<&'static str> {
    let mut args = vec!["mcp"];
    if ["figcraft", "texturecraft", "wordcraft"].contains(&server) {
        args.extend([
            "--automation-read-root",
            "{root}",
            "--automation-write-root",
            "{root}",
        ]);
    }
    if server == "figcraft" {
        args.extend(["--automation-allow-server", "ws://127.0.0.1:47900/"]);
    }
    args
}

pub fn installed(cli: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(cli).is_file()))
}

/// Where `scripts/install-craft-web` puts each app's web editor; the daemon serves it at `/craft`.
pub fn web_root() -> std::path::PathBuf {
    std::env::var_os("EMBERLOOP_CRAFT_WEB").map_or_else(
        || std::path::PathBuf::from("/usr/local/share/craft"),
        std::path::PathBuf::from,
    )
}

pub fn editor(root: &std::path::Path, name: &str) -> Option<String> {
    root.join(name)
        .join("index.html")
        .is_file()
        .then(|| format!("/craft/{name}/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_apps_that_demand_roots_get_them() {
        assert_eq!(mcp_args("cadcraft"), ["mcp"]);
        for app in ["figcraft", "texturecraft", "wordcraft"] {
            let args = mcp_args(app);
            assert_eq!(args[1], "--automation-read-root");
            assert_eq!(args[3], "--automation-write-root");
            assert_eq!(&args[2], &args[4]);
            assert_eq!(args[2], "{root}");
        }
        assert!(mcp_args("figcraft").contains(&"--automation-allow-server"));
        assert!(!mcp_args("wordcraft").contains(&"--automation-allow-server"));
    }

    #[test]
    fn every_app_is_unique_and_gated() {
        let mut names: Vec<&str> = APPS.iter().map(|app| app.name).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len());
        for app in APPS {
            let entry = default_entry(app);
            assert_eq!(entry["command"], app.cli);
            assert_eq!(entry["args"][0], "mcp");
            assert_eq!(entry["gated"], true);
            assert_eq!(entry["enabled"], true);
            assert_eq!(entry["summary"], app.summary);
            assert!(
                app.url.starts_with("https://getartcraft.com/apps/"),
                "{} has no ArtCraft page",
                app.name
            );
        }
    }

    #[test]
    fn the_catalogue_matches_the_verify_craft_table() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scripts/verify-craft.tsv"
        );
        let text = std::fs::read_to_string(path).unwrap();
        let mut rows: Vec<(&str, &str)> = text
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .map(|line| {
                let mut cells = line.split('\t');
                (
                    cells.next().unwrap_or_default(),
                    cells.next().unwrap_or_default(),
                )
            })
            .filter(|(name, _)| !matches!(*name, "figcraft" | "filmcraft" | "anicraft"))
            .collect();
        rows.sort_unstable();
        let mut apps: Vec<(&str, &str)> = APPS.iter().map(|app| (app.name, app.cli)).collect();
        apps.sort_unstable();
        assert_eq!(apps, rows);
    }

    #[test]
    fn an_installed_bundle_gets_a_path_under_craft() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(editor(root.path(), "photocraft"), None);
        std::fs::create_dir(root.path().join("photocraft")).unwrap();
        std::fs::write(root.path().join("photocraft/index.html"), "").unwrap();
        assert_eq!(
            editor(root.path(), "photocraft").as_deref(),
            Some("/craft/photocraft/")
        );
    }
}
