//! This module owns HTML injection for the explorer template.

use serde_json::Value;

const TEMPLATE: &str = include_str!("../../../../skills/taskalisk-explorer/assets/viewer.html");
const SLOT: &str = "__TASKALISK_GRAPH_JSON__";

/// JSON text that is safe inside a `<script>` element.
///
/// # Errors
///
/// The value cannot be serialized.
pub fn script_json(value: &Value) -> Result<String, &'static str> {
    let text = serde_json::to_string(value).map_err(|_| "explorer data is not JSON")?;
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c => out.push(c),
        }
    }
    Ok(out)
}

/// The bundled viewer with `data` in the graph slot.
///
/// # Errors
///
/// The template is missing the slot or contains it more than once, or the
/// data cannot be serialized.
pub fn render(data: &Value) -> Result<String, &'static str> {
    if TEMPLATE.matches(SLOT).count() != 1 {
        return Err("invalid explorer template");
    }
    Ok(TEMPLATE.replacen(SLOT, &script_json(data)?, 1))
}
