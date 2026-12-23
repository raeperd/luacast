# The app's targets live in app/Makefile. Only build adds the website, so building the app from
# source never needs Node or pnpm.
.PHONY: build release run dev lint fmt test shot website

build: website
	$(MAKE) -C app build

release run dev lint fmt test shot:
	$(MAKE) -C app $@

website:
	cd website && pnpm install --frozen-lockfile && pnpm build
