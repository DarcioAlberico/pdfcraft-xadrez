//! The chess surfaces in the dock: the Move list's column against the page (its side, shown or
//! closed), and the width the Chess column opens at ([`crate::chess_budget`]).
//!
//! What a chess panel asks of the dock while the dock is being drawn is kept and done at the start
//! of the next frame ([`MovesRequest`]): the area's own actions apply after its bodies ran.

use std::sync::Arc;

use craft::behavior::dock::{Action, DockEdge, DockError, DockPlacement, Permissions, Target, Workspace};

use super::side_panels::{PanelId, dock_columns, edge_of, permissions, refused, set_shown};
use crate::{PdfCraftApp, RightPanel};

/// The Move list's width when it opens beside the page, in points.
pub(crate) const MOVES_WIDTH: f32 = 260.0;

/// What was asked of the Move list in a frame, done where the dock is not being drawn: shown or
/// closed, or put against the page's left (`true`) or right edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MovesRequest {
    Show(bool),
    Side { left: bool },
}

/// Where a column against the page at `edge` goes: inward of the columns docked there, or in a
/// dock of its own.
fn beside_page(workspace: &Workspace<PanelId>, edge: DockEdge) -> Target<PanelId> {
    match dock_columns(workspace, edge).iter().rev().find_map(|column| column.panels().copied().find(|p| *p != PanelId::Moves)) {
        Some(inner) => Target::at(inner, DockPlacement::column(true)),
        None => Target::new_dock(edge),
    }
}

/// Docks the Move list at `edge`, against the page, [`MOVES_WIDTH`] wide. It is shown for it.
///
/// A closed one opens in a window first: the dock opens a panel with no recorded place as a tab
/// only, and it shares no column with the toolbar, nor with a column collapsed to its icons.
fn dock_moves(workspace: &mut Workspace<PanelId>, edge: DockEdge) -> Result<(), DockError> {
    let next = &mut workspace.clone();
    if !next.layout().contains(&PanelId::Moves) {
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(MOVES_WIDTH, 400.0));
        next.apply(Action::float(PanelId::Moves, window), false, permissions)?;
    }
    let to = beside_page(next, edge);
    next.apply(Action::move_column(PanelId::Moves, to), false, permissions)?;
    next.apply(Action::resize_column(PanelId::Moves, MOVES_WIDTH), false, permissions)?;
    workspace.replace(next.clone());
    Ok(())
}

/// Records the Move list's place in a new install's workspace: at the end edge, closed.
pub(super) fn close_moves_at_end(workspace: &mut Workspace<PanelId>) {
    if dock_moves(workspace, DockEdge::End).and_then(|()| set_shown(workspace, PanelId::Moves, false)).is_err() {
        log::warn!("the move list has no place in the default workspace");
    }
}

/// Shows the Move list at its recorded place, or against the page's right edge when that place is
/// gone or takes it no more (a tab of a column collapsed to its icons since).
fn show_moves(workspace: &mut Workspace<PanelId>) -> Result<(), DockError> {
    set_shown(workspace, PanelId::Moves, true).or_else(|_| dock_moves(workspace, DockEdge::End))
}

/// Closes the Move list the user put among the tabs of `panel`'s column: it does not collapse to an
/// icon, and the column is about to.
pub(super) fn close_moves_with(workspace: &mut Workspace<PanelId>, panel: PanelId) -> Result<(), DockError> {
    let Some(edge) = edge_of(workspace, panel) else { return Ok(()) };
    let together = dock_columns(workspace, edge).iter().any(|column| {
        let holds = |wanted: PanelId| column.panels().any(|p| *p == wanted);
        holds(panel) && holds(PanelId::Moves)
    });
    if together { set_shown(workspace, PanelId::Moves, false) } else { Ok(()) }
}

/// Whether the Move list stands at the start edge, or a closed one opens there.
pub(crate) fn moves_on_left(app: &PdfCraftApp) -> bool {
    if app.dock.layout().contains(&PanelId::Moves) {
        return edge_of(&app.dock, PanelId::Moves) == Some(DockEdge::Start);
    }
    let mut opened = (*app.dock).clone();
    show_moves(&mut opened).is_ok() && edge_of(&opened, PanelId::Moves) == Some(DockEdge::Start)
}

/// Does what was asked of the Move list; a closed one keeps closed and opens at the side asked.
pub(crate) fn settle_moves(app: &mut PdfCraftApp, request: MovesRequest) -> Result<(), String> {
    let mut next = (*app.dock).clone();
    let done = match request {
        MovesRequest::Show(true) => show_moves(&mut next),
        MovesRequest::Show(false) => set_shown(&mut next, PanelId::Moves, false),
        MovesRequest::Side { left } => {
            let open = next.layout().contains(&PanelId::Moves);
            let edge = if left { DockEdge::Start } else { DockEdge::End };
            dock_moves(&mut next, edge).and_then(|()| set_shown(&mut next, PanelId::Moves, open))
        }
    };
    done.map_err(|_| refused())?;
    app.dock = Arc::new(next);
    Ok(())
}

