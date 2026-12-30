# Build it yourself

[Back to the start page](../README.md)

You need [Rust](https://rustup.rs) with the MSVC build tools, [Node.js](https://nodejs.org) 22.12 or later, [CMake](https://cmake.org) and the [Vulkan SDK](https://vulkan.lunarg.com) (with `VULKAN_SDK` set).

```sh
npm ci
node scripts/release.mjs
```

The installer lands in `src-tauri/target/release/bundle/nsis`. Without the signing key of the project it is not signed for updates, but it works.

Checks, from `src-tauri`: `cargo test` and `cargo clippy --all-targets -- -D warnings`. After changing dependencies: `node scripts/notices.mjs`.

Your build looks for updates in this repository and would be replaced by the official one: change `endpoints` and `pubkey` in `src-tauri/tauri.conf.json` if you publish your own.

Made with [Tauri](https://tauri.app), [Vue](https://vuejs.org) and [transcribe.cpp](https://crates.io/crates/transcribe-cpp).
