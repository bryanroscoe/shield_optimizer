//! Pure validation and builders for Android TV Remote v2 app launch links.

use super::launcher::is_valid_package_name;

/// Maximum encoded length permitted for a Remote v2 deep link (2 KiB).
pub const MAX_APP_LINK_BYTES: usize = 2048;

/// Build a `market://launch?id=<package>` deep link after validating the
/// Android package identifier.
pub fn app_link_for_package(package: &str) -> Option<String> {
    if !is_valid_package_name(package) {
        return None;
    }
    let link = format!("market://launch?id={package}");
    (link.len() <= MAX_APP_LINK_BYTES).then_some(link)
}

/// Validate a user- or catalog-supplied app launch link before sending it to
/// the TV over Remote v2.
///
/// Only `https://` URLs with a non-empty host or `market://launch?id=<package>`
/// links for valid Android package IDs are accepted.
pub fn validate_app_link(link: &str) -> Result<(), &'static str> {
    if link.is_empty() {
        return Err("App link cannot be empty.");
    }
    if link.len() > MAX_APP_LINK_BYTES {
        return Err("App link exceeds 2048 bytes.");
    }
    if link.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("App link contains invalid whitespace or control characters.");
    }

    if let Some(rest) = link.strip_prefix("https://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.contains('@') {
            return Err("HTTPS app link must have a valid host.");
        }
        let host = if let Some(inner) = authority.strip_prefix('[') {
            let Some((v6, after)) = inner.split_once(']') else {
                return Err("HTTPS app link has an unclosed IPv6 host.");
            };
            if v6.is_empty() || (!after.is_empty() && !after.starts_with(':')) {
                return Err("HTTPS app link has an invalid IPv6 authority.");
            }
            v6
        } else {
            authority.split(':').next().unwrap_or("")
        };
        if host.is_empty() || host.starts_with('.') || host.ends_with('.') {
            return Err("HTTPS app link must have a non-empty host.");
        }
        return Ok(());
    }

    if let Some(pkg) = link.strip_prefix("market://launch?id=") {
        if is_valid_package_name(pkg) {
            return Ok(());
        }
        return Err("Invalid package identifier in market app link.");
    }

    Err("App links must use https:// or market://launch?id=.")
}

#[cfg(test)]
mod tests {
    use super::{app_link_for_package, validate_app_link, MAX_APP_LINK_BYTES};

    #[test]
    fn builds_and_validates_market_links_from_package_ids() {
        let link = app_link_for_package("com.netflix.ninja").expect("valid package");
        assert_eq!(link, "market://launch?id=com.netflix.ninja");
        assert!(validate_app_link(&link).is_ok());

        assert_eq!(app_link_for_package(""), None);
        assert_eq!(app_link_for_package("singleword"), None);
        assert_eq!(app_link_for_package("com.example;rm -rf /"), None);
        assert_eq!(app_link_for_package("com.example&extra=1"), None);
    }

    #[test]
    fn validates_https_and_rejects_unsafe_or_oversized_links() {
        assert!(validate_app_link("https://www.youtube.com/watch?v=dQw4w9WgXcQ").is_ok());
        assert!(validate_app_link("https://[fd00::1]:8443/app").is_ok());

        for bad in [
            "",
            "http://example.com",
            "intent://scan/#Intent;end",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://",
            "https:///path",
            "https://user@example.com/path",
            "https://example.com/with space",
            "https://example.com/\nnewline",
            "market://details?id=com.netflix.ninja",
            "market://launch?id=bad",
            "market://launch?id=com.netflix.ninja&referrer=x",
        ] {
            assert!(validate_app_link(bad).is_err(), "expected Err for {bad:?}");
        }

        let too_long = format!("https://example.com/{}", "a".repeat(MAX_APP_LINK_BYTES));
        assert!(validate_app_link(&too_long).is_err());

        let exact_max = format!(
            "https://example.com/{}",
            "a".repeat(MAX_APP_LINK_BYTES - "https://example.com/".len())
        );
        assert_eq!(exact_max.len(), MAX_APP_LINK_BYTES);
        assert!(validate_app_link(&exact_max).is_ok());
    }
}
