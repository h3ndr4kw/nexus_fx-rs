pub use crate::ui::file_explorer_view::FileExplorerViewState as FileExplorerPlaceholderView;

#[cfg(feature = "gui")]
pub mod gpui_view {
    pub use crate::ui::file_explorer_view::gpui_view::render_file_explorer_view as render_file_explorer_placeholder;
}
