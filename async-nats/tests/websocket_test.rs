// Copyright 2024 The NATS Authors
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

#[cfg(feature = "websockets")]
mod websockets {
    use futures_util::StreamExt;

    // Configure test runner based on target
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::*;

    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_test_configure!(run_in_browser);

    // WASM-only tests that connect to locally running NATS server
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen_test]
    async fn websocket_core() {
        web_sys::console::log_1(&"🧪 Starting WASM WebSocket core test".into());

        // Connect to the locally running NATS server (started by test script)
        // Use localhost:8444 as configured in ws.conf
        let client = match async_nats::ConnectOptions::new()
            .retry_on_initial_connect()
            .connect("ws://localhost:8444")
            .await
        {
            Ok(client) => {
                web_sys::console::log_1(&"✅ Successfully connected to NATS WebSocket server".into());
                client
            }
            Err(e) => {
                web_sys::console::log_1(&format!("❌ Failed to connect: {:?}", e).into());
                panic!("Failed to connect to NATS server");
            }
        };

        // Simple pub/sub test
        web_sys::console::log_1(&"📝 Testing simple pub/sub".into());
        let mut sub = client.subscribe("wasm.test.foo").await.unwrap();
        client.publish("wasm.test.foo", "hello from wasm".into()).await.unwrap();

        let msg = sub.next().await.unwrap();
        assert_eq!(msg.payload, "hello from wasm");
        web_sys::console::log_1(&"✅ Simple pub/sub test passed".into());

        // Test with binary data
        web_sys::console::log_1(&"📝 Testing binary message".into());
        let binary_data = bytes::Bytes::from(vec![1, 2, 3, 4, 5, 0xFF, 0xFE]);
        let mut sub2 = client.subscribe("wasm.test.binary").await.unwrap();
        client.publish("wasm.test.binary", binary_data.clone()).await.unwrap();

        let msg2 = sub2.next().await.unwrap();
        assert_eq!(msg2.payload, binary_data);
        web_sys::console::log_1(&"✅ Binary message test passed".into());

        // Test request/reply pattern
        web_sys::console::log_1(&"📝 Testing request/reply".into());
        let mut requests = client.subscribe("wasm.test.echo").await.unwrap();

        // Spawn a task to handle the echo request
        wasm_bindgen_futures::spawn_local({
            let client = client.clone();
            async move {
                if let Some(request) = requests.next().await {
                    if let Some(reply_to) = request.reply {
                        let _ = client.publish(reply_to, request.payload).await;
                    }
                }
            }
        });

        // Give a moment for the handler to be set up
        // gloo_timers::future::TimeoutFuture::new(100).await;

        let response = client.request("wasm.test.echo", "echo this".into()).await.unwrap();
        assert_eq!(response.payload, "echo this");
        web_sys::console::log_1(&"✅ Request/reply test passed".into());

        web_sys::console::log_1(&"🎉 All WASM WebSocket tests passed!".into());
    }

    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen_test]
    async fn websocket_adapter_functionality() {
        web_sys::console::log_1(&"🧪 Testing WebSocket adapter creation".into());

        use web_sys::WebSocket;
        use async_nats::connection::WebSocketAdapter;

        // Test that we can create a WebSocket and adapter
        let ws = WebSocket::new("ws://localhost:8444").unwrap();
        let adapter = WebSocketAdapter::new(ws);

        // Verify the adapter can be created
        assert!(adapter.is_ok());
        web_sys::console::log_1(&"✅ WebSocket adapter created successfully".into());
    }

    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen_test]
    async fn websocket_large_message() {
        web_sys::console::log_1(&"🧪 Testing large message handling".into());

        let client = async_nats::ConnectOptions::new()
            .retry_on_initial_connect()
            .connect("ws://localhost:8444")
            .await
            .unwrap();

        // Test with a reasonably large message (not too big for browser)
        let large_payload = bytes::Bytes::from(vec![42; 64 * 1024]); // 64KB
        let mut sub = client.subscribe("wasm.test.large").await.unwrap();

        client.publish("wasm.test.large", large_payload.clone()).await.unwrap();
        let msg = sub.next().await.unwrap();

        assert_eq!(msg.payload.len(), large_payload.len());
        assert_eq!(msg.payload, large_payload);

        web_sys::console::log_1(&"✅ Large message test passed".into());
    }

    // Native-only tests (original tests, only run when not in WASM)
    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn core() {
        let _server = nats_server::run_server("tests/configs/ws.conf");
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let client = async_nats::ConnectOptions::new()
            .retry_on_initial_connect()
            .connect("ws://localhost:8444")
            .await
            .unwrap();

        // Simple pub/sub
        let mut sub = client.subscribe("foo").await.unwrap();
        client.publish("foo", "hello".into()).await.unwrap();
        assert_eq!(sub.next().await.unwrap().payload, "hello");

        // Large messages
        let payload = bytes::Bytes::from(vec![22; 1024 * 1024]);

        let mut sub = client.subscribe("foo").await.unwrap().take(10);
        for _ in 0..10 {
            client.publish("foo", payload.clone()).await.unwrap();
        }
        while let Some(msg) = sub.next().await {
            assert_eq!(msg.payload, payload);
        }

        // Request/reply
        let mut requests = client.subscribe("foo").await.unwrap();
        tokio::task::spawn({
            let client = client.clone();
            async move {
                let request = requests.next().await.unwrap();
                client
                    .publish(request.reply.unwrap(), request.payload)
                    .await
                    .unwrap();
            }
        });
        let response = client.request("foo", "hello".into()).await.unwrap();
        assert_eq!(response.payload, "hello");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn tls() {
        use std::path::PathBuf;
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let _server = nats_server::run_server("tests/configs/ws_tls.conf");
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let client = async_nats::ConnectOptions::new()
            .user_and_password("derek".into(), "porkchop".into())
            .add_root_certificates(path.join("tests/configs/certs/rootCA.pem"))
            .connect("wss://localhost:8445")
            .await
            .unwrap();

        let mut sub = client.subscribe("foo").await.unwrap();
        client.publish("foo", "hello".into()).await.unwrap();
        assert_eq!(sub.next().await.unwrap().payload, "hello");
    }
}
