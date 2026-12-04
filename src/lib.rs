pub mod app;
mod config;
mod dependencies;
pub mod desktop_entries;
mod discovery;
mod edit;
mod export;
mod file_picker;
pub use file_picker::open_uri;
mod ini;
pub mod instance;
mod metadata;
pub mod mimeapps;
mod routing;
mod schema;
#[cfg(test)]
mod test_support;
mod theme;
mod toml_syntax;
mod umbriel;
pub mod update;
mod watch;

slint::include_modules!();
