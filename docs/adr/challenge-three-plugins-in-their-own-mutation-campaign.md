---
date: 2026-12-20
---

# Challenge three plugins in their own mutation campaign

## Status

Proposed.

## Context

The mutation campaign covered the telephone core and five verification functions.
A survey changed each decision of the archive and phonebook plugins, and 25 of 115 changes passed every native test.

## Decision

Run `just plugin-mutants` for the archive, notification, and phonebook plugins after the core campaign at the release gate.
Refuse a survivor, a timeout, and a campaign that skips a named plugin.
Bind the receipt to the plugin sources.

## Alternatives

One campaign for every crate keeps a single command.
A change in the telephone server takes about 80 seconds to check, so one bounded container can't finish that inventory.
Tests without a campaign let a later change reopen the gap.

## Consequences

Release verification gains one container run of at most 15 minutes.
The campaign leaves arguments of `ensure!` unchanged, so refusal tests still need review.
The AI reception plugin and the telephone server stay outside the campaign.

## Confirmation

The collector refuses a report that lacks one of the three plugins.
Reconsider the server boundary after the gateway adapter moves to the call API.
