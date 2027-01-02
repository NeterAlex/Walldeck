# Changelog

## [0.10.1](https://github.com/NeterAlex/Walldeck/compare/v0.10.0...v0.10.1) (2027-01-02)


### 🐛 问题修复

* Rust best-practices remediation, hot-path optimizations, and clippy guardrails ([#37](https://github.com/NeterAlex/Walldeck/issues/37)) ([6bab4de](https://github.com/NeterAlex/Walldeck/commit/6bab4def1fa5b8c930451b2eaa0fa57ca4d1b83b))


### ♻️ 重构与架构

* simplify and optimize workspace crates (phases 1-5) ([#36](https://github.com/NeterAlex/Walldeck/issues/36)) ([fd04a49](https://github.com/NeterAlex/Walldeck/commit/fd04a4906f551e8758d04a205b420c0a8938ddad))
* split application.rs, decompose UI renders, and group MainWindow fields ([#39](https://github.com/NeterAlex/Walldeck/issues/39)) ([a396ede](https://github.com/NeterAlex/Walldeck/commit/a396ede74bf46c7971165705530ec28a5806cbae))

## [0.10.0](https://github.com/NeterAlex/Walldeck/compare/v0.9.0...v0.10.0) (2027-01-01)


### ✨ 新功能

* **ui:** UI UX Pro Max 2.x accessibility, contrast, and interaction polish ([#33](https://github.com/NeterAlex/Walldeck/issues/33)) ([66c3c99](https://github.com/NeterAlex/Walldeck/commit/66c3c9929451a785e0bb71fb485a926efa711d85))
* **ui:** UI/UX Pro Max 2.0 and GPUI-kit polish pass ([#35](https://github.com/NeterAlex/Walldeck/issues/35)) ([bbdb4ec](https://github.com/NeterAlex/Walldeck/commit/bbdb4eccc9692cf0876b544375a8bd4fb316c020))

## [0.9.0](https://github.com/NeterAlex/Walldeck/compare/v0.8.2...v0.9.0) (2027-01-01)


### ✨ 新功能

* **ui:** add interactive animations, motion mode, and toast notifications ([#31](https://github.com/NeterAlex/Walldeck/issues/31)) ([116b8b9](https://github.com/NeterAlex/Walldeck/commit/116b8b967bb03ff17f47f87b901f5efc91f38ee0))

## [0.8.2](https://github.com/NeterAlex/Walldeck/compare/v0.8.1...v0.8.2) (2027-01-01)


### 🐛 问题修复

* **app-platform:** restore transitive windows feature gates and RPC_S_SERVER_UNAVAILABLE constant ([dbe7e46](https://github.com/NeterAlex/Walldeck/commit/dbe7e465314ed935c5f031a64ef2446880d77b3a))
* **app-ui:** avoid duplicate RT_MANIFEST already embedded by gpui.lib ([73df42f](https://github.com/NeterAlex/Walldeck/commit/73df42f38d4d53b7dc5ef1295c99e6d3925f3322))
* **app-ui:** normalize card preview types and use presentation().is_masked() ([48049ed](https://github.com/NeterAlex/Walldeck/commit/48049ed43390b36384a929f010d092958251ca0c))
* **app-ui:** resolve trait and unused import errors from Phase C split ([c6408d1](https://github.com/NeterAlex/Walldeck/commit/c6408d1fa438cb9ce7f41ca3f767af866df9e0df))
* **app-ui:** satisfy clippy::drop_non_drop in event_queue test ([7f4bfcd](https://github.com/NeterAlex/Walldeck/commit/7f4bfcdda75b8076814c366f6fac6d47a6cedf72))
* complete Phase A safety, error-reporting, and masking fixes ([6e1c462](https://github.com/NeterAlex/Walldeck/commit/6e1c4625ee8434c27c5f49543bf59a47e50175d1))
* Phase A 正确性、安全与错误反馈补漏 ([923a1a8](https://github.com/NeterAlex/Walldeck/commit/923a1a844ba1f4ec6895b850abe0985d3588c30d))
* resolve tray shutdown deadlock, CJK path slice panic, and SOCKS5 proxy feature ([#27](https://github.com/NeterAlex/Walldeck/issues/27)) ([cf2142e](https://github.com/NeterAlex/Walldeck/commit/cf2142e36a4dd70550998b8b9d9a292c331118f6))


### ♻️ 重构与架构

* apply GPUI-KIT 1.1.0 best practices across app-core and app-ui ([#28](https://github.com/NeterAlex/Walldeck/issues/28)) ([05ba65a](https://github.com/NeterAlex/Walldeck/commit/05ba65a89ab67cb06e1f1b27c1bd4a9d5ea92a32))
* Phase C deduplication, UI splits, theme cache, and a11y ([c3044f9](https://github.com/NeterAlex/Walldeck/commit/c3044f901919b3cd3262bb581be342d09894eca3))
* Phase C deduplication, UI splits, theme cache, and a11y ([3c94981](https://github.com/NeterAlex/Walldeck/commit/3c9498175736918e2d6b7f98c672fdaf71c843e0))

## [0.8.1](https://github.com/NeterAlex/Walldeck/compare/v0.8.0...v0.8.1) (2026-12-31)


### 🐛 问题修复

* **app-ui:** resolve Windows clippy unused imports, dead method, and recv naming ([c59c850](https://github.com/NeterAlex/Walldeck/commit/c59c850d0c2a2ba1568804b7ff35340e7b45c19a))


### ♻️ 重构与架构

* harden crates, split main_window, and format workspace ([7d335ae](https://github.com/NeterAlex/Walldeck/commit/7d335ae68b005d6a1be22f15bf6cc87e445a9ab7))
* 最佳实践加固、拆分 main_window 并全仓格式化 ([f4b00ae](https://github.com/NeterAlex/Walldeck/commit/f4b00ae42fe3e157a7e08811fefd149083776f91))

## [0.8.0](https://github.com/NeterAlex/Walldeck/compare/v0.7.0...v0.8.0) (2026-12-29)


### ✨ 新功能

* add SFW Konachan anime wallpaper source and remote thumbnail downscaling ([8996873](https://github.com/NeterAlex/Walldeck/commit/8996873b7382dd01b604e0390a9dc3b9982b44ca))


### 🐛 问题修复

* rename anime source labels to Konachan and tolerate null JSON fields ([9e5de65](https://github.com/NeterAlex/Walldeck/commit/9e5de6599a8fdad2cf169dbb8d3826ab6405a192))
* sniff thumbnail format for downscaling, block negated meta-tags, and scope API keys ([988f477](https://github.com/NeterAlex/Walldeck/commit/988f477e1784fb1189c510e1e82543626f9ad716))

## [0.7.0](https://github.com/NeterAlex/Walldeck/compare/v0.6.0...v0.7.0) (2026-12-29)


### ✨ 新功能

* add blacklist UI, lock screen sync, tray hotkeys, purity toggles, and explorer reveal ([f5780a1](https://github.com/NeterAlex/Walldeck/commit/f5780a180996b6a4dccc39c33dc7baef59537084))
* add contextual filter popover, search suggestions, active chips, and provider filters ([9ef4619](https://github.com/NeterAlex/Walldeck/commit/9ef46191f2f7e3d5221041004467f1846c6274a4))
* add smooth infinite scroll with per-tab pagination, Bing archive append, and snapshot caching ([02f8bf0](https://github.com/NeterAlex/Walldeck/commit/02f8bf01c83198a82e15a20e0b4b29a47b655e5f))


### 🐛 问题修复

* drop per-frame flag clones, guard deferred auto-load, and refine Bing search footer ([fe2c493](https://github.com/NeterAlex/Walldeck/commit/fe2c49330b0ec1f75ed18f352e5674cca065becc))
* handle portrait resolution filtering, Wallhaven palette hexes, popover layout, and empty states ([a66ed9d](https://github.com/NeterAlex/Walldeck/commit/a66ed9d29f4e5a91f7bb219174af564710c2c7a8))
* surface hotkey conflicts, validate explorer dir, and detach tray lock screen ([49b2e9f](https://github.com/NeterAlex/Walldeck/commit/49b2e9ffa04ca4fadc0a2a592c05534402858c5b))

## [0.6.0](https://github.com/NeterAlex/Walldeck/compare/v0.5.1...v0.6.0) (2026-12-29)


### ✨ 新功能

* add Windows 11 lock screen wallpaper support ([4c18f6d](https://github.com/NeterAlex/Walldeck/commit/4c18f6d87ae55c89f182f952450e32205f9b90ce))


### 🐛 问题修复

* flush jpeg writer, clear readonly lock screen copies, reject empty files ([2bbf27b](https://github.com/NeterAlex/Walldeck/commit/2bbf27b109a34020302828d06d7d4bdd54ea4bec))
* harden lock screen paths, format sniffing, errors, and card spacing ([73eed9d](https://github.com/NeterAlex/Walldeck/commit/73eed9d3949084150e2f92fbaa3913f6824c4fd5))
* persist lock screen state before returning to UI window ([54be96a](https://github.com/NeterAlex/Walldeck/commit/54be96ae8d4c31eda616c693608c726f3c635bbc))

## [0.5.1](https://github.com/NeterAlex/Walldeck/compare/v0.5.0...v0.5.1) (2026-12-28)


### 🐛 问题修复

* unify Bing search cache and guard stale tab loads ([4b3ccc8](https://github.com/NeterAlex/Walldeck/commit/4b3ccc8fd8569bd800e2b64147dd8e0804194c72))


### ♻️ 重构与架构

* merge Bing daily and archive into a unified Bing page ([df4daf7](https://github.com/NeterAlex/Walldeck/commit/df4daf707a81bd4e8b7eccd27d781a2c4a9eb8c4))

## [0.5.0](https://github.com/NeterAlex/Walldeck/compare/v0.4.1...v0.5.0) (2026-12-28)


### ✨ 新功能

* add monthly Bing archive page with year-month pager ([b546657](https://github.com/NeterAlex/Walldeck/commit/b54665710b5ebdd30a4da9de0c80cfec71d751c9))


### 🐛 问题修复

* harden Bing archive search, thumbnail fallback, and tab races ([c26bf52](https://github.com/NeterAlex/Walldeck/commit/c26bf5234f75445a492d8d2542afebdb56c88f33))

## [0.4.1](https://github.com/NeterAlex/Walldeck/compare/v0.4.0...v0.4.1) (2026-12-28)


### 🐛 问题修复

* **ci:** split release-please steps to avoid draft release loop ([be57bf2](https://github.com/NeterAlex/Walldeck/commit/be57bf21b29805c7e15b801ce72f41b66a5c35bb))
* enable DWM frame extension and clear Acrylic backdrop conflict ([0224af6](https://github.com/NeterAlex/Walldeck/commit/0224af685847c52d8e6e0a4d18b5f57f01d0ef5e))
* override gpui-component Root background to expose system backdrops ([72dc005](https://github.com/NeterAlex/Walldeck/commit/72dc0057a741139a3c36bdc2be859e959d57c29e))
* strip WS_SYSMENU to hide duplicate DWM caption buttons ([c13c4c8](https://github.com/NeterAlex/Walldeck/commit/c13c4c8218be8c3711e95b759fc496dec34ca3de))

## [0.4.0](https://github.com/NeterAlex/Walldeck/compare/v0.3.0...v0.4.0) (2026-12-28)


### ✨ 新功能

* upgrade main window and gallery UI craft ([ba2e9ad](https://github.com/NeterAlex/Walldeck/commit/ba2e9ada0deba85f4a10422b07bdacb74ab7b627))


### 🐛 问题修复

* polish CSD controls, narrow topbar, and DWM theme sync ([1ccdb6e](https://github.com/NeterAlex/Walldeck/commit/1ccdb6e10ae0bb769cd56ea9caf951b63f88239a))

## [0.3.0](https://github.com/NeterAlex/Walldeck/compare/v0.2.0...v0.3.0) (2026-12-28)


### ✨ 新功能

* add click-to-preview wallpaper overlay ([a0e3f4d](https://github.com/NeterAlex/Walldeck/commit/a0e3f4dd4c851a7692461665bb05917ca06bfdc5))
* add Phase 2 Win11 backdrop, theme-synced rotation, and Pexels/Unsplash BYOK providers ([d15d77c](https://github.com/NeterAlex/Walldeck/commit/d15d77c7d3134d3994c1f79ad75d97ae7b555dda))
* implement Walldeck Windows 11 static wallpaper app (Stages 0-4) ([19e4fa2](https://github.com/NeterAlex/Walldeck/commit/19e4fa28aec5730662f82fe5a4ad9f5917dc4593))
* redesign settings UI with two-column layout and folder picker ([a280127](https://github.com/NeterAlex/Walldeck/commit/a280127551d65209caf569d0bbb60ff1aa0e62eb))


### 🐛 问题修复

* address review issues in settings, proxy, dialog, and service ([6ebb3ef](https://github.com/NeterAlex/Walldeck/commit/6ebb3ef6c5b8e02e07299c67ddb9877e8f70188e))


### ♻️ 重构与架构

* introduce app-domain layer and ApplicationService ([d846a1c](https://github.com/NeterAlex/Walldeck/commit/d846a1c1290ad932758a13e37dca10c174bb4a3e))


### 📝 文档更新

* add project README ([d8386de](https://github.com/NeterAlex/Walldeck/commit/d8386de9e261eef88bc3b8bb0cef4760d7986b18))
* rewrite README for end users ([6c9286c](https://github.com/NeterAlex/Walldeck/commit/6c9286c90eead5067046216445240bfb70440d63))


### 🧰 构建与依赖

* **deps:** bump actions/attest-build-provenance from 3.0.0 to 4.2.2 ([0fc85b2](https://github.com/NeterAlex/Walldeck/commit/0fc85b27943a0fe6dd6e411c4cbe3240509d3a4e))
* **deps:** bump actions/attest-build-provenance from 3.0.0 to 4.2.2 ([d0c0de4](https://github.com/NeterAlex/Walldeck/commit/d0c0de4161c2dda10583d7ae668dc758192a64dc))
* **deps:** bump actions/checkout from 4.4.0 to 7.0.1 ([3b67953](https://github.com/NeterAlex/Walldeck/commit/3b679536016b8f168800e70cdea620ee703c09b4))
* **deps:** bump actions/checkout from 4.4.0 to 7.0.1 ([f503a00](https://github.com/NeterAlex/Walldeck/commit/f503a0031b6efa0aa2250af47d6bf6d5ea3eca9f))
* **deps:** bump googleapis/release-please-action from 4.4.1 to 5.0.4 ([1f51de7](https://github.com/NeterAlex/Walldeck/commit/1f51de79a6dcbffb7af86165724624753892ea80))
* **deps:** bump googleapis/release-please-action from 4.4.1 to 5.0.4 ([9d2f96a](https://github.com/NeterAlex/Walldeck/commit/9d2f96a6a1cb327524e8bad55dbd1d90caaf391c))
* **deps:** bump windows from 0.62.2 to 0.101.0 ([fb0a613](https://github.com/NeterAlex/Walldeck/commit/fb0a613652c4b8d0a700324e554e09933d947d9d))
* **deps:** bump windows from 0.62.2 to 0.101.0 ([5a916d7](https://github.com/NeterAlex/Walldeck/commit/5a916d7b846af487d83ee9fcc1ecc4479583ec55))


### 🔧 CI 工作流

* add release-please workflow and Windows CI ([f427479](https://github.com/NeterAlex/Walldeck/commit/f4274797a56b9c3f60a195e7af2d5f76d31b69e5))

## [0.2.0](https://github.com/NeterAlex/Walldeck/compare/v0.1.0...v0.2.0) (2026-12-28)


### ✨ 新功能

* add click-to-preview wallpaper overlay ([a0e3f4d](https://github.com/NeterAlex/Walldeck/commit/a0e3f4dd4c851a7692461665bb05917ca06bfdc5))
* add Phase 2 Win11 backdrop, theme-synced rotation, and Pexels/Unsplash BYOK providers ([d15d77c](https://github.com/NeterAlex/Walldeck/commit/d15d77c7d3134d3994c1f79ad75d97ae7b555dda))
* implement Walldeck Windows 11 static wallpaper app (Stages 0-4) ([19e4fa2](https://github.com/NeterAlex/Walldeck/commit/19e4fa28aec5730662f82fe5a4ad9f5917dc4593))


### ♻️ 重构与架构

* introduce app-domain layer and ApplicationService ([d846a1c](https://github.com/NeterAlex/Walldeck/commit/d846a1c1290ad932758a13e37dca10c174bb4a3e))


### 📝 文档更新

* add project README ([d8386de](https://github.com/NeterAlex/Walldeck/commit/d8386de9e261eef88bc3b8bb0cef4760d7986b18))
* rewrite README for end users ([6c9286c](https://github.com/NeterAlex/Walldeck/commit/6c9286c90eead5067046216445240bfb70440d63))


### 🔧 CI 工作流

* add release-please workflow and Windows CI ([f427479](https://github.com/NeterAlex/Walldeck/commit/f4274797a56b9c3f60a195e7af2d5f76d31b69e5))
