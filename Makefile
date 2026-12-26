.PHONY: build test fmt lint install-hooks release publish

# Date-based version, YYYYMMDD.0.N, where N increments for same-day releases
VERSION := $(shell \
	today=$$(date +%Y%m%d); \
	latest=$$(git tag -l "v$$today.*" | sort -V | tail -1); \
	if [ -z "$$latest" ]; then echo "$$today.0.0"; \
	else echo "$$today.0.$$(( $$(echo "$$latest" | sed 's/.*\.//') + 1 ))"; fi)

build:
	cargo build --release

test:
	cargo test

fmt:
	cargo fmt

lint:
	cargo fmt -- --check
	cargo clippy --all-targets -- -D warnings
	cargo test

install-hooks:
	@printf '#!/usr/bin/env bash\nset -e\nexec make lint\n' > .git/hooks/pre-commit
	@chmod +x .git/hooks/pre-commit
	@echo "Installed pre-commit hook -> make lint"

release: lint
	@test -n "$(VERSION)" || { echo "could not work out a version"; exit 1; }
	git checkout -b release/v$(VERSION)
	sed -i 's/^version = .*/version = "$(VERSION)"/' Cargo.toml
	cargo check --quiet
	git add Cargo.toml Cargo.lock
	git diff --staged --quiet || git commit -m "Bump version to $(VERSION)"
	git checkout main
	git merge --no-ff --no-edit release/v$(VERSION)
	git tag -a v$(VERSION) -m "Release v$(VERSION)"
	git push origin main v$(VERSION)
	$(MAKE) publish

# Separate so a failed upload can be retried without cutting another release
publish:
	cargo publish --locked

.PHONY: archive-demo archive-test archive-preview

archive-demo:
	cargo test archive::tests::demo -- --ignored --exact
	@echo "Open target/archive-demo/synthetic/index.html"

archive-test:
	cargo test archive::

archive-preview: archive-demo
	python3 -m http.server 8000 --bind 127.0.0.1 --directory target/archive-demo
