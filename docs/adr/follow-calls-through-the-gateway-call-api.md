---
date: 2026-12-20
---

# Follow calls through the gateway call API

## Status

Proposed.

## Context

The telephone server builds each call from the channels of the Asterisk REST Interface (ARI).
[Rusterisk](https://github.com/P4suta/Rusterisk/blob/main/docs/call-api.md) removed that interface and keeps the complete call itself.

## Decision

Use the gateway's Rust client at the commit that builds the gateway image.
Take the gateway's call identity instead of [channel fingerprints](consume-gateway-ingress-identities-before-publishing-calls.md).
Keep separate settings and data for each gateway, so a rollback finds its own files.
Offer incoming calls to every phone, and let the handset ring when the server is away.
After a reconnection, continue the recorded call that the gateway lists.
End a second call while the line is busy.
Count the recording limit of an adopted call from its start.

## Alternatives

Staying on version 0.1.0 keeps the tested server but retains four source patches.
A separate client in this repository avoids a Git dependency but can drift from the gateway.

## Consequences

The gateway decides which phone answers, so the console loses its takeover and dialing commands.
Building the server needs the public gateway repository.

## Confirmation

Run the lab, browser, deployment, and restart checks with received audio.
Reconsider the client if its commit and the gateway commit must differ.
