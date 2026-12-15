// SPDX-License-Identifier: MIT

//! Read and write one leaf of the configuration by its dotted key.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::schema::{ColorMode, ColorName, Config, ConfigFile, OutputFormat};
use crate::secret::HiddenString;
use crate::validate::{ValidationError, validate};

/// Set the dotted key of the password leaf.
const PASSWORD_KEY: &str = "modem.password";
/// Set the marker that replaces a secret in output.
const REDACTED: &str = "***";
/// Set the placeholder that stands in for an unrelated empty required key.
const REQUIRED_SENTINEL: &str = "x";

/// Select how a read treats secret values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GetOptions {
    /// Return the real secret value instead of the redacted marker.
    pub reveal_secrets: bool,
}

/// Report a key that the configuration store cannot read or write.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    /// Report a key that no section or field defines.
    #[error("unknown configuration key `{key}`")]
    Unknown {
        /// Set the dotted key.
        key: String,
    },
    /// Report a value that the field cannot hold.
    #[error("invalid value for `{key}`: {message}")]
    Invalid {
        /// Set the dotted key.
        key: String,
        /// Set the reason.
        message: String,
    },
}

/// Return one configuration value by its dotted key.
///
/// The password is redacted. Use [`get_with_options`] to reveal it.
///
/// # Errors
///
/// Return [`KeyError`] when the key names no leaf.
pub fn get(config: &Config, key: &str) -> Result<Value, KeyError> {
    get_with_options(config, key, GetOptions::default())
}

/// Return one configuration value by its dotted key with the chosen options.
///
/// # Errors
///
/// Return [`KeyError`] when the key names no leaf.
pub fn get_with_options(
    config: &Config,
    key: &str,
    options: GetOptions,
) -> Result<Value, KeyError> {
    let root = document(config);
    let value = walk(&root, key)?.clone();
    if !options.reveal_secrets && key == PASSWORD_KEY {
        return Ok(Value::String(REDACTED.to_owned()));
    }
    Ok(value)
}

/// Replace one configuration value by its dotted key.
///
/// The value is read as the type that the leaf already holds. An integer leaf
/// accepts a decimal integer, a boolean leaf accepts `true` or `false`, and the
/// `probes.sites` leaf accepts a comma-separated list. The check validates the
/// whole configuration, so a rejected set leaves the configuration unchanged.
/// Use [`set_partial`] to fill the required keys of a new file one at a time.
///
/// # Errors
///
/// Return [`KeyError`] when the key names no leaf, when the text does not fit
/// the leaf type, or when the result breaks a validation rule.
pub fn set(config: &mut Config, key: &str, value: &str) -> Result<(), KeyError> {
    set_impl(config, (key, value), false)
}

/// Replace one configuration value on a document that may still lack a
/// required key.
///
/// A new file from the template has `modem.host`, `modem.user` and
/// `modem.password` empty, so the operator sets them one at a time. This
/// function validates the changed value and every other rule: it probes a copy
/// where each unrelated empty required key holds a placeholder, then stores the
/// document with those keys still empty. Setting a required key to the empty
/// string is still rejected.
///
/// # Errors
///
/// Return [`KeyError`] when the key names no leaf, when the text does not fit
/// the leaf type, or when the result breaks a validation rule that this edit
/// can break.
pub fn set_partial(config: &mut Config, key: &str, value: &str) -> Result<(), KeyError> {
    set_impl(config, (key, value), true)
}

/// Replace one value and apply the chosen validation policy.
fn set_impl(
    config: &mut Config,
    edit: (&str, &str),
    allow_incomplete: bool,
) -> Result<(), KeyError> {
    let (key, value) = edit;
    let mut root = document(config);
    let current = walk(&root, key)?.clone();
    let next = coerce(&current, key, value)?;
    *walk_mut(&mut root, key)? = next;
    let file: ConfigFile =
        serde_json::from_value(root).map_err(|error| invalid(key, &error.to_string()))?;
    let next_config = Config::from(file);
    validate_next(&next_config, key, allow_incomplete)
        .map_err(|error| invalid(key, &error.to_string()))?;
    *config = next_config;
    Ok(())
}

/// Validate one edited document, filling unrelated empty required keys first.
fn validate_next(
    config: &Config,
    key: &str,
    allow_incomplete: bool,
) -> Result<(), ValidationError> {
    if !allow_incomplete {
        return validate(config);
    }
    let mut probe = config.clone();
    fill_required(&mut probe, key);
    validate(&probe)
}

/// Fill every empty required key except the one being set.
fn fill_required(config: &mut Config, target: &str) {
    let fields: [(&str, &mut String); 3] = [
        ("modem.host", &mut config.modem.host),
        ("modem.user", &mut config.modem.user),
        ("logging.filter", &mut config.logging.filter),
    ];
    for (name, value) in fields {
        if name != target && value.is_empty() {
            REQUIRED_SENTINEL.clone_into(value);
        }
    }
    if target != PASSWORD_KEY && config.modem.password.expose().is_empty() {
        config.modem.password = HiddenString::from(REQUIRED_SENTINEL);
    }
}

