//! The heading and section tabs of the board pages; the last tab is Settings.

use crate::{parts::all::*, prelude::*};
use iter_core::{db::Table, models::Board};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BoardSection {
    Agenda,
    Matrix,
    Retrospective,
    Info,
    Settings,
}

impl BoardSection {
    pub fn label(self) -> &'static str {
        match self {
            BoardSection::Agenda => "Agenda",
            BoardSection::Matrix => "Matrix",
            BoardSection::Retrospective => "Retrospective",
            BoardSection::Info => "Info",
            BoardSection::Settings => "Settings",
        }
    }
}

/// `lead` is the pick mode's "Moving p/t", left out when empty.
pub fn title_parts<'a>(lead: &'a str, rest: &[&'a str]) -> Vec<&'a str> {
    Some(lead)
        .filter(|lead| !lead.is_empty())
        .into_iter()
        .chain(rest.iter().copied())
        .collect()
}

pub fn board_tabs(id: i64, current: BoardSection) -> Vec<Tab> {
    let tab = |section: BoardSection, href: String| (section, Tab::link(section.label(), href));
    tabs_for(
        current,
        [
            tab(BoardSection::Agenda, board_url(id)),
            tab(BoardSection::Matrix, board_matrix_url(id)),
            tab(BoardSection::Retrospective, board_retro_url(id, None)),
            tab(BoardSection::Info, board_info_url(id)),
            tab(BoardSection::Settings, board_edit_url(id)),
        ],
    )
}

#[component]
pub(crate) async fn board_heading(board: &Board) -> Result<impl View> {
    let crumbs = [boards_crumb()];
    Ok(view! {
        page_header(title: board.name.as_str(), kicker: Kicker::Crumbs(&crumbs))
    })
}

#[component]
pub async fn board_header(board: &Board, section: BoardSection) -> Result<impl View> {
    let items = board_tabs(board.id(), section);
    Ok(view! {
        board_heading(board: board)
        tabs(label: "Board sections", items: &items)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_starts_at_the_page_when_nothing_is_picked() {
        assert_eq!(title_parts("", &["Agenda", "Work"]), ["Agenda", "Work"]);
        assert_eq!(
            title_parts("Moving p/t", &["Agenda", "Work"]),
            ["Moving p/t", "Agenda", "Work"]
        );
    }

    /// Task 152 R6: Retrospective sits between Matrix and Info.
    #[test]
    fn a_board_has_five_tabs_and_settings_is_the_last() {
        let items = board_tabs(2, BoardSection::Matrix);
        assert_eq!(items.len(), 5);
        assert_eq!(items[2].href(), "/board/2/retrospective");
        assert_eq!(items[4].href(), "/board/2/edit");
        assert_eq!(items.iter().filter(|t| t.is_current()).count(), 1);
        assert_eq!(BoardSection::Matrix.label(), "Matrix");
    }
}
