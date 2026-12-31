use super::{Block, Image, Inline};

/// Images to look at one after the other, and which one to start with.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Album {
    /// Never empty.
    pub images: Vec<Image>,
    pub index: u32,
}

impl Album {
    /// The images of a message that were sent together with `image`. What is quoted comes from
    /// another message, and a spoiler must not show by swiping, so each of those is on its own.
    pub fn new(blocks: &[Block], image: &Image) -> Self {
        let mut albums = vec![];
        add_album(&mut albums, blocks);
        let found = albums.into_iter().find_map(|images| {
            let index = images.iter().position(|other| *other == image)?;
            let images = images.into_iter().cloned().collect();
            Some(Self {
                images,
                index: index as u32,
            })
        });
        found.unwrap_or_else(|| Self::single(image.clone()))
    }

    pub fn single(image: Image) -> Self {
        Self {
            images: vec![image],
            index: 0,
        }
    }
}

fn add_album<'a>(albums: &mut Vec<Vec<&'a Image>>, blocks: &'a [Block]) {
    let mut images = vec![];
    add_blocks(albums, &mut images, blocks);
    albums.push(images);
}

fn add_blocks<'a>(
    albums: &mut Vec<Vec<&'a Image>>,
    images: &mut Vec<&'a Image>,
    blocks: &'a [Block],
) {
    for block in blocks {
        match block {
            Block::Images(more) => images.extend(more),
            Block::Paragraph(content) | Block::Heading { content, .. } => {
                add_inlines(images, content);
            }
            Block::ListBlock { items, .. } => {
                for item in items {
                    add_blocks(albums, images, item);
                }
            }
            Block::Table(rows) => {
                for cell in rows.iter().flat_map(|row| &row.cells) {
                    add_inlines(images, &cell.content);
                }
            }
            Block::Quote(blocks) => add_album(albums, blocks),
            Block::Spoiler { header, body } => {
                add_blocks(albums, images, header);
                add_album(albums, body);
            }
            _ => {}
        }
    }
}

fn add_inlines<'a>(images: &mut Vec<&'a Image>, inlines: &'a [Inline]) {
    for inline in inlines {
        match inline {
            Inline::InlineImage(image) => images.push(image),
            Inline::Bold(content)
            | Inline::Italic(content)
            | Inline::Strike(content)
            | Inline::Code(content)
            | Inline::Link { content, .. } => add_inlines(images, content),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(name: &str) -> Image {
        Image {
            url: format!("https://zulip.example.com/user_uploads/{name}"),
            original: None,
            width: None,
            height: None,
            animated: false,
            loading: false,
            alt: None,
        }
    }

    #[test]
    fn quotes_and_spoilers_are_on_their_own() {
        let inline = |name| Inline::InlineImage(image(name));
        let blocks = [
            Block::Quote(vec![Block::Images(vec![image("quoted")])]),
            Block::Images(vec![image("a"), image("b")]),
            Block::Spoiler {
                header: vec![Block::Paragraph(vec![inline("header")])],
                body: vec![Block::Images(vec![image("x"), image("y")])],
            },
            Block::ListBlock {
                start: None,
                items: vec![vec![Block::Paragraph(vec![Inline::Bold(vec![inline(
                    "listed",
                )])])]],
            },
        ];
        let open = |name: &str| {
            let album = Album::new(&blocks, &image(name));
            let names = album.images.iter().map(|i| i.url.rsplit('/').next());
            let names: Vec<_> = names.map(|name| name.unwrap().to_owned()).collect();
            (names.join(" "), album.index)
        };
        let all = |index| ("a b header listed".to_owned(), index);
        assert_eq!(open("a"), all(0));
        assert_eq!(open("b"), all(1));
        assert_eq!(open("listed"), all(3));
        assert_eq!(open("quoted"), ("quoted".into(), 0));
        assert_eq!(open("y"), ("x y".into(), 1));
        assert_eq!(open("elsewhere"), ("elsewhere".into(), 0));
    }
}
