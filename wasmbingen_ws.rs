use mmg_core::GameChange;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use ed25519_dalek::{Signer, SigningKey};
use futures::stream::Stream;
use leptos::*;
use serde_json;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{CloseEvent, ErrorEvent, MessageEvent, WebSocket};

pub struct NatsService {
    ws: Rc<WebSocket>,
    jwt: String,
    nkey: String,
}

impl NatsService {
    pub async fn new    (jwt: String, nkey: String) -> Result<Self, JsValue> {
        // For NGS WebSocket connections, we need to use the proper WebSocket endpoint
        // NGS supports WebSocket connections on port 443 with proper authentication
        let ws = WebSocket::new("wss://connect.ngs.global:443")?;
        ws.set_binary_type(web_sys::BinaryType::Arraybuffer);

        Ok(Self {
            ws: Rc::new(ws),
            jwt,
            nkey,
        })
    }

    pub fn subscribe_to_stream(&self, subject: &str) -> impl Stream<Item = GameChange> {
        let (tx, rx) = futures::channel::mpsc::unbounded();
        let ws = self.ws.clone();
        let subject = subject.to_string();
        let jwt = self.jwt.clone();
        let nkey_seed = self.nkey.clone();

        // Set up message handler
        let onmessage_callback = {
            let tx = tx.clone();
            let ws_for_ping = ws.clone();
            let ws_for_auth = ws.clone();
            let jwt_for_auth = jwt.clone();
            let nkey_for_auth = nkey_seed.clone();

            Closure::wrap(Box::new(move |e: MessageEvent| {
                let msg_str = if let Ok(text) = e.data().dyn_into::<js_sys::JsString>() {
                    text.as_string().unwrap_or_default()
                } else if let Ok(array_buffer) = e.data().dyn_into::<js_sys::ArrayBuffer>() {
                    let uint8_array = js_sys::Uint8Array::new(&array_buffer);
                    let bytes = uint8_array.to_vec();
                    String::from_utf8(bytes).unwrap_or_default()
                } else {
                    return;
                };

                log::info!("Received NATS message: {}", msg_str);

                // Handle NATS protocol messages
                if msg_str.starts_with("INFO ") {
                    log::info!("NATS server info received");

                    // Parse the INFO message to get the nonce
                    if let Some(info_json) = msg_str.strip_prefix("INFO ") {
                        if let Ok(info) = serde_json::from_str::<serde_json::Value>(info_json) {
                            if let Some(nonce) = info.get("nonce").and_then(|n| n.as_str()) {
                                log::info!("Server nonce: {}", nonce);

                                // Sign the nonce and send CONNECT
                                if let Err(e) = Self::send_authenticated_connect(
                                    &ws_for_auth,
                                    nonce,
                                    &jwt_for_auth,
                                    &nkey_for_auth,
                                ) {
                                    log::error!("Failed to send authenticated CONNECT: {:?}", e);
                                }
                            }
                        }
                    }
                    return;
                }

                if msg_str.starts_with("+OK") {
                    log::info!("NATS command acknowledged");
                    return;
                }

                if msg_str.starts_with("-ERR") {
                    log::error!("NATS error: {}", msg_str);
                    return;
                }

                if msg_str.starts_with("PING") {
                    // Respond to PING with PONG
                    let _ = ws_for_ping.send_with_str("PONG\r\n");
                    return;
                }

                // Parse NATS message format
                if let Some(payload) = parse_nats_message(&msg_str) {
                    log::info!("Parsed payload: {}", payload);
                    if let Ok(change) = serde_json::from_str::<GameChange>(&payload) {
                        log::info!("Successfully parsed GameChange");
                        let _ = tx.unbounded_send(change);
                    } else {
                        log::warn!("Failed to parse GameChange from payload: {}", payload);
                    }
                }
            }) as Box<dyn FnMut(_)>)
        };

        // Set up error handler
        let onerror_callback = Closure::wrap(Box::new(move |e: ErrorEvent| {
            log::error!("WebSocket error: {:?}", e);
        }) as Box<dyn FnMut(_)>);

        // Set up close handler
        let onclose_callback = Closure::wrap(Box::new(move |e: CloseEvent| {
            log::warn!("WebSocket closed: code={}, reason={}", e.code(), e.reason());
        }) as Box<dyn FnMut(_)>);

        // Set up open handler - just wait for INFO message now
        let onopen_callback = {
            let ws_for_open = ws.clone();
            let subject = subject.clone();
            Closure::wrap(Box::new(move |_: web_sys::Event| {
                log::info!("WebSocket connected to NATS, waiting for INFO message...");

                // Store subject for later subscription
                js_sys::Reflect::set(
                    &web_sys::window().unwrap(),
                    &"natsSubject".into(),
                    &subject.clone().into(),
                )
                .unwrap();

                // Store ws reference globally
                js_sys::Reflect::set(
                    &web_sys::window().unwrap(),
                    &"natsWs".into(),
                    ws_for_open.as_ref(),
                )
                .unwrap();
            }) as Box<dyn FnMut(_)>)
        };

        // Set all the callbacks
        ws.set_onmessage(Some(onmessage_callback.as_ref().unchecked_ref()));
        ws.set_onerror(Some(onerror_callback.as_ref().unchecked_ref()));
        ws.set_onclose(Some(onclose_callback.as_ref().unchecked_ref()));
        ws.set_onopen(Some(onopen_callback.as_ref().unchecked_ref()));

        // Forget the closures to prevent them from being dropped
        onmessage_callback.forget();
        onerror_callback.forget();
        onclose_callback.forget();
        onopen_callback.forget();

        rx
    }

