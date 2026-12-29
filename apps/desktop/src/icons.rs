//! gpui-kit bundles only the icons of its own components; ours come on top.

use std::borrow::Cow;

use gpui_kit::{assets::Assets, *};

pub use gpui_kit::assets::IconName;

gpui_kit::assets::icon_assets!(
    Extra,
    [
        Hash,
        Lock,
        Play,
        FaceSlightlySmilingPlus,
        Bookmark,
        BookmarkCheck
    ]
);

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match Extra.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut all = Assets.list(path)?;
        all.extend(Extra.list(path)?);
        Ok(all)
    }
}
