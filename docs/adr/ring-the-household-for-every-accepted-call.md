---
date: 2026-12-20
---

# Ring the household for every accepted call

## Status

Proposed.

## Context

The AI reception answers a call and talks to the caller through the gateway's audio stream.
The call API of the next Rusterisk controls calls without an audio stream.
The home installation keeps the reception off, as the [earlier decision](keep-ordinary-calls-local-with-ai-off.md) describes.

## Decision

Remove the reception and ring the household for every number that no rule blocks.
Refuse settings that ask for the reception, and name `ai.reception` in the message.
Keep transcripts and summaries, which read the saved recording after a call.

## Alternatives

An audio stream in Rusterisk could keep the reception.
That design adds a second media path to the gateway for a feature that the home installation keeps off.

## Consequences

The server can't screen callers, record a message, or read text aloud.
An installation with `openai` needs one new setting before its next start.
Stored calls keep their earlier states.

## Confirmation

Test the refused settings, ringing with transcripts configured, and the end of an unanswered call.
Answer lab calls in the browser and from a simulated handset.
Reconsider when the call API offers an audio stream and an installation needs the reception.
