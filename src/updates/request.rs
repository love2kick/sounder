//! The request to GitHub for the latest release.
//!
//! The request has only the fields that HTTP needs and the program name "Sounder" without a
//! version. The connection is HTTPS with a checked certificate. The time, the size of the
//! answer and the redirects have limits.

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use rustls::crypto::CryptoProvider;
use ureq::http::header::LOCATION;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Error, Proxy};

/// The address of the latest published release: GitHub leaves out drafts and pre-releases.
const LATEST: &str = "https://api.github.com/repos/love2kick/sounder/releases/latest";

/// The starts of the addresses that a redirect can lead to. The `/` ends the host name.
const PLACES: [&str; 2] = ["https://api.github.com/", "https://github.com/"];

/// The program name in the request.
const USER_AGENT: &str = "Sounder";

/// The longest time for one request with its answer.
const TIME_LIMIT: Duration = Duration::from_secs(10);

/// The longest time for the connection.
const CONNECT_LIMIT: Duration = Duration::from_secs(5);

/// The largest answer in bytes. The answer for a release with its files has about 12 kB.
const MAX_ANSWER: u64 = 512 * 1024;

/// The most redirects of one check.
const MAX_REDIRECTS: usize = 3;

/// The place that Sounder asks for the latest release.
pub(super) struct Source {
    address: String,
    /// The starts of the addresses that a redirect can lead to.
    places: Vec<String>,
    /// Tells if only HTTPS is allowed. Only the tests turn it off.
    https_only: bool,
    roots: RootCerts,
    proxy: Option<Proxy>,
    time_limit: Duration,
}

impl Source {
    /// GitHub, through the proxy of the system variables (`HTTPS_PROXY`) if there is one.
    pub(super) fn github() -> Self {
        Self {
            address: LATEST.to_owned(),
            places: PLACES.map(str::to_owned).to_vec(),
            https_only: true,
            roots: RootCerts::WebPki,
            proxy: Proxy::try_from_env(),
            time_limit: TIME_LIMIT,
        }
    }

    /// Give the text of the answer.
    ///
    /// # Errors
    ///
    /// Gives a message in plain words if there is no connection, or if the answer is an error,
    /// too large or a redirect to another place.
    pub(super) fn read(&self) -> Result<String, String> {
        let agent = self.agent();
        let mut address = self.address.clone();
        for _ in 0..=MAX_REDIRECTS {
            let mut answer = agent.get(&address).call().map_err(in_plain_words)?;
            let status = answer.status().as_u16();
            match status {
                200 => {
                    let body = answer.body_mut().with_config().limit(MAX_ANSWER);
                    return body.read_to_string().map_err(in_plain_words);
                }
                301 | 302 | 307 | 308 => {
                    let next = answer.headers().get(LOCATION);
                    address = next
                        .and_then(|next| next.to_str().ok())
                        .filter(|next| self.places.iter().any(|place| next.starts_with(place)))
                        .ok_or("GitHub sends the check to an unknown address.")?
                        .to_owned();
                }
                403 | 429 => {
                    return Err("GitHub takes no more requests now. Try again later.".into());
                }
                404 => return Err("GitHub shows no published release of Sounder.".into()),
                _ => return Err(format!("GitHub answers with the error {status}.")),
            }
        }
        Err("GitHub sends the check from one address to the next.".into())
    }

    /// Make the HTTP client.
    fn agent(&self) -> Agent {
        let tls = TlsConfig::builder()
            .unversioned_rustls_crypto_provider(crypto())
            .root_certs(self.roots.clone())
            .build();
        Agent::config_builder()
            .tls_config(tls)
            .https_only(self.https_only)
            .proxy(self.proxy.clone())
            .user_agent(USER_AGENT)
            .http_status_as_error(false)
            // `read` checks the place of each redirect.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .timeout_connect(Some(CONNECT_LIMIT.min(self.time_limit)))
            .timeout_global(Some(self.time_limit))
            .build()
            .new_agent()
    }
}

/// The cryptography of the connection.
#[expect(
    deprecated,
    reason = "ring has no post-quantum algorithms. The request has no secret, and the other \
              provider needs more build tools on Windows"
)]
fn crypto() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Give the message for the user. The log has the details.
fn in_plain_words(error: Error) -> String {
    tracing::debug!(%error, "The request for the latest release failed");
    let message = match &error {
        Error::Timeout(_) => "GitHub does not answer in time.",
        Error::BodyExceedsLimit(_) => "The answer of GitHub is too large.",
        _ if is_tls_error(&error) => {
            "The connection to GitHub is not secure, so Sounder ended the check."
        }
        _ => "No connection to GitHub. Is this computer online?",
    };
    message.to_owned()
}

/// Tell if the secure connection failed, for example because of a wrong certificate.
fn is_tls_error(error: &Error) -> bool {
    match error {
        Error::Rustls(_) | Error::Tls(_) => true,
        // An error during the handshake comes inside an error of the connection.
        Error::Io(error) => (error.get_ref()).is_some_and(|inner| inner.is::<rustls::Error>()),
        _ => false,
    }
}
