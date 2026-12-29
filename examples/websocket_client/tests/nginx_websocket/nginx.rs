//! shiguredo_container ベースの nginx WebSocket プロキシヘルパー

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use shiguredo_container::core::{ExtraHost, IntoContainerPort, Mount, WaitFor};
use shiguredo_container::{AsyncRunner, ContainerAsync, GenericImage, ImageExt};

const NGINX_READY_LOG: &str = "start worker processes";
const NGINX_IMAGE_NAME: &str = "nginx";
const NGINX_IMAGE_TAG: &str = "1.27-alpine";
const NGINX_INTERNAL_PORT: u16 = 80;

/// 一時ファイル名をプロセス内で一意にするための連番
static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// ホスト側の一時 nginx 設定ファイル。Drop 時に削除する
///
/// nginx master は起動時に設定を読むため、`with_copy_to` ではなく bind mount で見せる。
/// `shiguredo_container` の `with_copy_to` は macOS (Apple Container) ではコンテナ起動後に
/// 投入されるため、起動時に読む設定ファイルには使えない。
/// コンテナ稼働中はこのファイルを削除しないよう、`NginxHandle` のフィールドとして保持する。
struct TempConfigFile {
    path: PathBuf,
}

impl TempConfigFile {
    /// 内容を一時ディレクトリへ書き出し、ガードを返す
    fn write(contents: &[u8]) -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "shiguredo_websocket_nginx_conf_{}_{}.conf",
            std::process::id(),
            TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, contents)?;
        Ok(Self { path })
    }

    /// ホスト側の絶対パスを返す
    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempConfigFile {
    fn drop(&mut self) {
        // テスト終了時の後始末なので、削除に失敗しても黙る (残っても害は小さい)
        let _ = fs::remove_file(&self.path);
    }
}

/// 起動済み nginx コンテナへのハンドル
pub struct NginxHandle {
    // Drop 時にコンテナを停止するためフィールドとして保持する (直接参照はしない)
    _container: ContainerAsync<GenericImage>,
    // bind mount のソース (ホスト一時設定ファイル)。コンテナの後 (宣言順) に drop され削除される
    _config_file: TempConfigFile,
    /// コンテナの IP アドレスと nginx の内部ポート
    pub addr: SocketAddr,
}

/// echo サーバーへの WebSocket プロキシとして nginx を起動する
pub async fn spawn_ws_proxy(echo_server_port: u16) -> NginxHandle {
    let conf = format!(
        r#"server {{
    listen 80;
    location / {{
        proxy_pass http://host.docker.internal:{echo_server_port};
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_set_header Host $host;
        proxy_read_timeout 10s;
    }}
}}"#
    );
    let config_file = TempConfigFile::write(conf.as_bytes())
        .expect("nginx 設定の一時ファイル作成に失敗してはならない");

    let request = GenericImage::new(NGINX_IMAGE_NAME, NGINX_IMAGE_TAG)
        .with_exposed_port(NGINX_INTERNAL_PORT.tcp())
        .with_wait_for(WaitFor::message_on_either_std(NGINX_READY_LOG))
        .with_mount(Mount::bind_mount(
            config_file.path().to_string_lossy().into_owned(),
            "/etc/nginx/conf.d/default.conf",
        ))
        .with_host("host.docker.internal", ExtraHost::HostGateway)
        // macOS の shiguredo_container は with_host をコンテナ起動後に /etc/hosts へ
        // 反映する。nginx が起動時に upstream を解決して失敗しないよう、/etc/hosts に
        // エントリが入るまで nginx の起動を待つ
        .with_cmd([
            "sh",
            "-c",
            "until grep -q host.docker.internal /etc/hosts; do sleep 0.1; done; exec nginx -g 'daemon off;'",
        ]);

    let container = request
        .start()
        .await
        .expect("nginx コンテナの起動に失敗してはならない");
    // macOS の published port フォワーダは大きな応答を途中で切ることがあるため、
    // published port ではなくコンテナ IP 直結で接続する
    let ip = container
        .get_bridge_ip_address()
        .await
        .expect("nginx コンテナの IP アドレス取得に失敗してはならない");

    NginxHandle {
        _container: container,
        _config_file: config_file,
        addr: SocketAddr::new(ip, NGINX_INTERNAL_PORT),
    }
}
