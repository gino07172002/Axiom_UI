//! `axiom-ui-widgets`: Composable Desktop/Web/Game Widget Catalog,
//! Docking Workspace Engine, Desktop Controls, Virtualized Views & Declarative Skins.

pub mod desktop;
pub mod dock;

pub use axiom_ui_core::SCHEMA_VERSION;
pub use desktop::{
    build_file_explorer_display_list, build_studio_editor_display_list, FocusAndShortcutManager,
    ModalScope, PropertyField, PropertyGridModel, ShortcutScope, TextInputModel, TreeRow,
    TreeViewModel,
};
pub use dock::{DockController, DockDragPreview, DockNode, DockWorkspace, DropZone, FloatingPane, SplitAxis};
