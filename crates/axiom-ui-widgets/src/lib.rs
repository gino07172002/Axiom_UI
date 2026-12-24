//! `axiom-ui-widgets`: Composable Desktop/Web/Game Widget Catalog,
//! Docking Workspace Engine, Desktop Controls, Virtualized Views & Declarative Skins.

pub mod desktop;
pub mod dock;
pub mod slices;
pub mod standard_widgets;

pub use axiom_ui_core::SCHEMA_VERSION;
pub use desktop::{
    build_file_explorer_display_list, build_studio_editor_display_list,
    build_studio_editor_overlay_display_list, FocusAndShortcutManager, ModalScope, PropertyField,
    PropertyGridModel, ShortcutScope, TextInputModel, TreeRow, TreeViewModel,
};
pub use dock::{
    DockController, DockDragPreview, DockFloatingWindowLayout, DockNode, DockPaneMeta,
    DockSplitterLayout, DockTabGroupLayout, DockWorkspace, DropZone, FloatingPane, SplitAxis,
};
pub use slices::{
    build_aaa_game_ui_display_list, build_responsive_dashboard, DashboardData, PathLayout,
    RadialLayout,
};
pub use standard_widgets::register_standard_widgets;
