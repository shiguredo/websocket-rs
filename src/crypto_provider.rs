//! Sec-WebSocket-Accept の計算に使う SHA-1 を提供する暗号プロバイダー
//!
//! WebSocket ハンドシェイクでは RFC 6455 Section 4.2.2 により
//! Sec-WebSocket-Accept の計算に SHA-1 が使われる。このモジュールは
//! その SHA-1 計算を [`CryptoProvider`] としてライブラリの外から差し替えられるようにする。
//!
//! 既定の `aws-lc-rs` feature を有効にすると [`AwsLcRsCryptoProvider`] が使える。
//! `aws-lc-rs` feature を無効にする場合は、利用側で [`CryptoProvider`] を実装し、
//! `new_with_crypto_provider` 系の API に渡すこと。

/// Sec-WebSocket-Accept の計算に使う SHA-1 ダイジェストを提供する
///
/// RFC 6455 Section 4.2.2 でアルゴリズムが SHA-1 に固定されているため、
/// 実装は任意の入力に対して SHA-1 ダイジェストを返す必要がある。
/// 異なるアルゴリズムの値を返した場合、ハンドシェイクは失敗する。
pub trait CryptoProvider: Send + Sync {
    /// `data` の SHA-1 ダイジェスト (20 バイト) を返す
    fn sha1(&self, data: &[u8]) -> [u8; 20];
}

/// aws-lc-rs を使う暗号プロバイダー
///
/// `aws-lc-rs` feature を有効にした場合だけ利用できる。
#[cfg(feature = "aws-lc-rs")]
#[derive(Debug, Clone, Copy, Default)]
pub struct AwsLcRsCryptoProvider;

#[cfg(feature = "aws-lc-rs")]
impl AwsLcRsCryptoProvider {
    /// aws-lc-rs を使う暗号プロバイダーを作る
    pub const fn new() -> Self {
        Self
    }
}

#[cfg(feature = "aws-lc-rs")]
impl CryptoProvider for AwsLcRsCryptoProvider {
    fn sha1(&self, data: &[u8]) -> [u8; 20] {
        // RFC 6455 Section 4 の Sec-WebSocket-Accept 計算用 SHA-1 ダイジェスト。
        // SHA1_FOR_LEGACY_USE_ONLY という命名だが、RFC 6455 でアルゴリズムが
        // 固定されているハンドシェイク用途であり、他に選択肢はないためそのまま使う
        let hash = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA1_FOR_LEGACY_USE_ONLY, data);
        let mut out = [0u8; 20];
        out.copy_from_slice(hash.as_ref());
        out
    }
}
