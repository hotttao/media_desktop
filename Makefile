export PATH := $(HOME)/.cargo/bin:$(PATH)

.PHONY: help install-hooks idl build run worker-once smoke check
help:
	@echo "make install-hooks  安装本仓库的 Git 提交检查"
	@echo "make idl            从 Protobuf 生成并编译 Volo 协议"
	@echo "make build          编译工作区"
	@echo "make run            进入桌面应用"
	@echo "make worker-once    在指定的本机测试队列处理一步图片复制"
	@echo "make smoke          无界面执行本机 RPC 往返"
	@echo "make check          检查格式、架构、Clippy 和测试"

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

smoke:
	cargo run --locked -p media-desktop -- --smoke

check:
	python3 -I -B -m unittest discover -s harness/tests
	cargo fmt --all -- --check
	cargo run --locked -p archcheck
	cargo clippy --locked --workspace --all-targets -- -D warnings
	cargo test --locked --workspace
