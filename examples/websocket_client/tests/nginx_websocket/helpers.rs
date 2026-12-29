//! e2e テストの共通ヘルパー

pub mod echo_server;
pub mod nginx;

#[cfg(not(target_os = "macos"))]
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::process::Stdio;

/// コンテナランタイムが利用可能であることを確認する。無ければ panic で fail-fast する
///
/// macOS は Apple Container、それ以外は `shiguredo_container` が検出する
/// Docker / Podman の Unix ソケットの有無を確認する。
pub fn ensure_container_runtime() {
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("container")
            .args(["system", "status"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if !matches!(status, Ok(s) if s.success()) {
            panic!("この統合テストには起動中の Apple Container が必要です");
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        // shiguredo_container が接続先として検出するソケットと同じ候補を確認する
        if let Some(docker_host) = std::env::var_os("DOCKER_HOST")
            && !docker_host.is_empty()
        {
            return;
        }
        let mut candidates = vec![PathBuf::from("/var/run/docker.sock")];
        if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR") {
            let runtime_dir = PathBuf::from(runtime_dir);
            candidates.push(runtime_dir.join("docker.sock"));
            candidates.push(runtime_dir.join("podman/podman.sock"));
        }
        candidates.push(PathBuf::from("/run/podman/podman.sock"));
        if !candidates.iter().any(|path| path.exists()) {
            panic!(
                "この統合テストには起動中のコンテナランタイム (Docker または Podman) が必要です"
            );
        }
    }
}
