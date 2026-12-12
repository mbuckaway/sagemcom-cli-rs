// SPDX-License-Identifier: MIT

//! Probe the local link, the modem TCP port and the site list.
//!
//! The link gate is pure: [`link_up`] reads only the records that the caller
//! passes. [`local_link`] is the one adapter over interface enumeration. The
//! TCP and site probes are bounded by the configured probe timeout and never
//! panic (`DESIGN.md` §10.4-§10.5).

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::OnceLock;
use std::time::Duration;

use if_addrs::IfAddr;
use reqwest::Client;
use sagemcom_api::BoxFuture;
use tokio::net::TcpStream;
use tokio::task::JoinSet;

use crate::config::AUTO_INTERFACE;

/// Set the user agent that the shared probe client sends.
///
/// The daemon identifies itself so a probe is not mistaken for a browser hit.
const PROBE_USER_AGENT: &str = "sagemcom-daemon/probe";

/// Report whether the local link can route traffic (`DESIGN.md` §10.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkStatus {
    /// Report a usable, non-loopback, up interface.
    Up,
    /// Report that no usable interface exists.
    Down,
}

/// Set the interface flags that the link predicate reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InterfaceFlags(u8);

impl InterfaceFlags {
    /// Set the loopback flag (`IFF_LOOPBACK`).
    pub const LOOPBACK: Self = Self(0b0001);
    /// Set the admin-up flag (`IFF_UP`).
    pub const UP: Self = Self(0b0010);

    /// Return whether every bit of `other` is set.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Return the union of two flag sets.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Hold one interface name, its flags and its addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceRecord {
    /// Set the interface name.
    pub name: String,
    /// Set the flags that the link predicate reads.
    pub flags: InterfaceFlags,
    /// Hold the `IPv4` addresses.
    pub v4: Vec<Ipv4Addr>,
    /// Hold the `IPv6` addresses.
    pub v6: Vec<Ipv6Addr>,
}

impl InterfaceRecord {
    /// Build one record with no flags and no addresses.
    fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            flags: InterfaceFlags::default(),
            v4: Vec::new(),
            v6: Vec::new(),
        }
    }
}

/// Report that a probe cannot run.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProbeError {
    /// Report that the operating system cannot list the interfaces.
    #[error("cannot list the network interfaces: {message}")]
    Enumeration {
        /// Set the operating-system message.
        message: String,
    },
    /// Report that the shared HTTP client cannot be built.
    #[error("cannot build the probe HTTP client: {message}")]
    Client {
        /// Set the builder message.
        message: String,
    },
    /// Report that every site probe task died before returning a result.
    #[error("no site probe returned a result: {message}")]
    Task {
        /// Set the join-error summary.
        message: String,
    },
}

/// Return whether any record satisfies the link predicate.
///
/// The predicate is `!LOOPBACK && UP && (IPv4 outside 169.254.0.0/16 or IPv6
/// outside fe80::/10)` (`DESIGN.md` §10.4).
#[must_use]
pub fn link_up(records: &[InterfaceRecord]) -> bool {
    records.iter().any(record_is_usable)
}

/// Return whether one record satisfies the link predicate.
fn record_is_usable(record: &InterfaceRecord) -> bool {
    !record.flags.contains(InterfaceFlags::LOOPBACK)
        && record.flags.contains(InterfaceFlags::UP)
        && (has_routable_v4(record) || has_routable_v6(record))
}

/// Return whether the record holds one `IPv4` address outside 169.254.0.0/16.
fn has_routable_v4(record: &InterfaceRecord) -> bool {
    record.v4.iter().any(|address| !address.is_link_local())
}

/// Return whether the record holds one `IPv6` address outside `fe80::/10`.
fn has_routable_v6(record: &InterfaceRecord) -> bool {
    record.v6.iter().any(|address| !is_link_local_v6(*address))
}

/// Return whether the `IPv6` address is in `fe80::/10`.
const fn is_link_local_v6(address: Ipv6Addr) -> bool {
    address.segments()[0] & 0xffc0 == 0xfe80
}

/// Return the link status of the configured interface.
///
/// `"auto"` selects the first usable interface by name, because enumeration is
/// sorted by name. An explicit name must exist and satisfy the same predicate;
/// any other result is [`LinkStatus::Down`], and the cycle is then skipped
/// (`DESIGN.md` §10.4).
///
/// # Errors
///
/// Return [`ProbeError::Enumeration`] when the operating system cannot list the
/// interfaces.
pub fn local_link(interface: &str) -> Result<LinkStatus, ProbeError> {
    let interfaces = if_addrs::get_if_addrs().map_err(|error| ProbeError::Enumeration {
        message: error.to_string(),
    })?;
    Ok(select_link(&group(&interfaces), interface))
}

