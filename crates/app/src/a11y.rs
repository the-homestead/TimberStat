//! Words for screen readers. Pure text, no GPUI, so every label is tested without a window.
//!
//! The treemap is drawn as one board, so the board's accessible label has to carry what a
//! sighted user gets from the picture: which folder is shown, how big it is, and which item the
//! keyboard has reached. Those sentences are built here.

use crate::scan::{format_bytes, format_count};

/// The item the keyboard has reached on the treemap.
pub struct Reached<'a> {
    pub name: &'a str,
    pub is_dir: bool,
    pub bytes: u64,
}

/// The share of `whole` that `part` makes, as words: `34%`, or `under 1%` for a tiny share.
/// A zero `whole` has no share to give, so it reads as `no share`.
pub fn share_words(part: u64, whole: u64) -> String {
    if whole == 0 {
        return "no share".to_owned();
    }
    let percent = part as f64 * 100.0 / whole as f64;
    if percent < 1.0 && part > 0 {
        "under 1%".to_owned()
    } else {
        format!("{percent:.0}%")
    }
}

/// The treemap board's label. With nothing reached it names the folder and its contents, and
/// says how to move. With an item reached it also names that item, its size and its share of the
/// folder.
pub fn treemap_label(
    folder: &str,
    folder_bytes: u64,
    items: usize,
    reached: Option<Reached<'_>>,
) -> String {
    let count = if items == 1 {
        "1 item".to_owned()
    } else {
        format!("{} items", format_count(items as u64))
    };
    let head = format!(
        "Treemap of {folder}, {}, {count}.",
        format_bytes(folder_bytes)
    );
    match reached {
        Some(item) => {
            let kind = if item.is_dir { "folder" } else { "file" };
            let share = share_words(item.bytes, folder_bytes);
            format!(
                "{head} Reached: {}, {kind}, {}, {share} of {folder}. Arrow keys move between items.",
                item.name,
                format_bytes(item.bytes),
            )
        }
        None => format!("{head} Use the arrow keys to move between items, Enter to open a folder."),
    }
}

#[cfg(test)]
mod tests {
    use super::{Reached, share_words, treemap_label};

    #[test]
    fn share_is_a_whole_percent_or_under_one() {
        assert_eq!(share_words(50, 100), "50%");
        assert_eq!(share_words(1, 1000), "under 1%");
        assert_eq!(share_words(0, 1000), "0%");
        assert_eq!(share_words(5, 0), "no share");
    }

    #[test]
    fn label_names_the_folder_its_size_and_how_to_move() {
        let label = treemap_label("C:\\Games", 2048, 3, None);
        assert_eq!(
            label,
            "Treemap of C:\\Games, 2.0 KiB, 3 items. Use the arrow keys to move between items, \
             Enter to open a folder."
        );
    }

    #[test]
    fn a_single_item_is_not_pluralized() {
        let label = treemap_label("D:\\", 10, 1, None);
        assert!(label.contains("1 item."), "{label}");
        assert!(!label.contains("1 items"), "{label}");
    }

    #[test]
    fn a_reached_file_is_named_with_its_size_and_share() {
        let label = treemap_label(
            "C:\\Games",
            2048,
            5,
            Some(Reached {
                name: "setup.exe",
                is_dir: false,
                bytes: 1024,
            }),
        );
        assert!(
            label.contains("Reached: setup.exe, file, 1.0 KiB, 50% of C:\\Games."),
            "{label}"
        );
    }

    #[test]
    fn a_reached_folder_says_so() {
        let label = treemap_label(
            "C:\\",
            1000,
            2,
            Some(Reached {
                name: "Users",
                is_dir: true,
                bytes: 1,
            }),
        );
        assert!(label.contains("Users, folder,"), "{label}");
        assert!(label.contains("under 1% of C:\\."), "{label}");
    }

    #[test]
    fn an_empty_folder_has_no_share_to_report() {
        let label = treemap_label(
            "E:\\Empty",
            0,
            0,
            Some(Reached {
                name: "x",
                is_dir: false,
                bytes: 0,
            }),
        );
        assert!(label.contains("0 items"), "{label}");
        assert!(label.contains("no share of E:\\Empty."), "{label}");
    }
}
