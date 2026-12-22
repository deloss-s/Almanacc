//! Sends mail.

use std::time::Duration;

use almanacc_core::{
    Error, Result,
    model::{MailSettings, Security, Server},
    outbox::Outgoing,
};
use lettre::{
    Address,
    transport::smtp::{
        self,
        authentication::{Credentials, Mechanism},
        client::{AsyncSmtpConnection, TlsParameters},
        commands::{Data, Mail, Rcpt},
        extension::{ClientId, Extension, MailBodyParameter, MailParameter},
    },
};

use crate::tls::fingerprint;

const TIMEOUT: Duration = Duration::from_secs(60);

/// Signs in without sending anything.
pub async fn check(settings: &MailSettings, password: &str) -> Result<()> {
    let mut connection = sign_in(settings, password).await?;
    connection.abort().await;
    Ok(())
}

pub async fn send(settings: &MailSettings, password: &str, message: &Outgoing) -> Result<()> {
    let address = |text: &str| {
        text.parse::<Address>()
            .map_err(|_| Error::Refused(format!("“{text}” is not a valid address")))
    };
    let sender = address(&message.from)?;
    let recipients: Vec<_> = message
        .recipients
        .iter()
        .map(|recipient| address(recipient))
        .collect::<Result<_>>()?;

    let mut connection = sign_in(settings, password).await?;
    let host = &settings.outgoing.host;
    let mut parameters = Vec::new();
    if connection
        .server_info()
        .supports_feature(Extension::EightBitMime)
    {
        parameters.push(MailParameter::Body(MailBodyParameter::EightBitMime));
    }
    let result = async {
        connection
            .command(Mail::new(Some(sender), parameters))
            .await?;
        for recipient in recipients {
            connection.command(Rcpt::new(recipient, vec![])).await?;
        }
        connection.command(Data).await
    }
    .await;
    if let Err(error) = result {
        connection.abort().await;
        return Err(failure(host, &error));
    }
    // From here on the server may deliver the message even if its answer does not arrive.
    let result = connection.message(&message.raw).await;
    connection.abort().await;
    match result {
        Ok(_) => Ok(()),
        Err(error) if error.is_permanent() || error.is_transient() => Err(failure(host, &error)),
        Err(_) => Err(Error::Unconfirmed),
    }
}

async fn sign_in(settings: &MailSettings, password: &str) -> Result<AsyncSmtpConnection> {
    let server = &settings.outgoing;
    let mut connection = open(server).await?;
    let credentials = Credentials::new(settings.login.clone(), password.to_owned());
    match connection
        .auth(&[Mechanism::Plain, Mechanism::Login], &credentials)
        .await
    {
        Ok(_) => Ok(connection),
        Err(error) => {
            connection.abort().await;
            Err(if error.is_permanent() || error.is_client() {
                Error::SignIn(reason(&error))
            } else {
                failure(&server.host, &error)
            })
        }
    }
}

/// Connects and makes sure that the certificate is good, before anything secret is sent.
async fn open(server: &Server) -> Result<AsyncSmtpConnection> {
    if let Some(trusted) = &server.certificate {
        let mut connection = connect(server, true)
            .await
            .map_err(|error| failure(&server.host, &error))?;
        if connection
            .peer_certificate()
            .is_ok_and(|certificate| fingerprint(&certificate) == *trusted)
        {
            return Ok(connection);
        }
        connection.abort().await;
        // The server may have a proper certificate by now.
    }
    match connect(server, false).await {
        Ok(connection) => Ok(connection),
        Err(error) if server.security != Security::None => {
            // Find out whether only the certificate is the problem.
            let Ok(mut connection) = connect(server, true).await else {
                return Err(failure(&server.host, &error));
            };
            let certificate = connection.peer_certificate();
            connection.abort().await;
            Err(match certificate {
                Ok(certificate) => Error::Certificate {
                    host: format!("{}:{}", server.host, server.port),
                    fingerprint: fingerprint(&certificate),
                },
                Err(_) => failure(&server.host, &error),
            })
        }
        Err(error) => Err(failure(&server.host, &error)),
    }
}

/// With `any_certificate`, the caller must compare the certificate itself.
async fn connect(
    server: &Server,
    any_certificate: bool,
) -> std::result::Result<AsyncSmtpConnection, smtp::Error> {
    // The name of this computer is nobody's business.
    let client = ClientId::Domain("localhost".into());
    let address = (server.host.as_str(), server.port);
    let tls = || {
        TlsParameters::builder(server.host.clone())
            .dangerous_accept_invalid_certs(any_certificate)
            .dangerous_accept_invalid_hostnames(any_certificate)
            .build_rustls()
    };
    let wrapped = match server.security {
        Security::Tls => Some(tls()?),
        Security::StartTls | Security::None => None,
    };
    let mut connection =
        AsyncSmtpConnection::connect_tokio1(address, Some(TIMEOUT), &client, wrapped, None).await?;
    if server.security == Security::StartTls {
        // Fails when the server does not offer it, so that nothing goes on in the clear.
        connection.starttls(tls()?, &client).await?;
    }
    Ok(connection)
}

fn failure(host: &str, error: &smtp::Error) -> Error {
    if error.is_permanent() {
        Error::Refused(reason(error))
    } else if error.is_transient() || error.is_client() {
        Error::Provider(reason(error))
    } else {
        Error::Offline(host.to_owned())
    }
}

/// The server's own words, without the library's.
fn reason(error: &smtp::Error) -> String {
    let source = std::error::Error::source(error).map(ToString::to_string);
    match (error.status(), source) {
        (Some(code), Some(text)) => format!("{text} ({code})"),
        (Some(code), None) => code.to_string(),
        (None, Some(text)) => text,
        (None, None) => error.to_string(),
    }
}
