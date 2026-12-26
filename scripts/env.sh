# 사용법: 프로젝트 안 어디서든  . <경로>/scripts/env.sh
# 프로젝트 안의 도구만 쓰고 셸 설정은 바꾸지 않는다.
_root="$PWD"
while [ "$_root" != "/" ] && [ ! -d "$_root/.toolchain" ]; do _root="$(dirname "$_root")"; done
export RUSTUP_HOME="$_root/.toolchain/rustup" CARGO_HOME="$_root/.toolchain/cargo" npm_config_cache="$_root/.toolchain/npm-cache"
export PATH="$_root/.toolchain/cargo/bin:$_root/.toolchain/node/bin:$PATH"
