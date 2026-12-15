// SPDX-License-Identifier: MIT

//! Render the meta, raw, system, daemon, write and configuration views.

use serde_json::{Map, Value};

use super::super::{HumanRender, HumanView, generic_lines, token_text};
use super::{Column, View};

/// Select the columns of the command table.
const COMMAND_COLUMNS: [Column; 4] = [
    Column::text("cmd", "cmd"),
    Column::text("args", "args"),
    Column::text("opts", "opts"),
    Column::text("help", "help"),
];

/// Dispatch one meta and system view.
pub(super) fn render(view: HumanView, value: &Value, options: &HumanRender) -> Option<Vec<String>> {
    let lines = match view {
        HumanView::Describe => describe(value, options),
        HumanView::Tree => tree(value, options),
        HumanView::Commands => View::new(options).table(&COMMAND_COLUMNS, value),
        HumanView::GetScalar => get_scalar(value, options),
        HumanView::GetMulti => get_multi(value, options),
        HumanView::Login => login(value, options),
        HumanView::Logout => vec![View::new(options).ok("logged out")],
        HumanView::SystemAccounts => system_accounts(value, options),
        HumanView::SystemLogsSaved => system_logs_saved(value, options),
        HumanView::DaemonStatus => daemon_status(value, options),
        HumanView::DaemonCheck => daemon_check(value, options),
        HumanView::DaemonConfig => View::new(options).styled_object(value),
        HumanView::DaemonReload => daemon_reload(value, options),
        HumanView::DaemonReboot => daemon_reboot(value, options),
        HumanView::DaemonStop => daemon_stop(value, options),
        HumanView::Write => write_view(value, options),
        HumanView::DryRun => dry_run_view(value, options),
        HumanView::ConfigList => config_list(value, options),
        HumanView::ConfigScalar => vec![View::new(options).raw_scalar(value)],
        HumanView::ConfigDoctor => config_doctor(value, options),
        HumanView::ConfigPath => config_path(value, options),
        HumanView::ConfigInit => config_init(value, options),
        HumanView::ConfigSet => config_set(value, options),
        HumanView::ConfigMigrate => config_migrate(value, options),
        _ => return None,
    };
    Some(lines)
}

/// Render the describe view.
fn describe(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let Some(items) = value.as_array() else {
        return view.styled_object(value);
    };
    let mut lines = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            lines.push(String::new());
        }
        lines.extend(view.styled_object(item));
    }
    if lines.is_empty() {
        lines.push(view.none());
    }
    lines
}

/// Render the tree view.
fn tree(value: &Value, options: &HumanRender) -> Vec<String> {
    tree_lines(View::new(options), value, 0)
}

/// Render one tree node at one indentation level.
fn tree_lines(view: View<'_>, value: &Value, level: usize) -> Vec<String> {
    let Some(object) = value.as_object() else {
        return vec![format!("{}{}", " ".repeat(level), view.token(value))];
    };
    if object.contains_key("_len") {
        return tree_list_lines(view, object, level);
    }
    if object.is_empty() {
        return vec![format!("{}{}", " ".repeat(level), view.none())];
    }
    let width = object
        .iter()
        .filter(|(_, item)| !item.is_object())
        .map(|(key, _)| key.chars().count())
        .max()
        .unwrap_or(0);
    let prefix = " ".repeat(level);
    let mut lines = Vec::new();
    for (key, item) in object {
        if item.is_object() {
            lines.push(format!("{prefix}{}:", view.key(key)));
            lines.extend(tree_lines(view, item, level + 2));
            continue;
        }
        let padding = width.saturating_sub(key.chars().count()) + 1;
        lines.push(format!(
            "{prefix}{}:{}{}",
            view.key(key),
            " ".repeat(padding),
            view.token(item)
        ));
    }
    lines
}

/// Render one summarized list node.
fn tree_list_lines(view: View<'_>, object: &Map<String, Value>, level: usize) -> Vec<String> {
    let prefix = " ".repeat(level);
    let count = object.get("_len").map(token_text).unwrap_or_default();
    let mut lines = vec![format!("{prefix}[{count} items]")];
    if let Some(Value::Array(ids)) = object.get("_ids") {
        let text = if ids.is_empty() {
            view.none()
        } else {
            ids.iter()
                .map(|item| view.token(item))
                .collect::<Vec<_>>()
                .join(", ")
        };
        lines.push(format!("{prefix}{}: {text}", view.key("ids")));
    }
    if let Some(item) = object.get("_item") {
        lines.push(format!(
            "{prefix}{}: {}",
            view.key("item"),
            view.token(item)
        ));
    }
    lines
}

