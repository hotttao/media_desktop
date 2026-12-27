export PATH := $(HOME)/.cargo/bin:$(PATH)

.PHONY: help install-hooks idl build run worker-once muse-once muse-worker smoke check check-extension smoke-extension smoke-muse
help:
	@echo "make muse-worker    运行显式授权的 Muse 队列，muse-once 只处理一次"
	@echo "make install-hooks  安装本仓库的 Git 提交检查"
	@echo "make idl            从 Protobuf 生成并编译 Volo 协议"
	@echo "make build          编译工作区"
	@echo "make run            进入桌面应用"
	@echo "make worker-once    在指定的本机测试队列处理一步图片复制"
	@echo "make smoke          无界面执行本机 RPC 往返"
	@echo "make check          检查格式、架构、Clippy 和测试"
	@echo "make check-extension  测试浏览器扩展（Node.js 22+）"
	@echo "make smoke-extension  在独立临时 Chromium 中验证扩展"
	@echo "make smoke-muse       在离线 Chromium 中验证多图视频填入"

install-hooks:
	git config --local core.hooksPath harness

idl:
	cargo build --locked -p volo-gen

build:
	cargo build --locked --workspace

run:
	cargo run --locked -p media-desktop

worker-once:
	cargo run --locked -p media-desktop -- --worker-once

muse-once:
	cargo run --locked -p media-desktop -- --muse-once

muse-worker:
	cargo run --locked -p media-desktop -- --muse-worker

smoke:
	cargo run --locked -p media-desktop -- --smoke

check:
	python3 -I -B -m unittest discover -s harness/tests
	cargo fmt --all -- --check
	cargo run --locked -p archcheck
	cargo clippy --locked --workspace --all-targets -- -D warnings
	cargo test --locked --workspace

check-extension:
	node --test desktop/extension/tests/*.mjs

smoke-extension:
	cargo test --locked -p media-desktop --bin media-desktop browsers::extension::smoke::chromium_profile_modes -- --ignored --exact

smoke-muse:
	node desktop/extension/tests/browser/muse.mjs
