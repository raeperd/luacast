# A fresh shell may not have ~/.cargo/bin on PATH.
export PATH := $(HOME)/.cargo/bin:$(PATH)

VERSION := $(shell sed -n 's/^version = "\(.*\)"$$/\1/p' Cargo.toml | head -n 1)
APP := dist/luacast.app
# With SIGN_KEYCHAIN set to a keychain holding a Developer ID Application certificate, the app and
# image are signed for notarization; without it they are signed ad hoc, which only this Mac trusts.
SIGN = codesign --force $(if $(SIGN_KEYCHAIN),--timestamp --keychain "$(SIGN_KEYCHAIN)" --sign "Developer ID Application",--sign -)

TARGET := $(or $(CARGO_TARGET_DIR),target)
PROFILE := release

.PHONY: build release run dev lint fmt test shot

# A fresh worktree clones the newest worktree's target/ instead of compiling every dependency, then
# cleans luacast in every profile: cargo trusts file times, so the clone's luacast would pass as built.
$(TARGET):
	src=$$(git worktree list --porcelain | sed -n 's/^worktree //p' | while read -r w; do \
	  stat -f '%m %N' "$$w/app/target/debug" 2>/dev/null; done | sort -rn | head -n 1 | cut -d ' ' -f 2-); \
	[ -z "$$src" ] || { cp -c -R "$${src%/debug}" $(TARGET) && cargo clean -p luacast && cargo clean -p luacast --release && cargo clean -p luacast --profile dist; }

build: | $(TARGET)
	cargo build --profile $(PROFILE)
	rm -rf $(APP) dist/icon.iconset
	mkdir -p $(APP)/Contents/MacOS $(APP)/Contents/Resources dist/icon.iconset
	cp $(TARGET)/$(PROFILE)/luacast $(APP)/Contents/MacOS/
	cp -R extensions $(APP)/Contents/Resources/extensions
	cp assets/Info.plist $(APP)/Contents/
	plutil -replace CFBundleShortVersionString -string $(VERSION) $(APP)/Contents/Info.plist
	for size in 16 32 128 256 512; do \
	  sips -z $$size $$size assets/icon.png --out dist/icon.iconset/icon_$${size}x$${size}.png >/dev/null && \
	  sips -z $$((size * 2)) $$((size * 2)) assets/icon.png --out dist/icon.iconset/icon_$${size}x$${size}@2x.png >/dev/null || exit 1; \
	done
	iconutil -c icns dist/icon.iconset -o $(APP)/Contents/Resources/icon.icns
# The hardened runtime notarization requires blocks Apple Events unless the app is entitled to them.
	$(SIGN) --options runtime --entitlements assets/entitlements.plist $(APP)
	rm -rf dist/icon.iconset
	du -sh $(APP)

# The image holds the app beside a link to /Applications, so installing is one drag in one window.
# ULMO is LZMA, which macOS opens since 10.15; the app needs 11. It gets a step of its own, as `create` in
# a compressed format leaves up to 3 MB of holes in the file, another amount each time.
release: PROFILE := dist
# Panic messages hold the path of each source file, here under ~/.cargo, which would ship the builder's user
# name. Cargo's `trim-paths` profile option does this too, but is still unstable.
release: export RUSTFLAGS := --remap-path-prefix=$(HOME)/=
release: build
	rm -rf dist/luacast.dmg dist/image dist/image.dmg
	mkdir -p dist/image
	cp -R $(APP) dist/image/
	ln -s /Applications dist/image/Applications
	hdiutil create -volname luacast -srcfolder dist/image -format UDRW dist/image.dmg >/dev/null
	hdiutil convert dist/image.dmg -format ULMO -o dist/luacast.dmg >/dev/null
	$(SIGN) dist/luacast.dmg
	rm -rf dist/image dist/image.dmg
	du -sh dist/luacast.dmg

run: build
	open $(APP)

# Runs the bare binary, which finds the built-in extensions only through LUACAST_BUILTIN_DIR.
dev: | $(TARGET)
	LUACAST_BUILTIN_DIR=$(CURDIR)/extensions cargo run

lint: | $(TARGET)
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings

fmt:
	cargo fmt

# NAME picks one file, tests/$(NAME).rs, and FILTER goes to cargo test; without NAME every file
# runs. Each test starts the real app, headless, so nothing takes the focus. DESKTOP=1 opens its
# window and adds the tests marked `needs the desktop`, which press keys and open other apps.
# Headless, each test has its own clipboard, so JOBS of a file's tests run at the same time. With a
# window they share the system clipboard and the global shortcut, so they run one at a time under a
# lock shared by every checkout, taken after compiling.
JOBS := 4
test: | $(TARGET)
	cargo test --no-run --test '$(or $(NAME),*)'
	$(if $(DESKTOP),LUACAST_DESKTOP=1 lockf -k /tmp/1search-e2e.lock) cargo test --no-fail-fast --test '$(or $(NAME),*)' -- $(if $(DESKTOP),--test-threads=1 --include-ignored,--test-threads=$(JOBS)) $(FILTER)

# Opens the launcher without a window, sends it the control commands in DO, and draws it to
# target/shot.png with its element tree in target/shot.json: make shot DO="'type cal' 'key cmd+k'"
shot: | $(TARGET)
	../.agents/skills/create-pr/app.py --headless .. $(TARGET)/shot.png toggle $(DO)
	@echo $(abspath $(TARGET))/shot.png
