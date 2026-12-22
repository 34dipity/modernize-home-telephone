# Exercise the local telephone lab

Install the pinned tools with `mise install` and provide a Docker engine capable of running Linux ARM64 containers with host networking.
OrbStack supplies the engine on the development Mac.
On Linux, use Docker Engine and enable ARM64 emulation when the host architecture differs.
The lab binds HTTP to loopback and writes a fixed transcript and summary instead of asking an AI provider.
The Session Initiation Protocol (SIP) listener and the call API also use loopback.
It places no calls on a public telephone network.

```sh
mise x -- just lab
```

The command initializes `.local/telephone` when absent, builds the app and Rusterisk images, and starts the managed installation.
Open `http://localhost:8787` to enable browser audio, inspect history, and replay recordings.
Grant microphone access before starting browser calls.

```sh
mise x -- just lab-call 0312345678 30 20
```

The command calls the lab from a simulated telephone line with the credentials of the telephone adapter.
The caller waits up to 30 seconds for an answer, plays a tone for 20 seconds, and hangs up.
A caller without an answer gives up and cancels the call.
The browser command runs pinned Chromium on the same Linux loopback network as the gateway and supplies a microphone recording.

```sh
mise x -- just check
mise x -- just security
mise x -- just browser
mise x -- just deployment
```

The browser command starts a bounded SIPp responder using the User Datagram Protocol (UDP) on loopback port 5070.
The responder echoes Real-time Transport Protocol (RTP) media on port 6000.
The fixture leaves the adjacent control port closed while the browser checks the echoed audio.
The browser suite verifies outgoing calls, answered and abandoned incoming calls, hold, resume, number rules, recording, accessibility, and narrow layout.
It then restarts the gateway and calls a simulated handset that registered before the restart.
The handset must ring without another registration and stop after the caller gives up.
SIPp must report exactly one completed dialog and no failed or active call.

Deployment rehearsal requires an idle mock installation built from the current sources.
It registers a simulated handset that answers a sample call, keeps the recording, replaces the running service, rejects an invalid candidate, recovers an interrupted update, and boots a restored installation with a different identity.
The rehearsal compares recording hashes and returns service to the original lab installation.
Artifacts remain under `.cache/deployment` for inspection.

```sh
mise x -- cargo xtask doctor --directory .local/telephone
mise x -- cargo xtask stop --directory .local/telephone
```

Rebuild the lab after a source change before running browser or deployment verification.
The gate rejects images associated with a different source identity.
Run `boot` to recover an interrupted administrative operation before backup or replacement.
Use [the assurance contracts](assurance.md) for the heavier checks and the meaning of each verdict.
