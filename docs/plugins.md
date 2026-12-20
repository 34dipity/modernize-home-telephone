# Optional call plugins

The host owns line admission, call transitions, gateway channels and bridges, persistent events, and delivery checkpoints.
Optional implementations live in independent Rust crates.
Each plugin must remain independent of the server, administration tool, and other plugins.
The fast gate checks the dependency graph and compiles every host feature combination with warnings refused.
It also runs the server tests without optional features.
Without that feature, the default AI provider is `disabled`.

The `plugin-ai` Cargo feature selects `phone-plugin-ai`.
Select `openai` for `ai.provider`, set `ai.reception` to `false`, and provide the credentials to add a transcript and a summary to each recorded call.
The server no longer answers calls by itself, so it refuses settings that ask for the AI reception.
The [reception decision](adr/ring-the-household-for-every-accepted-call.md) explains the change.
The `plugin-ntfy` feature selects `phone-plugin-ntfy`.
Add `notifications.ntfy` and its publisher token to enable incoming-call publication.
The `plugin-nas` feature selects `phone-plugin-nas`.
Explicit `recording` configuration enables call recording independently of `plugin-ai`.
Add `recording.nas` and its credentials to transfer verified audio to the NAS.
The `plugin-phonebook` feature selects `phone-plugin-phonebook`.
Run `sync-phonebook` to name incoming callers from a local [Public Phonebook](phonebook.md) copy.

All four implementations are available in the standard image.
Production initialization keeps AI off and omits explicit call recording configuration.
Explicit block rules still apply, and unanswered calls end without a recorded message.

```toml
[ai]
provider = "disabled"
```

Build without optional implementations, or select the required plugins.

```sh
mise x -- cargo build --locked -p phone-server --no-default-features
mise x -- cargo build --locked -p phone-server --no-default-features --features plugin-ntfy
```

Use `disabled` for `ai.provider` when the AI implementation is absent.
Omit `notifications.ntfy` when the ntfy implementation is absent.
Omit `recording.nas` when the NAS implementation is absent.
The configuration checker rejects malformed settings.
During call-service startup, unavailable ntfy credentials leave its publisher off and produce a diagnostic without preventing ordinary calls.
Notification requests run outside call admission and keep their bounded timeout, retry, and durable acknowledgement rules.
Unavailable NAS credentials defer archive work without disabling ntfy or ordinary calls.
The [recording guide](recordings.md) describes bounded capture, manual retention, playback, and deletion recovery.
The [notification guide](notifications.md) describes the payload and delivery limits.

The plugin APIs are statically linked Rust interfaces with shared process memory.
Independent processes require an authenticated protocol and coordinated cancellation and recovery.
The [architecture decision](adr/compile-optional-features-as-independent-rust-plugins.md) records the boundary.
