pub mod app;
mod config;
mod dependencies;
mod discovery;
mod edit;
mod export;
mod file_picker;
pub mod instance;
mod metadata;
mod routing;
mod schema;
#[cfg(test)]
mod test_support;
mod theme;
mod toml_syntax;
mod umbriel;
mod watch;

slint::include_modules!();