    fn send_authenticated_connect(
        ws: &WebSocket,
        nonce: &str,
        jwt: &str,
        nkey_seed: &str,
    ) -> Result<(), JsValue> {
        // Decode NKEY seed and create signature
        let signature = Self::sign_nonce_with_nkey(nkey_seed, nonce)?;

        // Send CONNECT with JWT and signature
        let connect_msg = format!(
            "CONNECT {{\"verbose\":true,\"pedantic\":false,\"tls_required\":false,\"name\":\"bwin-frontend\",\"lang\":\"rust\",\"version\":\"1.0.0\",\"protocol\":1,\"echo\":true,\"jwt\":\"{}\",\"sig\":\"{}\",\"nkey\":\"{}\"}}\r\n",
            jwt, signature, Self::get_public_key_from_seed(nkey_seed)?
        );

        log::info!("Sending authenticated CONNECT: {}", connect_msg);
        ws.send_with_str(&connect_msg)?;

        // Schedule subscription after authentication
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(
                &js_sys::Function::new_no_args(
                    "if (window.natsWs && window.natsSubject) {
                        console.log('Subscribing to', window.natsSubject);
                        window.natsWs.send('SUB ' + window.natsSubject + ' 1\\r\\n');
                    }",
                ),
                1000,
            )
            .unwrap();

