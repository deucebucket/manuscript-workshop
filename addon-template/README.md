# Add-on template: page checklist

A complete, minimal add-on: one toggle per item in `settings.items`, with each
page's ticks saved in the add-on's own records (`records:addon.checklist`).
Copy this directory to start your own add-on; rename `id`, `name` and `entry`
in `addon.toml` and the package name in `Cargo.toml`.

```sh
rustup target add wasm32-unknown-unknown   # once
cargo test                                 # native unit tests with a fake host
cargo build --release --target wasm32-unknown-unknown
```

Install and approve it as described in [docs/addons/README.md](../docs/addons/README.md).
If you copy the template outside this repository, change the `ws-addon-sdk`
path dependency in `Cargo.toml` to your checkout of the workshop.