/// Render the get-scalar view.
fn get_scalar(value: &Value, options: &HumanRender) -> Vec<String> {
    if value.is_object() || value.is_array() {
        return generic_lines(value, options);
    }
    vec![View::new(options).token(value)]
}

/// Render the multi-xpath get view.
fn get_multi(value: &Value, options: &HumanRender) -> Vec<String> {
    let Some(object) = value.as_object() else {
        return generic_lines(value, options);
    };
    if object.is_empty() {
        return vec![View::new(options).none()];
    }
    let view = View::new(options);
    let width = object
        .keys()
        .map(|key| key.chars().count())
        .max()
        .unwrap_or(0);
    object
        .iter()
        .map(|(key, item)| {
            let padding = width.saturating_sub(key.chars().count()) + 1;
            format!(
                "{}:{}{}",
                view.key(key),
                " ".repeat(padding),
                multi_value_text(view, item)
            )
        })
        .collect()
}

/// Render one multi-xpath value.
fn multi_value_text(view: View<'_>, value: &Value) -> String {
    match value {
        Value::Object(object) => {
            if let Some(message) = object.get("error").and_then(Value::as_str) {
                return view.error(message);
            }
            view.string(&value.to_string())
        }
        Value::Array(_) => view.string(&value.to_string()),
        other => view.token(other),
    }
}

/// Render the login line.
fn login(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let host = value.get("host").map(token_text).unwrap_or_default();
    let user = value.get("user").map(token_text).unwrap_or_default();
    vec![view.info(&format!("logged in to {host} as {user}"))]
}

/// Render the system accounts view.
fn system_accounts(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let Some(items) = value.as_array() else {
        return generic_lines(value, options);
    };
    if items.is_empty() {
        return vec![view.none()];
    }
    let mut lines = Vec::new();
    for item in items {
        let name = item.get("name").map(token_text).unwrap_or_default();
        lines.push(format!("{}:", view.heading(&name)));
        let rows = [
            ("write", view.field_list(item, "write")),
            ("read_only", view.field_list(item, "read_only")),
        ];
        lines.extend(view.kv(&rows, 2));
    }
    lines
}

/// Render the saved-log line.
fn system_logs_saved(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let bytes = value
        .get("bytes")
        .map_or_else(|| "0".to_owned(), token_text);
    let path = value.get("path").map_or_else(String::new, token_text);
    vec![view.ok(&format!("saved {bytes} bytes to {path}"))]
}

/// Render the daemon status snapshot.
fn daemon_status(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let mut lines = vec![
        format!(
            "{}: {}",
            view.key("uptime"),
            view.field_duration(value, "uptime_secs")
        ),
        format!(
            "{}: {}",
            view.key("version"),
            view.field_token(value, "version")
        ),
        format!("{}: {}", view.key("wan state"), wan_state_text(view, value)),
    ];
    lines.extend(daemon_status_check(view, value));
    let rows = [
        (
            "consecutive failures",
            number_field_text(view, value, "consecutive_failures"),
        ),
        ("last reboot", last_reboot_text(view, value)),
        (
            "reboots last 24h",
            number_field_text(view, value, "reboots_last_24h"),
        ),
        (
            "cooldown",
            view.field_duration(value, "cooldown_remaining_secs"),
        ),
    ];
    lines.extend(view.kv(&rows, 0));
    lines
}

/// Render the last-check block of the daemon status.
fn daemon_status_check(view: View<'_>, value: &Value) -> Vec<String> {
    let Some(check) = value.get("last_check").filter(|check| check.is_object()) else {
        return vec![format!("{}: {}", view.key("last check"), view.none())];
    };
    let mut lines = vec![format!("{}:", view.key("last check"))];
    let result = match check.get("ok") {
        Some(Value::Bool(true)) => view.ok("ok"),
        Some(Value::Bool(false)) => view.error("failed"),
        _ => view.unknown(),
    };
    let rows = [("at", view.field_token(check, "at")), ("result", result)];
    lines.extend(view.kv(&rows, 2));
    if let Some(steps) = check.get("steps").and_then(Value::as_object) {
        lines.push(format!("{}{}:", " ".repeat(2), view.key("steps")));
        let step_rows = steps
            .iter()
            .map(|(key, item)| (key.as_str(), state_or_token(view, item)))
            .collect::<Vec<_>>();
        lines.extend(view.kv(&step_rows, 4));
    }
    lines
}