        Ok(())
    }

    fn sign_nonce_with_nkey(nkey_seed: &str, nonce: &str) -> Result<String, JsValue> {
        log::info!("Signing nonce '{}' with NKEY seed", nonce);

        // Decode the NKEY seed properly
        let seed_bytes = Self::decode_nkey_seed(nkey_seed)?;
        log::info!("Decoded NKEY seed, got {} bytes", seed_bytes.len());

        // NKEY seeds have a specific format: first 2 bytes are prefix, last 2 are CRC
        // The actual seed is in the middle
        if seed_bytes.len() < 34 {
            return Err(JsValue::from_str("Invalid NKEY seed length"));
        }

        // Extract the actual private key (skip first 2 bytes prefix, take 32 bytes)
        let private_key_slice = &seed_bytes[2..34];

        // Convert to fixed-size array
        let mut private_key_bytes = [0u8; 32];
        private_key_bytes.copy_from_slice(private_key_slice);

        // Create signing key
        let signing_key = SigningKey::from_bytes(&private_key_bytes);

        log::info!("Created signing key successfully");

        // Sign the nonce
        let signature = signing_key.sign(nonce.as_bytes());
        log::info!("Signed nonce successfully");

        // Return base64 encoded signature
        let sig_b64 = BASE64.encode(signature.to_bytes());
        log::info!("Signature (base64): {}", sig_b64);

        Ok(sig_b64)
    }

    fn decode_nkey_seed(seed: &str) -> Result<Vec<u8>, JsValue> {
        log::info!("Decoding NKEY seed: {}", seed);

        // NATS uses a custom base32 encoding for NKEY seeds
        // The alphabet is: ABCDEFGHIJKLMNOPQRSTUVWXYZ234567
        // This is different from the standard base32 alphabet

        // Custom NATS base32 decoding
        let nats_alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
        let mut result = Vec::new();
        let mut buffer = 0u64;
        let mut bits = 0;

        for ch in seed.chars() {
            if let Some(val) = nats_alphabet.find(ch) {
                buffer = (buffer << 5) | (val as u64);
                bits += 5;

                if bits >= 8 {
                    result.push((buffer >> (bits - 8)) as u8);
                    bits -= 8;
                }
            } else {
                return Err(JsValue::from_str(&format!(
                    "Invalid character in NKEY seed: {}",
                    ch
                )));
            }
        }

        log::info!("Decoded NKEY seed to {} bytes", result.len());
        Ok(result)
    }

    fn get_public_key_from_seed(seed: &str) -> Result<String, JsValue> {
        // Decode the seed to get the private key, then derive public key
        let seed_bytes = Self::decode_nkey_seed(seed)?;

        if seed_bytes.len() < 34 {
            return Err(JsValue::from_str("Invalid NKEY seed length"));
        }

        // Extract private key bytes
        let private_key_slice = &seed_bytes[2..34];

        // Convert to fixed-size array
        let mut private_key_bytes = [0u8; 32];
        private_key_bytes.copy_from_slice(private_key_slice);

        // Create signing key and get public key
        let signing_key = SigningKey::from_bytes(&private_key_bytes);
        let public_key = signing_key.verifying_key();

        // Encode public key in NKEY format using NATS base32
        let mut nkey_bytes = vec![0u8; 34]; // 2 bytes prefix + 32 bytes key
        nkey_bytes[0] = 0x0C; // User public key prefix (simplified)
        nkey_bytes[1] = 0x20;
        nkey_bytes[2..34].copy_from_slice(public_key.as_bytes());

        // Encode using NATS base32 alphabet
        let nats_alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
        let mut result = String::new();
        let mut buffer = 0u64;
        let mut bits = 0;

        for &byte in &nkey_bytes {
            buffer = (buffer << 8) | (byte as u64);
            bits += 8;

            while bits >= 5 {
                let index = ((buffer >> (bits - 5)) & 0x1f) as usize;
                result.push(nats_alphabet.chars().nth(index).unwrap());
                bits -= 5;
            }
        }

        // Handle remaining bits
        if bits > 0 {
            let index = ((buffer << (5 - bits)) & 0x1f) as usize;
            result.push(nats_alphabet.chars().nth(index).unwrap());
        }

        Ok(result)
    }
}

// Parse NATS message format: MSG <subject> <sid> [reply-to] <#bytes>\r\n[payload]\r\n
fn parse_nats_message(msg: &str) -> Option<String> {
    let lines: Vec<&str> = msg.split("\r\n").collect();
    if lines.len() >= 2 {
        let header = lines[0];
        if header.starts_with("MSG ") {
            let parts: Vec<&str> = header.split_whitespace().collect();
            if parts.len() >= 4 {
                // Get payload size
                if let Ok(_size) = parts[parts.len() - 1].parse::<usize>() {
                    // Return the payload (second line)
                    return Some(lines[1].to_string());
                }
            }
        }
    }
    None
}
