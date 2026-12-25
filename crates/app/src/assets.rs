//! The app's asset source: gpui-kit's default bundle plus the extra Lucide icons the app uses.
//! gpui-kit embeds only its default icons; any other icon renders blank unless it is listed here.

use gpui_kit::*;

gpui_kit::assets::icon_assets!(
    ExtraIcons,
    [
        Bookmark,
        BookmarkCheck,
        ChartPie,
        Disc,
        FolderTree,
        HardDrive,
        Layers,
        LayoutDashboard,
        LayoutGrid,
        FileArchive,
        FileCode,
        FileImage,
        FileMusic,
        FilePlay,
        FileSpreadsheet,
        Package,
        PackageX
    ]
);

/// Default bundle first, then the extra icons.
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::{AppAssets, AssetSource as _};
    use std::path::Path;

    /// Adds the icon names written as `Glyph::Name` in the sources under `dir`.
    fn used(dir: &Path, names: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                used(&path, names);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                names.extend(text.split("Glyph::").skip(1).filter_map(|rest| {
                    let end = rest.find(|c: char| !c.is_ascii_alphanumeric())?;
                    (end > 0).then(|| rest[..end].to_string())
                }));
            }
        }
    }

    #[test]
    fn every_icon_the_app_names_is_bundled() {
        let mut names = Vec::new();
        used(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut names,
        );
        names.retain(|name| name != "Name");
        assert!(names.len() > 20);
        for name in names {
            let mut file = String::new();
            for (at, letter) in name.char_indices() {
                if at > 0 && letter.is_ascii_uppercase() {
                    file.push('-');
                }
                file.push(letter.to_ascii_lowercase());
            }
            let found = AppAssets.load(&format!("icons/{file}.svg"));
            assert!(matches!(found, Ok(Some(_))), "{name} would draw blank");
        }
    }
}