/// Render one state string or another token.
fn state_or_token(view: View<'_>, value: &Value) -> String {
    match value {
        Value::String(text) => view.state(text),
        other => view.token(other),
    }
}

/// Render the upper-case WAN state.
fn wan_state_text(view: View<'_>, value: &Value) -> String {
    match value.get("wan_state") {
        Some(Value::String(text)) => view.state(&text.to_ascii_uppercase()),
        None | Some(Value::Null) => view.unknown(),
        Some(other) => view.token(other),
    }
}

/// Render one numeric field as a plain styled number.
fn number_field_text(view: View<'_>, value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::Number(number)) => view.number(&number.to_string()),
        None | Some(Value::Null) => view.unknown(),
        Some(other) => view.token(other),
    }
}

/// Render the last-reboot field.
fn last_reboot_text(view: View<'_>, value: &Value) -> String {
    match value.get("last_reboot") {
        None | Some(Value::Null) => view.muted("never"),
        Some(Value::Object(object)) => {
            let at = object
                .get("at")
                .map_or_else(|| "unknown".to_owned(), token_text);
            let reason = object
                .get("reason")
                .map_or_else(|| "unknown".to_owned(), token_text);
            view.string(&format!("{at} ({reason})"))
        }
        Some(other) => view.token(other),
    }
}

/// Render the daemon check result.
fn daemon_check(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let mut lines = vec![format!(
        "{}: {}",
        view.key("ok"),
        view.field_bool(value, "ok")
    )];
    let Some(steps) = value.get("steps").and_then(Value::as_object) else {
        return lines;
    };
    lines.push(format!("{}:", view.key("steps")));
    let rows = steps
        .iter()
        .map(|(key, item)| (key.as_str(), state_or_token(view, item)))
        .collect::<Vec<_>>();
    lines.extend(view.kv(&rows, 2));
    lines
}

/// Render the daemon reload summary.
fn daemon_reload(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let null = Value::Null;
    let config = value.get("config").unwrap_or(&null);
    let mut lines = Vec::new();
    if config.is_object() {
        lines.extend(view.section("config:", view.styled_object(config)));
    }
    lines.push(format!(
        "{}: {}",
        view.key("restart required"),
        view.field_list(value, "restart_required")
    ));
    lines
}

/// Render the daemon reboot result.
fn daemon_reboot(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    if value.get("accepted") == Some(&Value::Bool(true)) {
        return vec![view.ok("reboot accepted")];
    }
    generic_lines(value, options)
}

/// Render the daemon stop result.
fn daemon_stop(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    if value.get("stopping") == Some(&Value::Bool(true)) {
        return vec![view.ok("daemon stopping")];
    }
    generic_lines(value, options)
}

/// Render a write result.
fn write_view(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let Some(object) = value.as_object() else {
        return generic_lines(value, options);
    };
    match object.get("ok") {
        Some(Value::Bool(true)) => write_ok_lines(view, object, options),
        Some(Value::Bool(false)) => vec![view.error("failed")],
        _ if object.get("accepted") == Some(&Value::Bool(true)) => {
            vec![view.ok("accepted")]
        }
        _ if object.get("stopping") == Some(&Value::Bool(true)) => {
            vec![view.ok("stopping")]
        }
        _ => generic_lines(value, options),
    }
}

/// Render the lines of one `{ok:true}` write result.
fn write_ok_lines(
    view: View<'_>,
    object: &Map<String, Value>,
    options: &HumanRender,
) -> Vec<String> {
    let mut lines = vec![view.ok("ok")];
    let Some(result) = object.get("result") else {
        return lines;
    };
    if result.is_object() || result.is_array() {
        lines.push(format!("{}:", view.key("result")));
        for line in generic_lines(result, options) {
            lines.push(format!("  {line}"));
        }
    } else {
        lines.push(format!("{}: {}", view.key("result"), view.token(result)));
    }
    lines
}

/// Render a dry-run preview.
fn dry_run_view(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let Some(object) = value.as_object() else {
        return generic_lines(value, options);
    };
    let mut lines = vec![view.heading("would send:")];
    if let Some(actions) = object.get("actions").and_then(Value::as_array) {
        for action in actions {
            if let Some(item) = action.as_object() {
                lines.push(dry_run_line(view, item, ("xpath", "parameters")));
            }
        }
        if lines.len() == 1 {
            lines.push(format!("  {}", view.none()));
        }
        return lines;
    }
    if let Some(request) = object.get("request").and_then(Value::as_object) {
        lines.push(dry_run_line(view, request, ("path", "body")));
        return lines;
    }
    lines.push(format!("  {}", view.none()));
    lines
}

