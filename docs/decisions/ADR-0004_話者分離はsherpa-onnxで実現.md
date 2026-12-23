# 0004. Use sherpa-onnx with pyannote segmentation-3.0 ONNX weights for diarization

- Status: Accepted
- Date: 2026-06-24

## Context

The product must identify who spoke when. Full `pyannote.audio` brings in PyTorch and the
Python packaging risk in [ADR-0003](./ADR-0003_MLをRust単一ランタイムに集約.md). sherpa-onnx combines pyannote segmentation converted to
ONNX with speaker embeddings and clustering. It has a Rust API and runs offline with ONNX Runtime.

## Decision

Use **sherpa-onnx**. Only the segmentation-3.0 weights come from pyannote. Embeddings and
clustering use a separate stack. This meets the speaker separation requirement without torch.

Offline diarization needs a known speaker count or a clustering threshold. Meetings have
unknown counts, so tune the threshold on real devices. Finding a usable threshold for
Japanese meetings matters more than a raw DER score.

If tuning fails, option C swaps the diarization trait implementation and starts a minimal
Python sidecar for full `pyannote.audio` on demand in Phase 2 only.

## Consequences

Keep pyannote segmentation quality and a single Rust runtime with Core ML acceleration on
Apple Silicon. Different embeddings and clustering can change results. Verify early and
tune the threshold first. Native Rust diarization such as speakrs could replace this once
ort 2.0 stabilizes.
