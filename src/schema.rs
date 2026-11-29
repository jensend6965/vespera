use serde::Deserialize;

/// The JSON document emitted by `umbriel config schema --json`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SchemaDoc {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub revision: Option<String>,
    #[serde(default)]
    pub options: Vec<OptionDef>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OptionDef {
    pub path: String,
    #[serde(rename = "type")]
    pub type_name: String,
    #[serde(default)]
    pub values: Vec<String>,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub default: Option<serde_json::Value>,
}

impl SchemaDoc {
    /// Number of editable/leaf options, matching Umbriel's own summary.
    pub fn leaf_count(&self) -> usize {
        self.options
            .iter()
            .filter(|option| !option.is_container())
            .count()
    }

    pub fn leaves(&self) -> impl Iterator<Item = &OptionDef> {
        self.options.iter().filter(|option| !option.is_container())
    }

    pub fn get(&self, path: &str) -> Option<&OptionDef> {
        self.options.iter().find(|option| option.path == path)
    }
}

impl OptionDef {
    pub fn section(&self) -> &str {
        self.path.split(['.', '[']).next().unwrap_or("")
    }

    /// Tables and maps are containers, not rows a user edits directly.
    pub fn is_container(&self) -> bool {
        matches!(self.type_name.as_str(), "table" | "map" | "array_of_tables")
    }

    pub fn suffix_after_rule(&self) -> Option<&str> {
        self.path.split_once("[].").map(|(_, suffix)| suffix)
    }
}