/// Whether the dock shows the Move list's body.
pub(crate) fn moves_shown(app: &PdfCraftApp) -> bool {
    use craft::behavior::dock::PanelState;
    app.dock.layout().panel_state(&PanelId::Moves) == PanelState::Front
}

/// The width of the column holding `panel`, when it was given one.
fn width_of(app: &PdfCraftApp, panel: PanelId) -> Option<f32> {
    let edge = edge_of(&app.dock, panel)?;
    dock_columns(&app.dock, edge).iter().find(|column| column.panels().any(|p| *p == panel)).and_then(|column| column.width)
}

/// After the dock's pass: the Chess column takes the width the window allows it once it opened
/// ([`crate::chess_budget::BudgetState::pending_width`]), and a width the user drags from then on
/// is theirs for the session.
pub(super) fn after_dock(app: &mut PdfCraftApp) {
    if app.right() != Some(RightPanel::Chess) {
        app.chess.budget.set_width = None;
        // Another panel there resized by the user: the Chess column opens as wide as they left it.
        let now = app.right().map(PanelId::from).map(|panel| (panel, width_of(app, panel)));
        if let (Some((before, set)), Some((panel, width))) = (app.chess.budget.other_width, now)
            && before == panel
            && width.is_some_and(|now| set.is_none_or(|set| (set - now).abs() >= 1.0))
        {
            app.chess.budget.user_sized = true;
        }
        app.chess.budget.other_width = now;
        return;
    }
    app.chess.budget.other_width = None;
    let width = width_of(app, PanelId::Chess);
    if let Some(wanted) = app.chess.budget.pending_width.take() {
        if width.is_none_or(|w| (w - wanted).abs() >= 1.0)
            && Arc::make_mut(&mut app.dock).apply(Action::resize_column(PanelId::Chess, wanted), false, |_| Permissions::ALL).is_ok()
            && let Some(ctx) = &app.ctx
        {
            ctx.request_repaint();
        }
        app.chess.budget.set_width = width_of(app, PanelId::Chess);
    } else if let (Some(set), Some(now)) = (app.chess.budget.set_width, width)
        && (set - now).abs() >= 1.0
    {
        app.chess.budget.user_sized = true;
        app.chess.budget.set_width = None;
    }
}

#[cfg(test)]
mod tests {
    use super::super::side_panels::default_workspace;
    use super::*;
    use craft::behavior::dock::DockSide;

    /// A new install's Move list has a recorded place: it opens beside the Inspector's column, a
    /// column of its own at [`MOVES_WIDTH`], goes to the other edge and back, and closes.
    #[test]
    fn the_move_list_opens_against_the_page_at_either_edge() {
        for rail in [DockSide::Start, DockSide::End] {
            let mut w = default_workspace(rail);
            assert!(!w.layout().contains(&PanelId::Moves), "closed at first");
            set_shown(&mut w, PanelId::Moves, true).expect("its place was recorded");
            assert_eq!(edge_of(&w, PanelId::Moves), Some(DockEdge::End));
            for edge in [DockEdge::Start, DockEdge::End] {
                dock_moves(&mut w, edge).expect("it moves");
                let columns = dock_columns(&w, edge);
                let column = columns.last().expect("a column at the edge");
                assert_eq!(column.panels().collect::<Vec<_>>(), [&PanelId::Moves], "against the page, alone: {columns:?}");
                assert_eq!(column.width, Some(MOVES_WIDTH));
                set_shown(&mut w, PanelId::Moves, false).expect("it closes");
                show_moves(&mut w).expect("it opens again");
                assert_eq!(edge_of(&w, PanelId::Moves), Some(edge), "where it was");
            }
        }
    }

    /// The Move list among the Inspector's tabs does not keep the Inspector from collapsing to its
    /// icons: it closes with it, and opens again against the page.
    #[test]
    fn the_inspector_collapses_with_the_move_list_among_its_tabs() {
        let mut w = default_workspace(DockSide::End);
        set_shown(&mut w, PanelId::Chess, true).expect("the Chess panel opens");
        show_moves(&mut w).expect("the Move list opens");
        w.apply(Action::move_panel(PanelId::Moves, Target::at(PanelId::Chess, DockPlacement::tab(None))), false, permissions).expect("a tab");
        set_shown(&mut w, PanelId::Chess, true).expect("the Chess tab in front");
        set_shown(&mut w, PanelId::Chess, false).expect("the Inspector collapses");
        assert!(!w.layout().contains(&PanelId::Moves));
        show_moves(&mut w).expect("the Move list opens on its own");
        assert_eq!(edge_of(&w, PanelId::Moves), Some(DockEdge::End));
    }
}
