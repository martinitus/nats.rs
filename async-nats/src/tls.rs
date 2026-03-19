// Copyright 2020-2022 The NATS Authors
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
// http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

// TLS functionality is only needed for non-WASM targets
// WASM targets use browser's native TLS handling
#[cfg(not(target_arch = "wasm32"))]
mod tls_impl {
    use crate::connector::ConnectorOptions;
    use rustls_webpki::types::{CertificateDer, PrivateKeyDer};
    use std::io::{self, BufReader, ErrorKind};
    use std::path::PathBuf;
    use tokio_rustls::rustls::{ClientConfig, RootCertStore};

    /// Loads client certificates from a `.pem` file.
    /// If the pem file is found, but does not contain any certificates, it will return
    /// empty set of Certificates, not error.
    /// Can be used to parse only client certificates from .pem file containing both client key and certs.
    pub(crate) async fn load_certs(path: PathBuf) -> io::Result<Vec<CertificateDer<'static>>> {
        tokio::task::spawn_blocking(move || {
            let file = std::fs::File::open(path)?;
            let mut reader = BufReader::new(file);
            rustls_pemfile::certs(&mut reader).collect::<io::Result<Vec<_>>>()
        })
        .await?
    }

    /// Loads client key from a `.pem` file.
    /// Can be used to parse only client key from .pem file containing both client key and certs.
    pub(crate) async fn load_key(path: PathBuf) -> io::Result<PrivateKeyDer<'static>> {
        tokio::task::spawn_blocking(move || {
            let file = std::fs::File::open(path)?;
            let mut reader = BufReader::new(file);
            rustls_pemfile::private_key(&mut reader)?
                .ok_or_else(|| io::Error::other("could not find client key in the path"))
        })
        .await?
    }

    pub(crate) async fn config_tls(options: &ConnectorOptions) -> io::Result<ClientConfig> {
        let mut root_store = RootCertStore::empty();
        // load native system certs only if user did not specify them.
        if options.tls_client_config.is_some() || options.certificates.is_empty() {
            let certs_iter = rustls_native_certs::load_native_certs()
                .map_err(|err| io::Error::other(format!("could not load platform certs: {err}")))?;
            root_store.add_parsable_certificates(certs_iter);
        }

        // use provided ClientConfig or built it from options.
        let tls_config = {
            if let Some(config) = &options.tls_client_config {
                Ok(config.to_owned())
            } else {
                // Include user-provided certificates.
                for cafile in &options.certificates {
                    let certs = load_certs(cafile.clone()).await?;
                    root_store
                        .add_parsable_certificates(certs)
                        .map_err(|err| io::Error::other(format!("could not load certificates from {cafile:?}: {err}")))?;
                }

                let mut builder = ClientConfig::builder()
                    .with_root_certificates(root_store);

                if let Some(cert_path) = &options.client_cert {
                    if let Some(key_path) = &options.client_key {
                        let cert_chain = load_certs(cert_path.clone()).await?;
                        let key = load_key(key_path.clone()).await?;
                        builder = builder.with_client_auth_cert(cert_chain, key).map_err(|e| io::Error::other(format!("could not setup client auth: {e}")))?;
                    } else {
                        return Err(io::Error::new(ErrorKind::InvalidInput, "client cert provided without key"));
                    }
                } else {
                    builder = builder.with_no_client_auth();
                }

                Ok(builder)
            }
        }?;

        Ok(tls_config)
    }
}

// Re-export TLS functions for non-WASM targets
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use tls_impl::*;

// For WASM targets, provide stub implementations since TLS is handled by the browser
#[cfg(target_arch = "wasm32")]
pub(crate) mod wasm_tls_stubs {
    use crate::connector::ConnectorOptions;
    use std::io;

    pub(crate) async fn config_tls(_options: &ConnectorOptions) -> io::Result<()> {
        // TLS is handled by the browser in WASM
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "TLS configuration is not supported on WASM targets - browser handles TLS"
        ))
    }

    // Provide rustls stub module for WASM compatibility
    pub(crate) mod rustls {
        #[derive(Clone, Debug)]
        pub struct ClientConfig;

        impl ClientConfig {
            pub fn builder() -> ClientConfigBuilder {
                ClientConfigBuilder
            }
        }

        pub struct ClientConfigBuilder;

        impl ClientConfigBuilder {
            pub fn with_root_certificates(self, _root_store: RootCertStore) -> Self {
                self
            }

            pub fn with_no_client_auth(self) -> ClientConfig {
                ClientConfig
            }
        }

        pub struct RootCertStore;

        impl RootCertStore {
            pub fn empty() -> Self {
                RootCertStore
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) use wasm_tls_stubs::*;
