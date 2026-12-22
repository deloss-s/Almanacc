//! Which servers are in the user's own network. Newer Android versions ask the user before an app
//! may connect to them.

use std::net::IpAddr;

use almanacc_core::model::MailSettings;
use reqwest::Url;

fn is_private(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            let [a, b, ..] = address.octets();
            // The second one is shared by providers and by VPNs such as Tailscale.
            address.is_private() || (a == 100 && b & 0xc0 == 64) || address.is_link_local()
        }
        IpAddr::V6(address) => match address.to_ipv4_mapped() {
            Some(address) => is_private(address.into()),
            None => address.is_unique_local() || address.is_unicast_link_local(),
        },
    }
}

async fn is_local(host: &str) -> bool {
    let host = host.trim_matches(['[', ']']);
    if host.is_empty() {
        return false;
    }
    if host.to_lowercase().ends_with(".local") {
        return true;
    }
    match tokio::net::lookup_host((host, 443)).await {
        Ok(mut addresses) => addresses.any(|address| is_private(address.ip())),
        Err(_) => false,
    }
}

/// Whether one of the servers of an account is in a private network.
pub async fn has_local_server(settings: &MailSettings) -> bool {
    let address = settings.url.trim();
    let url = Url::parse(address).or_else(|_| Url::parse(&format!("https://{address}")));
    let web = url.ok().and_then(|url| url.host_str().map(str::to_owned));
    for host in [
        web.unwrap_or_default().as_str(),
        &settings.incoming.host,
        &settings.outgoing.host,
    ] {
        if is_local(host).await {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn private_addresses_are_local() {
        let at = |url: &str| MailSettings {
            url: url.into(),
            ..MailSettings::default()
        };
        for url in [
            "https://10.0.0.5/",
            "192.168.1.5:5232",
            "http://[fd00::1]:5232/mia",
            "https://nas.local/",
            "https://100.100.1.1",
        ] {
            assert!(has_local_server(&at(url)).await, "{url}");
        }
        for url in [
            "https://203.0.113.5/",
            "https://172.32.0.1",
            "https://[2606:4700::1]/",
            "",
        ] {
            assert!(!has_local_server(&at(url)).await, "{url}");
        }
    }
}