/// List every leaf as a dotted `section.field` key and its value.
///
/// The password leaf is redacted. The schema version has no section and is not
/// listed.
#[must_use]
pub fn list(config: &Config) -> Vec<(String, Value)> {
    let Value::Object(sections) = document(config) else {
        return Vec::new();
    };
    let mut leaves = Vec::new();
    for (section, value) in sections {
        let Value::Object(_) = &value else {
            continue;
        };
        flatten(&section, &value, &mut leaves);
    }
    leaves
}

fn flatten(prefix: &str, value: &Value, leaves: &mut Vec<(String, Value)>) {
    let Value::Object(fields) = value else {
        leaves.push((prefix.to_owned(), redact(prefix, value)));
        return;
    };
    for (field, value) in fields {
        let key = format!("{prefix}.{field}");
        flatten(&key, value, leaves);
    }
}

fn redact(key: &str, value: &Value) -> Value {
    if key == PASSWORD_KEY {
        Value::String(REDACTED.to_owned())
    } else {
        value.clone()
    }
}

fn document(config: &Config) -> Value {
    serde_json::to_value(ConfigFile::from(config)).unwrap_or(Value::Null)
}

fn split_key(key: &str) -> Result<Vec<&str>, KeyError> {
    let parts: Vec<&str> = key.split('.').collect();
    if parts.len() < 2 || parts.iter().any(|part| part.is_empty()) {
        return Err(KeyError::Unknown {
            key: key.to_owned(),
        });
    }
    Ok(parts)
}

fn walk<'a>(root: &'a Value, key: &str) -> Result<&'a Value, KeyError> {
    let mut current = root;
    for part in split_key(key)? {
        current = current.get(part).ok_or_else(|| KeyError::Unknown {
            key: key.to_owned(),
        })?;
    }
    Ok(current)
}

fn walk_mut<'a>(root: &'a mut Value, key: &str) -> Result<&'a mut Value, KeyError> {
    let mut current = root;
    for part in split_key(key)? {
        current = current.get_mut(part).ok_or_else(|| KeyError::Unknown {
            key: key.to_owned(),
        })?;
    }
    Ok(current)
}

fn coerce(current: &Value, key: &str, raw: &str) -> Result<Value, KeyError> {
    match current {
        Value::String(_) => coerce_string(key, raw),
        Value::Bool(_) => parse_bool(raw)
            .map(Value::Bool)
            .ok_or_else(|| invalid(key, "expected true or false")),
        Value::Number(number) if number.is_f64() => {
            let parsed = raw
                .parse::<f64>()
                .map_err(|_| invalid(key, "expected a number"))?;
            let number = serde_json::Number::from_f64(parsed)
                .ok_or_else(|| invalid(key, "expected a finite number"))?;
            Ok(Value::Number(number))
        }
        Value::Number(_) => {
            let parsed = raw
                .parse::<i64>()
                .map_err(|_| invalid(key, "expected an integer"))?;
            Ok(Value::Number(serde_json::Number::from(parsed)))
        }
        Value::Array(_) => parse_sites(key, raw).map(Value::Array),
        _ => Err(KeyError::Unknown {
            key: key.to_owned(),
        }),
    }
}

fn coerce_string(key: &str, raw: &str) -> Result<Value, KeyError> {
    if key == "output.format" {
        return coerce_enum::<OutputFormat>(key, raw);
    }
    if key == "output.color" {
        return coerce_enum::<ColorMode>(key, raw);
    }
    if key.starts_with("output.colors.") {
        return coerce_enum::<ColorName>(key, raw);
    }
    Ok(Value::String(raw.to_owned()))
}

fn coerce_enum<T>(key: &str, raw: &str) -> Result<Value, KeyError>
where
    T: DeserializeOwned + Serialize,
{
    let parsed: T = serde_json::from_value(Value::String(raw.to_owned()))
        .map_err(|error| invalid(key, &error.to_string()))?;
    serde_json::to_value(parsed).map_err(|error| invalid(key, &error.to_string()))
}

fn parse_bool(raw: &str) -> Option<bool> {
    match raw {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn parse_sites(key: &str, raw: &str) -> Result<Vec<Value>, KeyError> {
    raw.split(',')
        .map(str::trim)
        .map(|item| {
            if item.is_empty() {
                Err(invalid(key, "a site is empty"))
            } else {
                Ok(Value::String(item.to_owned()))
            }
        })
        .collect()
}

fn invalid(key: &str, message: &str) -> KeyError {
    KeyError::Invalid {
        key: key.to_owned(),
        message: message.to_owned(),
    }
}

#[cfg(test)]
mod tests;
