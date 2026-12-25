# Operate the telephone

## Runtime and package

The deployment target is Raspberry Pi 4 or 5 running a 64-bit Linux operating system with Docker or rootless Podman and OpenSSL available.
Use Raspberry Pi OS Lite 64-bit for the intended installation.
Raspberry Pi documents headless network and SSH setup in its [getting started guide](https://www.raspberrypi.com/documentation/computers/getting-started.html).
Docker documents ARM64 support and installation for the underlying Debian release in its [Debian installation guide](https://docs.docker.com/engine/install/debian/).
Physical Pi boot, thermal behavior, and storage durability remain hardware acceptance work.

Build the package on a development machine with the repository and a Docker engine supporting Linux ARM64 builds.
The destination must be absent.

```sh
mise x -- just package .local/package
```

The package contains the statically linked ARM64 `homephone` executable, app and gateway images, release fingerprints, and a checksum manifest.
It includes the project and Rusterisk sources used for the build.
Project code uses the root dual license.
Rusterisk, Debian components, and bundled sound recordings keep their respective upstream terms.
Manufacturer originals remain outside the package.
The [third-party notices](../THIRD_PARTY_NOTICES.md) describe the source boundary.

Copy the package to the Pi and run the following commands from a directory owned by the service user.
Replace the documentation address and origin with the Pi's observed local network address and private HTTPS origin.
The installation directory must be empty or absent.

```sh
install -m 755 package/homephone ./homephone
./homephone init --production --directory ./telephone --address 192.0.2.10 --origin https://phone.example.ts.net
./homephone install --package ./package --directory ./telephone
```

Initialization creates private configuration, gateway and browser passwords, administration credentials, WebRTC certificate keys, and push signing keys.
Production initialization keeps AI off for ordinary calls.
To add transcripts and summaries with the [AI plugin](plugins.md), select `openai` for `ai.provider`, set `ai.reception` to `false`, and add `OPENAI_API_KEY` to `telephone/config/secrets.env` using an editor.
The file contains literal assignments that the server parses as data.
The parser rejects shell syntax and duplicate assignments.
Keep the generated credentials when changing configuration.

The HTTP listener binds to `127.0.0.1:8787`.
Production browser access requires HTTPS and a Tailscale identity supplied by Serve.
The tailnet policy authorizes access to the management port without an app user list.
Configurations from earlier releases can keep `allowed_users`, which the server reads and ignores, so an update and its rollback both accept them.
The administration token remains available on the loopback management path.
[Tailscale Serve](https://tailscale.com/docs/reference/tailscale-cli/serve) can provide the private HTTPS endpoint and identity headers.

```sh
tailscale serve --bg http://127.0.0.1:8787
./homephone boot --directory ./telephone
./homephone doctor --directory ./telephone
```

Serve carries HTTP and Session Initiation Protocol (SIP) signaling over WebSocket.
WebRTC audio uses Interactive Connectivity Establishment (ICE) to choose a media path.
The gateway binds browser media to the address supplied to `init --address`, which must belong to a network interface on the Pi.
The path must reach the Pi's Real-time Transport Protocol (RTP) range, 10000 through 10099, over the User Datagram Protocol (UDP).
The HT813 needs local network access to port 5060 for SIP over UDP and the RTP range.
The gateway listens for the HT813 on the same address, so set the HT813 SIP server to that address.
Rusterisk serves its [call API](https://github.com/34dipity/Rusterisk/blob/main/docs/call-api.md) on loopback port 8088.
The gateway reads `config/gateway/rusterisk.toml`, keeps its call history under `gateway`, and stores recorded wave files under `spool/recording`.
The gateway answers an outside call only for the number `home`, which the generated HT813 settings name as the user of `Unconditional Call Forward to VoIP`.
Earlier releases accepted every number, so check the HT813 before an update.
Use the administration executable from the candidate package when upgrading an earlier installation.
The first start writes `config/gateway/rusterisk.toml` from the managed credentials and the advertised address.
If you changed `config/rusterisk` or the Asterisk files, the update stops and asks for a matching `config/gateway/rusterisk.toml`.
Earlier releases could listen on every address, which ended each answered call after 32 seconds.
The written settings name the advertised address, and the `doctor` command fails for an address that phones can't use.
Set `timers.ringing_seconds` below 60 before an update, because the server refuses the earlier range of up to 3600 seconds.
The gateway ends an unanswered call after 60 seconds, so a longer limit has no effect.
Remove a customized `sip.carrier_endpoint`, `sip.browser_endpoint`, `sip.handset_endpoint`, or `[ari]` setting from `homephone.toml`, because the gateway settings replace them.
The original configuration and recorded wave files remain available to the previous release during rollback.
Tailnet audio reachability and the local network firewall belong to installation acceptance.

## Supervise boot

Generate a systemd unit using the actual absolute executable path and service user.
The generated unit waits for Docker and the network, starts through the recovery-aware `boot` command, and stops the owned containers through `stop`.
The unit repeats a failed start every five seconds, because the gateway address can appear after the HT813 finishes starting.
Replace a unit from an earlier release to add the retry.
After a failed start, stop the systemd service before you run `stop`, because a pending retry can start the containers again.

```sh
./homephone unit --directory ./telephone --binary "$(pwd)/homephone" --user "$(id -un)" --output ./homephone.service
sudo install -m 644 ./homephone.service /etc/systemd/system/homephone.service
sudo systemctl daemon-reload
sudo systemctl enable --now homephone.service
```

The service user must already be able to use the Docker engine.
Runtime containers use the installation's user identity, read-only images, bounded memory and CPU, and bounded Docker logs.
The Pi runs prebuilt images and doesn't need the Rust or Node.js toolchain.

## Rootless containers

Use an unprivileged service account with subordinate user and group mappings, a running systemd user manager, and lingering configured by the machine baseline.
The account needs delegated CPU, memory, and process controllers.
Podman's [`keep-id` namespace](https://docs.podman.io/en/v5.4.2/markdown/podman-run.1.html#userns-mode) preserves private file access without changing ownership.
Select the engine for every administration command.
The generated user unit retains the selection and uses the recovery-aware lifecycle.

```sh
export HOMEPHONE_CONTAINER_ENGINE=podman
./homephone install --package ./package --directory ./telephone
./homephone unit --engine podman --directory ./telephone --binary "$(pwd)/homephone" --user "$(id -un)" --output ./homephone.service
install -m 644 ./homephone.service ~/.config/systemd/user/homephone.service
systemctl --user daemon-reload
systemctl --user enable --now homephone.service
./homephone doctor --directory ./telephone
```

The manager uses Podman's bounded file logger and Docker's rotated JSON logger.
The public `stop` operation refuses while a person is on a call.
It also refuses while the running gateway can have a call that the server misses.
If nobody talks, stop the gateway container that the message names, and repeat the operation.
From this check until the gateway stopped, the server ends each new call.
For an operator restart, run `stop` and continue to `boot` only after a successful stop.
Keep administrative recovery available independently of the telephone service.

Add `config/ht813-console.toml` to supervise the optional [gateway console](ht813-console.md) from the app image.
Use `/opt/homephone/console/dist` for its asset path inside the container.
The console binds to its configured loopback listener and keeps its own device sessions.
Configuration and static assets must pass startup checks before the installation becomes ready.

## Preserve and recover data

Backups contain credentials, call metadata, locally stored recordings, gateway spool files, and the data that the gateway keeps for itself.
NAS audio requires a separate NAS backup alongside the preserved archive configuration and receipts.
Take the NAS backup right after the app backup without deleting calls in between, as the [recording guide](recordings.md) describes.
Store backups as private artifacts.
The manager refuses backup during an active call and refuses to overwrite an existing destination.
It creates a consistent SQLite snapshot during maintenance, verifies the file inventory, and resumes after publication.
The phones still ring during maintenance, and the history omits those calls.
An update keeps the old version when such a call starts during its backup and continues after it.
From its last check until the old gateway stopped, the server ends each new call.
A failed candidate stops even during a call, because the earlier version has to return.

```sh
./homephone backup --directory ./telephone --output ./backups/before-update
./candidate-package/homephone update --directory ./telephone --package ./candidate-package --backup ./backups/update-transaction &&
  install -m 755 ./candidate-package/homephone ./homephone
```

Each backup destination must identify an absent path.
The `install` command copies the candidate executable to the path that systemd uses after a successful update.
If the update stops before completion, run `./candidate-package/homephone boot --directory ./telephone` to recover before replacing the service executable.
An update writes its journal only after the server closed the line, so an earlier interruption leaves the old gateway and its calls alone.
It stops the old service only after backup succeeds, and commits a candidate only after its event consumer and gateway reconciliation are ready.
A failed candidate restores the previous installation before accepting calls.
The manager removes the journal and synchronizes its parent directory before sending a request to reopen admission.
If journal retirement fails, the service remains quiesced.

```sh
./homephone boot --directory ./telephone
./homephone restore --backup ./backups/before-update --directory ./restored-telephone
./homephone rollback --directory ./telephone --snapshot ./backups/before-update --backup ./backups/before-rollback
```

`boot` recovers an interrupted operation before reopening the line.
Backup, installation, and replacement refuse a pending recovery journal.
A fresh restore receives a new installation identity and refuses an occupied destination.
Only one installation may own the configured HTTP and SIP ports at a time.
Restoring an earlier snapshot intentionally restores its earlier call history.

A committed update or rollback keeps the images of the running release and the release it replaced.
It then removes every other `homephone-app` and `homephone-gateway` source image that no container uses.
A removal failure reports an error after the commit, and the new release keeps running.
Keep one installation in each container engine store, because the manager can't see the releases of another installation without containers.
Before rolling back to an older backup, load its release images with `docker load --input PACKAGE/app.tar` and `docker load --input PACKAGE/gateway.tar`.
Keep the package directories of the running and previous releases, and delete older package directories after a successful update.

The default recording policy keeps finished recordings for 30 days with a 4 GiB quota.
Explicit [NAS recording](recordings.md) uses manual retention and a bounded local spool instead of the default expiry policy.
Capture and quota enforcement continue independently of slow transcription or summary requests.
Active and quarantined calls remain protected until gateway cleanup releases ownership.
The policy can temporarily exceed the quota while a protected recording remains active.
The [hardware acceptance procedure](hardware-acceptance.md) covers the physical telephone connection and recovery fallback.
