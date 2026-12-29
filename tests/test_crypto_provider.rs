//! crypto_provider.rs の単体テスト
//!
//! CryptoProvider を注入する API が aws-lc-rs feature の有無にかかわらず
//! 動作することを検証する。

use std::sync::Arc;

use base64ct::{Base64, Encoding};
use shiguredo_websocket::{
    ClientConnectionOptions, ConnectionEvent, ConnectionOutput, CryptoProvider, HandshakeValidator,
    RandomSource, ServerConnectionOptions, Timestamp, WebSocketClientConnection,
    WebSocketServerConnection,
};

/// テスト用の暗号プロバイダー
///
/// sha1 クレートには依存しないため、テストでは aws-lc-rs で SHA-1 を計算する。
struct TestCryptoProvider;

impl CryptoProvider for TestCryptoProvider {
    fn sha1(&self, data: &[u8]) -> [u8; 20] {
        let hash = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA1_FOR_LEGACY_USE_ONLY, data);
        let mut out = [0u8; 20];
        out.copy_from_slice(hash.as_ref());
        out
    }
}

/// テスト用の固定乱数ソース
struct FixedRandom;

impl RandomSource for FixedRandom {
    fn masking_key(&mut self) -> [u8; 4] {
        [0xAB, 0xCD, 0xEF, 0x12]
    }

    fn nonce(&mut self) -> [u8; 16] {
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
    }
}

/// nonce から Sec-WebSocket-Accept を計算する
fn compute_accept(nonce: &[u8; 16]) -> String {
    let key = Base64::encode_string(nonce.as_slice());
    let combined = format!("{}258EAFA5-E914-47DA-95CA-C5AB0DC85B11", key);
    let hash = TestCryptoProvider.sha1(combined.as_bytes());
    Base64::encode_string(hash.as_ref())
}

/// 注入した暗号プロバイダーでハンドシェイクレスポンスを検証できる
#[test]
fn handshake_validator_uses_injected_crypto_provider() {
    let nonce = [0x11; 16];
    let accept = compute_accept(&nonce);
    let response = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {}\r\n\
         \r\n",
        accept
    );

    let mut validator = HandshakeValidator::new_with_crypto_provider(nonce, &TestCryptoProvider);
    validator.feed(response.as_bytes());
    let response = validator
        .validate()
        .expect("ハンドシェイクレスポンスの検証に失敗してはならない")
        .expect("ハンドシェイクレスポンスが揃っているはず");

    assert!(
        response.protocol.is_none(),
        "サブプロトコルはネゴシエートされない"
    );
    assert!(response.extensions.is_empty(), "拡張はネゴシエートされない");
}

/// 注入した暗号プロバイダーでサーバーが Sec-WebSocket-Accept を計算できる
#[test]
fn server_connection_uses_injected_crypto_provider() {
    let request = "GET / HTTP/1.1\r\n\
                   Host: example.com\r\n\
                   Upgrade: websocket\r\n\
                   Connection: Upgrade\r\n\
                   Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
                   Sec-WebSocket-Version: 13\r\n\
                   \r\n";
    let mut conn = WebSocketServerConnection::new_with_crypto_provider(
        ServerConnectionOptions::new(),
        Arc::new(TestCryptoProvider),
    );
    conn.feed_recv_buf(request.as_bytes())
        .expect("ハンドシェイク要求の投入に失敗してはならない");
    conn.accept_handshake_auto()
        .expect("ハンドシェイクの受諾に失敗してはならない");

    let mut found = false;
    while let Some(output) = conn.poll_output() {
        if let ConnectionOutput::SendData(data) = output {
            let response =
                String::from_utf8(data).expect("ハンドシェイクレスポンスは UTF-8 であるはず");
            if response
                .lines()
                .any(|line| line == "Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=")
            {
                found = true;
            }
        }
    }

    assert!(
        found,
        "RFC 6455 の既知ベクタと一致する Sec-WebSocket-Accept が返るはず"
    );
}

/// 注入した暗号プロバイダーでクライアントがハンドシェイクを完了できる
#[test]
fn client_connection_uses_injected_crypto_provider() {
    let mut random = FixedRandom;
    let nonce = random.nonce();
    let accept = compute_accept(&nonce);
    let response = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {}\r\n\
         \r\n",
        accept
    );
    let mut conn = WebSocketClientConnection::new_with_crypto_provider(
        ClientConnectionOptions::new("example.com", "/ws"),
        random,
        Arc::new(TestCryptoProvider),
    );

    conn.connect().expect("接続処理に失敗してはならない");
    while conn.poll_output().is_some() {}
    while conn.poll_event().is_some() {}
    conn.feed_recv_buf(response.as_bytes(), Timestamp::from_millis(0))
        .expect("受信データの投入に失敗してはならない");

    let mut connected = false;
    while let Some(event) = conn.poll_event() {
        if matches!(event, ConnectionEvent::Connected { .. }) {
            connected = true;
        }
    }
    assert!(connected, "ハンドシェイク完了イベントが発行されるはず");
}

/// aws-lc-rs feature のプロバイダーが RFC 6455 の既知ベクタと一致する
#[cfg(feature = "aws-lc-rs")]
#[test]
fn aws_lc_rs_crypto_provider_matches_rfc6455_vector() {
    use shiguredo_websocket::AwsLcRsCryptoProvider;

    let provider = AwsLcRsCryptoProvider::new();
    let combined = "dGhlIHNhbXBsZSBub25jZQ==258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
    let hash = provider.sha1(combined.as_bytes());

    assert_eq!(
        Base64::encode_string(hash.as_ref()),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=",
        "Sec-WebSocket-Accept が RFC 6455 の既知ベクタと一致しない"
    );
}