/// Return the link status for one configuration value.
fn select_link(records: &[InterfaceRecord], interface: &str) -> LinkStatus {
    if interface == AUTO_INTERFACE {
        return auto_link(records);
    }
    explicit_link(records, interface)
}

/// Return `Up` for the first usable record in name order.
fn auto_link(records: &[InterfaceRecord]) -> LinkStatus {
    records
        .iter()
        .find(|record| record_is_usable(record))
        .map_or(LinkStatus::Down, |_| LinkStatus::Up)
}

/// Return `Up` when the named interface exists and satisfies the link predicate.
///
/// An explicit loopback or link-local-only interface reads as down, so the
/// cycle is skipped instead of counting a modem failure (`DESIGN.md` §10.4).
fn explicit_link(records: &[InterfaceRecord], interface: &str) -> LinkStatus {
    match records.iter().find(|record| record.name == interface) {
        Some(record) if record_is_usable(record) => LinkStatus::Up,
        _ => LinkStatus::Down,
    }
}

/// Group one entry per address into one record per interface.
///
/// A `BTreeMap` keeps the records in name order, so `"auto"` is deterministic.
/// An interface is up when any of its entries reports `IFF_UP`; the loopback
/// flag comes from the loopback address that the entry names.
fn group(interfaces: &[if_addrs::Interface]) -> Vec<InterfaceRecord> {
    let mut records: BTreeMap<&str, InterfaceRecord> = BTreeMap::new();
    for interface in interfaces {
        let record = records
            .entry(interface.name.as_str())
            .or_insert_with(|| InterfaceRecord::new(&interface.name));
        record.flags = record.flags.union(flags_of(interface));
        match &interface.addr {
            IfAddr::V4(address) => record.v4.push(address.ip),
            IfAddr::V6(address) => record.v6.push(address.ip),
        }
    }
    records.into_values().collect()
}

/// Map one `if_addrs` entry to the flags that the predicate reads.
fn flags_of(interface: &if_addrs::Interface) -> InterfaceFlags {
    let mut flags = InterfaceFlags::default();
    if interface.is_oper_up() {
        flags = flags.union(InterfaceFlags::UP);
    }
    if interface.is_loopback() {
        flags = flags.union(InterfaceFlags::LOOPBACK);
    }
    flags
}

/// Run the three probes that one cycle needs.
///
/// The daemon takes this trait so a test substitutes a recording probe set and
/// never enumerates the host's interfaces or opens a socket. The real
/// implementation is [`RealProbes`] (`DESIGN.md` §10.4-§10.5).
pub trait Probes: Send {
    /// Read the link status of the configured interface.
    ///
    /// # Errors
    ///
    /// Return [`ProbeError::Enumeration`] when the operating system cannot
    /// list the interfaces.
    fn link(&self, interface: &str) -> Result<LinkStatus, ProbeError>;

    /// Return whether the modem accepts a TCP connection before the timeout.
    #[expect(
        clippy::too_many_arguments,
        reason = "the probe mirrors the configured modem address and timeout"
    )]
    fn modem<'a>(&'a self, host: &'a str, port: u16, timeout: Duration) -> BoxFuture<'a, bool>;

    /// Return whether at least one site answers with a status below 400.
    ///
    /// # Errors
    ///
    /// Return [`ProbeError::Client`] when the shared HTTP client cannot be
    /// built, or [`ProbeError::Task`] when no site probe task returned a
    /// result. The caller counts neither as a site failure.
    fn sites<'a>(
        &'a self,
        sites: &'a [String],
        timeout: Duration,
    ) -> BoxFuture<'a, Result<bool, ProbeError>>;
}

/// Run the probes against the host.
///
/// This is the production [`Probes`] implementation; every agent-run test
/// replaces it with a recording fake, so no test dials a real host
/// (`DESIGN.md` §15.4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RealProbes;

impl Probes for RealProbes {
    fn link(&self, interface: &str) -> Result<LinkStatus, ProbeError> {
        local_link(interface)
    }

    fn modem<'a>(&'a self, host: &'a str, port: u16, timeout: Duration) -> BoxFuture<'a, bool> {
        Box::pin(tcp_reachable(host, port, timeout))
    }

