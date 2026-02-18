VERSION := $(shell grep '^version' Cargo.toml | sed 's/version = "\(.*\)"/\1/')
TAG := v$(VERSION)
DIST := dist
REPO := fabiodcorreia/mdserve

.PHONY: check-version setup-targets build-all package checksums release clean

check-version:
	@echo "Checking version $(TAG)..."
	@if git tag -l $(TAG) | grep -q $(TAG); then \
		echo "Error: Tag $(TAG) already exists locally"; \
		exit 1; \
	fi
	@if git ls-remote --tags origin 2>/dev/null | grep -q "refs/tags/$(TAG)$$"; then \
		echo "Error: Tag $(TAG) already exists on remote"; \
		exit 1; \
	fi
	@echo "Version $(TAG) is available for release"

setup-targets:
	rustup target add aarch64-apple-darwin x86_64-apple-darwin

build-all: check-version
	@echo "Building for aarch64-apple-darwin..."
	cargo build --release --target aarch64-apple-darwin
	strip target/aarch64-apple-darwin/release/mdserve
	
	@echo "Building for x86_64-apple-darwin..."
	cargo build --release --target x86_64-apple-darwin
	strip target/x86_64-apple-darwin/release/mdserve

package: build-all
	@mkdir -p $(DIST)
	@rm -f $(DIST)/*.tar.gz
	tar -czf $(DIST)/mdserve-$(TAG)-aarch64-apple-darwin.tar.gz \
		-C target/aarch64-apple-darwin/release mdserve
	tar -czf $(DIST)/mdserve-$(TAG)-x86_64-apple-darwin.tar.gz \
		-C target/x86_64-apple-darwin/release mdserve
	@echo "Created packages in $(DIST)/"

checksums: package
	@cd $(DIST) && sha256sum *.tar.gz > sha256sums.txt
	@echo "Checksums written to $(DIST)/sha256sums.txt"
	@cat $(DIST)/sha256sums.txt

release: checksums
	@echo ""
	@echo "Build complete! Files in $(DIST)/"
	@echo ""
	@echo "Next steps:"
	@echo "  1. git tag $(TAG)"
	@echo "  2. git push origin $(TAG)"
	@echo "  3. Create GitHub release at https://github.com/$(REPO)/releases/new"
	@echo "  4. Upload files from $(DIST)/"
	@echo "  5. Update homebrew-tap formula with checksums from $(DIST)/sha256sums.txt"

clean:
	rm -rf $(DIST)
	cargo clean
