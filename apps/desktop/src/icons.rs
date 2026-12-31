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
        BookmarkCheck,
        AtSign,
        Bold,
        Italic,
        Strikethrough,
        Code,
        SquareCode,
        Link,
        List,
        ListOrdered,
        TextQuote,
        Eye,
        EyeOff,
        StickyNote,
        ChartBar,
        ListTodo,
        ImagePlay,
        Video,
        Inbox,
        MessagesSquare,
        ListFilter,
        CheckCheck,
        SendHorizontal,
        MessageSquareText,
        Clock,
        CalendarClock,
        FilePen,
        Pencil,
        FaceSlightlySmiling,
        Hand,
        Leaf,
        Apple,
        Volleyball,
        Plane,
        Lightbulb,
        Shapes,
        Flag,
        Sparkles,
        Trash,
        BellOff,
        Calendar,
        Paperclip,
        User,
        ZoomIn,
        ZoomOut,
        Scan,
        Pause,
        Volume,
        VolumeX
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

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    /// A missing one is only an empty space on the screen.
    #[test]
    fn all_used_icons_are_bundled() {
        let mut names = vec![];
        let mut folders = vec![concat!(env!("CARGO_MANIFEST_DIR"), "/src").into()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir::<std::path::PathBuf>(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                let code = std::fs::read_to_string(path).unwrap();
                names.extend(code.split("IconName::").skip(1).map(|rest| {
                    let name = rest.split(|c: char| !c.is_alphanumeric()).next();
                    name.unwrap().to_owned()
                }));
            }
        }
        assert!(names.len() > 20);
        for name in names.iter().filter(|name| !name.is_empty()) {
            let mut file = String::new();
            for c in name.chars() {
                if c.is_uppercase() && !file.is_empty() {
                    file.push('-');
                }
                file.extend(c.to_lowercase());
            }
            let path = format!("icons/{file}.svg");
            assert!(matches!(Icons.load(&path), Ok(Some(_))), "{name}");
        }
    }
}
