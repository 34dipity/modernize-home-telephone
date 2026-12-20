---
date: 2026-12-20
---

# Follow calls through the gateway call API

## Status

Proposed.

## Context

The telephone server builds each call from channels and bridges of the Asterisk REST Interface (ARI).
[Rusterisk](https://github.com/P4suta/Rusterisk/blob/main/docs/call-api.md) removed that interface and keeps the complete call itself.

## Decision

Use the gateway's Rust client at the commit that builds the gateway image.
Take the gateway's call identity as the call identity of the home.
Offer incoming calls to every phone, and let the handset ring when the server is away.
After a reconnection, adopt the calls that the gateway lists.
End a second call while the line is busy.
Count the recording limit of an adopted call from its start.

## Alternatives

Staying on version 0.1.0 keeps the tested server but retains four source patches and the removed interface.
A separate client in this repository avoids a Git dependency but can drift from the gateway.

## Consequences

The gateway decides which phone answers, so the console loses its takeover and dialing commands.
Building the server needs the public gateway repository.

## Confirmation

Run the lab, browser, deployment, and restart checks with received audio.
Reconsider the client if its commit and the gateway commit must differ.
