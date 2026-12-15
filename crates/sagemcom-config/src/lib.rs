// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! Own the one configuration file that every Sagemcom tool reads.
//!
//! One configuration file owns every setting, so the code holds no compiled
//! default for the modem host, the user or the password. The loader never
//! substitutes a value for a missing key: an absent setting is an error, not a
//! silent fallback. This crate also owns the platform default paths, the
//! atomic write, the documented template and the dotted key store that the
//! loader and the saver share.

pub mod grant;
pub mod keys;
pub mod load;
pub mod migrate;
pub mod paths;
pub mod save;
pub mod schema;
pub mod secret;
pub mod template;
pub mod validate;

pub use grant::{
    BUNDLE_ID, BundleIdentity, GrantError, GrantRecord, GrantStatus, RECORD_NAME, RecordError,
    bundle_identity, check_at, evaluate, record_path,
};
pub use keys::{GetOptions, KeyError, get, get_with_options, list, set, set_partial};
pub use load::{ParseError, parse};
pub use migrate::{MigrateError, Migration};
pub use schema::{
    ColorMode, ColorName, ColorsConfig, Config, ConnectionConfig, ControlConfig, DaemonConfig,
    LoggingConfig, ModemConfig, OutputConfig, OutputFormat, ProbesConfig, Protocol, SCHEMA_VERSION,
    UnknownColorMode, UnknownColorName, UnknownOutputFormat,
};
pub use secret::HiddenString;
pub use template::{FILE_NAME, render};
pub use validate::{ValidationError, validate};