/// Render one dry-run action line.
fn dry_run_line(view: View<'_>, object: &Map<String, Value>, keys: (&str, &str)) -> String {
    let method = object.get("method").and_then(Value::as_str).unwrap_or("");
    let target = object.get(keys.0).and_then(Value::as_str).unwrap_or("");
    let mut line = format!("  {} {}", view.heading(method), view.string(target));
    if let Some(parameters) = object.get(keys.1) {
        let text = dry_run_parameters(view, parameters);
        if !text.is_empty() {
            line.push(' ');
            line.push_str(&text);
        }
    }
    line
}

/// Render the compact parameters of one dry-run action.
fn dry_run_parameters(view: View<'_>, value: &Value) -> String {
    let Some(object) = value.as_object() else {
        return match value {
            Value::Null => String::new(),
            other => view.token(other),
        };
    };
    if object.is_empty() {
        return String::new();
    }
    object
        .iter()
        .map(|(key, item)| {
            let styled = if item.is_object() || item.is_array() {
                view.string(&item.to_string())
            } else {
                view.token(item)
            };
            format!("{}={styled}", view.key(key))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Render the configuration key list.
fn config_list(value: &Value, options: &HumanRender) -> Vec<String> {
    let Some(object) = value.as_object() else {
        return generic_lines(value, options);
    };
    let view = View::new(options);
    object
        .iter()
        .map(|(key, item)| format!("{} = {}", view.key(key), view.raw_scalar(item)))
        .collect()
}

/// Render the configuration doctor checklist.
fn config_doctor(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let path = value.get("path").map(token_text).unwrap_or_default();
    let mut lines = vec![view.heading(&format!("config doctor: {path}"))];
    if let Some(checks) = value.get("checks").and_then(Value::as_array) {
        for check in checks {
            if let Some(item) = check.as_object() {
                lines.push(doctor_check_line(view, item));
            }
        }
    }
    lines
}

/// Render one doctor checklist line.
fn doctor_check_line(view: View<'_>, check: &Map<String, Value>) -> String {
    let name = check.get("name").map(token_text).unwrap_or_default();
    match check.get("problem").filter(|problem| !problem.is_null()) {
        Some(problem) => {
            let text = token_text(problem);
            view.error(&format!("FAIL {name}: {text}"))
        }
        None => view.ok(&format!("ok   {name}")),
    }
}

/// Render the resolved configuration path line.
fn config_path(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let path = value.get("path").map(token_text).unwrap_or_default();
    let state = match value.get("state").and_then(Value::as_str) {
        Some("present") => view.ok("present"),
        Some("absent") => view.warn("absent"),
        Some(text) => view.string(text),
        None => view.unknown(),
    };
    vec![format!("{} ({state})", view.string(&path))]
}

/// Render the configuration init report.
fn config_init(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let path = value.get("path").map(token_text).unwrap_or_default();
    let mut lines = vec![
        format!("{} {}", view.heading("wrote"), view.string(&path)),
        view.heading("set the modem settings before the first run:"),
    ];
    if let Some(hints) = value.get("hints").and_then(Value::as_array) {
        for hint in hints {
            lines.push(format!("  {}", view.muted(&token_text(hint))));
        }
    }
    lines
}

/// Render one configuration change confirmation.
fn config_set(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let key = value.get("key").map(token_text).unwrap_or_default();
    let null = Value::Null;
    let item = value.get("value").unwrap_or(&null);
    vec![format!("{} = {}", view.key(&key), view.raw_scalar(item))]
}

/// Render the configuration migration report.
fn config_migrate(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let path = value.get("path").map(token_text).unwrap_or_default();
    let mut lines = vec![
        format!("{} {}", view.heading("wrote"), view.string(&path)),
        format!(
            "{}: {}",
            view.key("carried"),
            view.field_list(value, "carried")
        ),
        format!(
            "{}: {}",
            view.key("dropped"),
            view.field_list(value, "dropped")
        ),
        format!("{}: {}", view.key("added"), view.field_list(value, "added")),
    ];
    if value.get("password_empty").and_then(Value::as_bool) == Some(true) {
        lines.push(view.warn(
            "modem.password is still empty; run `sagemcom config set modem.password --stdin`",
        ));
    }
    lines
}