    fn sites<'a>(
        &'a self,
        sites: &'a [String],
        timeout: Duration,
    ) -> BoxFuture<'a, Result<bool, ProbeError>> {
        Box::pin(sites_ok(sites, timeout))
    }
}

/// Return the configured probe timeout, kept at one second or more.
#[must_use]
pub(crate) fn probe_timeout(secs: i64) -> Duration {
    Duration::from_secs(u64::try_from(secs).unwrap_or(1))
}

/// Return whether the host accepts a TCP connection before the timeout.
///
/// A timeout, a refused connection or a name that does not resolve is `false`;
/// the function never panics (`DESIGN.md` §10.5).
#[must_use]
pub async fn tcp_reachable(host: &str, port: u16, timeout: Duration) -> bool {
    matches!(
        tokio::time::timeout(timeout, TcpStream::connect((host, port))).await,
        Ok(Ok(_stream))
    )
}

/// Return whether one HTTP status counts as a site success.
const fn response_ok(status: u16) -> bool {
    status < 400
}

/// Return whether at least one site answers with an HTTP status below 400.
///
/// Every site is probed concurrently with the shared client and the timeout.
/// An empty list is `false`. A site that times out, refuses the connection or
/// returns an error status does not fail the step when another site succeeds
/// (`DESIGN.md` §10.5).
///
/// # Errors
///
/// Return [`ProbeError::Client`] when the shared HTTP client cannot be built,
/// or [`ProbeError::Task`] when every site probe task died without returning a
/// result. Both are probe failures, not site results, so the caller must not
/// count them as unreachable sites.
pub async fn sites_ok(sites: &[String], timeout: Duration) -> Result<bool, ProbeError> {
    if sites.is_empty() {
        return Ok(false);
    }
    let client = probe_client(timeout)?;
    let mut probes = JoinSet::new();
    for site in sites {
        probes.spawn(probe_site(client.clone(), site.clone(), timeout));
    }
    drain_sites(probes).await
}

/// Return the site-step result from the drained probe tasks.
///
/// A task that returns `true` ends the step. A task that returns `false` is a
/// site result; a task that dies without a result is logged and is not folded
/// into a failed-site count. When no task returned a result every task died,
/// which is a probe failure ([`ProbeError::Task`]), not "all sites failed".
async fn drain_sites(mut probes: JoinSet<bool>) -> Result<bool, ProbeError> {
    let mut results = 0_usize;
    let mut failures = 0_usize;
    while let Some(joined) = probes.join_next().await {
        match joined {
            Ok(true) => return Ok(true),
            // The site answered with a failing status or a transport error;
            // another site may still succeed, so keep draining the set.
            Ok(false) => results = results.saturating_add(1),
            // A JoinError means the probe task panicked or was aborted. That is
            // a task death, not a site result.
            Err(error) => {
                failures = failures.saturating_add(1);
                tracing::warn!(%error, "a site probe task failed");
            }
        }
    }
    if results == 0 {
        return Err(ProbeError::Task {
            message: format!("{failures} site probe tasks failed"),
        });
    }
    Ok(false)
}

/// Return whether one site answers below 400 before the timeout.
async fn probe_site(client: Client, site: String, timeout: Duration) -> bool {
    let request = client.get(site).timeout(timeout);
    tokio::time::timeout(timeout, request.send())
        .await
        .ok()
        .and_then(Result::ok)
        .is_some_and(|response| response_ok(response.status().as_u16()))
}

/// Return the one HTTP client that every site probe reuses.
///
/// The first caller fixes the connect timeout; each request then carries its
/// own overall timeout. Only a successful build is memoized, so a transient
/// build failure is retried on the next cycle instead of turning every later
/// cycle into an "all sites down" result. A build failure is returned
/// separately from a site result, so the caller cannot reach the reboot
/// threshold because of a client problem.
fn probe_client(timeout: Duration) -> Result<Client, ProbeError> {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client.clone());
    }
    let client = build_client(timeout)?;
    let _stored = CLIENT.set(client.clone());
    Ok(client)
}

/// Build the shared site client with a bounded connect and read.
fn build_client(timeout: Duration) -> Result<Client, ProbeError> {
    Client::builder()
        .connect_timeout(timeout)
        .timeout(timeout)
        .user_agent(PROBE_USER_AGENT)
        .build()
        .map_err(|error| ProbeError::Client {
            message: error.to_string(),
        })
}

#[cfg(test)]
mod tests;
