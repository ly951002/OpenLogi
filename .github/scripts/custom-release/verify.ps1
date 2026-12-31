# 同步和独立发布使用相同的 Windows 检查。每条命令失败时立即退出。
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$env:RUSTFLAGS = '-D warnings'
$env:RUSTDOCFLAGS = '-D warnings'
$env:RUST_TEST_THREADS = '1'
$env:RUST_MIN_STACK = '16777216'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_PROFILE_TEST_DEBUG = '0'
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
# 包括修饰键输出、录制、旧配置、IPC 固定字节、更新源与签名验证。
cargo test --locked --workspace
cargo doc --locked --workspace --no-deps --document-private-items --exclude openlogi-ui --exclude openlogi-desktop --exclude openlogi-overlay --exclude openlogi-agent
