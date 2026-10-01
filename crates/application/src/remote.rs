//! Remote provider destination validation shared by HTTP and native hosts.
//!
//! A provider URL is an administrator-controlled destination.  Browser input
//! can request validation, but it cannot widen the allow-list or private
//! network policy.  Every resolved address is checked so a DNS answer cannot
//! move a previously accepted hostname into a sensitive network.

use std::{collections::BTreeSet, net::IpAddr, str::FromStr};

use thiserror::Error;
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinationPolicy {
    allowed_hosts: BTreeSet<String>,
    allow_private: bool,
}

impl DestinationPolicy {
    pub fn new<I, S>(allowed_hosts: I, allow_private: bool) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        Self {
            allowed_hosts: allowed_hosts
                .into_iter()
                .map(|host| normalize_host(host.as_ref()))
                .filter(|host| !host.is_empty())
                .collect(),
            allow_private,
        }
    }

    pub fn allows_private(&self) -> bool {
        self.allow_private
    }

    pub fn allows_host(&self, host: &str) -> bool {
        self.allowed_hosts.contains(&normalize_host(host))
    }

    /// Validate a provider URL and all currently resolved addresses.
    pub async fn validate(&self, raw_url: &str) -> Result<ValidatedDestination, DestinationError> {
        let url = parse_https_url(raw_url)?;
        let host = normalize_host(url.host_str().ok_or(DestinationError::MissingHost)?);
        if !self.allows_host(&host) {
            return Err(DestinationError::HostNotAllowed(host));
        }
        let addresses = resolve_host(&host, url.port_or_known_default().unwrap_or(443)).await?;
        for address in &addresses {
            if is_sensitive_address(*address) && !self.allow_private {
                return Err(DestinationError::SensitiveAddress(address.to_string()));
            }
        }
        Ok(ValidatedDestination { url, addresses })
    }

    /// Validate a redirect target against the same policy.  Redirects never
    /// inherit trust from the initial URL.
    pub async fn validate_redirect(
        &self,
        initial: &ValidatedDestination,
        redirect_url: &str,
    ) -> Result<ValidatedDestination, DestinationError> {
        let redirect = self.validate(redirect_url).await?;
        if redirect.url.scheme() != initial.url.scheme() {
            return Err(DestinationError::RedirectSchemeChanged);
        }
        Ok(redirect)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedDestination {
    pub url: Url,
    pub addresses: Vec<IpAddr>,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DestinationError {
    #[error("provider URL must use HTTPS")]
    InsecureScheme,
    #[error("provider URL is invalid: {0}")]
    InvalidUrl(String),
    #[error("provider URL has no host")]
    MissingHost,
    #[error("provider host is not on the administrator allow-list: {0}")]
    HostNotAllowed(String),
    #[error("provider host could not be resolved: {0}")]
    Resolution(String),
    #[error("provider address is sensitive and private destinations are disabled: {0}")]
    SensitiveAddress(String),
    #[error("provider redirect changed URL scheme")]
    RedirectSchemeChanged,
}

fn parse_https_url(raw_url: &str) -> Result<Url, DestinationError> {
    let url =
        Url::parse(raw_url).map_err(|error| DestinationError::InvalidUrl(error.to_string()))?;
    if url.scheme() != "https" {
        return Err(DestinationError::InsecureScheme);
    }
    if url.username() != "" || url.password().is_some() {
        return Err(DestinationError::InvalidUrl(
            "provider credentials must not be embedded in the URL".to_owned(),
        ));
    }
    Ok(url)
}

fn normalize_host(host: &str) -> String {
    host.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

async fn resolve_host(host: &str, port: u16) -> Result<Vec<IpAddr>, DestinationError> {
    if let Ok(address) = IpAddr::from_str(host) {
        return Ok(vec![address]);
    }
    let addresses = tokio::net::lookup_host((host, port))
        .await
        .map_err(|error| DestinationError::Resolution(error.to_string()))?
        .map(|address| address.ip())
        .collect::<Vec<_>>();
    if addresses.is_empty() {
        return Err(DestinationError::Resolution(
            "hostname returned no addresses".to_owned(),
        ));
    }
    Ok(addresses)
}

fn is_sensitive_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            address.is_private()
                || address.is_loopback()
                || address.is_link_local()
                || address.is_unspecified()
                || address.octets()[0] == 100 && (64..=127).contains(&address.octets()[1])
                || address.octets()[0] == 169 && address.octets()[1] == 254
                || address.octets()[0] == 192
                    && address.octets()[1] == 0
                    && address.octets()[2] == 0
                || address.octets()[0] == 198
                    && (address.octets()[1] == 18 || address.octets()[1] == 19)
                || address.octets()[0] >= 224
        }
        IpAddr::V6(address) => {
            if let Some(mapped) = address.to_ipv4_mapped() {
                return is_sensitive_address(IpAddr::V4(mapped));
            }
            address.is_loopback()
                || address.is_unspecified()
                || (address.segments()[0] & 0xfe00) == 0xfc00
                || (address.segments()[0] & 0xffc0) == 0xfe80
                || address.segments()[0] == 0x2001 && address.segments()[1] == 0x0db8
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejects_insecure_and_private_urls_even_when_host_is_allowed() {
        let policy = DestinationPolicy::new(["127.0.0.1", "[::1]", "localhost"], false);
        assert_eq!(
            policy.validate("http://127.0.0.1/model").await,
            Err(DestinationError::InsecureScheme)
        );
        assert!(matches!(
            policy.validate("https://127.0.0.1/model").await,
            Err(DestinationError::SensitiveAddress(_))
        ));
    }

    #[tokio::test]
    async fn checks_ipv6_literals_and_allow_list() {
        let policy = DestinationPolicy::new(["example.test"], false);
        assert!(matches!(
            policy.validate("https://[::1]/model").await,
            Err(DestinationError::HostNotAllowed(_))
        ));
        assert!(matches!(
            policy.validate("https://example.test/model").await,
            Err(DestinationError::Resolution(_))
        ));
    }

    #[tokio::test]
    async fn redirect_is_revalidated_instead_of_inheriting_initial_trust() {
        let policy = DestinationPolicy::new(["127.0.0.1"], true);
        let initial = policy
            .validate("https://127.0.0.1/model")
            .await
            .expect("initial");
        assert_eq!(
            policy
                .validate_redirect(&initial, "http://127.0.0.1/model")
                .await,
            Err(DestinationError::InsecureScheme)
        );
    }
}
