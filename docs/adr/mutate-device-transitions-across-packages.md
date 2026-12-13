---
date: 2026-12-13
---

# Mutate device transitions across packages

## Status

Proposed.

## Context

The [core diff](mutate-the-core-lines-that-changed-since-the-last-full-campaign.md) misses board and runtime changes.
A disconnect can invalidate an earlier report in unchanged code.

## Decision

Run mutations on changed lines in the core, board, sockets, host protocol, and runtime packages.
Include complete input, link, and update transitions.
Split each package into [shards](https://mutants.rs/shards.html) within the container limits.
Keep full campaigns after integration and before release.

Extend [receipt coverage](hash-the-packages-that-a-bounded-suite-builds-into-its-receipt.md) to selected packages, tests, embedded files, and workspace build settings.
Bind the test selection to the inventory.

## Alternatives

The previous scope costs less but misses faults outside the core.
A full campaign per edit repeats unrelated tests.

## Consequences

A test change invalidates the mutation result.
A timeout leaves the result open.

## Confirmation

Compare selected files with the checkout.
Test stale receipts and changes outside the diff.
Revisit the split when a shard exceeds its time limit.
