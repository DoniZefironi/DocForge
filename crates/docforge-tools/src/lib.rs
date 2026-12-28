pub mod registry;
pub mod runner;
pub mod windows_shell;

pub use registry::{ExternalToolKind, ToolInfo, ToolRegistry};
pub use runner::{run_external_command, CommandOutput};
pub use windows_shell::{
    is_context_menu_registered, register_context_menu, unregister_context_menu,
};
