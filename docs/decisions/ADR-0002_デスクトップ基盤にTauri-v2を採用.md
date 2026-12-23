# 0002. Use Tauri v2 for the desktop app

- Status: Accepted
- Date: 2026-06-24

## Context

To keep basic use free and operating costs at $0, inference must run on the user's device.
A hosted web app would incur inference costs. Browser-only WASM/WebGPU would mean repeated
multi-gigabyte downloads and hardware-dependent performance on long recordings and Japanese
large-v3 transcription. A desktop app fits best.

Electron would let us reuse Next.js work but adds considerable weight. Tauri v2 provides a
small shell and tight integration with the native Rust ML stack ([ADR-0003](./ADR-0003_MLをRust単一ランタイムに集約.md)).

## Decision

Build the desktop app with **Tauri v2**.

## Consequences

- No hosting costs. Core ML and Metal provide native acceleration.
- Accept the learning curve of introducing Rust ([requirements](../product/requirements.md) §7).
- Installation, code signing and notarization are required ([spec](../engineering/spec.md) §14).
