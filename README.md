# Fabric Carpet — Horizon Native Mod

A Horizon Rust (`native-mod`) port inspired by [gnembon/fabric-carpet](https://github.com/gnembon/fabric-carpet) (`MIT`), bundled with the official 512×512 PNG logo (`icon.png`).

## What's Included
- **`src/metrics.rs`** — Rolling MSPT/TPS `TickMeter` and color-keyed `HopperCounters` ledger.
- **`src/config.rs`** — Classic space-separated `config/carpet.conf` persistence (`flippinCactus`, `accurateBlockPlacement`, `creativeNoClip`, `renewableSand`, `stackableShulkerBoxes`, `hopperCounters`, `tickRate`, `debugChunkGrid`).
- **`src/lib.rs`** — Technical settings panel (`F10`, rebindable), live TPS/MSPT HUD badge, counter reset, and 3D chunk-grid overlay.
- **`icon.png`** — Official 512×512 PNG logo from `gnembon/fabric-carpet` (13 KiB).

## Build & Check Locally
```sh
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/fabric_carpet-0.1.0.hmod
```

## Horizon SDK Scope Note
Server-side Carpet mechanics (`/tick`, `creativeNoClip`, `renewableSand`, live hopper interception) await Horizon exposing server world/tick hooks. Client-side TPS/MSPT telemetry, `carpet.conf` rule management, and the chunk-grid overlay work directly against Horizon `mod_api` (`0.2`).
